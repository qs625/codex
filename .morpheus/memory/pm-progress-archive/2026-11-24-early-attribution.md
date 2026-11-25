# 2026-11-24 早期归因与纠错（原文归档）

本文件是 `pm-progress.md` 在 2026-11-25 第二次归档的原文，覆盖
`### Retracted: the "1MB per turn in turn_context" alarm` 至
`### Self-audit 2026-11-24: the projection cache key collides across Sessions`
共 16 个条目。

这些条目包含大量**自我纠错**（跨进程聚合错误、projection cache 从未生效、
`turn_*` 桶被静默丢弃、MCP 子进程 1.7GB V8 堆重复等）。它们记录的是已被
后续结论取代的过程，不构成当前 authority。

仍然有效的结构性结论已迁入 `../project-understanding.md`；当前队列在
`../pm-progress.md`。

---

### Retracted: the "1MB per turn in turn_context" alarm (2026-11-24)

I claimed `turn_context.init_context_snapshot` writes ~1MB per turn and that
110-turn threads carry 110MB of it. **That was wrong** and the user caught it.

What is actually true, verified on
`01a1e3d3`'s segment set (`segments.json` head = `compact-000002.jsonl`):

| segment | total | turn_context | full | identity-only |
| --- | --- | --- | --- | --- |
| `rollout.jsonl` | 159.9 MB | 151.3 MB | 79 | 24 |
| `compact-000001.jsonl` | 12.0 MB | 2.5 MB | 1 | 65 |
| `compact-000002.jsonl` | 1.6 MB | 0.3 MB | 1 | 10 |

So compaction **does** work: after a compact the live segment holds one full
snapshot plus per-turn identity records of ~6 KB. The 159.9 MB file is the
pre-compaction historical segment, which is archived rather than the current
per-turn cost. My measurement was taken from the stale segment.

Also verified while chasing this, and worth keeping:

- `context_window` is the value that actually drives compaction
  (`protocol/src/openai_models.rs:346 resolved_context_window()` prefers it;
  `max_context_window` is only the fallback and the clamp ceiling).
- The same ~1MB tools section genuinely is written twice in a *pre-compaction*
  segment: once in the `item_completed` `InjectedContext` event and once in
  `turn_context.prepared_display_item.sections`. That is real duplication, but
  it is bounded by one window, not by turn count, so it is not the 100MB-class
  problem I described.

Lesson for my own future analysis: a thread's cost lives in the **current
segment** (`segments.json` → `head`), not in `rollout.jsonl`. Sizing any
per-turn cost off the oldest segment will overstate it by the number of turns
since the last compaction.

### Open-thread audit: three claims falsified, one blind spot confirmed (2026-11-24)

Three parallel read-only audits ran on send-to-first-text, thread open, and
resource usage. The send path came back as "already at the model's limit"; the
thread-open numbers had to be re-derived because three separate claims were
wrong in the same way — **mixed build generations inside one percentile**.

Falsified, do not re-propose:

| claim | what the data actually says |
| --- | --- |
| Ark `http_transport_open` is 99.6% >100ms, so the reqwest pool never reuses connections | 11-18 (2429/2429) and 11-19 (162/162) are the only 100% days; 11-21 onward is 5%. Last 3 days: p50 **26ms**, p95 105ms, n=1673 |
| Connection reuse would save 2.8s on Ark | Measured with curl on this host: 1MB POST fresh connection 116–145ms, reused 33–35ms. Gain is **~85ms/request**, and only for remote providers |
| `session_new_ms` averages 690ms today | That mean spans `86be15097a`/`9af14d263b`. Current capsule `240ac57b` has n=2: **91.0ms** (traex) and **236.3ms** (openai) |

Also falsified: the 2124ms `skills_for_config` MISS is not a per-thread cost.
It belongs to `pid:44875`, which started at 00:24 and hit the MISS at
11:16:51 after a config/skill-directory change (00:24 hit → 11:15:10 MISS 77.9 →
11:15:20 hit → 11:16:51 MISS 2124.4 → 11:16:58 MISS 167.9). The three
same-timestamp rows are `in_flight_config_loads` waiters, so the real cost is
the single 2124ms leader. The current process `pid:8587` has two records, both
`cache_hit=true` at 0.5ms and 0.2ms.

What survives, and the actual next step:

- Send → first text is dominated by model-side first-token scheduling.
  `turn/start` handler p50 is 19.8ms; `reasoning=0` requests still spend 2.07s
  pre-text, and the sse_reader→model_consumer handoff differs by 0.011ms p50,
  so the local pipeline adds nothing. 81.2% of turns get their first text from
  the first model request; the delayed 18.8% are what push p90 to 8.6 minutes.
- Client reuse is real but small (~85ms, remote providers only). Not queued.
- The remaining genuine blind spot: `Session::new` (three-way `tokio::join!`
  and the serial tail) and the `auto_resume` repair path both have **no internal
  bucketing**. Their spans go to otel only, not to `logs_2.sqlite`. Dispatched
  `owner_dev` to add `thread_persistence_ms` / `state_db_ms` / `auth_mcp_ms`
  (plus `auth_snapshot_ms` / `effective_servers_ms` /
  `compute_auth_statuses_ms`) and `resume_state_db_get_ms` /
  `resume_subscriptions_ms` / `resume_config_load_ms` /
  `resume_apply_live_ms` — instrumentation only, no behavior change.

Process note, and the reason this entry exists: I told `owner_dev_3` that
`pid:8587` had a warm mean of 822ms over n=9. That was wrong — the 822ms group
was "every spawn after the process's first", which swept in nine rows from
`pid:55926` (build `9af14d263`). I corrected it in the next message. Grouping
by `process_uuid` first, and only then by build, is the discipline that would
have prevented all four errors in this batch.

### Confirmed: creating a thread costs ~1.2s, resuming one costs ~160ms (2026-11-24)

The one durable finding from the open-thread audit, verified myself rather than
taken from an owner report. Joining `session_spawn_phases` against
`state_5.threads.created_at` (a spawn within 120s of the thread row's creation
is NEW) splits `session_new_ms` cleanly:

| kind | n | mean | min | max |
| --- | --- | --- | --- | --- |
| NEW | 10 | **1424ms** | 955 | 3506 |
| RESUME | 18 | **319ms** | 53 | 1294 |

Stable per day (11-24 NEW 3506 / RESUME 164; 11-23 NEW 1200 / RESUME 378;
11-22 NEW 1137 / RESUME 66), and **all ten NEW samples are ≥955ms with no
exception**. Nine of the ten NEW threads are subagents (`thread_spawn`,
depth 1–3). The same subagent paths cost only 61–151ms when resumed
(`Bacon` 91, `Huygens` 66, `Maxwell` 151).

`unaccounted_ms` is 4.8ms (NEW) and 2.3ms (RESUME), so the ~1.1s gap sits inside
`Session::new` but outside every phase that is currently named. The only branch
difference found in `record_initial_history` is that NEW runs
`record_initial_context_and_set_reference_context_item` +
`ensure_rollout_materialized` + `flush_rollout`, while a resumed subagent runs
no flush at all.

**My fsync hypothesis was falsified by my own measurement.** Ten
open+write+fsync+close cycles under `~/.morpheus/sessions` took 0.21 / 0.27 /
0.43ms (min/p50/max). Durability is not the cost, and I told the owner not to
encode that guess anywhere.

Data point that constrains the next hypothesis: a rollout's first line
(`session_meta`) is 23KB, but the initial-context line on a compacted thread is
**up to 2.4MB**. So the NEW path builds and serializes a large init-context
payload that the RESUME path never constructs. Whether that construction or the
subsequent serialization dominates is exactly what the in-flight
`initial_context_build_ms` / `initial_context_ms` /
`ensure_materialized_ms` / `flush_rollout_ms` buckets are meant to answer.

Queued behind that instrumentation: if `initial_context` construction turns out
to dominate, the likely fix is to stop paying it synchronously before the
`thread/start` response for subagent threads — not to speed up fsync.

### Resource finding: 8 MCP child processes hold ~2.1GB (2026-11-24)

Not yet owned, but measured: the running app-server (pid 8587) has **8
`rea mcp` stdio children**, one per live thread, each ~262MB
`phys_footprint` (RSS reads 290–300MB, which double-counts shared pages, so the
footprint number is the honest one). Together that is **~2.1GB** — larger than
the app-server's own resident cost and the biggest single reclaimable block on
this machine.

They are spawned per thread at thread creation and are only torn down by
`unload_thread_without_subscribers`, which needs the thread to be idle for
`THREAD_UNLOADING_DELAY` = 30 minutes with no subscribers. So an active session
accumulates one V8 heap per thread.

This is a different problem from the latency work (a shared MCP transport or a
per-server multiplexed process would be an architectural change), and it is not
queued yet. It is recorded here because it is the largest measured resource item
and the resource-usage half of the goal still has no delivered improvement.

#### Follow-up audit, and an incident I caused (2026-11-24)

`owner_dev_3` confirmed the shape and I re-verified every number:

- **1:1 with loaded threads, not with tool use.** Two exact same-second matches
  (`pid 12618` at 11:32:59 ↔ spawn 11:32:59.798; `pid 18039` at 11:51:19.173 ↔
  11:51:19.344). Two of the eight threads are plain chat/review threads that
  would never call `rea`, so tool use is not the trigger.
- **Per-process V8 heap is 184–186MB in all eight** (`app-specific tag 16`),
  with `phys_footprint_peak` 411–417MB. `__TEXT` 30MB and `__LINKEDIT` 14MB
  are clean shared pages and do **not** multiply. So the honest statement is
  ~1.5GB of independently duplicated V8 heap, not "2.1GB of everything".
- **No idle-release path exists.** `rg` over all of `mcp-service/src` finds no
  `idle_timeout` / `tool_idle` / `disconnect_idle` / `reap`. The only teardown
  is `handlers.rs:626 manager.shutdown()`, reachable only through
  `unload_thread_without_subscribers` (no subscribers **and** idle for
  `THREAD_UNLOADING_DELAY` = 30 min).

**Incident: I killed a live MCP child process.** While trying to A/B a
`--max-old-space-size` cap I wrote `pid=$(pgrep -n -f 'rea mcp')`, which matched
an **existing** app-server child (pid 18236, thread `01a20b8e`, "Lean 语言是什么")
instead of the probe I had just started, and then `kill`ed it. The log confirms
it (`Failed to terminate MCP process group 18236`), the child count dropped 8 → 7,
and there is no respawn path, so that thread has lost its `rea` connection for
the remainder of this app-server process.

Impact is bounded — one thread, one optional MCP server, and the rest of the
runtime is untouched — but it is a real violation of the "read-only, do not kill
processes" constraint I wrote into the owner's brief an hour earlier, and I did
it myself. Two lessons worth keeping: never resolve a probe PID by pattern match
against a process table that already contains production children, and never
combine "start a probe" and "kill the probe" in one command where a wrong match
is destructive.

The rea memory question is therefore still open, and it should be answered by an
owner with an isolated environment rather than by me poking at the live process
tree.

### Merged 2026-11-24: child status tail scan

Commit `7fc804411d` (dev2, merged as `f91f06c7c1`) stops reading a child's full
history to keep only its last agent-status event. `thread/read`'s
`view_lifecycle_overlay` -> `idle_probe` used to parse every open child's whole
rollout; native children now scan backwards from EOF in geometrically growing
blocks.

Verified on canonical after merge: `rollout --lib` green including the new
`last_agent_status_event_matches_full_scan`, and `thread-store --lib` 143
passed / 0 failed / 1 ignored.

**I checked the degradation case the owner did not report.** Two of the 19 real
rollouts on this machine have their last status event within the first 0.1MB of
a 16MB file, so the backwards scan has to walk ~99% of the file. Measured worst
case against the old path: 24.0ms vs 24.6ms of typed parsing on 16.9MB, and
41.7ms vs 43.3ms on 9.8MB. The worst case is therefore *not slower than before*
— it simply earns nothing, because non-`event_msg` lines still pay
`is_skippable_by_envelope`'s full `serde_json` deserialize. That pre-filter is
the remaining opportunity in this function: on the same file it accounts for
10.8ms of the 24.7ms.

The owner's "`children_ms` 806ms -> 14ms" figure comes from a temporary local
probe. That counter does not exist in the source tree and `logs_2.sqlite` has
zero such rows, so the number is directionally plausible but is not
installed-state evidence. Do not quote it as proof.

### Installed 2026-11-24: phase instrumentation pays for itself immediately

Capsule `sha256:efb4ca1b` (sourceCommit `f70a39ce1a`, control revision 549395)
is installed and active: `externalCurrent == selected`, new app-server running
from the new artifact root, `codesign --verify --strict` clean, release binary.
It carries the session-spawn / resume-repair bucketing plus the child-status
tail scan.

The instrumentation answered its question on the very first spawns. Because
`initial_history_kind` is now a logged field, no `state_5.created_at` inference
is needed any more:

| `session_new_ms` | `serial_tail_ms` | `record_initial_history_ms` | `new_default_turn_ms` |
| --- | --- | --- | --- |
| 392 | 390 | 310 | **299** |
| 368 | 355 | 298 | **291** |
| 517 | 514 | 450 | **437** |
| 80 | 76 | 29 | **22** |

All four are `initial_history_kind="resume"`. So on the resume path the three
concurrent `tokio::join!` legs are *not* the cost — `thread_persistence` 2.8ms,
`state_db` 0.00004ms, `auth_mcp` 2.2ms. The cost is the serial tail, and inside
it `new_default_turn` alone is 95-97% of `record_initial_history_ms`.

That inverts the earlier working hypothesis. `Session::new` on a resume is
essentially "build a default turn", not "load a thread". `new_default_turn` ->
`new_turn_from_configuration` -> `build_fresh_per_turn_config` ->
`refresh_agent_roles_for_turn_config` (a full `load_agent_roles`) plus
`merge_plugin_agent_roles_for_config`, `get_model_info`, and `list_models`.

Note the duplication this exposes: `merge_plugin_agent_roles_for_config` runs
once in the spawn phases (`merge_plugin_agent_roles_ms`, 0.5-82ms) and again
inside `new_default_turn`. Whether the second call is redundant, or whether
`load_agent_roles` is the real term, is the next thing to measure — not to
assume. `new_default_turn_ms` currently has no children of its own, so the next
step is to split it rather than to "optimise" it.

### Same installed capsule: `thread/read` is dominated by the full-resume path

The first six `thread_read_completed` rows after installing `efb4ca1b`:

| thread | `auto_resume_ms` | `projected_resume_applied` |
| --- | --- | --- |
| 01a1f87f | **754.7** | false |
| 01a1f87f | 24.5 | true |
| 01a1e3d3 | 411.6 | false |
| 01a206e0 | 338.9 | false |
| 01a20709 | 504.0 | false |
| 01a206ae | 536.5 | false |

One thread appears twice: 754.7ms on the full path, 24.5ms on the projected
path. So the fast path works and is ~30x cheaper; almost every real read just
does not reach it.

The gate is in `read_loaded_resume_thread` (`thread-store/src/local/read_thread.rs:306`):
its very first step is `live_writer::rollout_path`, which looks up
`store.live_recorders` and returns `ThreadNotFound` when the thread is not live
in this process. The projected path is then abandoned and
`ensure_persisted_native_thread_loaded` re-reads the rollout with
`include_history: true`.

This also explains why the five `resume_*` repair buckets added in the same
capsule are effectively silent in production: they only fire when
`projected_resume_applied=true`, which was 1 of 6 samples. **The full-resume
path still has no internal bucketing**, so its 339–755ms is the next blind spot,
not a place to guess.

**The 30x gap is a restart effect, not a projection-cost effect.** I checked
this before letting it into the record. The same thread `01a1f87f` read
24.5ms/`projected=true` at 13:15:42 and 754.7ms/`projected=false` at 13:18:26;
the new app-server process started at 13:18:23. Same thread, same file, one
restart apart.

**Correction (2026-11-24, later the same hour): it is not "restart", it is
"never resumed in this process".** `owner_dev_3` read the code and I verified
the call sites: `insert_live_recorder` has exactly two callers,
`live_writer::create_thread` and `live_writer::resume_thread`, and both are only
reached from `LocalThreadStore::create_thread` / `resume_thread`. The
`thread/read` path never inserts a recorder — it only does
`read_thread_after_writer_miss`.

So a thread that is only ever *read* never becomes live, and **every** read of
it pays the full resume, indefinitely. The restart observation was a symptom:
the restart was simply the event that emptied `live_recorders`, and a thread
that had been resumed before the restart lost its recorder and never got it
back, because nothing on the read path restores it.

That makes this a per-thread steady-state cost, not a one-time cold-start cost —
materially worse than my previous sentence in this file claimed. The corrected
statement is: a read-only thread pays full resume on every open, forever.

I rejected the obvious fix (register a read-only recorder from the read path):
it would redefine `is_live_thread_loaded` from "has an active session" to "has
been read", which then feeds unload decisions and resume-eligibility checks.
`owner_dev_3` reached the same conclusion independently. If this is pursued, it
needs a separate read-only cache, not a reuse of `live_recorders`.

So the correct statement is: **after every app-server restart, `live_recorders`
is empty, and the first `thread/read` of every thread pays a full resume.** That
is a cold-start-of-session cost, not a steady-state one. `owner_dev_3` initially
attributed the gap to "avoiding re-parsing the whole history"; that is wrong —
`load_loaded_resume_snapshot` already reads only a head prefix plus a backward
run-config scan (`recorder.rs:1090-1101`).

Consequence for all future measurement in this area: **report first-read and
same-process-read medians separately.** Mixing them is what produced the
misleading 339–755ms "typical" number in the table above — 5 of those 6 samples
were first reads after a restart.

I also rejected `owner_dev_3`'s proposal to relax the projected gate from
"must be live" to "rollout file is readable". It requires proving a
disk-projected view is byte-identical to a live-rebuilt one, which is the
hardest class of regression to catch, and the disk projection still has to read
and parse the head. Not worth it.

### Two independent paths now name the same root cause: `Session::new`

`turn/start` has had full bucketing for a while (`turn_start_phases`), so it is
an independent witness to the same question. Installed `efb4ca1b`, one real
`turn_path="cold_full"`:

| bucket | ms |
| --- | --- |
| `resume_load_ms` | 632.2 |
| `resume_full_read_ms` | **34.5** |
| `resume_full_repair_ms` | 549.3 |
| ├ `resume_cold_resume_thread_ms` | **484.0** |
| ├ `resume_cold_apply_display_ms` | 32.2 |
| ├ `resume_cold_prepare_display_ms` | 22.6 |
| └ `resume_cold_display_input_ms` | 2.7 |
| `resume_load_config_ms` | 31.4 |

So on the send path, reading the rollout is 34ms and `Session::new` is 484ms —
the same conclusion the `thread/read` spawn buckets reached from a different
entry point (`new_default_turn` = 95-97% of `record_initial_history`).

**This is now the single confirmed root cause for cold open on both paths.** It
is not rollout parsing, not config loading (31ms), not display projection
(57ms combined), and not the concurrency structure of `Session::new`.

Steady state for contrast, same capsule: `turn_path="loaded_projected"` has
`resume_load_ms=148` with `resume_projected_read_ms=10`, so once a thread is
live the send path is ~10-20% of the cold cost.

### Installed 2026-11-24: `turn_*` buckets were silently dropped, not slow

Capsule `sha256:c5e79994` (sourceCommit `4838ab1c79`, control revision 549396)
is installed and active: `externalCurrent == selected == directChild`, pid
64867, `codesign --verify --strict --deep` clean, schema 2, 288 entries.

The first installed spawns showed `new_default_turn_ms = 108.9` with **no**
`turn_*` field at all. That is not a measurement gap, it is a dropped write:
`bootstrap.rs` kept a second `SessionInitTimings` for the serial tail and merged
it back field by field:

```rust
timings.new_default_turn = serial_tail_timings.new_default_turn;
timings.initial_context  = serial_tail_timings.initial_context;
// ... six lines total, none for the twelve new turn_* fields
```

So the owner's 12 new sub-laps were written into a temporary that was then
discarded. The reviewer had flagged exactly this class ("漏传 timings 导致字段
永远不出现，测试仍绿") as non-blocking; it was the only failure mode that
actually happened. Two rounds of review and a full green test run did not catch
it, because every existing assertion only proves the sink starts empty.

**Lesson to carry, not just to note:** a measurement is not "wired" until a
log line from an installed build contains the field. Treat "field absent in
installed logs" as a bug report, not as "not sampled yet".

Fix in progress on canonical main: remove the second struct entirely. The serial
tail now writes into the caller's sink (`let mut sink = init_timings;`), so a new
field cannot be lost without a compile error. This replaces the merge convention
rather than adding a 13th copy line.

### Missed dispatch: project task board design never reached the designer

User asked on 2026-11-20 for a project-level task board (three columns: pending /
in progress / done, model updates card state through a tool). On 2026-11-24
06:50 I wrote the design brief and called `followup_task`, but passed `content`
as a JSON **string** instead of the structured parts array. The call failed with
`failed to parse function arguments`; the conversation then moved on to the
DynamicTool question and I never re-sent it. The design did not exist at all —
it was not stuck in review.

Root cause is procedural, not technical: I treated a failed tool call as a
non-event because the next user message changed topic. A dispatch is only
complete when the target acknowledges it.

Re-dispatched 2026-11-24 with one decision resolved up front (task state lives in
the backend; the client only subscribes and renders), so the designer is not
blocked on the open question that stalled the original brief.

### Re-measured 2026-11-24: the MCP child block is 1.7GB of duplicated V8 heap

Re-measured on installed capsule `c5e79994` (pid 64874) rather than the older
pid 8587, so the numbers below are current, not inherited:

| item | value |
| --- | --- |
| `rea mcp` children | **6** |
| RSS per child | 256–320MB |
| children RSS sum | **1715MB** |
| app-server own RSS | 2090MB (includes the above as children, not shared) |

Six threads loaded → six `rea` processes. `mcp_child_lifecycle` confirms the
1:1 shape: four threads each emit exactly 4 `start` events (one per configured
server: `rea`, `computer_use`, `codex_apps`, `morpheus_browser`), with no
shutdown except on an explicit runtime rebuild.

Two facts that matter for scoping a fix:

1. **The lifecycle event proves the cost is per-thread, not per-tool-use.** A
   thread that never calls `rea` still holds its own V8 heap.
2. **There is no idle-release path.** The only teardown is
   `handlers.rs:626 manager.shutdown()`, reached only from
   `unload_thread_without_subscribers` after 30 minutes idle *and* zero
   subscribers. An actively-read thread never qualifies.

I also checked and rejected two cheaper hypotheses before writing this:

- `list_models(Offline)` on the turn path is **not** a hot spot:
  `session_catalog_lookup` shows `resolve_default_model_ms` of 1.0–1.9ms.
  My earlier suspicion that it re-reads the 520KB cache per turn was wrong.
- The `turn/start` warm path is already 13–16ms p50. One 160ms outlier traced
  to `projected_read` 95.9ms + `load_config` 45.8ms, i.e. cold filesystem
  jitter, not a structural cost.

So the largest remaining measured item on the resource half of the goal is the
per-thread MCP child set, and it is unowned.

#### Why nothing is ever released today

The release mechanism exists but has never fired once in this install:

```sql
select count(*) from logs where feedback_log_body like '%has no subscribers and is idle%';
-- 0
```

`unload_thread_without_subscribers` (`thread_lifecycle.rs:830`) requires **both**
zero subscribers **and** 30 minutes idle (`DEFAULT_THREAD_IDLE_UNLOAD_SEC =
30 * 60`, now overridable via `agents.thread_idle_unload_sec`). An app-server
that keeps a thread's listener attached never satisfies the subscriber
condition, so the timer never even starts. That is why six children persist
across hours of uptime.

The cheapest sufficient fix therefore is **not** a new shared MCP transport. It
is to make the MCP child set follow the *turn* lifecycle rather than the
*thread* lifecycle:

- The child set is only needed while a turn can call a tool.
- Between turns the runtime holds ~1.7GB of idle V8 heaps for zero benefit.
- `McpConnectionManager` is already `Arc<RwLock<Box<dyn McpConnectionRuntime>>>`
  per session (`state/service.rs:57`), so it can be swapped and the old one
  shut down without changing the trait.

Rejected alternatives, with reasons:

- **Shared multiplexed MCP process across threads.** It is the architectural
  end state, but it changes ownership, auth scoping, and elicitation routing;
  far too large to be the first move and not provably needed yet.
- **Lower `thread_idle_unload_sec`.** It cannot help, because the subscriber
  condition is what blocks the timer, not the duration.
- **Cap the V8 heap via `--max-old-space-size`.** A previous attempt at this
  killed a live production child by pattern-matching a PID; the cap also only
  bounds growth, not the base ~185MB per process.

#### The constraint that decides the design

I traced what actually needs a live MCP connection, because that decides whether
"release between turns" is even safe:

`thread-service/src/session/turn.rs:2881` — `build_turn_tool_inputs` reads
`mcp_connection_manager.read().await.list_all_tools()` **synchronously at turn
start**. The model-visible tool list is built from it (`model_visible_tool_specs`
at `:3031`), and a second read at `:347` covers plugin mentions.

So the correct shape is **lazy start, eager release**, not "release and hope":

- Turn start must still see the tool list. If the child set was released, the
  turn must start it (cold start cost ≈ one `rea mcp` spawn) *before* building
  tool inputs.
- Between turns the manager can be shut down and swapped for an uninitialized
  one, which is exactly what `McpConnectionManager::new_uninitialized` already
  produces for the connector-probe path.
- That keeps the invariant "a turn never runs with a stale or absent tool list",
  while removing the idle heap for threads that sit idle for minutes.

This is a real trade: the first turn after idle pays a spawn. Whether that trade
is worth it depends on the measured spawn cost, which is **not yet measured** and
must be measured before the fix is scoped. Do not assume it is cheap because the
process is already warm in the page cache — measure `mcp_child_lifecycle`
`start` → first successful `list_all_tools`.

#### Measured 2026-11-24: a cold `rea mcp` handshake costs ~1.26s

Probed the real binary with a minimal JSON-RPC client (not a synthetic benchmark):

| step | ms |
| --- | --- |
| `initialize` request → response | **963** |
| `tools/list` → 207 tools | **296** |
| total to a usable tool list | **~1260** |

For reference, `rea --version` alone is 1437ms wall, i.e. most of it is Node/V8
startup, not our protocol.

That number changes the shape of the right fix, and I want the trade stated
plainly rather than assumed:

- Releasing between turns saves ~290MB per idle thread.
- The first turn after release pays ~1.26s before the tool list exists.
- 1.26s is larger than the entire warm `turn/start` path (13–16ms) by two
  orders of magnitude. Doing this naively would make the *first message after
  idle* dramatically slower — a direct regression against this goal's
  "send → first visible text" objective.

So a turn-boundary release is **not** acceptable as stated. The viable variants
all keep the process alive across the turns of an active conversation and only
release on a longer inactivity threshold (the shape the existing 30-minute
unload was trying to express, minus the unreachable subscriber condition):

1. **Idle-based MCP release with a short-ish window** (e.g. 5–10 min since last
   turn end), independent of subscriber count. Bounded worst case: one 1.26s
   stall when the user returns after a real break.
2. **Release only the servers the session has not used**, keeping `rea` warm if
   it was used recently. More state to track; defer unless (1) proves too coarse.
3. **Shared process across threads** — still the architectural end state, still
   out of scope for a first tranche.

Recommendation: (1), and only after adding a `mcp_child_startup_ms` measurement
so the 1.26s figure is confirmed in-process rather than by my external probe.
The measurement should come first because it is cheap and it is the number the
whole trade rests on.

#### Ready-to-dispatch brief: `mcp_child_startup_ms`

Scouted the exact insertion points so this tranche is instrumentation-only and
can be handed over without further design:

- Emitter already exists: `emit_mcp_child_lifecycle` at
  `mcp-service/src/connection_manager.rs:965`. It fires `start` **before** the
  child is spawned (`:291`), so it currently proves intent, not readiness.
- The real readiness signal is `McpStartupCompleteEvent` built at `:390-410`
  from `join_set.join_all()`. `summary.ready` is the per-server success list.
- Therefore the correct measurement is: record `Instant::now()` at the existing
  `start` emit, carry it per server, and emit one
  `mcp_child_startup` event per server when the startup summary resolves, with
  `server`, `thread_id`, `ok`, and `startup_ms`.
- Gate: reuse `model_service::ProviderPhase::enabled()` exactly as the existing
  emitter does, so a normal install still reads no clock.

Acceptance for that tranche:

1. `cargo test -p mcp-service --lib` passes with the baseline failure set.
2. A test that proves the field is absent when the gate is off and present when
   it is on (the same two-direction shape that caught the `turn_*` bug).
3. Installed-state evidence: real `mcp_child_startup` rows with plausible
   `startup_ms` values, compared against my external probe's 963ms
   `initialize` + 296ms `tools/list`.

Do **not** combine this with the release-on-idle behavior change. The
measurement must land and be observed first; the threshold decision depends on
it.

#### Blind spot found: the "first visible text" metric stops at session delivery

The goal names "send → first visible text" explicitly. I traced the existing
instrumentation and it deliberately stops one hop short:

`thread-service/src/session/turn.rs:3474-3550` emits
`response_first_visible_text_emit` with a `monotonic_us` stamp, and its own log
message says **"not IPC or UI commit"**. `tasks/mod.rs:494-505` pairs it with a
subagent `turn_start` marker on the same clock.

So today the measurement ends when the item is handed to session event delivery.
Everything after that — app-server → IPC → renderer state → React commit →
paint — is unmeasured. Concretely:

- `rg "performance.mark|performance.measure|PerformanceObserver"` over
  `apps/root-worker-prototype/src` returns **nothing**. The renderer has no
  timing instrumentation at all.
- The renderer path is `codex:subscribeThread` IPC
  (`electron/main.cjs:1450`) → `normalizeThread` → React state → paint.

That is the one remaining gap between "we measure our own plumbing" and the
user-visible promise in the objective. A client-side mark at the paint of the
first assistant text item, correlated to the existing `monotonic_us` /
`turn_id`, would close it without inventing a new event system.

Not yet dispatched: it needs a design decision about where the mark lives
(Electron main vs renderer vs both) and how it reaches `logs_2.sqlite`, since
the renderer cannot write there directly. Recording it here so the next free
checkout gets a scoped brief instead of an open-ended "add client metrics".

Scouted the transport so that brief is ready rather than open-ended:

- The renderer already has an established "report to main" IPC shape:
  `codex:reportRendererContext` / `codex:reportRendererFatal` /
  `codex:reportRendererHealthy` (`electron/main.cjs:1156-1200`). Each handler
  validates the sender window via `applicationWindowForEvent` and caps string
  payloads at 240 chars.
- So the client mark does not need a new channel: add
  `codex:reportFirstVisibleText { threadId, turnId, itemId, monotonicUs }`,
  validate the same way, and forward it to the existing performance log target.
- Correlation is already possible: `turn_id` + `monotonic_us` are both present
  on the session-side `response_first_visible_text_emit`, so the two marks can
  be subtracted without inventing a shared clock or new IDs.

Invariants the brief must state: the mark fires once per turn (first paint of
first assistant text, not every token), it must never block rendering, and it
must be inert when the provider-phase gate is off.

### Merged 2026-11-24: the serial-tail sink seam is gone

`9fcb3adc42` merges `fix/turn-sub-lap-sink` (`b0bec602d0` + `450a87881c`).

The fix replaces the throwaway `serial_tail_timings` with the caller's own sink,
so a sub-lap added to `SessionInitTimings` cannot be silently dropped by
forgetting a copy line. That was the actual cause of the twelve missing
`turn_*` fields — not a sampling gap.

I verified this myself rather than trusting the report:
`cargo test -p thread-service --lib -- spawn_phase_tests spawn_timings_reach_the_caller_sink`
on canonical main → **4 passed**.

The owner's falsification evidence is the part that matters: restoring the old
two-struct version makes the new test fail with `new_default_turn=98.26ms`
populated and all twelve `turn_*` fields `None` — byte-for-byte the installed
symptom I recorded from capsule `c5e79994`. A test that reproduces the
production failure when the fix is reverted is worth more than a green run.

Known residual seam, deliberately not in scope: `load_auth_and_mcp` still copies
six fields by hand. Same class of bug, different leg. If a sub-lap is ever added
there, it will be dropped the same way. Recorded so it is not rediscovered.

### Installed 2026-11-24: `turn_skills` is 80.6% of `new_default_turn`

Capsule `sha256:20a70d69` (sourceCommit `9fcb3adc42`, control revision 549400)
is installed and active: `externalCurrent == selected == directChild`, pid 36666,
codesign strict clean, schema 2, 288 entries.

The `turn_*` fields appeared on the very first spawns — the sink fix works. Seven
resume samples with full bucketing:

| bucket | p50 ms | max ms |
| --- | --- | --- |
| `new_default_turn_ms` | **243.2** | 544.9 |
| ├ `turn_skills_ms` | **196.1** | 326.4 |
| ├ `turn_build_config_ms` | 7.9 | 213.3 |
| │ └ `turn_refresh_agent_roles_ms` | 7.8 | 213.2 |
| ├ `turn_make_context_ms` | 1.8 | 6.4 |
| ├ `turn_tools_config_ms` | 1.7 | 2.8 |
| ├ `turn_merge_agent_roles_ms` | 0.7 | 5.5 |
| ├ `turn_list_models_ms` | 0.3 | 0.6 |
| └ `turn_model_info_ms` | 0.0 | 0.0 |

**`turn_skills` is 80.6% of `new_default_turn` at the median.** That single
bucket is the cold-open cost, and it was invisible until an hour ago.

#### Root cause: the skill cache is per-thread and never hits

`skills_for_config_phases` on this capsule: **27 calls, 0 cache hits**. Miss
costs range 8ms → 637ms (p50 ≈ 180ms), and `load_config_outcome_ms` is 99% of
each miss, so it is a real full rescan, not lock waiting.

The cache itself is not broken: `cache_by_config` is an unbounded `HashMap`
(`skill-service/src/manager.rs:118`), so eviction is not the cause.

The cause is ownership. `SkillService::new_with_restriction_product(...)` is
constructed **inside** the per-thread `ThreadService` builder
(`app-server/src/message_processor.rs:641`), and every consumer in that builder
gets `thread_service.skill_service()`. One service — and therefore one cache —
per thread. Two threads with identical cwd, rules, and allowlist each pay a full
scan, and neither can ever observe the other's result.

That also explains the shape of the data: eight misses inside the same second
are eight different threads starting at once, not one key being re-missed.

#### Fix direction (not yet dispatched)

Hoist `SkillService` to app-server scope and share one instance across threads.
The cache key already includes roots, skill config rules, and allowlist patterns
(`manager.rs:410`), which is exactly the input set that must distinguish
sessions — so sharing is safe by construction rather than by assumption.

Open questions a brief must settle before implementation:

- `restriction_product` is currently per-session-source. If two threads in one
  process have different restriction products, one shared service cannot carry
  both. Either key the cache by restriction product, or keep one service per
  distinct product. This must be decided from real code, not assumed.
- `clear_cache()` is called per turn for remote environments and on plugin
  changes. Sharing turns those into process-wide invalidations. That is
  probably correct, but it must be stated as an accepted behavior change.
- Skill watchers currently hold the per-thread service. Sharing changes who
  observes a file change; the watcher path must be checked, not just the load
  path.

Expected payoff if the cache starts hitting: ~196ms p50 removed from
`new_default_turn`, which is ~80% of the cold-open cost on the resume path.
That is the single largest latency win available right now, and it is a
correctness-neutral cache-scope change rather than a new mechanism.

#### Verification that sharing will actually hit (done before dispatch)

Two facts I checked so the tranche is not a guess:

1. `ConfigSkillsCacheKey` (`manager.rs:403`) already derives
   `Debug, Clone, PartialEq, Eq, Hash` over `roots + skill_config_rules +
   allowlist_patterns`. Two threads with the same cwd, same rules and same
   allowlist produce the same key by construction — no new key design needed.
2. `skill-service/src/manager_tests.rs:203`
   (`skills_for_config_reuses_cache_for_same_effective_config`) already proves
   the key is stable for the same effective config **within one service**. The
   missing piece is only that each thread has its own service, so that test
   never exercises the cross-thread case.

That makes the acceptance test for the tranche unambiguous: build two
independent sessions, assert the second hits the cache. The existing test cannot
be reused as-is because it shares one service.

Also confirmed the risk I flagged is real, not theoretical:
`skill_cache_needs_per_turn_clear` keys on `environment.is_remote()`, and
`turn_context.rs` calls `clear_cache()` on every remote turn. Sharing turns that
into a process-wide flush. It has never fired on this install (0 hits for
`skills cache cleared`), so local behavior is unaffected, but the brief requires
the owner to state the accepted behavior change rather than leave it implicit.

#### Baseline to beat (capsule `20a70d69`, 8 resume spawns)

| metric | p50 | max |
| --- | --- | --- |
| `total_ms` | 482.0 | 755.7 |
| `session_new_ms` | 316.1 | 633.9 |
| `serial_tail_ms` | 311.8 | 617.9 |
| `new_default_turn_ms` | 210.3 | 544.9 |
| `turn_skills_ms` | **171.5** | 326.4 |

Acceptance for the shared-cache tranche is not "tests pass". It is:

1. `skills_for_config_phases` shows `cache_hit=true` for threads that share a
   cwd/config, on the installed capsule.
2. `turn_skills_ms` p50 drops from ~171ms to single-digit ms on the second and
   later threads of the same project.
3. `new_default_turn_ms` p50 drops from ~210ms toward ~40ms.

If (2) does not happen, the sharing did not take effect regardless of what the
unit tests say — that is the same trap the `turn_*` bug taught: a green test is
not evidence that the value reaches the sink.

#### The `restriction_product` constraint resolves to two values, not many

I checked the actual distribution instead of leaving it as an open risk:

`SessionSource::restriction_product()` (`protocol/src/protocol_parts/session_history.rs:488`):

| session source | product |
| --- | --- |
| `Cli`, `VSCode`, `Exec`, `Mcp`, `Unknown` | `Some(Product::Codex)` |
| `Internal(_)`, `SubAgent(_)` | `None` |
| `Custom(name)` | `Product::from_session_source_name(name)` |

So for the sources this app-server actually creates, there are exactly **two**
distinct values: `Some(Codex)` and `None`. `Custom` is the only open-ended arm,
and it is not produced by the app-server thread paths.

That makes "one shared service per distinct product" cheap and correct: a map
with two entries in practice, not a per-session-source explosion. It also
removes the need to add product to the cache key, which would have widened a
key that currently has clean semantics.

`ThreadService` already takes `skill_service` as a constructor parameter
(`thread/manager.rs:352`, accessor at `:909`), so injecting a shared instance
needs no trait change — only the app-server assembly point changes.

#### Correction: `clear_cache` does fire, and it would kill the whole win

I earlier wrote "0 hits for `skills cache cleared`, so local behavior is
unaffected". That inference was wrong, and the correction matters:

`skill-service/src/manager.rs:363` emits it at **`info!`** level, and
`logs_2.sqlite` only retains WARN and above. Zero rows is an observation gap,
not evidence of absence. Do not reuse that reasoning.

What the code actually shows:

- `SkillsWatcher::register_thread_skill_watch_paths`
  (`app-server/src/skills_watcher.rs:67-81`) calls
  `skill_service.clear_cache()` **unconditionally on every attach**, to cover
  edits made while the thread had no listener.
- `thread_lifecycle.rs:330` calls it once per thread listener attach.

So with one shared `SkillService`, **every thread open flushes every thread's
skill cache**. That directly cancels the 171ms win this tranche exists to get —
open thread A (full scan), open thread B (clears A's entry, full scan), return
to A (cleared again, full scan).

This is not a theoretical edge case; it is the normal path for every thread
switch. The brief must be amended before implementation, not after.

Viable shapes, to be decided by the owner with reasons:

1. **Key-scoped invalidation.** Clear only the entries whose roots overlap the
   attaching thread's watch paths, instead of the whole map.
2. **Drop the attach-time clear.** Rely on the watcher's event loop plus the
   admission-time version gate. Risk: edits made while no listener existed
   would be missed until the next real invalidation — this is exactly what the
   existing comment says the clear exists to prevent, so it needs a replacement
   guarantee, not just deletion.
3. **Per-root epoch instead of a flush.** Bump a generation for the affected
   roots and let keys embed it, so only readers of those roots rescan.

(1) and (3) preserve the correctness intent. (2) is only acceptable if the
owner can show the watcher cannot miss an offline edit, which the current
comment says it can.

#### Same cost shows up on `thread/read` as `listener_ms`

One cold `thread/read` on this capsule breaks down as:

| bucket | ms |
| --- | --- |
| `handler_ms` | 592.0 |
| ├ `auto_resume_ms` | 303.4 |
| │ └ `resume_full_restore_ms` | **283.5** (`Session::new`) |
| └ `listener_ms` | **276.3** |
| `view_ms` | 2.3 |
| `persisted_history_ms` | 9.9 |

`listener_ms` is `ensure_conversation_listener`
(`thread_processor/listing.rs:375-383`), which is the attach path that calls
`register_thread_skill_watch_paths` → `clear_cache()` + watch registration.
276ms for that is consistent with one full skill rescan.

So the skill-cache defect is paid **twice** per cold open: once inside
`Session::new` (`turn_skills`), and again when the listener attaches and clears
what was just computed. That also means the shared-cache fix must land together
with the scoped-invalidation fix — fixing only one leaves the other in place,
and fixing sharing without scoping invalidation would make the second cost hit
every thread instead of one.

Revised acceptance for the tranche, in addition to the earlier items:

4. On the installed capsule, a cold `thread/read` shows `listener_ms` dropping
   from ~276ms to single digits when another thread of the same project already
   warmed the cache.

#### `listener_ms` is not only `clear_cache()` — it does a second scan

I traced the attach path rather than assuming the 276ms was all one call.
`ensure_conversation_listener` → `register_thread_skill_watch_paths` is preceded
by `thread_skill_watch_paths(thread_id)`
(`thread-service/src/thread/manager.rs:4175`), which itself:

1. reads the thread's config and builds `SkillsLoadInput`, calling
   `plugin_runtime.effective_skill_roots_for_config(...)`, then
2. calls `skill_service.skill_root_paths_for_config(...)` with the
   environment's filesystem.

So the attach path scans roots to compute *watch paths*, and only then calls
`clear_cache()` + registers them. The 276ms is the sum of both, and neither is
cached today.

Consequence for scoping: making `clear_cache()` scoped is necessary but not
sufficient for `listener_ms`. The watch-path computation is a separate
allocation-free-of-cache call on every attach. Whether it is worth caching is a
separate decision — `effective_skill_roots_for_config` may already be cheap
(`effective_skill_roots_ms` is 0.1-0.9ms in spawn phases), so the cost is likely
in `skill_root_paths_for_config`.

I am **not** adding this to the current tranche. It is recorded because the
`listener_ms` acceptance target (single digits) may not be reachable by scoped
invalidation alone, and I would rather the owner discover a documented
expectation than an unexplained miss.

#### Follow-up evidence: the watch-path scan is pure IO and cacheable

Confirmed the second scan is real filesystem work, not bookkeeping:

`repo_skills_roots_for_dirname` (`skill-service/src/loader.rs:383`) does, per
attach:

1. `find_project_root(fs, cwd, &project_root_markers)` — walks upward from cwd
   looking for marker files,
2. `dirs_between_project_root_and_cwd(...)`, then
3. one `fs.get_metadata(&repo_skills, ...)` per directory between the project
   root and cwd.

Its output depends only on `cwd`, the project-root markers, and the config layer
stack — all of which are already inputs to `ConfigSkillsCacheKey`. So caching it
is a straightforward extension of the same key, not a new contract.

That makes the eventual target reachable in two steps rather than one:

- Step 1 (current tranche): share the service + scope `clear_cache`. Removes the
  duplicate full rescan.
- Step 2 (if `listener_ms` is still not single-digit): cache
  `skill_roots_for_config` under the existing key shape. It is a pure function
  of inputs we already hash.

Recording the split so the current tranche is not blocked on Step 2, and so
nobody re-derives `find_project_root` from scratch later.

### Corrected 2026-11-24: the skills cache is process-scoped, and my "0 hits" claim was wrong

I told the owner that `SkillService` was built per-thread and that
`skills_for_config_phases` had 0 cache hits in 27 calls, then dispatched a
"share the service" task on that basis. Both halves were wrong.

`MessageProcessor::new` runs once per process (`lib.rs:860`,
`in_process.rs:431`); `SkillService::new_with_restriction_product` is
constructed inside it, `ThreadService` holds an `Arc`, and each `Session` only
clones it. Sharing was already true, so the planned change was a no-op.

The "0 hits" number came from a short window, not the population. Reading
`logs_2.sqlite` for every `skills_for_config_phases` row: 88 calls, hit=32 /
miss=56 (36.4%), hit p50 0.30ms, miss p50 127.85ms. Hits and misses interleave
inside a single pid (e.g. `pid:14263` had 5 hits and 4 misses in a 9-call run),
which is the signature of repeated invalidation, not of per-thread splitting.

Real cause: `SkillsWatcher::register_thread_skill_watch_paths`
(`skills_watcher.rs:67-81`) calls the process-wide `clear_cache()` on every
listener attach, from `request_processors/thread_lifecycle.rs:318-332`. Every
thread switch wipes every thread's cache.

**Lesson:** I derived a root cause from one narrow log slice and shipped a
brief on it. Two independent checks would have caught it: counting over the
whole log table rather than a window, and reading the constructor's call
graph. An owner pushing back with a call-graph argument deserves immediate
re-verification, not a restated brief.

### Corrected again 2026-11-24: the "3 spawns in 4 seconds" claim mixed processes

I told the MCP-leak owner that one thread spawned three Sessions inside four
seconds, and used that as evidence of unsynchronized concurrent `thread/read`.
The owner re-cut the same `mcp_child_lifecycle` rows **by `process_uuid`** and
showed the spawns belonged to three different app-server processes
(`pid:14263`, `pid:64874`, `pid:36673`). They were process restarts, not
in-process concurrency. Re-cutting by process, no `(process, server, thread)`
triple has net > 1; the only real leak is one process where a thread got
8 starts and 4 shutdowns (one extra child per server).

This is the same failure as the skills-cache one: I aggregated rows that are
only meaningful within a process. `process_uuid` is a mandatory grouping key
for every lifecycle metric, not an optional detail — a restart looks exactly
like a duplicate spawn if you drop it.

The underlying fixes were still right (concurrent resume had no single-flight;
stale entries were removed without shutdown), but my stated evidence was wrong
and I should say so. Two more honest notes from this tranche:

- `shutdown_and_wait` had no timeout; a wedged old session would block resume
  forever. Now bounded at 10s with a warn-only failure path.
- The third leak path was real and I had missed it: `resume_live_thread_if_running`
  called `threads.remove()` and returned without shutting the session down.

### Retracted 2026-11-24: the projection cache never took effect in the install

This entry originally claimed the turn-projection cache was "installed and
effective", turning `01a1bede` `view_ms` from 535–565ms into 67–84ms. **Both
claims were wrong.** I retract them.

`listing.rs:1057` reads:

```rust
let display_items_revision =
    (!legacy_init_context_facts.is_empty()).then_some(display_snapshot.items_revision);
```

For a normal thread `legacy_init_context_facts` is empty, so `is_empty()` is
`true`, `!` makes it `false`, and `then_some` returns `None`. The cache is
therefore **bypassed on every normal `thread/read`**; the only path that passes a
revision is the legacy-init-context upgrade — exactly the case the comment says
must *not* reuse a projection. The condition is inverted relative to its own
comment.

Two independent checks confirm it:
- Same process, `01a1bede`, 8 consecutive reads: `view_ms` stays flat at
  67–84ms. A cache hit should collapse to near zero (just an `Arc` clone).
- `01a1e3d3` reads 13–16ms and `01a1bede` 68–84ms — proportional to payload size,
  which is what an uncached rebuild looks like.

The 535→84ms improvement is real but belongs to `49ac384c56` (share display
rollout items across view snapshots) and `75655bc48` (read only restart history
instead of the full rollout). I attributed other people's work to my cache.

**How I got this wrong twice:** I "verified" the boolean by evaluating
`not facts` (truthiness) instead of `not facts.is_empty()`, and in a second pass I
repeated the same substitution. `[]` is falsy, but `[].is_empty()` is `true`, so
`!is_empty()` is `false` — the opposite of what I asserted. I then wrote that
false conclusion into project memory as fact.

Fix dispatched to owner_dev: invert the condition to
`legacy_init_context_facts.is_empty().then_some(items_revision)`, plus a test that
goes through `thread_read_response_inner` (the existing one hand-passes
`Some(42)` and therefore cannot catch this line).

**Falsified: "startup allocates a fixed ~1.5GB".** I ran the installed binary
under throwaway `MORPHEUS_HOME` dirs on separate ports, never touching the user
process:

| condition | RSS |
| --- | --- |
| empty home | 40MB |
| empty home + real `config.toml` | 40MB |
| home with one rollout dir (455MB) | 130MB |
| home with the full 3.9GB `sessions/` | 369–389MB |
| + `thread/read` on 4 threads | 734MB (~70–90MB per thread) |
| same thread read 6x | 534→625MB (~18MB/read) |

So startup is ~40MB, not 1.5GB; the 1.5GB figure was a snapshot taken after many
threads were already loaded. The 640B bucket did **not** grow across repeated
reads (stayed at 151,188), so it is a per-loaded-thread resident projection, not
a per-read leak. The ~18MB/read growth with a flat bucket count is allocator
high-water from response bodies, not retained heap objects.

This also retires the earlier claim that the 640B bucket was giant enums:
`RolloutItem` is 736B and `EventMsg` is 720B, so both land in the 768B bucket
(~47k objects, ~24MB), 30x smaller than the 640B population. I did not approve
`MALLOC_STACK_LOGGING` restart; it is no longer the highest-value next step.
