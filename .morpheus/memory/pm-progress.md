# PM Progress

## History

Earlier records are archived verbatim and do not override the active queue:

- [2026-11-19/20 goal narrative and early batches](pm-progress-archive/2026-11-19-20-goal-narrative-and-early-batches.md)
- [2026-11-21/22 pre-byte-guard narrative](pm-progress-archive/2026-11-22-goal-narrative-pre-byte-guard.md)
- [2026-11-22/23 throughput, cold spawn and resume attribution](pm-progress-archive/2026-11-22-23-throughput-and-resume.md)
  — 87 entries covering the byte guard, parallel skill scan, request-body guard,
  display-store slimming and the resume config de-duplication.
- [2026-11-24 early attribution and corrections](pm-progress-archive/2026-11-24-early-attribution.md)
  — 16 entries including the cross-process aggregation errors, the retracted
  projection-cache claim, and the 1.7GB MCP V8-heap finding.

## Active queue — 2026-11-26

### Retracted 2026-11-26: the whole 2026-11-24 debug phase table

Two premises I derived from that single instrumented debug run are now disproved,
so **no number in it may be quoted again** — including
`record_context_updates_and_set_reference_context_item` 155–521ms,
`run_user_prompt_submit_hooks` 116–222ms, and `built_tools` 0–9ms.

- hook context (tranche P): zero-handler full chain is **0.033ms**; first-ever
  `persist()` is 5.0ms (8MB: 26ms) once per thread; a real handler costs 73ms.
  Synthesised in-order control (big context write then hook) leaves the hook span
  in the tens of microseconds. Task closed, no code change.
- `record_context_updates`: no instrumentation exists in the installed log at all
  (0 rows of 219k). Bounding it by `turn_start_completed` → first provider
  `boundary="start"` (release, no probes, n=25 / 14 processes) gives steady-state
  **p50 2.8ms / p90 5.3ms / max 5.8ms** for the whole pre-sampling span that
  contains it. Slow turns are **process-first-turn only** (p50 109ms / max 420ms)
  and track `resume_load` / `resume_apply_metadata`, not context size — the
  420ms turn had 0.04MB of input while a 5.89MB turn took 184ms.

Conclusion: per-process-first-turn resume cost is real but paid once per process,
so it ranks below per-request costs. Not re-opened.

### Tranche Q closed: warm-turn config reload has a low ceiling

Installed `turn_start_phases` (loaded_projected, n=13): `resume_load_ms`
med 20.9 / p90 25.1, of which `resume_load_config_ms` med 5.8 / p90 10.5 and
`resume_cfg_load_for_cwd_ms` med 5.8. Measured decomposition (real
`~/.morpheus`, real repo cwd, wrapped ExecutorFileSystem): steady-state total
3.4ms (debug), of which disk is only **0.19ms READ + 0.13ms STAT ≈ 6%**; the rest
is deterministic CPU (user layer 1.30 = toml parse 0.53 + relative-path resolve
0.34 + layer fingerprint 0.44; project_trust 0.33; project_layers 0.29; Config
construct 0.82). Unchanged files still repay everything on every load.

Cacheable ceiling ≈1.3ms out of a 5.8ms slice that is ~0.3% of a seconds-long
turn — not worth the mtime/override invalidation and equivalence-test surface.
Closed with no code change.

### Tranche R dispatched: every provider request builds a fresh reqwest Client

Installed `provider_phase` aggregation (24h, 3780 rows):

| phase | boundary | n | med | p90 | max |
| --- | --- | --- | --- | --- | --- |
| http_transport_open | opened | 871 | **46.0ms** | 61.0ms | 10383ms |
| http_transport_open | failed | 59 | 47.0ms | 69.0ms | 289ms |
| http_apply_auth | end | 923 | 0.0ms | 0.0ms | 0.0ms |

Auth is free; connect dominates. Cause: `model-service/src/deps.rs:242`
`execute_provider_http_request` does `ReqwestTransport::new(build_reqwest_client())`
per request, and reqwest pools connections per-Client, so every request starts
with an empty pool. The same file already keeps a long-lived transport in
`DefaultHttpClient` (:263-271) — the main path just does not use it.

Also ruled out this round: streaming delivery is not a bottleneck (363 paired
SSE-reader→model-consumer first-text samples, med and p90 both 0.0ms).

### Installed baseline (2026-11-26 10:37, authoritative)

Installed: Capsule `sha256:e92fc737cf2c646b190062cd24217584a13c744cf275f0986577f7dea0f603b8`
(source `b194f55f31ecd0b8406b4e6be1bfa947ee0163d1`), `selected` + `directChild`
pid 31602, app-server pid 31612. Supersedes `30edb363`.

Adds tranche L: the warm `turn/start` path no longer reloads plugins every turn.

### Method change: attribute from installed logs, not synthetic benches

The previous four rounds measured synthetic fixtures. This round switched to the
installed log DB (`~/.morpheus/logs_2.sqlite`), which already carries nested
phase timers, and that immediately produced a bigger and more real target:

| phase (warm `loaded_projected`) | value |
| --- | --- |
| `resume_apply_metadata_ms` | median **46ms**, max 242ms — 60–94% of `resume_load_ms` |
| └ `build_hooks_ms` | 95%+ of the above |
| &nbsp;&nbsp;└ `build_hooks_plugin_sources_ms` | 43.9 / 45.3 / 55.8ms in the slow samples |
| &nbsp;&nbsp;└ `build_hooks_runtime_create_ms` | 0.3ms — not the cost |

`cold_full` always reports `resume_apply_metadata_ms = 0.0` because it takes
`LiveThreadHooksPolicy::Skip`; the cost is **warm-path only**.

### Fixed: plugin cache invalidation had a scope mismatch

`plugin_cache_config_version` is **per-Session** (`session/session.rs:161`,
`session/bootstrap.rs:811` starts it at `None`), but `plugins_manager` and its
`(config_version, plugin_hooks_enabled)` cache are **process-wide shared**
(`plugin-service/src/manager.rs`). The old helper treated the first observation
(`None`) as "changed", so every new Session's first warm turn called
`clear_cache()` and wiped a cache another thread had just filled, forcing a full
plugin reload.

Evidence was a clean correlation, not a guess: of 67 `resume_apply_waits`
events, **all 9** with `build_hooks > 10ms` had `plugin_clear_ms > 0`, and 52 of
the 58 fast ones had `plugin_clear_ms == 0`.

`skill_config_changed_since_last_load` in the same file had already been fixed
to the correct shape; the plugin helper had simply missed that change. L aligns
it: same version → no clear; real change → clear; first observation → record
baseline, no clear.

Verified: reverting `None → true` fails 6 tests (including
`first_warm_turn_does_not_clear_a_shared_plugin_cache`); a probe against the
real `PluginsManager` shows the cache still hits after the first admission.
Installed warm turns now report `plugin_clear_ms = 0.0` and
`build_hooks_ms = 0.0`.

### Installed baseline (2026-11-26, authoritative)

Installed: Capsule `sha256:30edb363116657b0a6deb0d067db1ba9a579ad391d7a21f617bf05fea5edb03b`
(source `435022316213328f34c97990d3c136828dda489a`), `selected` + `directChild`
pid 69467, app-server pid 69477. `capsule.json` sourceCommit matches the merge.
Binary differs from the previous capsule (`45051fff`, 306,489,096 B @04:54) at
306,594,760 B @08:16 and carries this round's new strings
(`failed to enumerate rollout candidates:`, `skipping unreadable rollout head
during subscription enumeration:`). Supersedes `45051fff`.

Contains four startup-path tranches (all merged on canonical, all installed):

| tranche | commit | change | measured effect |
| --- | --- | --- | --- |
| G | `73b05c5037` | thread-list head scan skips inert `event_msg` lines | 283–285ms → 177–179ms (−37%) |
| H | `97052cbf7d` | head scan computes the envelope once per line | 192–194ms → 161–165ms (−16%) |
| J | `d3461821bd` | startup subscription rollouts scanned 8-way concurrent | 541–546ms → 489–497ms (−9.5%) |
| K | `4350223162` | subscription enumeration reads only the first `session_meta` | 342–358ms → 88–93ms (−74%) |

K is the tranche that actually pays off at startup:
`list_thread_ids_with_active_subscriptions` drops from ~345ms to ~90ms on the
real 72-thread data set, and the remaining ~90ms is the 71 real subscription
scans themselves.

**Correction that governs the next rounds**: the production client's thread
list always sends `useStateDbOnly: true` (`electron/threadConfig.cjs`), which
costs ~1ms for 72 threads. The G/H head-scan work therefore does **not** sit on
the client's main list path; it only helps `useStateDbOnly: false` callers.
Startup enumeration (K) was the real cold-start cost, not the list page.

Goal active: optimize Morpheus end-to-end core flows — cold/warm thread open
through readable history, Send through local ACK/backend admission and first
visible text, streaming through visible updates and completion — measured at
each boundary plus CPU/memory under comparable installed workloads, with
reviewed fixes and installed before/after evidence, preserving
skills/plugins/tools/recovery. Actual CPU/GiB improvement and the sustained
output gap remain unproved.

### Installed baseline (2026-11-25, authoritative)

Installed: Capsule `sha256:65cebcfb…` (source `e4c406f7d4`), control revision
549417, `externalCurrent == selected`, directChild pid 6984 / app-server 6992.
Contains the restart-history stat cache and the MCP image-payload bounding.
Does **not** contain the projection-cache fix (`9ed18333a0`), the usage cache,
or MCP lazy startup.

**Installed 2026-11-25 13:16**: Capsule `sha256:553c5d26a7…` (source
`59d63ae47a`), control revision 549425, `externalCurrent == selected ==
directChild`, app-server pid 81452. Verified clean: the asar has **zero**
`projectTask` / `manage_project_tasks` symbols, so it contains only committed
code. Superseded `65cebcfb`.

Two capsules are **poisoned and must not be cited as evidence**:
`9302a073` and `4c8839f7` were built at 13:07/13:08 while another owner had 746
lines of uncommitted task-board WIP in canonical. Both claim
`sourceCommit: 59d63ae47a`, yet their asars differ (`4c8839f7` contains
`manage_project_tasks`, `9302a073` does not) — the same commit id produced two
different payloads. Any measurement taken from them is void.

### Installed acceptance 2026-11-25 (capsule `553c5d26`, pid 81452)

| check | result |
| --- | --- |
| mobile WS capability token | `HTTP/1.1 101 Switching Protocols`; token file mtime still 12:14, i.e. **not rotated** by the restart |
| MCP lazy startup | cold `thread/read` of unloaded `01a1fdcb` produced **0** `mcp_child_lifecycle start` rows for that thread while the read itself succeeded |
| `view_ms`, 01a1e3d3 (416KB) | cold 17.7ms → warm 11.4ms |
| `view_ms`, 01a1bede (1566KB) | cold 73.3ms → warm 56.2ms |
| `persisted_history_ms` warm | 0.1ms on both threads |

The remaining cold cost is still `auto_resume_ms` (587ms / 346ms) — i.e.
`Session` construction, not projection or usage. That is the open lead below.

### In flight (2026-11-25, after an external termination)

All three owner worktrees survived a 12.8-hour outage (app-server pid 62898 was
terminated mid-stream at 22:19:34 on 11-24; machine stayed awake, no crash
report, `CoreServicesUIAgent` re-launched the app). Work is resumed, not lost.

| owner | branch | state |
| --- | --- | --- |
| `owner_dev` | free | task board `7567d10612`; `list` action merged as `2fc7940d15` |
| `owner_dev_2` | free | `perf/context-usage-cache` merged as `7e640d78c5` |
| `owner_dev_3` | free | `perf/skill-scan-dedup` merged; B2 (version gate) still open |
| `owner_compact_retry` (temp, dev-4) | `fix/compact-summary-retry` | in progress: one-shot retry + warning + stop projecting the placeholder |

### Merged 2026-11-25 (all four, verified on canonical)

| merge | what |
| --- | --- |
| `b70b29c4ce` | app-server exit supervision (bounded restart, Host escalation) |
| `0fd08f4937` | mobile WS token reused across launches instead of rotated |
| `9824a89252` | MCP lazy startup: cold `thread/read` forks no child |
| `7e640d78c5` | context-usage byte-cost cache shared by read and turn |
| `7567d10612` | client-owned project task board (`11a869a4f9`, zero `codex-rs` change) |
| `2fc7940d15` | read-only `list` action on `manage_project_tasks` (`353d18fc2d`) |
| `6d3e0a5001` | `list` schema/test follow-up (`b562e7c6d0`) |
| `perf/skill-scan-dedup` | one skill scan shared across allowlists (`364a03aaa7`) |
| `fdbf82310a` | skill cache kept on first config observation (`ae8f009d91`) |
| `0dfb71666e` | `manage_project_tasks` served via the `morpheus_browser` MCP server (`cff3bf10c8`) |
| `dc052e65a3` | task panel: empty-state create button removed, widen removed, detail composer added (`2e8dc4c3a1`) |
| `aa7878eb57` | project tasks scoped by agent-path first segment + self-board migration + `update` action |

### Delivered 2026-11-25: project tasks keyed by agent path

Capsule `sha256:a756d4858104…`, `sourceCommit aa7878eb57`, installed (pid 37199,
app-server 37209). PM verified independently, not only via the owner's report.

- Migration on a copy of the production DB (10 tasks, version 37): all rows moved
  to `/self`, version preserved at 37, old cwd board empty, re-run `migrated=0`,
  reopen clean. Closed-DB failure returns a typed `ok:false` instead of throwing.
- Installed DB after restart: `project_tasks` holds only `/self` (10 rows),
  `project_task_versions` = 39, idempotency rows also all `/self`.
- Live `manage_project_tasks list` in this thread → `projectPath /self`, 10 tasks.
- A spawned sub-agent (`/self/verify_shared_board`, cwd `/tmp`) got the same
  `/self` board and the same 10 tasks: the split-by-cwd bug is gone.
- Live `update`: description edit bumped 39→40, restore bumped to 41, and a
  same-value call returned `unchanged` with no bump.
- asar of the installed capsule contains `resolveProjectTaskScope(thread.agentPath, thread.cwd)`
  and the 7-action `PROJECT_TASK_ACTIONS` including `update`.
- Backend 74 tests (store/tool/preload/browserMcp/threadConfig/threadList) and
  frontend 37 tests pass; `pnpm build` passes. The 4 `tsc` errors in
  `App.renderer-output.test.tsx` and `clientPerformance.test.ts` already exist on
  canonical and are unrelated.

Known residual (owner-reported, no data loss): migrated `position` mixes two
ordering schemes so relative order can shift slightly; migration uses `BEGIN`
rather than `BEGIN IMMEDIATE` (single-process, no practical difference); an
older `self-project.json` whose `path` is a real path makes the migration skip
silently and log.

### Delivered 2026-11-25: task panel UI polish

Capsule `sha256:4de29261d65a…`, `sourceCommit dc052e65a3`, installed (pid 27797,
app-server 27807). Verified in the installed asar:

- empty-state block no longer renders a `newTask` button; header keeps one.
- no `widen` / `isWidened` / `nextProjectTaskWidenWidth` anywhere in `src`.
- `project-task-composer` exists in the detail view, with an IME guard
  (`event.nativeEvent.isComposing`) before the Enter-to-send branch.

### Delivered 2026-11-25: task tool moved to MCP + skill cold-clear fix

Capsule `sha256:27625e42b3d1…`, `sourceCommit 0dfb71666e`, installed (pid 25070,
app-server 25082). Installed-state checks I ran myself:

- asar `threadConfig.cjs`: `dynamicTools` is `[buildArtifactDynamicTool()]` only.
- Live `tools/list` on `http://127.0.0.1:55268/mcp` → 2 tools: `browser`,
  `manage_project_tasks`; `serverInfo.name` is `morpheus-client`.
- Live `tools/call` `list` with this thread's id → `ok:true`,
  `projectPath /Users/bytedance/.morpheus/source_workspace`, `tasks: []`.

**Owner's reported risk 1 is void.** `manage_project_tasks` was never persisted
as a dynamic tool: `state_5.sqlite` has 72 threads and **0** rows in
`thread_dynamic_tools`, and no `session_meta` in `~/.morpheus/sessions` carries
`dynamic_tools`. So there is no stale frozen spec to migrate away.

Known behavior: `threadCwdById` is filled by `thread/started` or `readThread`.
A tool call for a thread the client has not loaded in this process returns a
typed `missingCwd` error (verified with an unopened thread id). In practice the
model only calls during its own turn in a loaded thread, where cwd is present.

### Delivered 2026-11-25: project task board capsule

`capsule-1795586884395-71001885c7f8467e` / `sha256:a13968475a38…`,
`sourceCommit 7567d10612`, installed and active (app-server pid 4583).
Verified in the installed asar: `electron/projectTaskStore.cjs`,
`electron/projectTaskTool.cjs`, `src/components/ProjectTaskBoardPanel.tsx`.
Task authority is `app.getPath("userData")/project-tasks.sqlite` under
`~/Library/Application Support/@my-codex/root-worker-prototype`; the file is
created lazily on first tool/IPC use, so absence before first use is expected.

Owner process failure to not repeat: `owner_dev` implemented the whole board in
canonical instead of `-dev` and produced two capsules from uncommitted WIP. Its
installed-state evidence (incl. `4c8839f7`) is void. The merge itself is clean
and canonical had no leftover diff.
| `8bcb1fe6b6` | my own fix: both tranches added a same-named test helper |

Independent verification I actually ran:
- `node --test appServerSupervisor* appServerClient appLifecycle` → 125 passed
- `cargo test -p mcp-service --lib` → 178 passed
- `cargo test -p app-server --lib -- thread_read` → 75 passed
- `cargo test -p codex-context-usage --lib` → 12 passed
- `cargo test -p codex-context-manager --lib -- history::tests` → 94 passed
- MCP lazy startup re-measured on canonical with a real child process:
  `spawnedByRead=false`, `childrenAfterRead` 1→1, `spawnedByTurn=true`,
  `hasMcpTool=true` in both runs.

Two failures are **pre-existing on canonical**, confirmed by running them
there: `session::tests::thread_context_usage_recomputes_after_resume_without_persisted_snapshot`
and `session::tests::interrupting_regular_turn_waiting_on_startup_prewarm_emits_turn_aborted`.
Also `cargo clippy -p protocol -- -D warnings` is already red on canonical, so
"whole-repo `-D warnings` must be green" is not a usable gate; I check that a
tranche adds no *new* warnings instead.

### Decision 2026-11-25: the project task board is client-owned

The design at `.morpheus/design/project-task-board/review.html` (reviewer PASS,
15 assets) assumed a backend task service. The user rejected that twice:
"客户端提供的功能是独立的功能不要和后端耦合在一起" and "客户端的持久化和
后端持久化用独立的数据库吧". So the authority moves to the client:

- Storage: the Electron main process owns its own SQLite file under
  `app.getPath("userData")`, via `node:sqlite` (verified available in the
  installed Electron 37.10.3 / Node 22.21.1, no flag needed).
- Model writes: reuse the existing client-declared dynamic-tool channel
  (`publish_artifact` in `electron/artifactTool.cjs` → `threadConfig.cjs`
  `dynamicTools` → `main.cjs` `handleArtifactToolCall`). No backend service,
  no `state/migrations`, no app-server protocol change.
- Renderer: only reads a full snapshot per cwd and posts create intents; it
  never keeps a task ledger or applies optimistic writes (unchanged from the
  design's read-only boundary).

**Process failure to not repeat:** I dispatched this at 03:30 with a backend
service, the user corrected the architecture at 03:34, and I then let the topic
move to a server-crash question and re-assigned the checkout without
re-dispatching. Same failure mode as the 11-24 `followup_task` argument error:
a dispatch is only complete when the target acknowledges it *and* the user's
latest constraint is in the brief.

### Merged 2026-11-25: app-server exit supervision (`b70b29c4ce`)

`85fd616863` → merge `b70b29c4ce`. The 11-24 uncontrolled exit had a real
consequence I could not fix from the Launcher side: `AppServerClient.restart()`
had **zero callers**, so an app-server exit left the client on `connected:false`
forever.

What landed: a typed `exit` event carrying `{code,signal,pid,at,expected}`, a
per-child `expectedExits` WeakMap so a Host stop is not misread as a crash, and
a pure policy module (`electron/appServerSupervisor.cjs`) that classifies
expected/fatal/unexpected, retries up to 3 times with 500ms→5s backoff, resets
the budget only after 60s of healthy uptime, and escalates once (relaunch, then
Host exit) when the budget is gone. `shouldSuppress` reuses the existing
`fatalPayloadExitRequested` / `quittingAfterAppServerStop` /
`runtimeRestartController.isInFlight()` facts instead of inventing a new
quitting flag. Renderer shows a `role="status"` recovering banner.

Independently verified on canonical: `node --test appServerSupervisor*.test.cjs
appServerClient.test.cjs appLifecycle.test.cjs` → 125 passed, including 4 guard
mutation tests that go red when quit-suppression, fatal classification, the
attempt cap, or the `.finally` intent cleanup are removed.

### Found 2026-11-25: the mobile WS token is rotated on every launch

`appServerClient.cjs` generated a **fresh random** capability token on every
`start()` and overwrote `~/.morpheus/root-worker-mobile-ws-token`, but the
running app-server reads that file exactly once at startup
(`app-server-transport/src/transport/auth.rs` → `policy_from_settings`).

Observed: pid 6992 started 11:06:47, the token file was rewritten at 12:04:46
and again at 12:14:46, and the server then rejected the current file token:
`rejecting websocket client during upgrade ... invalid websocket bearer token`.
I confirmed directly with `Authorization: Bearer $(cat token file)` → 401. So
the installed mobile channel is currently broken.

Two triggers, one of them created by my own merge: (1) a second Host instance
(`main.cjs` has no `requestSingleInstanceLock`) fails to bind 8910, moves to
another port, and still overwrites the shared token file; (2) the new
supervisor restarts the child, and each restart would rotate the token and kick
every connected client. Dispatched as `fix/mobile-ws-token-stability`: reuse a
non-empty persisted token, only write when the content changes, atomic rename.

### Found 2026-11-25: compaction silently discards the handoff summary

Across all 160 `compacted` records in `~/.morpheus/sessions`, **5** stored the
placeholder `Memory-backed checkpoint recorded.` with a 2-item
`replacement_history` (only the developer + user init context). In 4 of them the
model emitted a tool-call-shaped reply (`<｜｜DSML｜｜ calls> ...`) instead of a
summary; `compact_summary_is_usable` correctly rejects it, and the fallback then
persists the placeholder — so the thread loses **all** handoff context with no
error surfaced. One (11-20) had a good summary in the transcript but still
stored the placeholder, which suggests the usable text was not selected on that
path.

The UI makes it look like a successful summary: `${id}:summary` is projected as
an ordinary assistant message, so the placeholder renders as a chat bubble.
Planned: retry compaction once with a corrective instruction when the summary is
unusable, and stop projecting the placeholder as a summary message.

### Verified 2026-11-25: cold first turn is resume-bound, not MCP-bound

Installed `turn_start_phases` on a real `cold_full` turn (pid 62898):

| phase | ms |
| --- | --- |
| `resume_load_ms` | 495.4 |
| └ `resume_full_repair_ms` | 437.6 |
| &nbsp;&nbsp;└ `resume_cold_resume_thread_ms` | **419.9** |
| └ `resume_full_read_ms` | 45.7 |
| `resume_load_config_ms` | 11.9 |
| `listener_ms` | 12.4 |

Warm `loaded_projected` turns are 28ms. So the 517ms cold-first ACK is ~420ms of
`Session` construction; this is exactly the block `owner_dev` is now splitting.

### Open 2026-11-25: stale `running` lifecycle rows

Three threads left `last_run_status = {"type":"active","active_flags":["running"]}`
in `state_5.sqlite` after the 11-24 termination and **are still stale today**:

```
01a1f90e-aaa2  updated 11-24 22:19:34
01a1f90e-b19a  updated 11-24 22:19:26
01a1f90e-b864  updated 11-24 22:18:24
```

`thread/read` correctly returns `final/completed` and marks the last turn
`interrupted` in memory, but the DB row is not rewritten by that read. Not yet
classified as defect vs. by-design (cold reads may deliberately not persist).
Needs a decision before closing.

### Still-open older leads (kept as pointers, details in archive)

- `read_stored_thread_head_for_session_init` was an 86ms head read guaranteed to
  fail on the cold-spawn path (11-22 attribution). Verify whether a later slice
  removed it.
- Per-turn `Config` rebuild (`build_fresh_per_turn_config`) — partially addressed
  by `0d120a2abb`, confirm nothing else re-reads the layer stack.
- Warm path re-streaming the rollout for head metadata (11-23) — check whether
  the restart-history cache superseded it.

### Confirmed defect 2026-11-24: `thread/read` eagerly spawns every MCP child

Reading a never-loaded thread triggers auto-resume, which constructs a `Session`,
which calls `McpConnectionManager::new` and **immediately** `spec.start(...)` for
every enabled server (`mcp-service/src/connection_manager.rs:737-800`). My 4 probe
reads produced 16 `mcp_child_lifecycle action="start"` rows (4 threads x 4 servers:
`codex_apps`, `computer_use`, `morpheus_browser`, `rea`), each child ~270–290MB.

A pure read should not spawn children. The lazy path already exists —
`ensure_client()` (`:218`) restarts a released child on demand — so the fix is to
defer the *first* start into `ensure_client` too. Dispatched to dev-3 with the
invariant that `turn/start`, tool dispatch and `list_all_tools` must still block
until ready.

Operational note: my own probes are what put 8+ children under pid 29815. Probe
side effects on the real install are not free; prefer temp-home isolation.

### Self-audit 2026-11-24: the projection cache key collides across Sessions

Reviewing my own merged code found a real defect, not a false alarm this time.

`turn_projection_cache` keys on `(thread_id, revision)`. `revision` comes from
`DisplayRolloutItems`, which is `#[derive(Default)]` with `revision: 0`, and every
`From<Vec<RolloutItem>>` / `from_resumed` / `from_full_replay` starts from
`default()` and bumps once — so a rebuilt Session begins at revision 1 again.
The cache has a `remove(thread_id)` method but **no production caller**
(`git grep 'turn_projection_cache::shared'` is empty outside the module), and no
unload path touches it; only the 16-thread LRU ever evicts.

So: thread unload → new Session → revision climbs from 1 → matches a pre-unload
entry → stale turns.

My repro attempt did **not** show wrong output: with `thread_idle_unload_sec=2`
in a temp home, both reads returned the same 15 turns / 232 items. That is
because the rebuilt items were identical, so the stale projection happened to be
correct. I did not claim it was safe on that basis; the key simply does not
encode Session identity while revision is not cross-Session monotonic.
Unload paths do fire in production (`failed to read live thread agent status
before idle unload` rows exist), so it is reachable.

Dispatched to owner_dev with three candidate fixes and the invariant that
same-Session repeat reads must still hit (13–85ms), real display changes must
miss, and no cache key may leak into wire/persistence.

**Lesson:** a cache keyed on a counter must prove that counter's lifetime is at
least the cache's lifetime. I accepted "revision" without checking where it is
initialized. When merging someone else's perf cache, the first question is what
invalidates it and whether every invalidation edge is actually wired — a
`remove()` that only tests call is a red flag.

### Installed evidence 2026-11-24: MCP idle release works (stage 2 verified)

Pid 29815 confirms stage 2 in the installed capsule. Across 4 threads the log
shows `mcp_child_lifecycle action="shutdown" reason="idle_release"` for all four
servers (`codex_apps`, `computer_use`, `morpheus_browser`, `rea`) at 20:24:17
and 20:24:47 — roughly 34 minutes after those children started, consistent with
the default 1800s threshold. Counts: 12 starts / 24 shutdowns, and live children
fell from 8 (~442MB) to 1 (101MB).

This closes the stage-2 acceptance that was previously blocked on "won't fire in
a short window". No config change was needed; the default threshold fired on its
own.

### Corrected 2026-11-24 (third time): the 49ms send-path number mixed processes

I reported `resume_apply_metadata` median 49ms as the send-path top cost. That
was aggregated across many app-server processes — the exact mistake I had
already written up twice for `mcp_child_lifecycle` and `skills_for_config_phases`.
Re-cutting by `process_uuid`:

`turn_start_completed.handler_ms` on `loaded_projected`, per process:

| pid | n | med | min | max |
| --- | --- | --- | --- | --- |
| 36673 | 7 | 33.0 | 26.9 | 206.6 |
| 8587 | 3 | 30.8 | 29.4 | 102.9 |
| 17089 | 4 | 88.7 | 71.9 | 112.4 |
| 14263 | 4 | 88.3 | 13.2 | 175.5 |
| 55926 | 4 | 162.4 | 105.3 | 360.0 |
| 27664 | 3 | 398.8 | 344.6 | 414.2 |

`resume_apply_waits` in pid 36673: med 8.99ms, max 193ms. In pid 29815 all 13
rows are med 1.27ms / max 4.46ms.

So the steady-state send path is already ~30ms; the real problem is the **first
few turns in each app-server process** (200–400ms). Also: `plugins_for_config_split`
rows that made plugin loading look like a recurring cost are from 2026-11-21
processes, not the current install — the installed binary does not even contain
that string.

**Lesson (repeated):** `process_uuid` is mandatory for every latency metric, not
just lifecycle ones. Any "median" that spans processes measures restart
behaviour, not steady state. I should have applied the rule I wrote down.

### Installed and verified 2026-11-24: restart-history cache cuts hist to ~0.07ms

Capsule `sha256:65cebcfb…` (sourceCommit `e4c406f7d4`, pid 62898) is live.
Measured on the installed binary via the mobile WS probe, same thread read twice:

| thread | cold `persisted_history_ms` | warm | ratio |
| --- | --- | --- | --- |
| 01a1bede | 24.33ms | **0.075ms** | ~324x |
| 01a1ba2a | 11.07ms | **0.076ms** | ~146x |
| 01a1e3d3 | 2.78ms | **0.073ms** | ~38x |

Warm reads land in a tight 0.073–0.076ms band across all three threads — that is
a single stat, exactly the designed cost. This is the first optimisation in this
goal that is both implemented *and* proven effective on the installed capsule.

Same run also re-confirmed the projection cache was still inert at that capsule:
`view_ms` stayed 16–85ms, proportional to payload size, with no collapse on the
second read. That matched the inverted-condition finding; the fix landed later as
`9ed18333a0` (see the merged entry above).

### Merged 2026-11-24: MCP image payload bounding (verified on canonical)

`6b922cfeb6`, merged as `58351ed383`. `thread/read` no longer ships MCP
`result.content` image `data`; the field becomes
`[image data omitted: N base64 bytes]` while the part, `type`, `mimeType` and
position stay. `arguments`, `structuredContent`, `_meta`, `error` and text parts
are untouched, and the operation is idempotent.

Independently verified on canonical (not just the owner's report):
- `cargo test -p app-server --lib -- mcp_image_payload` → **7 passed**
- `cargo test -p app-server --lib -- thread_read` → **74 passed**

Owner measured thread `01a1bede`: response **4461KB → 1661KB** (-2800KB across 7
parts). Data remains retrievable — rollout is never rewritten, and
`thread/resume` / `turn/start` / fork still carry full base64; pinned by
`original_image_data_stays_available_outside_the_bounded_response`.

Two review items I pushed back on and the owner fixed: a `#[ignore]` measurement
module hardcoding `/Users/bytedance/.morpheus/sessions/...`, and the missing
"data still retrievable" proof.

### Verified 2026-11-24: two mutation checks on owner tests

I did not take "tests pass" as proof. For both critical regressions I reverted
the fix locally, confirmed the new test fails, then restored:

- Projection cache: reinstating `(!legacy_init_context_facts.is_empty())` made
  `thread_read_populates_and_hits_the_turn_projection_cache` fail with
  `counts: (0, 0)` — the first read never even built, so the handler was
  bypassing the cache entirely.
- Prewarm policy: short-circuiting the `Schedule` branch to `if false && ...`
  made `resume_prewarm_policy_follows_the_caller` fail.

Both files were restored and re-grepped to confirm no residue. This is the
standard I should apply to every "the test covers it" claim.

### Merged 2026-11-24: projection cache fix, and the `view_ms` attribution it disproved

`06a2608d98`, merged as `9ed18333a0`. The inverted condition is gone:
`display_revision_for_projection(items_match_revision, items_revision)` now names
the invariant instead of encoding it as `!facts.is_empty()`, so normal reads pass
their revision and the cache actually engages.

Independently verified on canonical: `cargo test -p app-server --lib --
turn_projection_cache` → 7 passed; `cargo test -p app-server --lib -- thread_read`
→ 75 passed, 0 failed.

**The important part is what the owner's measurement disproved.** In-process
probes on `01a1bede` (273MB, 15 turns, 232 items) show `build rev=3` once then
`hit rev=3` three times — the cache works — yet `view_ms` does not move
(base 151–173ms vs fix 130–183ms). Phase-split timing explains it:

| phase | cost |
| --- | --- |
| `live_thread_display_snapshot` | 95–101ms |
| └ `usage_snapshot(Include)` | 93–101ms |
| &nbsp;&nbsp;└ `build_thread_context_usage_from_history` | 47–52ms |
| &nbsp;&nbsp;└ `compact_token_usage_estimate` | 46–50ms |
| projection (cache hit) | 2.0–2.2ms |
| `turns.clone()` | 1.3–1.8ms |

So the 29ms→2ms projection win is only ~20% of `view_ms`. My earlier prediction
that the cache would take repeat reads "to single digits" was wrong, and I told
the owner so. Do not record this commit as a `view_ms` improvement.

Root cause of the remaining ~100ms, read from source: `Session::usage_snapshot`
walks `projected_model_input_items()` **twice** under the session-state lock, and
each walk serializes every item through `serde_json::to_writer` purely to count
bytes (`estimate_response_item_model_visible_bytes`). Dispatched to owner_dev_2
as `perf/context-usage-cache`.

Note for that task: `ContextManager::history_version` only bumps on *rewrites*;
`record_prepared` appends without bumping, and neither
`set_registered_tool_metadata_bytes` nor `set_reasoning_content_replay` nor
`update_token_info` bump it. A cache keyed on `history_version` alone is unsound.

### Decisive 2026-11-24: `view_ms` is almost entirely `usage_snapshot`, not turns

I measured the installed capsule (pid 62898) with `includeTurns=false` vs `true`
on the same threads, twice each. `includeTurns=false` returns a 5KB response
(turns are projected then cleared), so response serialization and turn cloning
cannot be the cost:

| thread | payload | `view_ms` turns=false | `view_ms` turns=true |
| --- | --- | --- | --- |
| 01a1e3d3 | 416KB | 15.0 / 20.7 | 15.3 / 24.9 |
| 01a1bede | 4367KB | 89.3 / 119.5 | 85.7 / 87.5 |

For the 4.3MB thread, `view_ms` is ~90ms **with or without turns**. Turn
projection plus `turns.clone()` therefore contribute ~0 at this size, and the
whole residual is `usage_snapshot`. For the 416KB thread the split is roughly
15ms usage / 5–10ms projection.

This also kills the earlier "18µs/KB linear" attribution to turn projection: the
byte-linear slope belongs to context-usage estimation, which serializes every
item twice to count bytes.

Corollary for dev-2's acceptance: a correct fix should make the 01a1bede
`view_ms` collapse toward the 01a1e3d3 range (~15–25ms) while leaving the
416KB thread roughly where it is.

### Found 2026-11-24: MCP child restarts emit no lifecycle event

`emit_mcp_child_lifecycle(Start)` is only called in `McpConnectionManager::new`
(`connection_manager.rs:743`). The restart path used by `ensure_client` →
`starter.start(...)` (`:225-240`) emits **nothing**. `release_idle_servers` does
emit `Shutdown` (`:662`), so a released-then-restarted child produces a shutdown
with no matching start.

Observed consequence: 9 `rea` children under pid 62898 at 21:31 (started
21:03:35–21:06:04, ~230MB each, ~2GB total) while the log held only 4 `rea`
`start` rows for that window and 5 threads. Idle release then reclaimed 7 of
them by 21:34, so this self-heals — but the diagnostic counter I rely on
("count `action=start`") under-reports, and the transient spike is real memory.

Do not quote `mcp_child_lifecycle` start counts as a spawn count without
accounting for this. dev-3's area; reported to them.

### Cold first turn attributed (2026-11-24, merged `e4fd46cbc4`)

`owner_dev` built an isolated matrix: 5 fresh app-server processes per arm × 2
arms (with/without MCP) × 6 turns, separate `HOME`/`CODEX_HOME`/`MORPHEUS_HOME`,
local mock provider, events parsed from stderr, each sample carrying its own
`process_uuid` with no cross-process aggregation. Re-runnable scripts live in
`.morpheus/audits/cold-first-turn/`.

Handler ack barely moves with MCP: 253.6ms [238–324] no-mcp vs 274.2ms
[269–346] mcp. Inside it, `resume_full_repair` 186ms (→
`resume_cold_resume_thread` 182ms) dominates `resume_full_read` 65ms, and
`resume_apply_metadata` is only 3–5ms. **My earlier 49ms apply_metadata figure
was cross-process aggregation and is retracted.**

After ack, to first token is the bigger cost and *does* move with MCP:
`first_provider_ms` 1418ms [1274–2369] no-mcp vs 3212ms [3031–3648] mcp.
Function-level split of the `turn` span (debug, single instrumented sample):

| segment | ms |
| --- | --- |
| `record_context_updates_and_set_reference_context_item` | 155–521 |
| `run_user_prompt_submit_hooks` | 116–222 |
| `built_tools` / `run_pre_sampling_compact` | 0–9 |

The MCP effect is entirely `startup_prewarm_build_tools` 1080–2289ms feeding
`startup_prewarm_resolve` 1061–2202ms, which `run_turn` **awaits serially**
(`tasks/regular.rs:70` → `session_startup_prewarm.rs:219`). So dev-3's lazy-MCP
work buys first-token time, not ack time — the acceptance metric had to change.

`build_hooks_plugin_sources` 36–146ms in the real install is confirmed
per-process-first-turn only (18/69 rows >1ms, all in each process's first turn,
0.0–1.0ms after the cache warms), and the isolated home cannot reproduce it
because the 95MB curated plugin tree is not copied.

Dispatched follow-up to `owner_dev`: verify H2 — whether
`run_user_prompt_submit_hooks` really costs 116–222ms with zero hooks configured
(fixed scan cost) and whether it is per-turn or per-process.
