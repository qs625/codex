# PM Progress

## Current Priority

User-created active goal: 持续清理优化，减少冗余防御分支、重复校验与复杂错误处理。
三批清理及后续旧API/IPC收口均已安装生效，无待交付代码；
frontend tsc零诊断，历次验证范围与限制分别归档。
审计排除证据已归档；
同步 checkout 后继续从真实重复authority/旧路径选择后续有界批次。

DeepSeek is paused by user request. Preserve its saved branch; dev2 is available
for other work. Close non-DeepSeek bugs and recover incomplete design work.
Design review PASS never substitutes for explicit user design approval.

## Installed Runtime Verification

`e1ffd33d3` idle shutdown/goal scheduling and `ebee7b81e` cold listener fixes
remain included in complete signed Capsule 0413fe65, source c5d8f0960.
Latest restart preserves all six full Completed statuses and task/input/abort
counts exactly. Active /self resumes. Control 548516, Launcher 22263,
payload 90902, app-server 90910, lastDiagnostic absent.
Latest evidence: `pm-progress-archive/2026-11-06-closeout/metrics-worker-contract-cleanup.md`.
The reproducible same-release supervisor_retry is tracked
separately below. Full evidence, migration history and isolated test limitations:
`pm-progress-archive/2026-11-06-closeout/fixed-writer-verification.md`.

## Active Queue

- id: `settings-unused-section-snapshot`
  owner: `owner_dev`
  checkout: `source_workspace-dev`
  branch: `refactor/remove-unused-settings-sections-snapshot`
  task_type: behavior_preserving_code_health
  depends_on: none
  files: renderer lib configSettings/runConfig/accountSettings and direct callers
  base_commit: `f7a76831d`
  status: pending_capsule_delivery
  next_action: batch with guardian/rollout cleanups then installed verification
  validation: preserve wire/provider-null and external config boundaries; no UI change
  commit: `ad1d7c9e3` (merged main)
  validation_result: fixed review PASS; 28 tests, tsc/Vite/diff PASS;
    no full UI click E2E

- id: `guardian-unused-spawn-entry`
  owner: `owner_dev_2`
  checkout: `source_workspace-dev-2`
  branch: `refactor/remove-unused-guardian-entrypoints`
  task_type: behavior_preserving_code_health
  depends_on: none
  files: approval-service/src/guardian.rs
  base_commit: `f7a76831d`
  status: pending_capsule_delivery
  next_action: canonical batch Capsule and installed verification
  validation: preserve real approval/guardian/network policy gates and diagnostics
  commit: `6614475ff` (merged main)
  validation_result: fixed review PASS; timeout 1 PASS, rejection 1 FAIL at
    unchanged fixture Arc ownership assertion before approval call (no baseline
    rerun); PM accepts coverage gap for dead API deletion. Debug build/static/diff PASS.

- id: `rollout-unused-config-alias`
  owner: `owner_dev_3`
  checkout: `source_workspace-dev-3`
  branch: `refactor/remove-rollout-config-alias`
  task_type: behavior_preserving_code_health
  depends_on: none
  files: rollout-api/src/lib.rs, rollout/src/config.rs, rollout/src/lib.rs
  base_commit: `f7a76831d`
  status: pending_capsule_delivery
  next_action: batch delivery after guardian validation
  validation: preserve durability/replay/quarantine/history order and barriers
  commit: `e64d2dbcf` (merged main)
  validation_result: fixed review PASS; rollout-api 38/38, debug app-server,
    precise alias inventory/diff PASS; no new durability E2E claim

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
    Latest unchanged-payload restart repeats at 2026-11-06T19:54:22.690Z,
    control548501/payload76284/app-server76292; sixDone unchanged, automatic recovery.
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

- 当前 release `bcd6dce9…` / source `3d5675033`，两个无caller telemetry
  closure wrapper已删除安装，无pending Capsule。review/7tests/debug/full
  build/签名/hash/进程PASS。六Done保留，dev2基线后重启前确认回合的差异
  已按事件时间归因，不宣称六个逐字不变；无新增abort/input。
  `pm-progress-archive/2026-11-06-closeout/telemetry-wrapper-removal.md`。
- 前一 release `3f8f8349…` / source `8811fbe8c`，preview重复save policy与
  无consumer MCP refresh转发已删除安装，无pending Capsule。
  独立review、150tests/tsc0/Vite/debug/full build/签名/hash/进程/六Done PASS；
  实际scratch编辑保存/顺序root切换通过，scratch与临时tabs清理、面板还原、
  reload console0。Monaco自动化输入失败及覆盖边界均单列。
  `pm-progress-archive/2026-11-06-closeout/preview-mcp-owner-cleanup.md`。
- 前一 release `a743b8e2…` / source `3fd002290`，plugin旧projections和memory
  transport便利入口已删除安装，无pending Capsule。五文件95纯删，
  独立review、47项focused tests/debug/full build/签名/hash/进程/六Done PASS。
  memory测试非stdio E2E，Bazel未跑；空间不足只清理四个own completed staging。
  `pm-progress-archive/2026-11-06-closeout/plugin-memory-dead-api-removal.md`。
- 前一 release `b0a23c87…` / source `2c52f5ee9`，workflow旧构造器及
  infallible Result accessor收口已安装，无pending Capsule。review/service7/
  Node runner+FakeBridge1/debug/full build/签名/hash/进程/六Done均PASS；
  Node用例非live-agent E2E。证据：
  `pm-progress-archive/2026-11-06-closeout/workflow-service-construction.md`。
- 孤立extension副本 `a9467788c` / merge `2fa5e752f` 已完成：两文件101行删除，
  review/examples check/debug build PASS。完整producer证明manifest entries与
  当前d1ad5c10逐项相同，无运行产物差距、无新installed source metadata。
  重启/签名/hash/进程链/六Done验收通过；已知same-release误诊断单列。
  `pm-progress-archive/2026-11-06-closeout/orphan-extension-source-removal.md`。
- 前一 release `d1ad5c10…` / source `ad18d4aa1`，旧tool typed adapter/构造器、
  manual Terminal Reattach IPC已删除并安装，无pending Capsule。
  独立review、103项focused tests、tsc0/Vite/debug/full build及签名/版本/
  进程/hash/六Done保持均PASS。真实Electron临时两空shell创建/选择/终止/
  关闭与reload不复活PASS；tabs0、正常tombstones2、面板还原、console0。
  streaming consumer行为测试未覆盖限制明确，见
  `pm-progress-archive/2026-11-06-closeout/tool-terminal-dead-api-removal.md`。
- 前一 release `c16b3c10…` / source `0b58fe3e3`，未使用ToolOutput preview API
  已删除并安装，无pending Capsule；四文件150行纯删除，review/21项测试/
  debug/full build/签名/hash/进程链及六Done保持PASS。trace fixture限制单列，
  不计绿。证据：`pm-progress-archive/2026-11-06-closeout/tool-output-preview-removal.md`。
- 前一 release `2853d18a…` / source `617bac47d`，shutdown pending-work修复已安装；
  独立review、8项精确回归、debug/full build、签名/hash/进程链PASS，
  六Done完整status与三事件计数不变。证据：
  `pm-progress-archive/2026-11-06-closeout/shutdown-pending-work-delivery.md`。
- 前一 release `34932d7e…` / source `02b58345a`，第三批类型/边界修复已安装，
  无pending Capsule。canonical tsc零诊断、396/396、独立review/full build/签名/
  manifest/进程均PASS。真实Electron DOM拖放：raw保留占位/返回不移除tab，
  concrete返回同Browser ID；临时资源已清理、面板还原，reload provider不变、
  console0、active goal恢复、六Done不变。细节/限制/两次错误标题假设超时：
  `pm-progress-archive/2026-11-06-closeout/code-health-batch-three.md`。
- 前一 release `b9a6a444…` / source `617e5c9bb`，第二批 `29be42a07`、
  `a7c1995da` 已安装，无 pending Capsule。review、routing实际进程三出口、
  core-op四个精确用例、debug/full build、签名/manifest hash/进程、安装态
  workflow与普通工具、console0、active goal以及六Done不变均通过：
  `pm-progress-archive/2026-11-06-closeout/code-health-batch-two.md`。
- 首批清理（前一 release `f0064725…` / source `24552f33a`），前端 `1e92ffe5a`
  与后端 `cb193f991` 均已生效，无 pending Capsule。独立 review、前端
  204/204、MCP 6+3+2、debug/full build、签名、manifest hash、实际进程、
  renderer reload/console0、active goal 恢复及四 Done 不变均有证据：
  `pm-progress-archive/2026-11-06-closeout/code-health-batch-one.md`。
  下列旧版本信息仅是历史证据，当前 release 以上述bcd6dce9为准。

- historical release `sha256:c422957fe5c60738507f8e12e701e4a1f1551272e7ae15e593336f6e764534d7`
- historical manifest source `c999b2ace13a905118573ab2cfd435e5ef4b2288`
- Earlier exec/annotation/catalog installation evidence below is retained from
  the preceding 0614e82f release; all remain included in current34932d7e.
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
- 旧submission-loop缺TurnAborted记录经当前源码复核已陈旧，未实施修复；
  独立pending-work teardown问题已修复交付，见shutdown-pending-work-delivery.md。

## Checkout and Asset Safety

- 本批实现均已提交/merge/安装，三个dev在本轮收尾同步canonical；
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
