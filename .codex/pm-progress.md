# PM Progress

## Current Priority

User-created active goal: 持续清理优化，减少冗余防御分支、重复校验与复杂错误处理。
第173–195轮已完成修改均包含于当前实际source，历史证据见archive/index。
第184轮sandbox验证仍受既有V8 artifact404阻塞（改后/exact baseline同失败），
默认Capsule不代表sandbox验证或修复。
当前installed release0552ced3/source98675bfdb（R251完整交付）。
R251几何修复及此前R248/R249已生效，GPT动作仍受AX权限阻断。
第190轮曾内容等价且旧source未更新，历史证据归档保留。
旧same-release supervisor_retry保留独立shell门禁，未修；
本次新release诊断null不代表修复该旧问题。
限定NO-GO排除证据已归档，保真实解析、阻断、事件与恢复边界。
既往完成项、失败原始记录与覆盖限制已归档，见archive/index.md。
继续以真实caller/测试接线选择有界闭包，不复活已退休authority。

DeepSeek is paused by user request. Preserve its saved branch; dev2 is available
for other work. Close non-DeepSeek bugs and recover incomplete design work.
Design review PASS never substitutes for explicit user design approval.

## Installed Runtime Verification

`e1ffd33d3` idle shutdown/goal scheduling and `ebee7b81e` cold listener fixes
remain included in complete signed Capsule0552ced3, actual source98675bfdb.
Latest restart preserves all six full Completed statuses and task/input/abort
counts exactly, including full rollout hashes/bytes. Active /self resumes.
Control548803, Launcher22263, payload50254, app-server50264.
New-release diagnostic null; old same-release shell issue not repaired.
Candidate source47e0726e9 / actual source98675bfdb; metadata differs,
non-metadata manifest fully equal, not full manifest equality.
Signature,entrypoint and binary hash PASS. R251 installed-effective.
Latest raw verification: `/tmp/morpheus-round251-verification.json`.
The reproducible same-release supervisor_retry is tracked
separately below. Full evidence, migration history and isolated test limitations:
`pm-progress-archive/2026-11-06-closeout/fixed-writer-verification.md`.

## Build Cache Capacity

User-requested disk cleanup after R250: available17→108GiB (about91GiB freed).
Explicit cargo clean --manifest-path <dev>/codex-rs/Cargo.toml --target-dir
<dev>/codex-rs/target completed for all three idle fixed dev checkouts.
Cargo reported18.2/32.9/49.2GiB removed; physical free-space change differs
from summed artifact sizes. All three full Git statuses unchanged, including
dev1's two untracked paths. Canonical target34G, evidence and installed/rollback
Capsules retained. Dev targets now absent; future builds cold unless separately
authorized/justified hydration. Raw before statuses /tmp/morpheus-disk-clean-before.json.
User additionally requested canonical cleanup: explicit cargo clean on canonical
codex-rs/target removed124449 files/35.9GiB reported; free108→141GiB.
Canonical full Git status byte-equal before/after; no Cargo/rustc was running.
Canonical target now absent too; all four checkouts need cold future builds.
Installed/current/rollback Capsules and raw evidence retained, no restart.
Earlier measurements below are historical, not current capacity.

Latest Round174 dev2 debug target about24GiB, available disk about77GiB;
actual measurements reused native crate target, no hydration.
Round176 dev3 reused debug23G and required tests grew artifacts; free76→70GiB,
no hydration/clean. These are timestamped observations, not current quotas.

Round97 user-prioritized disk cleanup completed,available about144GiB.
All three idle dev Cargo targets cleaned with explicit target-dir; source and
historical assets preserved,canonical target and installed/rollback/candidate
Capsules untouched. Dev2 rebuilt debug cold for round98; dev3 rebuilt native
debug0 check/app target in round139, grew to ~7.47GiB after round151.
Dev1 rebuilt native debug0/testdebug0 in round143, grew to ~9.63GiB in round160;
round135 temporary measurement target/evidence retained separately.
Git ff does not restore caches.
Hydrate only for a concrete build task,per build skill,with both codex-rs paths.
Evidence: archive round97-disk-and-candidate.md.

## Active Queue

- id: `round254-file-and-layout-delivery`
  owner: `owner_main` build/install
  checkout: canonical for complete producer only
  branch: main
  task_type: complete_capsule_delivery
  depends_on: File mergea3bac2d61, R253 mergeaee15eb45, usage2a merge261b6a57a
  files: installedArtifactUpdate.cjs full producer; no source edits
  base_commit: `aee15eb4545d2e457d31f237527caaa09e8db8fc`
  status: pm_complete_capsule_build
  next_action: user explicitly reserves Capsule build/install/restart to PM.
    Prior owner build never started; PM runs canonical producer then validates
    installed identity and native File/layout checks. Include source presence
    facts only; epoch/coverage/final R203 UI still not implemented.
  validation: preserve old baseline test failure limitations; no new skill,
    hydrate or debug artifact substitute. Not R203 full completion.
  commit: none

- id: `round253-composer-overflow`
  owner: `owner_dev_2`
  checkout: `source_workspace-dev-2`
  branch: `fix/round253-supported-window-layout`
  task_type: existing_ui_bugfix
  depends_on: user misalignment report, real installed DOM evidence
  files: existing pane/composer layout CSS/components to identify
  base_commit: `2427d7486`
  status: merged_pending_capsule_delivery
  next_action: installed native width/content/pane acceptance after R254 build.
  validation: real viewport/DPR/zoom/thread/pane identity bound before/after;
    stop invalid pairs on drift, restore only owned changes. No build/Cargo/
    hydrate. Initial browser attempt CLI0/gate1, no mutation or coverage.
    Old CSS1280 candidate precisely retired; final native min1400/body1400.
    Syntax0/new declaration PASS; old selector FAIL exactbase same assertion.
    Full two-test pass false. PM verified47 evidence files/source/exactpatch.
  commit: owner01c0fb359 / mergeaee15eb45

- id: `round252-unified-code-cell-events`
  owner: `owner_dev_3`
  checkout: `source_workspace-dev-3`
  branch: `feature/unified-exec-cell-events`
  task_type: runtime_api_migration
  depends_on: user request retire wait tool in favor of poll_event, fixed review
  files: code-mode-api/runtime, tool-service exec/wait, pending-event owner/tests
  base_commit: `9269fc0ae`
  status: owner_independent_development
  next_action: user requests continuation; dev3 owns complete wait→poll_event
    migration including proven execution ownership and bounded output. Prior
    design blockers must close, not mere tool hiding; coordinate R203 files.
    PM explicitly authorizes narrow scheduler continuation execution owner,
    preserving cross-turn capability rather than blanket idle/other-turn Abort.
    Immutable original permission/capability ceiling remains; no background grant.
    Bounded private notification permit may live through commit, with proven
    shutdown/drain/join release ordering and bounded terminal reservations.
  validation: owner autonomous fixed review/tests/build/commit, completion
    notification to PM. Preserve cross-turn authority/cancel/join/replay and
    multimodal results; no routine PM slots. Capsule only PM.
  commit: none

- id: `round251-computer-use-geometry`
  owner: `owner_dev_3`
  checkout: `source_workspace-dev-3`
  branch: `fix/round251-window-server-geometry`
  task_type: bugfix
  depends_on: user live inventory/start failure, fixed independent review
  files: electron/computerUseMacNative.swift target geometry binding/tests
  base_commit: `8ca54b0ac`
  status: installed_geometry_fixed_action_permission_blocked
  next_action: user enables runtime Accessibility permission, then PM retries
    GPT new conversation/你好 using start/act direct observations.
  validation: two live start failures, AXfalse/screen granted; no chat sent.
    One authorized fresh live recheck reproduces failure; exact guard unproven.
    Start/act already return observation in source; verify live without extra
    observe calls after repair. Diagnosis fixed GO; actual diff review then PM
    validation slot granted; no Cargo/hydrate or user-app owner actions.
    Attempt1 three PASS/HTTP test-contract FAIL; fixed test increment then
    attempt2 HTTP1 PASS/0skip, actual AXfalse/rawscope/no-retry/4geometry coverage.
  reviewed_sha: Swift c17059ddbea7be3be6e4d86b2fe2fd1a1c77fea1c0d517ec52e52ac73f3a6321,
    tests 57325eeee13e453e0cd638b8b55ba2eb79bea24a969e6b4bb838687413c54b1d
  installed: release0552ced3, actual source98675bfdb vs candidate47e0726e9;
    manifest non-metadata equal, signature/hash/process/sixDone snapshots PASS.
    Live GPT start succeeds; act blocked/dispatch none/AXfalse; scope stopped,
    no new conversation or message. Not user-operation E2E complete.
  commit: ownerd8cc22dcf, merged28886a66

- id: `round203-request-cache-hit-rate-design`
  owner: `owner_dev`; design authority `ui_design`
  checkout: `source_workspace-dev`
  branch: `feature/r203-composer-usage-files`
  task_type: approved_full_stack_feature
  depends_on: captured Morpheus/dsh baseline, recovered fixed design reviewer
  files: `.morpheus/design/request-cache-hit-rate/review.html`, `assets/`
  base_commit: `d8283235c`
  status: tranche2a_merged_epoch_implementation
  next_action: user explicitly approved final design with “可以”.
    Tranche1 typed boundary fixed GO, exact12–13 source files plus tests approved.
    File20files fixed final PASS,128 distincttests/typecheck/Vite through three
    preserved attempts; PM checked31 evidence files and20 committed blobs.
    Source presence2a merged261b6a57a after fixed review/17distincttests/debug;
    original decoder-first best-effort source extraction preserves provider
    errors. Owner independently continues2b epoch/coverage and final UI.
  implementation_scope: File native picker, real snapshot bytes at send,
    UTF8 text through existing UserInput Text and existing images through Image;
    text1MiB/file and4MiB/batch, atomic failure preserves draft/no truncation.
    No generic Rust File/path authority/preflight states. Usage exact source/
    retry/epoch facts reviewed per unit; no parallel statistics ledger.
  validation: same fixed reviewer_composer final graphic/contract and validation
    text PASS; Chrome390/640/1024/1440 image/keyboard/focus/contain PASS.
    Installed0552 new visible link→A→real ZoomableImage toolbar→Close/focus PASS.
    PM verified final HTML SHA63b0d2c43792500abe830362404c349e9856085908c006e082215c38ec56f071,
    26img/20 unique assets and every asset hash. Evidence correction: no per-call
    raw JSON archive; actual thread tool returns, two .playwright-cli snapshots
    and /tmp/r203-final-host-toolbar.png. Invalid placeholder call id withdrawn.
    File payload/usage presence+compact epoch need backend authority; minimum
    full layout width remains measured implementation requirement, not560px.
    User design approval recorded; do not reinterpret as wait/cell redesign.
  commit: `fffd4ed347e43e34e7a8eca7a515f45410926aec`
  implementation_commit: File owner1debcc233 / mergea3bac2d61
  usage2a_commit: owner0516d02f5 / merge261b6a57a
  pending_capsule_delivery: File/sourcepresence not in installed0552/source98675bfdb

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
  validation: latest same-release full rebuild/restart repeats at
    2026-11-08T05:28:45.747Z, supervisor_retry/exit-status-0.
    Control548746/payload72261/app-server72270; six Done snapshots unchanged,
    active /self automatically resumed. Evidence round190 delivery archive;
    original root-cause/repeats remain in fixed-writer-verification archive.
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

- 第111轮安装前全部dev已同步`5867ba2fb`并idle；
  收尾纯文档提交后仅Git快进，无未归档产品改动。
- dev1 round143 native debug0 cache约5.71GiB；Git同步不恢复或复制缓存。
- dev retains unique untracked `annotation-input-inspect` historical proposal
  plus generated images. Current N–R covers its bounded Inspector contract;
  wider chronology/DTO/drawer proposal is historical, not approved scope.
  Preserve originals; do not delete as duplicates.
- dev1第98轮收口复核：两exact目录无main tracked替代或Git提交来源，
  不虚构作者；10文件同步前后SHA256 inventory相等，tracked clean。
- canonical other untracked design/generated assets remain owned user material;
  invalid CLI reference candidates are not valid official App references.
- 历史ENOSPC回收证据见archive；最新容量以Build Cache Capacity与第98轮
  记录为准，当前/回滚/Seed仍保留。

## Archive

Full pre-delivery evidence and older retained debt:
`.codex/pm-progress-archive/2026-11-06-closeout/pre-delivery.md`.
Earlier archives remain under `.codex/pm-progress-archive/`.
