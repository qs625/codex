"""Bounded two-launch native regression; never attaches to the installed app."""
import hashlib
import http.server
import json
import os
from pathlib import Path
import signal
import sqlite3
import subprocess
import sys
import threading
import time

source = Path(__file__).resolve().parent
repo = source.parents[2]
electron = Path(sys.argv[1]).resolve(strict=True)
app_server = Path(sys.argv[2]).resolve(strict=True)
out = Path(sys.argv[3]).resolve()
out.mkdir(parents=True, exist_ok=False)
(out / "core").mkdir()
inputs = [source / name for name in [
    "main.cjs", "applicationWindow.cjs", "browserPanelPersistence.cjs",
    "browserPanelPersistence.fixture.cjs", "browserPanelPersistence.run.py",
    "browserPanelTabs.cjs", "browserMcpTools.cjs", "browserMcpEvaluate.cjs",
    "browserMcpLocalFiles.cjs", "localHtmlDocument.cjs", "browserPanelConfig.cjs",
    "threadConfig.cjs",
    "browserPagePreload.bundle.cjs",
]] + [electron, app_server]


class Pages(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/slow":
            # Keep a real native navigation pending until the fixture aborts.
            time.sleep(12)
            return
        body = b"""<!doctype html><title>Restored HTTP</title><h1>HTTP page</h1>
        <input aria-label="Name"><button onclick="document.querySelector('h1').textContent='clicked'">Apply</button>"""
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Pages)
threading.Thread(target=server.serve_forever, daemon=True).start()
env = dict(os.environ, R328_OUTPUT=str(out), R328_APP_SERVER=str(app_server),
           R328_HTTP_URL=f"http://127.0.0.1:{server.server_port}/")
env.pop("ELECTRON_RUN_AS_NODE", None)
(out / "input.json").write_text(json.dumps({
    "sha256": {str(p): hashlib.sha256(p.read_bytes()).hexdigest() for p in inputs},
    "source_head": subprocess.check_output(["git", "-C", str(repo), "rev-parse", "HEAD"], text=True).strip(),
    "electron": str(electron), "app_server": str(app_server), "per_launch_deadline_seconds": 55,
}, indent=2))
results = []
try:
    for phase in (1, 2):
        started = time.monotonic()
        timed_out = False
        child = None
        code = None
        try:
            with (out / f"process-{phase}.log").open("wb") as log:
                child = subprocess.Popen(
                    [str(electron), str(source / "browserPanelPersistence.fixture.cjs"),
                     "-ApplePersistenceIgnoreState", "YES"],
                    cwd=repo, env=dict(env, R328_PHASE=str(phase)),
                    stdout=log, stderr=subprocess.STDOUT, start_new_session=True)
                try:
                    code = child.wait(timeout=55)
                except subprocess.TimeoutExpired:
                    timed_out = True
        finally:
            if child:
                try:
                    os.killpg(child.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                child.wait(timeout=3)
        result = {"phase": phase, "exit": code, "timed_out": timed_out,
                  "elapsed": time.monotonic() - started, "pgid": child.pid if child else None}
        results.append(result)
        (out / "runner-result.json").write_text(json.dumps(results, indent=2))
        print(json.dumps(result), flush=True)
        if timed_out or code != 0:
            sys.exit(2 if timed_out else code or 1)
        if phase == 1:
            # Synthetic historical metadata in this runner's isolated Core DB:
            # prove real Core listing includes a different provider/subagent.
            # No user home or rollout is read or changed.
            ids = json.loads((out / "thread-ids.json").read_text())
            with sqlite3.connect(out / "core" / "state_5.sqlite") as connection:
                source_kind = json.dumps({"subagent": {"thread_spawn": {
                    "parent_thread_id": ids["A"], "depth": 1,
                }}})
                changed = connection.execute(
                    "UPDATE threads SET model_provider=?, source=? WHERE id=?",
                    ("historical-fixture-provider", source_kind, ids["B"])).rowcount
                if changed != 1:
                    raise RuntimeError("Isolated historical metadata fixture was not seeded")
finally:
    server.shutdown()
    server.server_close()
