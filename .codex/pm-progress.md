# PM Progress

## Current Priority

User-created active goal: 持续清理优化，减少冗余防御分支、重复校验与复杂错误处理。
第四十五轮plugin map/environment adapter已merge，10独立tests及相关
checks/debug通过，待完整Capsule；sticky原基线冲突与fixture恢复证据归档。
第四十四轮config测试ownership已merge：副本退休并恢复3项merge执行，
8tests首次PASS、config check/app debug通过，净减136行；纯测试无需Capsule。
第四十二轮config未接线副本与TUI plugin description已merge，生产净减97行；
5独立tests及相关check/debug通过。未编译文件删除无需安装，TUI仅CLI构建验证。
证据见config-orphans-plugin-description归档，无pending桌面交付。
第四十一轮Azure/env/popup已merge，41独立tests及相关checks/debug通过；
Azure backend去重已完整Capsule安装ceb19d1d，无pending桌面交付。
TUI两项仅source/build或check验证，全文证据见azure-env-popup-authorities归档。
duplicate-root ID死投影已完成完整Capsule安装。
Review formatter去重已完成完整Capsule安装。
第三十一轮network pattern已完整Capsule安装；
TUI parser/resume修复已merge并CLI debug验证，Capsule不含独立CLI可执行文件。
第三十八/三十九轮skill interface/dependencies已完整Capsule安装；
11独立tests、app/CLI debug及TUI check通过，生产净减55行。
TUI仅源码集成/CLI debug及check验证，Capsule不含独立CLI安装。
第三十四轮ENOSPC已恢复，容量与原失败日志归档；源码和用户素材保持。
最近两项既有验证盲区已用真实exec dispatch与guardian HTTP400路径恢复，
原严格断言通过；纯测试不重启。完整范围与历史失败分别归档。
审计排除证据持续保留；从真实重复authority/旧路径选择后续有界批次。
第三十轮voiceInput新完整库存NO-GO，其余四线索历史门禁停止；
该历史审计阶段未改产品/运行验证；第三十一轮交付证据另行归档。

DeepSeek is paused by user request. Preserve its saved branch; dev2 is available
for other work. Close non-DeepSeek bugs and recover incomplete design work.
Design review PASS never substitutes for explicit user design approval.

## Installed Runtime Verification

`e1ffd33d3` idle shutdown/goal scheduling and `ebee7b81e` cold listener fixes
remain included in complete signed Capsule ceb19d1d, source 48e1869b8.
Latest restart preserves all six full Completed statuses and task/input/abort
counts exactly. Active /self resumes. Control 548585, Launcher 22263,
payload 37605, app-server 37633, diagnostic field absent.
Latest evidence: `pm-progress-archive/2026-11-06-closeout/azure-env-popup-authorities.md`.
The reproducible same-release supervisor_retry is tracked
separately below. Full evidence, migration history and isolated test limitations:
`pm-progress-archive/2026-11-06-closeout/fixed-writer-verification.md`.

## Active Queue

- id: `plugin-config-reader`
  owner: `owner_dev`
  checkout: source_workspace-dev
  branch: refactor/plugin-config-reader
  task_type: behavior_preserving_code_health
  depends_on: fixed Final PASS then PM Cargo window
  files: plugin-service manager/loader; inline tests
  base_commit: `916751170`
  status: merged_pending_capsule_delivery
  next_action: batch complete Capsule after environment adapter validation
  validation: Final PASS; 5tests/plugin check/app debug PASS; warning target relocation archived
  commit: `075e9a6aa` merged; pending_capsule_delivery

- id: `environment-request-adapter`
  owner: `owner_dev_2`
  checkout: source_workspace-dev-2
  branch: refactor/environment-request-adapter
  task_type: behavior_preserving_code_health
  depends_on: fixed Final PASS then PM Cargo window
  files: request_processors parent, turn processor, thread ops/start; separate sticky fixture
  base_commit: `916751170`
  status: merged_pending_capsule_delivery
  next_action: full Capsule batch with plugin config reader
  validation: complete review; final5tests/app debug PASS; 3fail logs retained and baseline confirmed, fixture home isolated
  commit: `816253ec0` + `25badb092` merged; pending_capsule_delivery

- id: `workspace-plugin-gate-wrapper`
  owner: `owner_dev_3`
  checkout: source_workspace-dev-3
  branch: refactor/workspace-plugin-gate
  task_type: behavior_preserving_code_health
  depends_on: fixed reviewer Final PASS then PM validation window
  files: request_processors parent, catalog/apps/plugins
  base_commit: `29d997e30`
  status: merged_pending_capsule_delivery
  next_action: complete canonical Capsule with preceding two backend cleanups
  validation: Final+format review PASS; 2tests/app debug PASS; baseline fmt and coverage limits archived
  commit: `3c3ba57b3` merged; pending_capsule_delivery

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

duplicate-root ID清理已安装；77项相关聚焦测试、tsc/Vite及完整安装验收通过。
完整suite未重跑、negative max和真实App点击覆盖限制见本批归档。
历史交付详见 archive index，各批次原始证据保留在对应归档。

## Checkout and Asset Safety

- 第三十八/三十九轮已merge并完整Capsule安装；三个dev在本轮收尾同步canonical；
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
