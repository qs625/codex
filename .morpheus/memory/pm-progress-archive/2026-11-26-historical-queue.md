# 2026-11-26 历史活跃队列（原样归档）

归档日期：2026-12-10。

## Historical active queue — 2026-11-26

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

## 2026-11-27 .. 11-30 性能轮次（已归档）

原文归档：[2026-11-27-30-performance-rounds.md](pm-progress-archive/2026-11-27-30-performance-rounds.md)
— 覆盖第 10 轮性能测量、OAuth/凭据分裂修复、compact 段累积、view_proj/skills/restart_recovery 系列归因、代码健康与 clippy 批次，共约 1400 行。

## 2026-12-01 00:20 Capsule a3be1bf257 交付（三项性能优化）
- 构建 release 14m45s，capsule 112 文件 / 164 目录 / 14 symlink，`codesign --verify --deep --strict` 通过。select + restart 成功，directChild pid 41075，previous 自动指向 f8c889c4（可回滚）。`panicked at` 计数 0；4 条 ERROR 均为既有噪音（ollama/lmstudio 本地端口不可达、chatgpt token 过期、worker transport closed）。
- **a721e1a5 安装态证实**：重启后 resume 样本里 `turn_refresh_agent_roles_ms` / `turn_list_models_ms` 出现率 0/1，基线为 46/46（24h 内 46 个 resume 样本全部打印）。turn_build_config 1.2–95ms → 0.15ms。
- **8b084cae 安装态证实**：`overlap = leg_gap − queue` 从配对基线 −0.1/−0.2ms 变为 **+29.7ms**（≈ display 30.07ms 全程并行）。唯一新样本 display=30.07/queue=30.35/gap=60.07；配对基线 hooks≈29–30ms & display≈33–36ms。
- **1a2e2b8e 结论推翻（PM 前提错误）**：4 次 thread/list 是 cursor **顺序分页**（ts_nanos 759/789/831/859，间隔 30–42ms），scanned=6/4/14/7 互不重叠 → 单飞永无并发窗口，是死代码。24h 内 31 次启动的 ms/scan 常态 3.4–7.2、尖峰 9.1–15.2；新 Capsule 的 4.28 属常态，不能归因 single-flight。此前写的「246/179/67/370 → 54/35/20/23」混淆了两次不同重启；「list 1070ms → 170ms」中 1070ms 是 14:40 争用尖峰（4 页合计 862ms）。决定回滚 96a74e330b（任务 48425998 继续，改派回滚）。

## 2026-12-01 00:50 Capsule 075ad94102 交付（回滚 single-flight）
- 回滚 `96a74e330b` → canonical `5b7c8a45eb`。owner 用 `git revert --no-edit`，4 文件 -229/+2 与引入完全对称；PM 核实 4 文件对 `96a74e330b^` 逐字节 identical、7 个残留符号 rg 全空、thread-store restart_recovery 2/2 通过。
- 构建 release 11m53s，结构 112/164/14、`codesign --verify --deep --strict` OK。select + restart，pid 48810，0 panic，previous 指向 a3be1bf257。
- 安装态：4 页 restart_recovery_ms=35.1/37.9/20.7/37.6、scanned=7/14/4/6（与回滚前同形态，无回归）；bootstrap list 185ms；resume Reconstruction 仍生效（2 个 spawn 样本 0 个含 turn_refresh_agent_roles_ms）。
- 任务 `48425998` → done。
- **方法论教训（本轮两次出错）**：①把不同重启周期的日志混在同一句对比里；②误读一条来自 11-30 19:29 的 399ms 行当作「第二个样本」。今后凡引用安装态数字，必须带上 ts/样本数并逐条从 DB 重取。
- 已否决/已澄清：`view_overlay_runtime_status` 慢样本（67–326ms）全部伴随 auto_resume 848–1354ms 的冷 resume 余波；但进一步取证发现这正是**连带阻塞**（auto>800ms 组 med 100ms vs auto<200ms 组 med 0.2ms），于是转为可修项。

## 2026-12-01 01:27 Capsule e8421acf56 交付（rollout 解析移出 async worker）
- 任务 `075a439e`：`load_rollout_snapshot_inner` 保留 async 段路径解析，随后 `spawn_blocking` 跑新增同步 `load_rollout_snapshot_blocking`（std BufReader 64KiB）；新增 `for_each_rollout_line_blocking`；panic→`resume_unwind`、cancellation→`panic!`；三个 thread_local 测试计数器改为 `RolloutSnapshot` 的 `#[cfg(test)] parse_counters`；`tracing::Span` 带入 blocking 闭包（owner 跑测试时发现的真实回归：`Resuming rollout from …` 脱离 RPC trace）。
- 合并 canonical `a1e253a784`（`4d67203875`，2 文件）。PM 复跑 `cargo test -p rollout` 210 pass、`thread-store` 161 pass。
- 四档实测：4.5KB +36µs / 100KB +19µs / 1MB +1µs / 10MB −525µs → 最大绝对劣化 36µs，未加尺寸阈值。
- Capsule e8421acf56（pid 65057，0 panic，previous 075ad94102）。初步安装态（n=2）：`view_overlay_runtime_status` 基线 auto>150ms 组 med 100.0 → 18.6/7.5；`listener` med 42.8 → 33.0/30.8；`snapshots` 0.8 与 77.5 各一次（基线 med 75.6）。样本偏少，需继续观察。
- 派生任务 `3e224e55`：resume 的 `reconstruct_history_from_rollout` 仍是同步函数跑在 async worker（残余 p50 59ms / max 659ms），已派 owner_dev 只读评估「能否与 075a439e 的 blocking 解析合并成一次」。

## 2026-12-01 02:12 Capsule 9584aa259d 交付（resume 重建+drop 移出 worker）
- 任务 `3e224e55`：Resumed 分支把 owned `resumed_history.history` **零 clone** move 进 `spawn_blocking`，完成 recon + last_compact_window + registered_tool_metadata + last_token_info 后 drop items；回 worker 仅锁内 replace + set metadata。抽出 `commit_rollout_reconstruction` 与 policy-explicit `reconstruct_history_from_rollout_items`；Forked 保持 inline（注释说明 persist 仍需 items）。
- **owner 实测推翻我的前提（重要）**：59ms 残余主体不是重建算法——release 实测 171MB/8055 items：`reconstruct_history_from_rollout` 仅 **0.490ms**，而 `clone(items)` 92.17ms、`drop(items)` 50.84ms。故本任务真实收益 = 把 ~51ms drop + 0.5ms recon 移出 worker。1-worker runtime 实测：inline 期间并发 ticker 0 次 → offload 26 次。
- 合并 canonical `f933016c83`（`9837ad1261`，3 文件）。PM 复跑 rollout_reconstruction_tests 18 pass、record_initial_history 10 pass。
- Capsule 9584aa259d（pid 97722，0 panic，previous e8421acf56）。安装态：`record_initial_history_ms` 72.9/89.3 → **36.7/44.2**；`view_overlay_runtime_status` med 100 → **8.3/10.9**。
- 排查并排除：`queue_wait_ms` max 1683ms 全部来自同一 thread 01a1e3d3（171MB）自身的 per-thread 串行化，合理语义；`startup_resume_lock`/lifecycle locks 均已 per-thread；MCP rea 慢启动不阻塞 `initial_context_build.mcp_list_ms`（p50 6.98ms）。

## 2026-12-01 04:40 Capsule d83439e09c25 交付（SessionConfigured 不再带全量历史）
- 任务 `414843be`（owner_dev_2）：`bootstrap.rs` 删除 `get_event_msgs()` 调用、`initial_messages` 改 `None` + 注释；`protocol/session_history.rs` 删除零调用方的 `get_event_msgs()`（-25 行）。合并 canonical `6f02bc9175`（`6b0a2efa1d`）。
- 安装态：`setup_events_ms` 基线 p50 22.9 / 稳定 30–32ms → **0.045 / 0.041 / 0.465ms**（3 个 resume 样本）。
- 排除方向：`resume_cfg_load_for_cwd_ms` 尖峰（52–130ms）与同秒 `resume_full_read_ms` 366/250ms 同步出现，是冷 resume 大文件读 IO 争用，非独立代码成本；`setup_stored_head` 自身在近期样本已归零（p50 0.04ms），`leg_gap` 是并行头启动量非新增延迟。
- 方法论：按「进程启动后 age」分层后确认所有冷 resume 样本都落在启动后 0–15 秒的重启恢复期，稳态与风暴期必须分开统计。

## 2026-12-01 04:36 Capsule f94aad231d7f 交付（冷 resume display 投影三连移出 worker）
- 任务 `b98a3bcc`（owner_dev_3，分支 perf/turn-start-cold-display-projection，HEAD 30ab85c6bc）：`bbddf72ae9` 把 cache_usage → prepare_persisted_display_projection_owned → apply 整体 move 进 `spawn_blocking`（owned thread + display_input 零 clone 进出，thread move 出）；三 sub-lap 池内计时、await 后重置 cold_lap、panic→resume_unwind、cancellation→panic!、measure=false 零时钟。`dfd4c76e85` 修 reviewer 指出的 unused_mut。
- 方案 B（删 compact_native + 借用 raw slice）由 parity 测试证伪：owned prepare 的 boundary facts 在 rewrite 后 items 上算，借 raw slice 重扫会漏边界（raw=0 vs rewritten=1）。记录为后续大重构项。
- PM 独立复跑：thread_read_activity_projection 81 pass/2 ignored、turn_processor 10 pass；并亲自反向验证 falsifier（改坏 compact_native turn_id → 测试 FAILED，还原后 ok）。
- 1-worker ticker：inline 33ms 投影 ticker 推进 1 次 → offload 28.5ms 推进 12 次。
- 合并 canonical `2d7eca741b`。Capsule f94aad231d7f（pid 35767，previous d83439e09c25，0 panic）；完整性 111/111 sha256 全对、codesign --strict OK。
- 安装态首个冷 resume 样本：`listener_ms` 1.35（此前基线 17–58ms），prep/apply 绝对值不变（符合预期：收益是并发不被独占）。
- 教训：我误并发启动了两次 Capsule 构建（cargo 抢 artifact lock），已终止后启动的那个；后续构建前先确认无残留 cargo/package 进程。

## 2026-12-01 04:50 当前队列
- 进行中：`96a38aae`（owner_dev）— thread/read 冷 resume 的 auto_resume ~106ms 无 lap 缺口分解 + 与同秒 turn/start 重复投影判定，先测量后决定。证据见任务描述。
- 待用户决策：`4c7e0d02` 去品牌化（命名/范围/crate 名）、`2f0ce804` 队列 UI 方向、`73afe0de` Input 来源标识 + reply tool 是否批准实现。
- 常驻：`ce7013e7` 持续性能优化。

## 2026-12-01 06:40 本轮连续交付（3 个 Capsule + 1 次紧急回滚）

### Capsule 768eaeb562e4（9c0d775143）：确定性网关错误不再重试
- 任务 `861573d9`（owner_dev_3）：SSE 分类层 `api_error_from_response_error` 新增窄且结构化判定——数字码 4001（须来自 `trae gateway error (` 前缀、纯数字、精确相等）或整词 `rpc error: code = ErrParamInvalid` → `ApiError::InvalidRequest`（不可重试）；瞬时错误保持可重试。
- 证据：24h 内 49 条 ErrParamInvalid 被重试（含 retries=3 delay=128s），修复后重启窗口 0 条。PM 亲自反向验证（让判定恒 false → 3 条断言变红，瞬时错误仍绿）。

### Capsule 8b93490ff7c1（36b739fa55）：codex_apps auth 恢复 —— **引入回归，已回滚**
- 任务 `57efaabc`（owner_dev_2）：修复 `.shared()` 永久缓存 Err、shutdown 重告警（128/24h → 0）、登录后重建 manager。
- **回归**：`catalog()` 每调用一次就 rearm 一次（不是每 turn 1 次），而 catalog() 每 turn/刷新/重连都调，且 codex_apps auth 是静态快照 → 每 2-8 秒重启一次，35 分钟 63 次，内存 1.9→2.0GB。
- 教训：我在验收时只跑了单测与反向验证，没检查「高频调用路径上的重试放大」；后续同类修复必须显式问「这个分支被调用多频繁」。

### Capsule 238c15d67e2a（0c8892e2da）：风暴止血
- 同任务补丁 `8288b5ea5e`：每-entry `auth_recovery_remaining` 预算（常量 1），catalog()/ensure_client() 共用，用尽后失败 child 保持缓存；预算只在重建 manager 时重置 → 有界性不依赖调用频率。
- 安装态：新进程仅 3 次 restart（三 thread 各 1 次）后完全安静 85s+；shutdown 重告警 0，panic 0。PM 亲自反向验证（去掉预算守卫 → restorm 测试变红）。

### Capsule 592e55dc30df（14a79e1970）：thread/read 冷 resume display 投影 offload
- 任务 `6a5543bc`（owner_dev）：`prepare_cold_display_blocking`（borrowed 投影 + cache_usage + subscription 扫描）与 `apply_cold_display_blocking` 各自 spawn_blocking，history/thread move 进出零 clone；两段因中间隔着 async restore 不能合并。
- PM 独立复跑 4/4（含 canonical 字节 parity、worker 释放）；亲自反向验证（丢弃 display → parity 测试变红）。
- 安装态：listener 6.4/0.01ms 与基线 5.2/0.008 同量级未变差；auto_resume 绝对值不变符合预期。

### 重要环境发现
- 4 个 worktree 共享同一 cargo target 目录（`~/.cargo/targets/source_workspace-50c3ce8f` → canonical `target`，见 `scripts/cargo-trial.md`），所以 PM 的 Capsule 构建会和 owner 的测试串行抢锁；多个 app-server release 编译并行会把单次构建从 5 分钟拉到 15+ 分钟。这是设计内行为，不要改配置绕过。
- `select-candidate` 回滚会被 launcher 重启时的 `apply_selected_candidate` 覆盖（externalCurrent 写回），紧急回滚需 select 后确认 selected 稳定再重启。

### 当前队列
- 进行中：`859f7358`（owner_dev_2）— codex_apps 改读 live AuthManager（方案 A，已 3 commit）；`ce7013e7` 常驻性能。
- 待用户决策：`4c7e0d02` 去品牌化、`2f0ce804` 队列 UI、`73afe0de` Input 来源标识。

## 2026-12-01 07:15 Capsule 592e55dc30df + 9bc63c129d6b 交付

### 592e55dc30df（14a79e1970）：thread/read 冷 resume display 投影 offload
- 任务 `6a5543bc` 安装态验收：listener 6.4/0.01ms vs 基线 5.2/0.008，未变差；auto_resume 绝对值不变（符合预期，收益是 worker 不被独占）。任务收口。

### 9bc63c129d6b（ba2e29779c）：codex_apps 改读 live auth
- 任务 `859f7358`（owner_dev_2，三段 tranche a2dea361d1 / 4bb33f60d6 / 0906d96d65，8 文件 +340/-9）：`LiveMcpAuthHeaderProvider` 持 `SharedAuthRuntime`，`to_auth_headers()` 每请求同步读 `auth_cached()`（无 await/无网络/不触发刷新）；thread-service 两处 live child 接线，无 runtime 回退 static；`codex_apps_auth_context` 保留 snapshot；`auth_recovery_remaining` 保留作兜底。
- PM 独立复跑 mcp-service 227 pass/0 fail；亲自反向验证（把 provider 冻结成首调用快照 → live_provider_reads_current_token_without_refreshing FAILED）。
- 安装态：新进程 codex_apps 仅 2 条 start（无风暴）、shutdown 重告警 0、panic 0。当前 `~/.morpheus/auth.json` 仍是永久刷新失败态（last_refresh 2026-11-18），故 codex_apps 仍失败属预期；恢复能力已由单测证明，真正 ready 需凭据有效。

### 当前队列
- 进行中：`ce7013e7` 常驻性能。
- 待用户决策：`4c7e0d02` 去品牌化、`2f0ce804` 队列 UI、`73afe0de` Input 来源标识。

## 2026-12-01 07:45 本轮新发现与派发

### 2a869c56 结案（rea 启动慢归因，不做）
- owner_dev 只读测量：clean 环境 rea 冷启动 initialize 570ms（node 50 + 3.5MB bundle 250 + provider chunk 46 + serve/握手 230）、tools/list 首次 212ms、207 工具 schema 3.16MB、稳态 RSS 418MB/child。生产 1.5-8s = CPU 争用 + thundering herd（同一进程 3s 内 16 个 thread 各起一个 rea），6 核 burn 实验证实。
- PM 验收：结论可复现，接受不做。证据 analysis-artifacts/2a869c56/REPORT.md。

### 两个新任务（PM 独立发现）
- 2bb43def（owner_dev_2）：打开 thread 时对同一 thread 连发两次 thread/read（true 加载 + false 订阅），per-thread 串行化后重复 resume，首屏多等 p50 228ms / max 983ms。72h 内 21 个 (进程,thread) 对每个恰好 2 次。触发点 BrowserPanel.tsx:854 useEffect -> onRelatedThreadChange -> App.tsx:4984/5084 -> ensureThreadSubscribed。
- 6251da7d（owner_dev_3）：MCP 启动并非按需——turn 装配的 list_all_tools() 会 ensure_started() 启动 startup plan 内全部 server 并解析全部 catalog（rea 9.9MB），即使该 turn 不调用它们。修正 2a869c56 owner 的 lazy-start 已实现表述。

### 新发现：内存（用户目标的一部分）
- 95e7b676（owner_dev）：app-server 单进程 RSS 3.1GB，对应 3 个 live session（rollout 357M/617M/331M）；Capsule 总 6.7-6.8GB，Renderer 2.2GB。20 分钟稳定，非持续泄漏。要求给 3.1GB 构成表与可回收项。

### 其他观察（未立任务）
- http_transport_open p50 45ms / p99 2.1s / max 21s（1082 样本，84 次 >200ms）。5dd40442 已改共享 client，剩余长尾疑为网络/网关侧，暂不动。
- thread/list restart_recovery 24h 352 次里 scanned>0 的 112 次，p50 38ms / max 454ms，cache_hits 仍恒 0（与 48425998/1a2e2b8e 结论一致：串行分页无并发窗口，单飞是死代码）。

## 2026-12-01 09:20 连续交付 2 个 Capsule

### bd61aabdfe06（385017f549）：MCP 按需启动
- 任务 6251da7d（owner_dev_3，6068aa9abc，3 文件 +260/-0）：ServerStarter::cached_catalog 暴露 Plain 快照；launch_all_servers 对快照 server 写 state.catalog 并跳过 fork，补发 Ready 并纳入 McpStartupComplete.ready（reviewer 发现的 P1：不发状态会让启动轮挂起）；快照按 enabled/disabled_tools 过滤；codex_apps 保留 live 路径。
- PM 反向验证：把 cached_catalog 加 filter 恒 false → cached_catalog_serves_tools_without_starting_the_child FAILED。
- 安装态：新进程 rea fork 0 次（旧行为每 thread 首次 turn 各 1 次），无 rea 子进程、无 panicked、无 catalog 缺失告警。

### b13cdeb5c7cb（4aeaf08e45）：thread/read 去重
- 任务 2bb43def（owner_dev_2，4 commit，4 文件 +680/-39）：新增 threadHydrationGate.ts（引用计数 hydration gate + 订阅协调器），App.tsx 接线 reserve/begin/finish/drop/forget，electron readThread 补 threadRuntimeById 记账。
- PM 反向验证：移除 waitFor(pendingHydration) → 2 条用例变红；还原后 4 文件 sha256 与 reviewed_hashes.txt 一致。
- 安装态：打开 thread 只 1 次 thread/read（原为 true+false 两次，第二次排队 p50 637ms），0 panic。

### 环境教训（本轮）
- 后台 nohup/setsid 构建会被 exec cell 结束时连带杀掉（macOS 无 setsid）；pkill -f cargo build 会误杀正在跑的构建，导致 package 脚本报 exited with null。正确做法：单个前台 cell 跑 package:mac:capsule 并轮询 EXIT= 标记，期间不要起第二个构建。
- 本轮 app-server release 编译 + dsymutil（1.1GB debug info）约 5-6 分钟；前端-only 改动时 Rust 部分可复用。

## 2026-12-01 10:35 Capsule 938432aef9ab（Renderer turns 回收）

- 任务 db862ac0（owner_dev，0043117940，3 文件 +431/-0）：lib/thread.ts 新增纯谓词 canReclaimIdleThreadTurns + reducer reclaimThreadTurns；App.tsx 在 idle 退订成功分支回收非选中 thread 的 turns（清 loaded/live 标记、标 stale、清 hydratedCompactionIds），updater 内二次判 active/in-flight 防竞态。
- PM 独立复跑 13/13，反向验证 2 条变红，3 文件 sha256 与 reviewed 一致。
- 安装态：Renderer 主进程 233MB、Capsule 总 2.7GB（上一 Capsule 同场景 6.8GB）；thread/read 仍 1 次；0 panic。
- 已知限制（P3，不阻塞）：>10min 长跑后台线程退订后 lifecycle 停在 active 会使其不回收（既有 stale-active 行为）。

### 本轮累计（4 个 Capsule 连续交付）
- 768eaeb562e4 / 592e55dc30df / 9bc63c129d6b（前序）
- bd61aabdfe06：MCP 按需启动（rea fork 0）
- b13cdeb5c7cb：thread/read 去重（1 次读）
- 938432aef9ab：Renderer turns 回收（6.8GB → 2.7GB）

## 2026-12-01 11:00–11:30 诊断 flag 关闭 + 登录失效定位

### 关闭 provider-phase-trace.flag（无新 Capsule，仅配置）
- 证据：24h 内 `codex_otel.trace_safe.phase` 13150 行（占 77%）。按 logical_request_id 串 523 对 `wire_facts → provider_body_size`：p50 17.21ms / p90 22.67ms / max 88.07ms。
- 处置：`~/.morpheus/diagnostics/provider-phase-trace.flag` 移到 `/tmp/provider-phase-trace.flag.bak`，restart。
- 安装态验证：新进程 71438 `provider_phase_gate enabled=false`、`provider_body_size` 0 条、`codex_otel.trace_safe.phase` 仅 gate 事件本身（1 条）；旧进程同窗口 2190 条。
- **副作用（已确认）**：同一 gate 也控制 thread/read 的 `view_*`/`resume_*` 子分段与 `turn_start_phases`，关闭后定位能力变盲 → 派生任务 1a1ed9be 拆 gate。

### 证伪 owner_dev_3 的「Capsule 用 debug 打包」
- 安装态 app-server sha256 `f9e582a8c94d9bc26efa102cdcef2eeda42ba1076163dc56202da2b5d79f5e09` == `source_workspace/codex-rs/target/release/app-server`。
- `scripts/package-mac-app.cjs:446` 明确 `--release`（profiling 时才是 `--profile profiling`）。
- 结论：生产是 release；17ms 窗口不是 debug 放大，也不是 measure 本身（owner release 实测 measure 仅 1.24–1.49ms），而是窗口内还包含 auth.apply_auth 与一次额外 `serde_json::to_value`。

### body-size 探针任务 2844d6f7 收口为「不做」
- release 实测 2.7MB=1.238ms p50、3.6MB=1.486ms p50（31 样本，真实 rea schema 58 tools/725KB）。
- flag 默认关闭后该成本不在生产路径；唯一消除方案需重写序列化路径，风险大于收益。

### 后端 thread/read 主耗时归因（不做）
- 近 6h 23 次 thread/read：handler p50 254ms / p90 570ms；其中 auto_resume p50 217ms（全量 rollout 读 92ms + codex spawn 75ms）、view p50 33ms。
- projected 路径显著更快（handler p50 约 130ms）。
- 判定：冷恢复固有成本，属设计内，不投入。

### 登录凭据静默失效（新任务 ed9e6c63，真实产品缺陷）
- `codex_login::auth::manager` 3377 条 ERROR：refresh token 已被服务端判 reused；首次 2026-11-28 11:39，持续至今。auth.json access_token 已于 11-28 11:34 过期，last_refresh 停在 11-18。
- 连带：codex_apps MCP 每 thread `Auth required` 失败（12-01 8 次、11-30 61 次）；插件目录/模型列表/遥测全部 401。
- 用户零感知，因为主模型走本地网关 127.0.0.1:8766。
- 根因需用户重新登录；缺陷在于协议 `GetAccountResponse` 无 typed 失效事实、UI 无提示。已派 owner_dev_3 做后端 tranche。

### 本轮任务
- 1a1ed9be（owner_dev，dev，perf/split-diag-gates）：拆 provider 昂贵 gate 与廉价 timings gate，并修 `turn.rs` context-window recovery 里 gate 前无条件 `serde_json::to_vec`。
- ed9e6c63（owner_dev_3，dev-3，fix/auth-permanent-failure-typed）：GetAccountResponse 增 authFailure typed 字段。
- a53bb70e（owner_dev_2）：插件缺失归因，进行中。

## 2026-12-01 12:00–12:40 两个 Capsule 合并

### c815a0045b：插件可见性（merge ef9b6a0909，任务 a53bb70e）
- 归因：客户端零安装入口（plugin/list、plugin/install、externalAgentConfig、marketplace/add 全 0 次），`load_plugin` 无 cache 直接 return，不回退源目录 → 7 个 plugin 100% 不生效。
- 关键发现：`f9c654d71c` 把 WARN 降成 INFO，而 log DB 默认 WARN（仅 4 个白名单）、stderr 无 RUST_LOG 时滤 INFO → 等于诊断消失。已改为每 spawn 一条 WARN（含排序名单+count）。
- 区分两状态：not-materialized（源存在未装）vs source-unavailable（local 源目录已无 manifest）。后者并入既有 `PluginListResponse.marketplace_load_errors`，无 schema 变更。
- PM 独立验证：`cargo test -p plugin-service --lib` 281 passed / 0 failed。
- 未生效：这 7 个插件仍不会被安装。惰性物化方案（复用 `refresh_non_curated_plugin_cache`，app-server 初始化后触发一次）已由 owner 给出，待用户决定是否单开任务。

### 4c43e547bf：登录失效 typed 事实后端（merge af124fc7e0，任务 ed9e6c63）
- `GetAccountResponse` 增 `authFailure { reason: expired|exhausted|revoked|other, message }`，只在永久失败时填充（`refresh_failure_for_auth` 已按 auth 相等过滤，瞬时/网络错误不进）。
- reviewer 拦下的 P1：`RefreshTokenFailedReason` 无 JsonSchema/TS 派生 → schema-export 构建失败。已修（396183dfee），PM 独立跑 `cargo build -p app-server-protocol --features schema-export` exit=0。
- 前端 types.ts 已镜像（af124fc7e0），tsc 仅 4 个既有测试文件失败。
- 前端根因（下一个 tranche）：`accountSettings.ts` 的 `resolveOpenAiAuthState` 在 account 为 chatgpt/apiKey 时无条件返回 authenticated，忽略 authFailure。任务 b45ee855 已派 owner_dev_2。

### 方法论教训（滚动问题）
- PM 用 `el.scrollTop += N; dispatchEvent(new Event('scroll'))` 合成滚动，得出「40 帧窗口冻结」的结论是**错的**；真实滚轮（`page.mouse.wheel`）下 syncViewport/渲染正常。
- 真实滚轮 + 真实矩形测得：1500 cell 快滑最多连续 4 帧、约 14% 局部空白；帧率满帧 16.7ms、无 longtask。
- 教训：虚拟列表/滚动类测量必须用真实输入事件（mouse.wheel），不能直接改 scrollTop 后派发合成事件。

## 2026-12-01 v8_session 合并（任务 7a0cf852）

- owner_dev_2 交付分支 `feat/code-mode-v8-session`（base adde65f44c），5 个 commit，HEAD `ba69782cfe`：ee994e2c6e 复用 V8 isolate 并删 store/load；54ce3290ec 会话启动不占 async worker；a2d6564e12 让持久会话可用且 destroy 安全；2cfda2a668 Terminate 解锁 parked 单元 + 锁外 join；ba69782cfe 被打断单元报 Terminated。
- 关键设计：每个 v8_session 一个常驻 V8 线程（isolate/context 建一次），同 session 自然串行；跨 session/无 session 走原一次性路径；每单元 `install_globals` 重装 tools/ALL_TOOLS；destroy 用 current_command 槽先发 Terminate 解锁 parked 单元，再 terminate_execution + Destroy + 锁外 join（5s 兜底）。
- PM 独立验收：`cargo test -p codex-code-mode --lib` 56 passed；`cargo build -p thread-service -p codex-tool-service -p codex-code-mode` Finished（仅 codex-agent-runtime 既有 unused_mut）；rg 确认 stored_values/store_callback/load_callback 零残留。
- 已 merge canonical `4a8962c21d`，merge 后重跑 56 passed。
- 已知风险（既有非本任务引入）：install_globals 每单元 delete console/Atomics/SharedArrayBuffer/WebAssembly，持久会话里用户同名全局自定义会被抹；finish 的 terminate 与单元起始 cancel_terminate 之间极窄窗口，纯 JS 死循环可逃过 terminate 退化为 5s 超时。
- 与 owner_dev 的 refactor/remove-code-mode-yield-and-wait 撞同批文件，已先合本分支，后合时需解冲突。

## 2026-12-01 21:xx 两条 code-mode tranche 合并

- **2c35545701**（merge `2f113e4b4c`，任务 `754ed3fa`）：删 yield_control / code-mode cell wait / 模型可设 yield_time_ms。验收：codex-code-mode --lib 54 passed；生产与 test profile 均零 warning；thread-service --lib code_mode 25 passed；yield_control/YieldRequested/stored_values 全仓零残留。
- **与 v8 session 的 6 处冲突由 PM 手工解**：code-mode-api 同时保留 v8_session/destroy 并去掉 stored_values/yield_time_ms；background/runtime/service/code_mode_cells/tool-service 的持久会话改用 `effective_exec_yield_time_ms()`，删除 `RuntimeState.yield_sent`；两处测试的 `request.yield_time_ms = Some(60_000)` 删除。
- 教训：v8 session 与 yield 删除改同一批文件，谁先合谁就要在第二次合并时手工解语义冲突——这类并行应先约定「同一 crate 不并行」。
- **fa51da530b**（merge `b6f86add38`，任务 `76911ee7`）：exec cell 通知改走 command inputFact UI，去掉「Exec cell …/来源…/call…」技术文案，orderedContent 内联保留。验收：conversation.test 134 passed、Conversation.test.tsx 80 passed、cellNotification i18n 零残留、反向验证 1 条变红。
- **待办**：`76911ee7` 有一个 reviewer 晚到的 P2（orderedContent 渲染在 `<button>` 内，链接点击会冒泡误触 inspect，且 `<button>` 内嵌 `<a>/<img>` 非法）。已派 owner_dev_2 在分支 `fix/exec-cell-ordered-content-click` 修复。
- 去品牌化（`4c7e0d02`）已完成只读调研：114 个 codex crate（非 91）、91 个 Codex* 标识符中仅 70 个是真类型声明、15 个去前缀会撞名（CodexErr→Err / CodexResult→Result 最危险，改 ProtocolErr/ProtocolResult）、122 个 CODEX_* env 全保留。决定：不改 `codex-rs` 目录名、不改 bin 名。计划在 `~/.morpheus/analysis-artifacts/deprefix/PLAN.md`。

## 2026-12-01 去品牌化（4c7e0d02）开工

- 三条前置（v8_session / yield_control 删除 / external agent 删除）已全部合并；canonical = `e941a99894`。三个 dev checkout 已 fast-forward 并 clean。
- 权威执行资产（`~/.morpheus/analysis-artifacts/deprefix/`）：`crate_mapping.json`（114 crate 的 package/lib 映射，cargo metadata 实测）、`rename.py`（分节感知机械改名，跳过字符串字面量、不动 `[[bin]] name`/目录名/`Cargo.lock`）、`BATCHES.md`（批次 + 标准操作 + 硬约束 + 已知例外）。
- 实测结论：114 个 codex 前缀 crate；package/lib 名去前缀无冲突、无与外部 crate 撞名；449 个 insta 快照文件名来自 `codex_tui`，随 `codex-tui` 改名；Bazel target 名 110/112 已无前缀，只 `crate_name` 需改；`codex-apply-patch` 改后 lib 与 bin 同名 `apply_patch`（Cargo 允许，已用最小工程验证）。
- 批次：B1(43, fan-in≤2) → B2(43, 3–10) → B3(15, 11–30) → B4(2, config-types 39 / utils-absolute-path 65) → B5(windows-sandbox 下划线别名) → B6(10 个 bin crate，含 tui 快照改名)。
- B1 已派 owner_dev_2（分支 `refactor/deprefix-b1-low-fanin`）。
- B1（43 个低 fan-in crate）已合并 canonical `902e8ded3b`（owner_dev_2，commit `abf9608c20`，236 文件）。PM 独立验收：cargo metadata 确认 43 个新名齐全、剩余 71 个 codex- crate；旧名零残留（此前子串命中是 B2 的 `codex-analytics-api`/`codex-connectors-api`）；bin 名/`[[bin]]`/字符串字面量/目录名零改动；workspace 独立编译 0 error。owner 修了 3 处脚本缺陷：workspace members 是目录路径被误改、cargo-shear ignore 列表、tui 5 处 `connectors` 模块遮蔽改 `::connectors`。三个 dev checkout 已同步。
- B2（43 个中 fan-in crate）已派 owner_dev（分支 `refactor/deprefix-b2-mid-fanin`）。重点手工项：`apply-patch` 改后 lib/bin 同名、`arg0` 的 `codex-execve-wrapper` 字符串保留、`file-search` 的 schema 生成物不手改。
- 类型批次 B7 已定稿（`BATCHES.md`）：只改 70 个真类型声明，**枚举变体不改**（`RawTraceEventPayload::CodexTurnStarted` 序列化 tag 是 `codex_turn_started` 持久化格式，`Feature::CodexGitCommit` key 出现在 config schema）。冲突名改语义新名：`CodexErr→ProtocolErr`、`CodexResult→ProtocolResult`、`CodexStatus→ExecStatus`、`CodexThread→SessionThread`、`CodexTurn→TraceTurn`、`CodexHttpClient→TransportHttpClient`、`CodexClient→AppServerTestClient`、`CodexRequestBuilder→TransportRequestBuilder`、`CodexAuth→AuthMethod`。工具 `rename_types.py` 已备好。
- B2（43 个中 fan-in crate）已合并 canonical `70716fd9c6`（owner_dev，commit `860d225ab6`，562 文件）。PM 独立验收：workspace 编译 0 error；warning 与 B1 基线归一化比对完全相同（51=51，零新增）；9 个 crate focused 测试全绿；旧名零残留；bin 名/字符串字面量/目录名零改动。`apply-patch` 改后 lib 与 bin 同名 `apply_patch` 编译通过。
- B3（15 个高 fan-in crate）已派 owner_dev_3（分支 `refactor/deprefix-b3-high-fanin`），要求每 3~5 个 crate 一个 commit 便于回滚。重点：`tool-service-api` 的 lib 名本来就无前缀、`wfp-otel` feature 名不动、`cargo_bin("codex")` 字符串保留、`codex_cli_rs` originator 保留、`Feature::CodexGitCommit` key 保留。
- 磁盘事件：B3 验证时可用空间降到 14GB。PM 清理 `~/.cargo/targets/source_workspace-50c3ce8f` 下 43G `debug/incremental` + 5000+ 重复 fingerprint 目录（每 crate 保留最新 5 份），恢复 14GB→82GB。只删可再生构建产物。已同步到用户偏好记录：以后阈值低于 30G 就主动清理。
- B2 收口中发现真实缺陷：机械重命名把 3 处 `use codex_file_search as file_search;` 改成 `use file_search as file_search;` 自别名（tui/src/file_search.rs、rollout/src/list.rs、app-server/src/fuzzy_file_search.rs）。已要求 owner_dev 改回有意义别名并 focused 验证。
- 已决策 B2 的 P2-1（`.github/scripts/verify_cargo_workspace_manifests.py` 命名策略冲突）：选 B 不改 `.github/**`。实测 canonical main 上该门禁 **exit=1 / 48 处违规**（32 处 features/optional 既有 + 16 处 utils 命名），且自带单测 8 passed（只测策略函数不测真实清单）→ 门禁早已整体失效，不是本系列引入。已单独建任务 `5d35218d` 跟踪「重对齐或退役该门禁」。
- B3 另发现同类真实风险：crate 改名会让 tracing 默认 target 漂移（`codex_otel::...` → `otel::...`），owner 已用显式 `target:` 钉住 5 处；`tui/src/lib.rs:1138` 的 `EnvFilter::new("codex_core=info,codex_tui=info,...")` 属 B6，已在 BATCHES.md 记录。
- B3（15 个高 fan-in crate）已合并 canonical `8a2267ad79`（owner_dev_3，6 commit，543 文件）。PM 独立验收：workspace 编译 0 error；warning 集与 B2 基线归一化比对完全相同（50=50，零新增）；15 crate lib 测试 15/15 ok、382 passed / 0 failed；旧名零残留；bin 名/目录名零改动；唯一字符串改动 login EnvFilter 已核必要且正确。owner 修 3 处脚本漏改 + otel 5 处默认 tracing target 显式钉住。dev-2/dev-3 已同步。
- B4（config-types fan-in 39 / utils-absolute-path fan-in 65）已派 owner_dev_2，要求两个 crate 分开 commit、逐个 workspace 编译验证。
- 累计已去前缀 86+15=101 个 crate；剩 B4(2) + B5(windows-sandbox) + B6(10 bin crate) + B7(类型名 5 子批)。
- B4（utils-absolute-path fan-in 65 / config-types fan-in 39）已合并 canonical `27d76631b4`（owner_dev_2，2 commit，559 文件）。PM 独立验收：workspace 编译 0 error；warning 集与 B3 基线完全相同（50=50）；config-types 536 + utils-absolute-path 34 + config-service 25 passed / 0 failed；旧名零残留。
- B2 补充提交已合并 `1053ef5b3b`（README/命令旧包名、doc-comment、3 处 `file_search` 自别名→`file_search_lib`）。
- 累计 103/114 crate 完成。剩 B5（windows-sandbox）+ B6（10 个 bin crate，含 tui 449 快照与 EnvFilter target）。已派 owner_dev。
- **crate 名去前缀全部完成：114/114，canonical `7e8378b39d`，零残留**。B5+B6 共 5 commit（windows-sandbox / B6a bin crate / B6b cli+debug-client / B6c tui 449 快照改名 / 陈旧 -p 引用）。PM 独立验收：`cargo metadata` 确认剩余 codex- package = 0；全部 bin target 名完整保留（codex、codex-tui、codex-exec、codex-mcp-server、codex-linux-sandbox、codex-stdio-to-uds、codex-responses-api-proxy、codex-file-search、codex-write-config-schema、codex-windows-sandbox-setup、codex-command-runner、codex-debug-client、md-events、bwrap、apply_patch）；workspace 编译 0 error；tui 2550 passed / 0 failed / 1 ignored（449 快照改名后全部匹配）。`discard_side_thread_keeps_local_state_when_server_close_fails` 在默认 2MB 栈下溢出，已在 canonical 27d76631b4 基线复现同样 SIGABRT，确认 pre-existing；RUST_MIN_STACK=16MB 下全绿。
- 进入 B7 类型名批次。B7a（39 个 analytics event 类型，256 处/15 文件）已派 owner_dev_2。
- B7a（39 个 analytics event 类型）已合并 canonical `5108808713`。验收：serde 属性/event_type/字段名/枚举变体零改动；analytics 76 + rollout-trace-api 7 全绿；thread-service compact 子集 123 passed（skip 2 条已登记挂起用例）。
- B7b（19 个 Apps/ToolCall/Spawn/OpTarget 类型，194 处/41 文件）已派 owner_dev_3。
- 磁盘：又清了一次（incremental 38G + 2774 个旧 fingerprint），31GB → 134GB。
- B7b（19 个 Apps/ToolCall/Spawn/OpTarget 类型）已合并 canonical `0b6d2985c8`。验收：workspace 0 error、warning 50=50 零新增；mcp-service 232 + mcp-types 55 + rollout-trace-api 7 全绿；旧名零残留（仅 ToolsCacheKind::CodexApps 枚举变体保留）；"codex_apps" 字面量 34 处不变。
- B7c（CodexAuth→AuthMethod / CodexErrorInfo→ErrorInfo / CodexFeedback→Feedback / CodexTurnId→TurnId，共 579 次引用）已派 owner_dev_2。关键：CodexErrorInfo 会改变导出 schema 的 $defs 与 TS 类型名，需用官方生成命令重生成而非手改。
- 剩余：B7d（CodexErr→ProtocolErr 854 次 / CodexResult→ProtocolResult 499 次）、B7e（CodexStatus/Thread/Turn/HttpClient/Client/RequestBuilder 6 个）。
- 已知基线问题（2026-12-02，owner_dev_3 在 5108808713 独立 worktree 复现）：thread-service `--lib` 全量有 19 个既有失败（spawn 2 / tool_call 2 / turn_context 1 / guardian 13 / codex_delegate 1，部分重叠），如 `codex_delegate_tests.rs:247 request_permissions` 1s 超时、guardian 13 条。与 deprefix 无关。**B7d/B7e 验证 thread-service 时必须用 `--skip` 或只跑相关子集**，不能把既有失败当成回归。另有已知挂起用例（`8a51cbc1`）：compact_hidden_http_fallback_failure_retries_http_until_success / compact_keeps_retrying_http。
- B7c（CodexAuth→AuthMethod / CodexErrorInfo→ErrorInfo / CodexFeedback→Feedback / CodexTurnId→TurnId）已合并 canonical `44390c3201`（3 commit：代码 118 文件 + schema 重生成 20 文件 + README 修正）。验收：workspace 0 error、warning 50=50；login 76 / feedback 241 / protocol 8 / rollout-trace-api 88 / analytics 261 / app-server-protocol 7 全绿；旧名零残留；`codex_turn_id` 字段名不变；schema 官方命令复跑验证收敛。
- 新登记任务 `b13bba86`：sdk/python `generated/v2_all.py` 长期陈旧（基线 schema 已有 agentPath 但生成物缺），重生成产生 2390 行无关漂移，故不混入 B7c。
- 最后一批 B7d（CodexErr→ProtocolErr / CodexResult→ProtocolResult，1353 次）+ B7e（6 个语义新名）已派 owner_dev。

## 2026-12-02 去品牌化（4c7e0d02）完成

- **全部完成并安装生效**。canonical 最终 `32837b55db`，累计 1808 文件 +13228/-13211。
- 114/114 crate 去 codex 前缀（B1 43 / B2 43 / B3 15 / B4 2 / B5 1 / B6 10）。
- 类型名批次：B7a 39 个 event 类型、B7b 19 个 Apps/ToolCall/Spawn/OpTarget、B7c AuthMethod+ErrorInfo+Feedback+TurnId、B7d ProtocolErr+ProtocolResult（1353 次）、B7e ExecStatus+SessionThread+TraceTurn+TransportHttpClient+AppServerTestClient+TransportRequestBuilder。
- 保留（按设计）：11 个枚举变体（CodexOp/CodexVersion/CodexHooks/CodexApi/CodexTurnStarted/Ended/CodexApps/CodexGitCommit/CodexConfig）、8 个 OS 字符串字面量、CodexError/CodexAppServerProtocol（use-only）；全部 CODEX_* env、provider id、模型名、.codex-plugin、event_type、serde 字段名、bin 名、codex-rs 目录名。
- Capsule：releaseId `sha256:fec1fec160e5…`，sourceCommit 32837b55db，externalPrevious = 265a3da2…（可回滚），revision 549769。安装态验收：进程从新 payload 运行、App URL 指向新 asar、新 app-server 二进制含 8 处新类型名 / 0 处旧名、UI 完整渲染（项目树/Thread 分析/目标/对话列表）、codesign 正常。
- 遗留独立任务：`5d35218d`（CI 门禁 verify_cargo_workspace_manifests 已整体失效）、`b13bba86`（sdk/python generated/v2_all.py 长期陈旧）。
- 经验：机械改名必须靠 `cargo build --workspace` 兜底，脚本字符串扫描有缺陷（字符字面量 `'"'` 误判）；tracing 默认 target 会随 crate 名漂移，需显式钉住；insta 快照文件名随 crate 名变化。
- 重启后收尾：owner_dev 报的 P3 文档修正（分支 `454ccc0d90`，把 transport-client README 的「仍保留旧名做兼容」改成「旧名已移除」）经核实与代码事实相反——`transport-client/src/lib.rs:22-24` 仍公开导出 `build_reqwest_client`/`create_client`/`try_build_reqwest_client`，全仓 40 处调用点仍在使用。**已丢弃该分支，main 未受影响**。旧名 re-export 不含 Codex 字样，不属去品牌化范围，保持原样正确。
- 已清理 9 个已合并 deprefix 分支；三个 dev checkout 均已 detached 到 canonical `32837b55db` 且 clean。
- 误判归因（owner_dev 自查）：`git grep ... main -- 'codex-rs/*.rs'` 的 pathspec 只匹配 `codex-rs/` 直接子目录下的 `.rs`，**不递归到 `codex-rs/<crate>/src/*.rs`**，返回 0 造成「调用点已清零」假象；叠加「该文件删了几行 re-export」外推成「旧名都删了」。教训：验证残留/调用点必须用 `rg` 全树递归，不要用带 `*` 的 git pathspec 判断覆盖范围。
- `7a0cf852`（code-mode v8_session）状态由 doing 推进到 **done**。代码早已合并（merge `4a8962c21d`），此前只差安装态验收。2026-12-02 在运行中的新 Capsule 上用 exec 工具完成真实端到端验证：同 session 跨 exec 共享 globalThis（read=alive）、destroy 后同 id 复用重置（undefined）、不同 session 隔离、无 session 一次性 exec 互不共享。code-mode --lib 54 passed；store/load 全链路零残留。

## 2026-12-02 Capsule 交付 1092aa06（exec 10s 窗口 + MCP 去重）

- 已合并两条到 canonical `77c7dac3e2`：`99e2798faf`（merge fce5c3b502，c8c34e76 exec_command 固定 10s 窗口 + 旧字段全删，77 文件 +24/-412）、`77c7dac3e2`（merge 1b45309d25，77fc0d79 MCP 工具走 exec 去重，6 文件 +392/-7）。
- Capsule 构建：`CARGO_BUILD_JOBS=2 pnpm run package:mac:capsule`，release 编译 15m57s，codesign EXIT=0，manifest 288 entries，sourceCommit=canonical HEAD。安装后 releaseId `sha256:1092aa066e91…`，control revision 549772，externalPrevious `fec1fec160e5…`（可回滚）。
- 安装态验收（exec 10s 窗口）：二进制 `initial_wait_ms` 残留 0；echo 直返无 command_id；`sleep 20` + 显式传 `initial_wait_ms=60000` 仍在 10.0s 转后台返回 command_id=33466（旧字段静默忽略、窗口固定），后台随后输出 slow-done。→ c8c34e76 done。
- 安装态验收（MCP 去重）：新建 subagent（新 Capsule 代码路径）顶层 `mcp__rea__*` 数量 **0**、顶层工具总数约 33、无 browser/computer_use 顶层残留。当前 PM 线程的 214 个 `mcp__*` 是重启前旧快照（无 tool_search → search_tool=false → 旧代码直出全量），非回归。mcp-service 7 项 tool_exposure 测试全过（含 `directly_exposes_computer_use_when_large_tool_sets_are_searchable`）。→ 77fc0d79 done。
- 机制备查：`should_defer = tools_config.search_tool && (AlwaysDefer || eligible>=100)`；`search_tool = model_info.supports_search_tool && features.enabled(ToolSearch)`，ToolSearch 默认 Stable/on；traex DeepSeek-V4.1-Flash 的 model_info 未在 models.json 内置，故本线程未开 search_tool。去重只在 exec 可用（has_environment && freeform_exec_tool）时搬走非 defer 且非图像型 server 的 direct MCP 工具。
- 待办：`387a886c`（rollout lineage sealed-prefix 缓存）仍在 owner_dev 开发，未提交；完成后需再交付一次 Capsule 才算真正修复输入卡顿。
- `source_workspace-dev-2` 已同步到 `77c7dac3e2`；`-dev-3` 已是 `77c7dac3e2`；`-dev` 保持 owner_dev 在途。

## 2026-12-02 lineage 缓存 + 两项收口合并（canonical 8db07d0692）

- `5d35218d`（CI 门禁）合并 `c5b9b85791`（4 文件 +57/-354）：canonical 上 `python3.14 verify_cargo_workspace_manifests.py` exit=0；6 单测 OK；负向注入 utils/backoff→codex-utils-backoff 得 exit=1、还原 exit=0。保留 version/edition/license=workspace 与 [lints] 检查；命名改「包名==目录名」+8 例外；删 feature/optional 禁令；ci.yml 接入单测 + pipefail。遗留：Cargo [features] 与 Bazel crate_features 无 parity 检查（7 crate）。
- `b13bba86`（SDK 类型刷新）合并 `2b5e507bbc`（5 文件 +2320/-283）：官方生成器重生成，漂移全真实（+162/-15/改30 类），fresh regen 字节一致；ruff/compileall 通过；pytest 净修好 3 个。已核实 schema↔pin 漂移 pre-existing（BASE Thread 已要求 lifecycle_status，HEAD 再加 runtime_session_id/thread_id）。**用户 2026-12-02 明确「先不管 python 这个 sdk schema」，故不另开 pin 对齐任务**，已知风险保留。
- `387a886c`（lineage 缓存）合并 `8db07d0692`（merge 51b460f167，6 文件 +914/-23）：sealed prefix fold 单条缓存（key=rollout_path+prefix_paths+initialization_id），live head 每轮重 fold；warm 路径加 stat(len+mtime) 校验，段被删/截断/改写即回退冷路径，不可读仍 fail-closed 带路径；rollback 清缓存。6 新增测试 + 12 passed。基准：59 段×10MB warm 1.4s→0.2ms。本地 nightly rustfmt 与仓库版本不一致（base 树既有 102 处 diff），新增代码无 fmt diff。
- 已同步 `-dev-3` 到 `8db07d0692`；`-dev-2` 在跑 `ebba6743`（MCP tool_exposure，分支 feat/mcp-tool-exposure-policy）。
- 正在构建新 Capsule（`package:root-worker-prototype:mac:capsule`，注意不是 `package:mac:capsule`）。
- 遗留新任务候选：`live_thread.flush()` 失败 100ms 无限重试（owner_dev 发现，非本任务引入）。

## 2026-12-02 MCP 改造三连：tool_exposure + codex_apps 删除 + MCP push input（Capsule 1010b4a5）

- `ebba6743`（MCP per-server tool_exposure）：合并 `8a0639c70d`（34+4 文件，+807/-356 与修复 +118/-45）。Always/Deferred 两档、默认 Deferred；删 DIRECT_MCP_TOOL_EXPOSURE_THRESHOLD 与 ToolSearchAlwaysDeferMcpTools；tool_search 加 server 模式（server 优先于 query，双空报错）；loaded server 从 history 严格配对 ToolSearchCall{server}+同 call_id ToolSearchOutput 派生（compaction 自动卸载，无 session 状态）；MCP dispatch 加 flat-name 回退（仅 namespaced 失败后、必须唯一命中）；traex d369fba 三处最小改动。reviewer 首轮拦下 codex_apps 多 namespace 折叠错误（High）与 schema 未重生成（Med），均修复。canonical 验证：build 0 error、tool_search_runtime 8/8（含多 namespace）、tool_exposure 8/8、schema fixture 1/1、tool-types 36/36。
- `4370e8b4`（MCP server 主动推 input）：合并 `03ac16fe19`。b1 方案：initialize 声明 extensions{io.codex/mcp-input}（仅有 sink 时），server 用 notifications/io.codex/mcp-input CustomNotification 推 {inputId, content}；结构 {kind=mcp_server, server_name(取自连接配置防伪造), input_id(原样透传)}，渲染 <mcp_input>{json}</mcp_input> 包 role=user；落 durable rollout，重启回放；走既有 enqueue_async_input（hooks + 排队不中断）。**按用户决策：UI 展示与去重都不做**，UI 待 73afe0de 定案统一接入（届时为 source.kind=external_app 实例），input_id 保留透传供将来 reply/去重。关键回归守卫 0ef5d9fe60：用真实生产入口 build_turns_from_rollout_items 断言单个 McpInput → 空 turns，防将来误加 display 分支。
- `62b5e939`（codex_apps 彻底删除）：合并 `fe4a558f02`。B1（abec0435ea，5 commits）先停注入消除 401 根因；B4（7e8c56a4b2 + 28088cd3a5 + da3c5b9ac1，81 文件 +224/-7742）删连接管理/缓存/auth provider/elicitation 链/Feature::Apps/apps 初始上下文/TUI 分支；app/list 保留空响应保协议兼容；plugin tool-suggest 改为仅按 tools_config.tool_suggest 门控（对 API-key 用户也生效，预期放宽）。11 个 #[ignore] 处置：2 个通用 MCP resource-read 改用用户配置 test_resources 恢复，其余随 apps 面删除。合并时与 push-input 在 mcp_session.rs/connectors.rs 冲突，PM 手工解（保留 McpInputSink、取 codex_apps 删除侧空 stub）。
- Capsule：releaseId `sha256:1010b4a5131b…`，sourceCommit fe4a558f02，288 entries，codesign --verify --deep --strict 通过，externalPrevious 3e9c3805（可回滚），revision 549781。安装态验收：进程从新 payload 启动（23:31:48），此后 codex_apps 日志 0、mcp_child_lifecycle 0、MCP 401 0；二进制 host_owned_codex_apps=0、hard_refresh=0、io.codex/mcp-input=1、McpInput=17。剩余 401 仅 analytics/plugin 既有凭据问题（用户明确不处理）。
- 新发现遗漏（已建任务 `ef8893a6`）：`model-service/models.json` 的 4 个 GPT-6 `instructions_template` 仍内嵌 `# Apps (Connectors)` 整段，`get_model_instructions()` 无条件使用模板 → 会真实注入告诉模型用不存在的 codex_apps。B4 前即存在（非回归），已派 owner_dev_3 修。
- 磁盘教训：`~/.cargo/targets` 单次可涨到 216G；owner 构建期间只能用 mtime>2h 的指纹目录定向清理，不能整删。`runtime-launcher/incoming/` 里已导入的旧 capsule 暂存可安全回收。

## 2026-12-03 收尾：prompt 文案 + B4 死代码，Capsule c08c6392

- 安装态验收发现 B4 遗漏：`model-service/models.json` 的 4 个 GPT-6 `instructions_template` 内嵌 `# Apps (Connectors)` 整段，`get_model_instructions()` 无条件使用模板 → 每轮真实注入「apps 等价于 codex_apps MCP 工具」。B4 前即存在（非回归）。修：`19af759977`（合并 c7819945a0）删该节 + Plugins 段去 apps 措辞 + 删无引用 `search_tool/tool_description.md`。
- 同类运行期残留：`context-manager/src/instructions/available_plugins_instructions.rs:42/:60` 每轮注入的 plugins 段仍写 "skills, MCP servers, and apps"/"app tools"。修：`f51ba94573`（合并 eb9c2c4f5f）改 "skills and MCP servers"/"skills and MCP tools"，顺带修 code-mode-api exec guidance 的 "MCP/app tools" 与删 `request_plugin_install_description.md`。
- B4 死代码收尾：`86b62ab58f`+`ccf43505b2`（合并 3ddcaf97b5、288a6e5749）删 `plugin_apps_needing_auth` 孤儿函数、ConfigRequestProcessor 的 plugin_runtime/environment_manager 字段、derive_session_mcp_startup_plan 的 auth_snapshot 参数（**注：PM 原判 features 为 unused 有误，实际是 auth_snapshot，owner 按护栏纠正**）。
- Capsule `sha256:c08c6392e36e…`，sourceCommit 288a6e5749，revision 549784，externalPrevious 1010b4a5。静态验收：二进制中 Apps prompt 三句、host_owned_codex_apps、hard_refresh_codex_apps 全 0，io.codex/mcp-input=1。运行时：codex_apps 日志 0、MCP 401 0、mcp_child_lifecycle 0。
- 遗留（不影响功能，未修）：`mcp-service/rmcp_client.rs:88` 的 server_instructions 字段是冗余副本（`turn_plugin_injection.rs:81-88` 与 `plugin-service/src/mentions.rs:128-136` 的 "Apps from this plugin" 文案因 `turn.rs:374` available_connectors 恒空而不可达，任务 `ad6f39a3`）。
