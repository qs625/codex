import hashlib
import json
import os
import re
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import time

base = Path(__file__).parent
name, *args = sys.argv[1:]
started = time.time()
process = None
peak = 0
guard = None
error = None
code = None
pre = {"phase": name, "argv": args, "cwd": os.getcwd()}


def terminate_group():
    """Bound cleanup even if the target ignores TERM."""
    deadline = time.monotonic() + 5
    try:
        os.killpg(process.pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
    try:
        process.wait(timeout=5)
    except subprocess.TimeoutExpired:
        pass
    # Leader exit does not prove its process group is empty.
    time.sleep(max(0, deadline - time.monotonic()))
    try:
        os.killpg(process.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    return process.wait(timeout=5)


try:
    env = os.environ.copy()
    explicit = {
        "CARGO_BUILD_JOBS": "2",
        "CARGO_INCREMENTAL": "0",
        "CARGO_PROFILE_DEV_DEBUG": "0",
        "CARGO_PROFILE_TEST_DEBUG": "0",
        "RUSTUP_TOOLCHAIN": re.search(
            r'(?m)^\s*channel\s*=\s*"([^"]+)"', Path("codex-rs/rust-toolchain.toml").read_text()
        ).group(1),
    }
    env.update(explicit)
    env["ROUND212_REPORT"] = str(base / (name + ".counts.json"))
    rustc = subprocess.check_output(
        ["rustup", "which", "--toolchain", explicit["RUSTUP_TOOLCHAIN"], "rustc"],
        cwd="codex-rs", env=env, text=True,
    ).strip()
    cargo = subprocess.check_output(
        ["rustup", "which", "--toolchain", explicit["RUSTUP_TOOLCHAIN"], "cargo"],
        cwd="codex-rs", env=env, text=True,
    ).strip()
    env["RUSTC"] = rustc
    if args[0] == "cargo":
        args[0] = cargo
    build_env = {
        key: env.get(key) for key in [
            *explicit, "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_TARGET_DIR",
            "CC", "CXX", "AR", "CARGO_HOME", "RUSTC", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER",
        ]
    }
    sources = [
        "codex-rs/Cargo.lock", "codex-rs/turn-items/src/lib.rs",
        "codex-rs/turn-items/src/round212_measurement.rs",
        "codex-rs/protocol/src/models.rs", "codex-rs/protocol/src/items/types.rs",
    ]
    tracked = subprocess.check_output(["git", "ls-files"], text=True).splitlines()
    sources += [
        path for path in tracked
        if path.endswith(("Cargo.toml", "rust-toolchain.toml", "rust-toolchain"))
        or "/.cargo/config" in path or path.startswith(".cargo/config")
    ]
    cargo_home = Path(env.get("CARGO_HOME", str(Path.home() / ".cargo")))
    sources += [str(cargo_home / "config"), str(cargo_home / "config.toml")]
    sources += [
        str(parent / ".cargo" / filename)
        for parent in [Path.cwd(), *Path.cwd().parents]
        for filename in ["config", "config.toml"]
    ]
    hashes = {
        path: hashlib.sha256(Path(path).read_bytes()).hexdigest()
        for path in sorted(set(sources)) if Path(path).exists()
    }
    hashes["runner"] = hashlib.sha256(Path(__file__).read_bytes()).hexdigest()
    toolchain = {
        "rustc_path": rustc, "cargo_path": cargo,
        "rustc": subprocess.check_output([rustc, "-Vv"], cwd="codex-rs", env=env, text=True),
        "cargo": subprocess.check_output([cargo, "-Vv"], cwd="codex-rs", env=env, text=True),
        "rustc_sha256": hashlib.sha256(Path(rustc).read_bytes()).hexdigest(),
        "cargo_sha256": hashlib.sha256(Path(cargo).read_bytes()).hexdigest(),
        "selection_cwd": str(Path("codex-rs").resolve()),
    }
    pre.update({
        "argv": args, "source_hashes": hashes, "toolchain": toolchain,
        "explicit_env": explicit, "build_env": build_env,
        "build_env_sha256": hashlib.sha256(json.dumps(build_env, sort_keys=True).encode()).hexdigest(),
        "profile_label": "dev/test; actual profile determined by recorded argv",
        "git_head": subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip(),
        "git_status": subprocess.check_output(["git", "status", "--short"], text=True),
        "free_disk_bytes": shutil.disk_usage(".").free,
    })
    (base / (name + ".pre.json")).write_text(json.dumps(pre, indent=2) + "\n")
    if name != "baseline":
        baseline = json.loads((base / "baseline.pre.json").read_text())
        assert baseline["toolchain"] == toolchain, "toolchain changed"
        assert baseline["build_env"] == build_env, "build environment changed"
        product = "codex-rs/turn-items/src/lib.rs"
        assert baseline["source_hashes"].keys() == hashes.keys(), "input file set changed"
        for path, value in hashes.items():
            if path != product:
                assert baseline["source_hashes"][path] == value, f"input changed: {path}"
    if shutil.disk_usage(".").free < 11 * 1024**3:
        guard = "disk_before_start"
    else:
        with open(base / (name + ".stdout"), "w") as out, open(base / (name + ".stderr"), "w") as err:
            process = subprocess.Popen(args, stdout=out, stderr=err, env=env, start_new_session=True)
            while process.poll() is None:
                rows = subprocess.check_output(["ps", "-axo", "pid=,ppid=,rss="], text=True).splitlines()
                data = [tuple(map(int, row.split())) for row in rows]
                children = {process.pid}
                while True:
                    expanded = children | {pid for pid, parent, rss in data if parent in children}
                    if expanded == children:
                        break
                    children = expanded
                rss = sum(rss for pid, parent, rss in data if pid in children) * 1024
                peak = max(peak, rss)
                if shutil.disk_usage(".").free < 11 * 1024**3:
                    guard = "disk"
                elif rss > 9 * 1024**3:
                    guard = "tree_rss"
                if guard:
                    break
                time.sleep(1)
            if not guard:
                code = process.wait(timeout=5)
except BaseException as exc:
    error = f"{type(exc).__name__}: {exc}"
finally:
    if process is not None:
        try:
            if guard or error or process.poll() is None:
                code = terminate_group()
            else:
                code = process.wait(timeout=5)
                members = subprocess.check_output(
                    ["ps", "-axo", "pid=,pgid=,stat="], text=True
                ).splitlines()
                survivors = [
                    int(fields[0]) for row in members
                    if len(fields := row.split()) == 3
                    and int(fields[1]) == process.pid and not fields[2].startswith("Z")
                ]
                if survivors:
                    error = f"live process-group members after leader exit: {survivors}"
                    code = terminate_group()
        except BaseException as exc:
            error = (error or "") + f"; cleanup {type(exc).__name__}: {exc}"
            try:
                code = terminate_group()
            except BaseException as cleanup_exc:
                error += f"; fallback cleanup {type(cleanup_exc).__name__}: {cleanup_exc}"
    runner_exit = 1 if guard or error or code is None or code < 0 else code
    result = {
        **pre, "exit": code, "runner_exit": runner_exit, "guard": guard, "error": error,
        "peak_tree_rss_bytes": peak, "wall_seconds": time.time() - started,
    }
    (base / (name + ".json")).write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps(result))
sys.exit(runner_exit)
