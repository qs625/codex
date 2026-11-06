# PM Progress

## Current Priority

User-created active goal: 持续清理优化，减少冗余防御分支、重复校验与复杂错误处理。
首轮只读审计已并行派发，基线 main `8c5cbd5c6`，三个 dev tracked clean
并已 fast-forward；保留全部 untracked 资产。审计回报后再确定有界实现 brief。

DeepSeek is paused by user request. Preserve its saved branch; dev2 is available
for other work. Close non-DeepSeek bugs and recover incomplete design work.
Design review PASS never substitutes for explicit user design approval.

## Installed Runtime Verification (historical implementation detail below)

Final fixed→fixed verification passed: four Completed threads retained exact
durable status and task/input/abort counts. Active /self resumed. Current full
Capsule c422957f, source c999b2ace, revision 548473, payload 37600,
app-server 37608. Exact renderer console zero. Full final evidence and test
limitations: `pm-progress-archive/2026-11-06-closeout/fixed-writer-verification.md`.
One separate supervisor_retry diagnostic remains for bounded investigation;
do not claim a diagnostic-free restart.

- id: `cold-turn-start-lifecycle-projection`
  owner: `owner_dev_2`
  checkout: `source_workspace-dev-2`
  branch: `fix/restart-idle-thread-recovery`
  task_type: runtime_bugfix
  depends_on: first fixed-writer installation exposed stale interrupted
  files: app-server turn_processor and actual process regression
  base_commit: `fb57a7312`
  status: installed_effective
  next_action: normal cold turn/start must ensure the existing idempotent
    conversation listener before submit, so real native events update lifecycle.
    Cold interrupted→turn/start→Active/Completed→new process list regression,
    fixed review/debug build, commit/merge/Capsule.
  validation: owner_dev3 rollout real recovery completed at 16:13:36.387Z but
    DB lifecycle remained interrupted. Root cause: cold ensure-load resumes and
    upserts old state but turn/start never attaches conversation listener;
    updated_at matches rollout metadata and does NOT prove status rewrite.
    Existing TurnStarted/Complete projections themselves clear status correctly.
    Fixed reviewer Final PASS. Actual process 1/1, listener attach 7/7,
    lazy role 1/1, invalid input 1/1, unsubscribe idle 1/1 and debug build PASS.
    Extra cached-SystemError unsubscribe fixture times out before unsubscribe
    because its one-shot retryable server-error mock exhausts into retrying 404;
    source-reviewed unchanged baseline, NOT independently baseline-run and NOT PASS.
  commit: `ebee7b81e6b3eb2829dcb8a6e95380463f95e46b` merged canonical
  prepared_capsule: `c422957fe5c60738507f8e12e701e4a1f1551272e7ae15e593336f6e764534d7`
    source `c999b2ace13a905118573ab2cfd435e5ef4b2288`, full build and
    codesign deep/strict PASS; `/tmp/morpheus-cold-listener-capsule.json`.
    After activation confirm old interrupted facts clear via normal recovery,
    capture four completed DB/rollout baselines to
    `/tmp/morpheus-fixed-writer-before.json`, then controlled restart of same
    built release and compare unchanged Done counts. No extra owner prompts.

- id: `restart-child-notification-burst`
  owner: `owner_dev_2`
  checkout: `source_workspace-dev-2`
  branch: `fix/restart-idle-thread-recovery`
  task_type: runtime_bugfix
  depends_on: installed restart at `0614e82f…`
  files: restart interrupted selection, startup recovery fanout, child notifications
  base_commit: `1107e5a09`
  status: installed_effective
  pending_sync_from_main: false (all three clean dev checkouts fast-forwarded
    to merge `fb57a7312`; unique untracked user/design assets preserved)
  next_action: fix idle loaded shutdown incorrectly using RuntimeRestartInterrupted,
    preserve active interruption barrier and normal shutdown of all processes;
    reuse normal goal continuation under the already-held restart permit to
    close the real finalize→continuation gap, with strict DB/goal-id revalidation
    failures blocking selection. Normal task completion must participate in
    the same existing gate so a fast task cannot invalidate snapshot before
    interruption; review lock/join/cancel ordering before installation.
    No new startup recovery protocol or client state.
    Implementation and review complete; full Capsule building. First old→fixed
    activation still uses old writer and may create one legacy recovery burst.
    Then validate a restart initiated by the fixed writer; do not hide facts
    in the client or edit DB. Four-Done baseline saved at
    `/tmp/morpheus-restart-idle-before.json` must be recaptured after migration.
    Prepared complete signed Capsule
    `6fbb1e6ead2de50354e81b48b43bf39423f182116b4d2534a1985feb1c27382a`,
    source `fb57a7312735ff1390a5c63f03a32b6dae99c403`,
    details `/tmp/morpheus-restart-idle-capsule.json`.
    Activated control revision 548465, direct child 32267, lastDiagnostic null;
    renderer exact 6fbb1e6e. Legacy handoff recovered owner3 as expected, but
    cold-turn-start listener gap prevented durable lifecycle clear; fix that
    normal lifecycle path before recapturing Done baseline/controlled restart.
    After listener migration capture four completed threads again, then request
    one controlled fixed-writer restart using the already-built complete release;
    same-release selection is idempotent and preserves external previous.
    Prove a new payload PID/ready and compare DB final + rollout counts without
    waking owners. Do not manufacture code changes just to change release identity.
  validation: rollout confirms Done owners/reviewers had no active turn before
    restart. Blanket shutdown calls RuntimeRestartPrepare with empty turn id,
    then unconditionally persists interrupted and startup fanout recovers it.
    Final reviewer PASS. Final runtime 11/11, goal continuation 6/6,
    normal shutdown active goal 1/1, shutdown wait/guardian 4/4,
    native completion 3/3, mixed real app-server process 1/1,
    debug app-server build and status 28/28 PASS.
    Additional old cancellation fixture fails before pending input/abort;
    exact baseline run on clean dev3 `5cbfba303` reproduces same failure
    (`context_and_history.rs:5020`), not caused by this fix.
  commit: `e1ffd33d3ed32a37e7470021911c432c2f2bc4fe` merged canonical

## Active Queue

- id: `code-health-frontend-audit`
  owner: `owner_dev`
  checkout: `source_workspace-dev`
  branch: current branch (read-only audit)
  task_type: refactor_discovery
  depends_on: none
  files: root-worker TypeScript caller/validation/error boundaries
  base_commit: `8c5cbd5c6`
  status: dispatched
  next_action: propose 1–2 coherent deletion/narrowing tranches with ownership,
    invariants, caller evidence and focused regression matrix; no implementation yet.
  validation: no Cargo/build during discovery; independent review before later Rust checks.
  commit: none

- id: `code-health-backend-audit`
  owner: `owner_dev_3`
  checkout: `source_workspace-dev-3`
  branch: current branch (read-only audit)
  task_type: refactor_discovery
  depends_on: none
  files: app-server provider-neutral request/event boundaries
  base_commit: `8c5cbd5c6`
  status: dispatched
  next_action: propose 1–2 coherent tranches; avoid restart/goal and Launcher hotspots.
  validation: prove redundant checks via authority/types/callers, preserve error
    observability and liveness; no implementation/Cargo yet.
  commit: none

- id: `same-release-supervisor-retry-diagnostic`
  owner: `owner_dev_2`
  checkout: `source_workspace-dev-2`
  branch: current branch (read-only audit)
  task_type: investigation
  depends_on: controlled same-release restart
  files: runtime-launcher supervisor and existing logs
  base_commit: `c999b2ace`
  status: dispatched
  next_action: classify exit-status-0 retry at 16:35:41.681Z; current payload
    stable and recovery succeeded. No repeat restart or product change yet.
  validation: user-requested repeat reproduces supervisor_retry/exit-status-0
    at 17:48:58.706Z. Control 548478, payload 47838, app-server 47846.
    Four Done statuses and event counts again unchanged; active /self resumed.
    Evidence in fixed-writer-verification archive and repeat before/after captures.
  commit: none

- id: `inter-agent-directionality-annotation-design`
  owner: `ui_design`
  checkout: none
  branch: canonical design assets
  task_type: ui_design
  depends_on: explicit user approval
  files: `.morpheus/design/inter-agent-directionality/review.html`, `assets/`
  base_commit: `70a40bdc4`
  status: design_complete_awaiting_user_approval
  next_action: present authoritative design; do not implement before confirmation.
  validation: fixed reviewer Final PASS; baseline+A–R/19 visual sections,
    60 references/28 assets, host 22/22, installed trusted toolbar, keyboard/focus,
    390×844 no overflow, console zero.
  commit: `1047f3d19`

- id: `update-tool-item-design`
  owner: `ui_design_2`
  checkout: none
  branch: canonical design assets
  task_type: ui_design
  depends_on: official Codex App reference access
  files: `.morpheus/design/update-tool-item/review.html`, `assets/`
  base_commit: `c0bed4990`
  status: blocked_official_app_reference
  next_action: obtain official App reference. Fixed reviewer confirms all
    self-service design/host blockers closed; remaining reference gap cannot
    be replaced by CLI screenshots. No implementation.
  validation: ordinary browser input/focus/narrow/console passed; exact installed
    trusted host toolbar captured; host typed reject tests 22/22. Final reviewer
    BLOCKED solely for official App reference, no other design blockers.
  commit: `760f9883d` after partial design `c0bed4990`.
  blocker: `/Applications/Root Worker Computer Use.app` lacks Accessibility
    authorization; screen recording is granted. Official App is in Settings,
    not an update flow. Actual App update screenshots can also resolve reference gap.

- id: `command-event-grouping-design`
  owner: `ui_design`
  checkout: none
  branch: canonical design assets
  task_type: ui_design
  depends_on: none
  files: `.morpheus/design/command-event-grouping/`
  base_commit: `1107e5a09`
  status: design_complete_awaiting_user_approval
  next_action: present unique review.html with grouping boundaries and complete
    speaker snapshot/start/stop/error/new-event/thread-switch contract for
    explicit user approval. No current product TTS implementation. Browser voices
    initially empty, then voiceschanged reveals 180; API presence is not proof
    of product playback. No new external TTS service assumed.
  validation: fixed reviewer `/self/ui_design/reviewer` codex_cli external
    Final PASS with actual nine-state/baseline/three-reference image reading;
    native image transport failures remain recorded, not counted as native PASS.
    20 markers, keyboard/focus, 390–1280 layout, console zero, installed trusted
    toolbar and host 22/22 passed. Only 14 new valid PNGs plus HTML committed.
  commit: `3927b048a`

- id: `computer-use-act-frame-design`
  owner: queued
  checkout: none
  branch: none
  task_type: ui_design
  depends_on: designer capacity and restored original intent evidence
  files: `.morpheus/design/computer-use-act-frame/`
  base_commit: `1107e5a09`
  status: queued_reaudit
  next_action: audit existing A–F/contract against persistent cursor semantics,
    verify actual references and preview fail-closed behavior. Do not turn old
    timing assumptions or cursor teardown into runtime requirements.
  validation: 18 references/9 assets present; no recovered PASS/user approval.
  commit: none

- id: `config-workspace-tab-design`
  owner: queued
  checkout: none
  branch: none
  task_type: ui_design
  depends_on: official Codex App reference access, designer capacity
  files: `.morpheus/design/config-workspace-tab/`
  base_commit: `1107e5a09`
  status: blocked_reference_and_review
  next_action: restore Settings reference and full reviewer audit, then explicit
    user approval. Do not treat old trusted-host screenshot as full verification.
  validation: draft 28 sections/47 images; explicit prior reviewer BLOCKED.
  commit: none

## Paused Work

- `deepseek-resume-provider-binding`: user-paused; no active checkout reservation.
  Saved `fix/deepseek-reasoning-text-runtime` and alias `preserve/deepseek-926f6f824`
  point to `926f6f8242a2da118c9d6e409a561ef62ff7caf8`. Its unique DeepSeek prompt-role
  fix is NOT merged. Previously merged full-history/provider binding work remains
  in main; final actual DeepSeek resume smoke is deliberately deferred.

## Installed-Effective Delivery

- current release `sha256:c422957fe5c60738507f8e12e701e4a1f1551272e7ae15e593336f6e764534d7`
- manifest source `c999b2ace13a905118573ab2cfd435e5ef4b2288`
- Earlier exec/annotation/catalog installation evidence below is retained from
  the preceding 0614e82f release; all remain included in current c422957f.
- canonical full producer and deep/strict signature verification passed.
- restart tool returned aborted across process handoff; post-restart control
  revision `548462`, selected/current/directChild agree, PID `22509`,
  lastDiagnostic null; CDP renderer loads exact new artifact.
- exec owner `2f569c9a5`, merge `1107e5a09`: worker availability, typed exec/wait
  start/end, cell cancellation and queued-call isolation. Reviewer PASS; V8 22,
  bridge/tool-service focused tests, debug app-server and real live/loaded/cold
  integration passed. Installed nested exec and async yield→wait complete;
  exec/wait Completed cards remain visible after renderer reload; console zero.
- Annotation owner `6543987c6`, helper cleanup `a79ba8808` merged and installed:
  Inspect structured input preserves original input. Frontend 263, protocol 2,
  debug backend/production frontend and reviewer PASS. No user annotation was
  sent merely to create a smoke test.
- catalog `eab73cc2e` / merge `1a3782e909`: fresh reviewer PASS, manager 33,
  model-list focused tests and debug build PASS. Installed listModels returns
  GPT-6.1 Sol/Terra with default low; availability remains remote-owned.
- command notification `b63c0159c` / `bf5cd44f0` and restart cleanup `4b1bd4b631` /
  `6fae9921a` were already in previous `970fa7b1`; retained in new release.
  Real async command exit remains visible, inline command remains a tool item.
- separate known residual: submission-loop channel close lacks TurnAborted;
  do not claim this delivery repaired it.

## Checkout and Asset Safety

- All three dev checkouts synchronized to `c999b2ace` before final verification;
  idle, tracked clean, unique untracked assets preserved.
- dev retains unique untracked `annotation-input-inspect` historical proposal
  plus generated images. Current N–R covers its bounded Inspector contract;
  wider chronology/DTO/drawer proposal is historical, not approved scope.
  Preserve originals; do not delete as duplicates.
- canonical other untracked design/generated assets remain owned user material;
  invalid CLI reference candidates are not valid official App references.
- ENOSPC resolved by deleting only own dev2/dev3 incremental caches and 49
  obsolete incoming capsule staging directories older than seven days and
  unreferenced by control. Current/previous/Seed artifacts were untouched.
  Recovered ~55–57 GiB system free, ~48 GiB remained after builds.

## Archive

Full pre-delivery evidence and older retained debt:
`.codex/pm-progress-archive/2026-11-06-closeout/pre-delivery.md`.
Earlier archives remain under `.codex/pm-progress-archive/`.
