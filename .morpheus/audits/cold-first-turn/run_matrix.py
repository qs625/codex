"""Run probe.py for N fresh processes per arm and dump raw jsonl."""
import json
import os
import pathlib
import subprocess
import sys

HERE = pathlib.Path(__file__).parent
SAMPLES = int(os.environ.get("SAMPLES", "5"))
TURNS = os.environ.get("TURNS", "6")
ARMS = os.environ.get("ARMS", "no-mcp,mcp").split(",")
FIXTURE = os.environ["FIXTURE_DIR"]
BIN = os.environ["APP_SERVER_BIN"]

out = HERE / "raw.jsonl"
with out.open("w") as sink:
    for arm in ARMS:
        for sample in range(SAMPLES):
            home = HERE / f"home-{arm}-{sample}"
            subprocess.run(["rm", "-rf", str(home)], check=True)
            env = dict(os.environ)
            env.update(
                FIXTURE_DIR=FIXTURE,
                APP_SERVER_BIN=BIN,
                PROBE_HOME=str(home),
                TURNS=TURNS,
                ARM=arm,
                LABEL=f"{arm}#{sample}",
            )
            proc = subprocess.run(
                [sys.executable, str(HERE / "probe.py")],
                env=env,
                capture_output=True,
                text=True,
                timeout=1800,
            )
            line = proc.stdout.strip().splitlines()
            if not line:
                print(f"{arm}#{sample} FAILED rc={proc.returncode}", flush=True)
                print(proc.stderr[-2000:], flush=True)
                continue
            record = json.loads(line[-1])
            record["sample"] = sample
            sink.write(json.dumps(record) + "\n")
            sink.flush()
            first = record["turns"][0] if record["turns"] else {}
            print(
                f"{arm}#{sample} ack={first.get('ack_ms')} "
                f"first_provider={first.get('first_provider_ms')} "
                f"events={len(record['events'])}",
                flush=True,
            )
print(f"wrote {out}")
