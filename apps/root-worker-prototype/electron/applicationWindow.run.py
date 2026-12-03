"""Run the real Electron/HTTP composition regression without installing an app."""
import hashlib
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import time

source = Path(__file__).resolve().parent
repo = source.parents[2]
binary = Path(sys.argv[1]).resolve(strict=True)
out = Path(sys.argv[2]).resolve()
out.mkdir(parents=True, exist_ok=False)
fixture = source / "applicationWindow.fixture.cjs"
inputs = [source / name for name in [
    "main.cjs", "applicationWindow.cjs", "applicationWindow.fixture.cjs", "applicationWindow.fixturePixels.cjs", "applicationWindow.run.py",
    "browserMcpServer.cjs", "browserMcpResponse.cjs", "browserMcpTools.cjs", "browserMcpEvaluate.cjs",
    "scheduleStore.cjs", "scheduleSpec.cjs", "scheduleTool.cjs",
    "browserMcpLocalFiles.cjs", "localHtmlDocument.cjs", "browserPanelConfig.cjs",
    "browserPanelSurface.cjs", "browserPanelTabs.cjs", "appLifecycle.cjs", "preload.cjs", "browserPagePreload.bundle.cjs",
]] + [binary]
argv = [str(binary), str(fixture), "-ApplePersistenceIgnoreState", "YES"]
(out / "input.json").write_text(json.dumps({
    "sha256": {str(p): hashlib.sha256(p.read_bytes()).hexdigest() for p in inputs},
    "argv": argv, "source_repo": str(repo),
    "source_head": subprocess.check_output(["git", "-C", str(repo), "rev-parse", "HEAD"], text=True).strip(),
    "hard_deadline_seconds": 60,
}, indent=2))
env = dict(os.environ, R322_OUTPUT=str(out))
env.pop("ELECTRON_RUN_AS_NODE", None)
started = time.monotonic()
timed_out = False
code = None
with (out / "process.log").open("wb") as log:
    child = subprocess.Popen(argv, cwd=repo, env=env, stdout=log,
                             stderr=subprocess.STDOUT, start_new_session=True)
    try:
        code = child.wait(timeout=max(0, 60 - (time.monotonic() - started)))
    except subprocess.TimeoutExpired:
        timed_out = True
    finally:
        try:
            os.killpg(child.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        child.wait(timeout=3)
result = {"exit": code, "timed_out": timed_out, "elapsed": time.monotonic() - started, "pgid": child.pid}
(out / "runner-result.json").write_text(json.dumps(result, indent=2))
print(json.dumps(result))
sys.exit(2 if timed_out else code)
