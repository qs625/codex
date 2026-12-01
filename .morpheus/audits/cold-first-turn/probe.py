"""Cold first-turn attribution probe for app-server.

One sample = one fresh app-server process with an isolated MORPHEUS_HOME.
Runs `turn/start` N times on a copied real rollout and records, per turn:

  * ack_ms              - turn/start response (handler)
  * first_provider_ms   - when the mock provider actually received a request
  * turn_done_ms        - when turn/completed arrived
  * every phase row the runtime writes to logs_2.sqlite

Never aggregate across processes: every row carries its own process_uuid.
"""
import json
import os
import pathlib
import re
import shutil
import signal
import sqlite3
import subprocess
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

_fixture = pathlib.Path(os.environ["FIXTURE_DIR"])
# Accept either the session directory or the rollout file inside it.
SRC = _fixture / "rollout.jsonl" if _fixture.is_dir() else _fixture
BIN = pathlib.Path(os.environ["APP_SERVER_BIN"])
HOME = pathlib.Path(os.environ["PROBE_HOME"])
TURNS = int(os.environ.get("TURNS", "6"))
ARM = os.environ.get("ARM", "no-mcp")          # no-mcp | mcp
LABEL = os.environ.get("LABEL", ARM)

provider_hits: list[float] = []


class Mock(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def do_POST(self):
        n = int(self.headers.get("Content-Length", 0))
        if n > 64 * 1024 * 1024 or self.path != "/v1/responses":
            self.send_error(400)
            return
        self.rfile.read(n)
        provider_hits.append(time.monotonic())
        events = [
            dict(type="response.created", response=dict(id="mock")),
            dict(
                type="response.output_item.done",
                item=dict(
                    type="message",
                    role="assistant",
                    id="mock-item",
                    content=[dict(type="output_text", text="Mock done")],
                ),
            ),
            dict(
                type="response.completed",
                response=dict(
                    id="mock",
                    usage=dict(input_tokens=1, output_tokens=1, total_tokens=2),
                ),
            ),
        ]
        body = "".join("data: " + json.dumps(e) + "\n\n" for e in events).encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        self.send_error(404)


MCP_TOML = """
[mcp_servers.rea]
command = "/opt/homebrew/bin/rea"
args = ["mcp"]
startup_timeout_sec = 10
tool_timeout_sec = 300
default_tools_approval_mode = "prompt"

[mcp_servers.computer_use]
command = "sh"
args = ["-c", "exec \\"$MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE\\" mcp-server"]
env_vars = ["MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE"]
startup_timeout_sec = 5
tool_timeout_sec = 30
default_tools_approval_mode = "prompt"
"""


def install_fixture(home: pathlib.Path, port: int) -> str:
    cwd = home / "cwd"
    cwd.mkdir(parents=True, exist_ok=True)
    dest = home / "sessions" / "2026" / "11" / "04" / SRC.parent.name
    dest.mkdir(parents=True)
    thread_id = None
    with SRC.open("rb") as src, (dest / "rollout.jsonl").open("wb") as out:
        for raw in src:
            try:
                item = json.loads(raw)
            except json.JSONDecodeError:
                out.write(raw)
                continue
            if item.get("type") in ("session_meta", "turn_context"):
                payload = item["payload"]
                payload["cwd"] = str(cwd)
                if item["type"] == "session_meta":
                    thread_id = payload["id"]
                    payload["model_provider"] = "mock_provider"
                    payload["agent_path"] = None
                raw = (
                    json.dumps(item, ensure_ascii=False, separators=(",", ":")) + "\n"
                ).encode()
            out.write(raw)
    assert thread_id, "fixture has no session_meta"
    return thread_id


def read_rows(db: pathlib.Path):
    try:
        with sqlite3.connect(f"file:{db}?mode=ro", uri=True) as conn:
            return conn.execute(
                "select process_uuid, feedback_log_body from logs "
                "where target in ('app_server.performance','codex_otel.log_only',"
                "'codex_otel.trace_safe.phase') order by id"
            ).fetchall()
    except sqlite3.Error:
        return []


def fields(body: str):
    return {
        k: (a or b)
        for k, a, b in re.findall(r'([\w.]+)=(?:"([^"]*)"|([0-9.eE+-]+))', body)
    }


def main():
    HOME.mkdir(parents=True, exist_ok=True)
    (HOME / "diagnostics").mkdir(exist_ok=True)
    # Diagnostics are split across two independent gates since the
    # provider-phase/timings split:
    #   - performance-timings.flag: cheap clock laps + the INFO events they
    #     feed (`turn_start_phases`, `thread_read_completed`, spawn/archive laps).
    #   - provider-phase-trace.flag: the expensive provider items (JSON body
    #     size walks, RSS probes, token estimates).
    # This probe records every event it sees and cannot tell which ones are
    # "expensive", so enable both: otherwise enabling only the provider flag
    # silently drops the cheap timing events this audit is built to capture.
    (HOME / "diagnostics" / "performance-timings.flag").write_text("1")
    (HOME / "diagnostics" / "provider-phase-trace.flag").write_text("1")
    (HOME / "tmp").mkdir(exist_ok=True)

    server = ThreadingHTTPServer(("127.0.0.1", 0), Mock)
    port = server.server_address[1]
    threading.Thread(target=server.serve_forever, daemon=True).start()

    thread_id = install_fixture(HOME, port)
    config = f'''
model = "mock-model"
model_provider = "mock_provider"
approval_policy = "never"
sandbox_mode = "danger-full-access"
model_auto_compact_token_limit = 1000000

[model_providers.mock_provider]
name = "Mock"
base_url = "http://127.0.0.1:{port}/v1"
wire_api = "responses"
request_max_retries = 0
stream_max_retries = 0
supports_websockets = false
'''
    if ARM == "mcp":
        config += MCP_TOML
    (HOME / "config.toml").write_text(config)

    env = {
        "HOME": str(HOME),
        "CODEX_HOME": str(HOME),
        "MORPHEUS_HOME": str(HOME),
        "TMPDIR": str(HOME / "tmp"),
        "PATH": "/usr/bin:/bin:/usr/local/bin:/opt/homebrew/bin",
        # The stderr layer is the reliable event sink in an isolated home: the
        # SQLite log layer only admits a narrow target set at INFO.
        "RUST_LOG": os.environ.get(
            "RUST_LOG",
            "app_server.performance=info,codex_otel=info,warn",
        ),
    }
    stderr = (HOME / "probe-stderr.log").open("wb")
    child = subprocess.Popen(
        [str(BIN), "--listen", "stdio://"],
        cwd=HOME / "cwd",
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=stderr,
        start_new_session=True,
    )

    def send(method, params=None, id=None):
        row = {"method": method}
        if params is not None:
            row["params"] = params
        if id is not None:
            row["id"] = id
        child.stdin.write(json.dumps(row).encode() + b"\n")
        child.stdin.flush()

    def pump(stop):
        """Drain stdout, recording turn/completed arrival times."""
        for line in child.stdout:
            try:
                msg = json.loads(line)
            except json.JSONDecodeError:
                continue
            method = msg.get("method")
            if method == "turn/completed":
                done.append(time.monotonic())
            elif msg.get("id") is not None:
                responses[msg["id"]] = msg
            if stop.is_set():
                return

    responses: dict = {}
    done: list = []
    stop = threading.Event()
    threading.Thread(target=pump, args=(stop,), daemon=True).start()

    result = {"label": LABEL, "arm": ARM, "turns": []}
    try:
        send("initialize", {"clientInfo": {"name": "cold-first-turn", "version": "1"},
                            "capabilities": {"experimentalApi": True}}, 1)
        deadline = time.monotonic() + 60
        while 1 not in responses and time.monotonic() < deadline:
            time.sleep(0.005)
        send("initialized")

        for i in range(TURNS):
            before_hits = len(provider_hits)
            before_done = len(done)
            t0 = time.monotonic()
            send("turn/start", {
                "threadId": thread_id,
                "input": [{"type": "text", "text": f"probe turn {i}"}],
            }, 100 + i)
            while (100 + i) not in responses and time.monotonic() < t0 + 300:
                time.sleep(0.005)
            ack = (time.monotonic() - t0) * 1000
            first_provider = None
            while time.monotonic() < t0 + 300:
                if len(provider_hits) > before_hits:
                    first_provider = (provider_hits[before_hits] - t0) * 1000
                    break
                if len(done) > before_done:
                    break
                time.sleep(0.002)
            while len(done) <= before_done and time.monotonic() < t0 + 300:
                time.sleep(0.005)
            turn_done = (done[before_done] - t0) * 1000 if len(done) > before_done else None
            result["turns"].append({
                "i": i,
                "ack_ms": round(ack, 1),
                "first_provider_ms": round(first_provider, 1) if first_provider else None,
                "turn_done_ms": round(turn_done, 1) if turn_done else None,
            })
    finally:
        stop.set()
        child.stdin.close()
        try:
            child.wait(timeout=20)
        except subprocess.TimeoutExpired:
            os.killpg(child.pid, signal.SIGKILL)
            child.wait(timeout=5)
        stderr.close()
        server.shutdown()

    # Parse the stderr stream: one tracing event per line, `event="..."`.
    result["events"] = []
    proc = None
    stderr_text = (HOME / "probe-stderr.log").read_text(errors="replace")
    stderr_text = re.sub(r"\x1b\[[0-9;]*m", "", stderr_text)
    for line in stderr_text.splitlines():
        event = fields(line)
        name = event.get("event") or event.get("event.name") or ""
        if not name:
            continue
        # tracing writes an RFC3339 timestamp as the first token of the line.
        stamp = re.match(r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+Z)", line)
        if stamp:
            event["ts"] = stamp.group(1)
        if proc is None:
            # The isolated home has exactly one app-server process; use its
            # reported pid marker when present so the row is still traceable.
            pid = re.search(r"pid=(\d+)", line)
            proc = f"pid:{pid.group(1)}" if pid else "pid:unknown"
        result["events"].append({"event": name, **event})
    result["process_uuid"] = proc
    print(json.dumps(result), flush=True)


if __name__ == "__main__":
    main()
