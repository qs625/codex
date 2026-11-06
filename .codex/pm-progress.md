# PM Progress

## Current Priority

User-created active goal: 持续清理优化，减少冗余防御分支、重复校验与复杂错误处理。
两批四项清理均已安装生效，无待交付代码。审计排除证据已归档；
同步 checkout 后继续从真实重复authority/旧路径选择后续有界批次。

DeepSeek is paused by user request. Preserve its saved branch; dev2 is available
for other work. Close non-DeepSeek bugs and recover incomplete design work.
Design review PASS never substitutes for explicit user design approval.

## Installed Runtime Verification

`e1ffd33d3` idle shutdown/goal scheduling and `ebee7b81e` cold listener fixes
remain included in complete signed Capsule b9a6a444, source 617e5c9bb.
Two fixed→fixed restarts preserve four Completed statuses and all task/input/
abort counts. Active /self resumes. Latest control 548484, payload 57249,
app-server 57273, lastDiagnostic None for this different-release activation.
The reproducible same-release supervisor_retry is tracked
separately below. Full evidence, migration history and isolated test limitations:
`pm-progress-archive/2026-11-06-closeout/fixed-writer-verification.md`.

## Active Queue

- id: `code-health-provider-identity-types`
  owner: `owner_dev`
  checkout: `source_workspace-dev`
  branch: `refactor/run-config-view-identity`
  task_type: behavior_preserving_type_repair
  depends_on: none
  files: frontend Thread identity, run-config/send snapshots and callers
  base_commit: `99786a206`
  status: merged_pending_capsule_delivery
  pending_capsule_delivery: true
  next_action: 与剩余明确类型错位修复批量交付，保留wire string/reject-null。
  validation: 固定review PASS，focused/Electron 79/79和Vite PASS；tsc
    9→8唯一消除sendMessagePayload TS2322，新增0，其余诊断逐条一致。
    PM复核日志，3生产文件无runtime表达式变化。全项目尚未typecheck绿。
  commit: `1e48b2497cd1f08284d5be9ecce90ccd72cb80d8`, merge `2291c1f47`

- id: `type-boundary-conversation-audit`
  owner: `owner_dev`
  checkout: `source_workspace-dev`
  branch: `fix/display-fact-type-boundaries`
  task_type: type_repair_and_bounded_bugfix
  depends_on: provider view merged
  files: conversation.ts, relatedThreadContext.ts and relevant type callers
  base_commit: `2291c1f47`
  status: merged_pending_capsule_delivery
  pending_capsule_delivery: true
  next_action: 与provider view/restart/drag同批交付，related中断label显式bugfix。
  validation: 固定review PASS；206/206、Vite PASS；tsc8→5仅目标3条删除，
    其余逐条相同；raw Inspect/live-replay、system图标不变、5个final label覆盖。
  commit: `8101ba8bd`（类型）和`d39749e0f`（标签bugfix），已merge canonical

- id: `type-boundary-restart-progress-audit`
  owner: `owner_dev_2`
  checkout: `source_workspace-dev-2`
  branch: `refactor/restart-progress-narrowing`
  task_type: behavior_preserving_refactor
  depends_on: none
  files: runtimeRestartProgress.ts and existing test
  base_commit: `2291c1f47`
  status: merged_pending_capsule_delivery
  pending_capsule_delivery: true
  next_action: 与provider/display/drag批量交付；不新增producer/改变Launcher。
  validation: 固定review PASS，10/10；目标3诊断消除无新增。canonical合并后
    typecheck仅余drag两条（exit2），无其他诊断。兼容字段无当前producer，
    不宣称在线Launcher shape覆盖。
  commit: `e3e51dda6053ee7a8549edbd3ca771be884e7dbc`，已merge canonical

- id: `type-boundary-workspace-drag-audit`
  owner: `owner_dev_3`
  checkout: `source_workspace-dev-3`
  branch: `fix/workspace-drag-boundary-types`
  task_type: type_repair_and_external_input_bugfix
  depends_on: none
  files: workspaceObjectDrag.ts and consumers/tests
  base_commit: `2291c1f47`
  status: implementation_in_progress
  next_action: 保留raw kind-only形状/可绑定占位，read型反映实际union并派生
    consumer签名；属性收窄代cast。无ID return仅保留面板切换/展开，
    不关闭tab/无效focus，作为独立bugfix提交。最多helper/App/RightPanel。
    两提交有依赖，仅整体review/验证/merge/安装；AST实际handler测试不冒称E2E。
  validation: 固定review后raw/JSON/现代/legacy/arraylike/占位绑定/concrete
    return矩阵、tsc无新增；不把raw normalize成truthy active或放宽具体ID型。
  commit: none

- id: `same-release-supervisor-retry-diagnostic`
  owner: `owner_dev_2`
  checkout: `source_workspace-dev-2`
  branch: current branch (read-only audit)
  task_type: investigation
  depends_on: controlled same-release restart
  files: runtime-launcher supervisor and existing logs
  base_commit: `c999b2ace`
  status: blocked_stable_shell_delivery
  next_action: root cause confirmed: Host controlled exit0 + release-only
    supervision classification makes same-release restart unexpected.
    Existing App/DMG producer supports whole-shell replacement; Capsule producer
    cannot update running Launcher. Defer implementation until coordinated shell
    install/session exit is in scope; no unsigned binary overwrite or half-migration.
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

- 当前 release `b9a6a444…` / source `617e5c9bb`，第二批 `29be42a07`、
  `a7c1995da` 已安装，无 pending Capsule。review、routing实际进程三出口、
  core-op四个精确用例、debug/full build、签名/manifest hash/进程、安装态
  workflow与普通工具、console0、active goal以及六Done不变均通过：
  `pm-progress-archive/2026-11-06-closeout/code-health-batch-two.md`。
- 首批清理（前一 release `f0064725…` / source `24552f33a`），前端 `1e92ffe5a`
  与后端 `cb193f991` 均已生效，无 pending Capsule。独立 review、前端
  204/204、MCP 6+3+2、debug/full build、签名、manifest hash、实际进程、
  renderer reload/console0、active goal 恢复及四 Done 不变均有证据：
  `pm-progress-archive/2026-11-06-closeout/code-health-batch-one.md`。
  下列旧版本信息仅是历史证据，当前 release 以上述 b9a6a444 为准。

- historical release `sha256:c422957fe5c60738507f8e12e701e4a1f1551272e7ae15e593336f6e764534d7`
- historical manifest source `c999b2ace13a905118573ab2cfd435e5ef4b2288`
- Earlier exec/annotation/catalog installation evidence below is retained from
  the preceding 0614e82f release; all remain included in current b9a6a444.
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

- 本批实现均已提交/merge，三个 dev 已 clean fast-forward 到 `99786a206`；
  没有新的未归档产品改动。unique untracked assets 全部保留。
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
