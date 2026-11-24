"""Turn raw.jsonl into per-phase p50/min/max tables, grouped by process."""
import json
import pathlib
import statistics as st

HERE = pathlib.Path(__file__).parent
rows = [json.loads(line) for line in (HERE / "raw.jsonl").read_text().splitlines() if line.strip()]

WANT = [
    "resume_load_ms", "resume_full_read_ms", "resume_full_repair_ms",
    "resume_cold_resume_thread_ms", "resume_cold_resume_thread_ms",
    "resume_apply_metadata_ms", "resume_load_config_ms",
    "resume_projected_read_ms", "resume_projected_repair_ms",
    "skills_for_config_ms", "session_new_ms", "spawn.total_ms",
    "route_ms", "listener_ms", "submit_ms", "post_submit_ms",
]


def fmt(vals):
    if not vals:
        return "-"
    return f"{st.median(vals):.1f} [{min(vals):.1f}-{max(vals):.1f}] n={len(vals)}"


def collect(record, event_name, field):
    out = []
    for e in record["events"]:
        if e["event"] != event_name:
            continue
        try:
            out.append(float(e[field]))
        except (KeyError, ValueError):
            pass
    return out


for arm in sorted({r["arm"] for r in rows}):
    arm_rows = [r for r in rows if r["arm"] == arm]
    print(f"\n=== arm {arm}  samples={len(arm_rows)}")
    print("-- first-turn ack / first provider / turn done")
    for key in ("ack_ms", "first_provider_ms", "turn_done_ms"):
        vals = [r["turns"][0][key] for r in arm_rows if r["turns"] and r["turns"][0].get(key)]
        print(f"  {key:20} {fmt(vals)}")
    print("-- steady turn (i>=1) ack")
    vals = [t["ack_ms"] for r in arm_rows for t in r["turns"][1:]]
    print(f"  {'ack_ms':20} {fmt(vals)}")

    print("-- turn_start_phases (first turn of each process)")
    for field in WANT:
        vals = []
        for r in arm_rows:
            ev = [e for e in r["events"] if e["event"] == "turn_start_phases"]
            if not ev:
                continue
            try:
                vals.append(float(ev[0][field]))
            except (KeyError, ValueError):
                pass
        if vals:
            print(f"  {field:34} {fmt(vals)}")

    print("-- session_spawn_phases")
    for field in ("total_ms", "merge_plugin_agent_roles_ms", "effective_skill_roots_ms",
                  "skills_for_config_ms", "user_instructions_ms", "exec_policy_ms",
                  "session_new_ms", "skills_prewarm_dispatch_ms"):
        vals = collect(arm_rows[0] if False else {"events": [e for r in arm_rows for e in r["events"]]}, "session_spawn_phases", field) if False else []
        for r in arm_rows:
            for e in r["events"]:
                if e["event"] == "session_spawn_phases" and field in e:
                    try:
                        vals.append(float(e[field]))
                    except ValueError:
                        pass
        if vals:
            print(f"  {field:34} {fmt(vals)}")

    print("-- resume_apply_waits")
    for field in ("total_ms", "build_hooks_ms", "build_hooks_plugin_sources_ms",
                  "build_hooks_runtime_create_ms", "instr_ms", "sync_mcp_ms",
                  "plugin_clear_ms", "skill_clear_ms", "state_block_ms"):
        vals = []
        for r in arm_rows:
            for e in r["events"]:
                if e["event"] == "resume_apply_waits" and field in e:
                    try:
                        vals.append(float(e[field]))
                    except ValueError:
                        pass
        if vals:
            print(f"  {field:34} {fmt(vals)}")

    print("-- skills_for_config_phases")
    for field in ("total_ms", "load_config_outcome_ms", "skill_roots_for_config_ms"):
        vals = []
        for r in arm_rows:
            for e in r["events"]:
                if e["event"] == "skills_for_config_phases" and field in e:
                    try:
                        vals.append(float(e[field]))
                    except ValueError:
                        pass
        if vals:
            print(f"  {field:34} {fmt(vals)}")

    print("-- startup phases (codex.startup_phase)")
    phases = {}
    for r in arm_rows:
        for e in r["events"]:
            if e["event"] == "codex.startup_phase":
                try:
                    phases.setdefault(e.get("startup.phase", "?"), []).append(float(e["duration_ms"]))
                except (KeyError, ValueError):
                    pass
    for name, vals in sorted(phases.items()):
        print(f"  {name:34} {fmt(vals)}")

    print("-- mcp lifecycle events")
    starts = sum(1 for r in arm_rows for e in r["events"] if e["event"] == "mcp_child_lifecycle")
    print(f"  mcp_child_lifecycle rows: {starts}")
