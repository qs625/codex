# PM Progress

## Current Priority

User-created active goal: 持续清理优化，减少冗余防御分支、重复校验与复杂错误处理。
第173–195轮已完成修改均包含于当前实际source，历史证据见archive/index。
第184轮sandbox验证仍受既有V8 artifact404阻塞（改后/exact baseline同失败），
默认Capsule不代表sandbox验证或修复。
当前installed releasebc69e7c2/source7883e7c63（R206完整交付）。
R206 native cold followup与此前R201/R204/R205/R202/R200已安装生效。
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
remain included in complete signed Capsulebc69e7c2, actual source7883e7c63.
Latest restart preserves all six full Completed statuses and task/input/abort
counts exactly, including full rollout hashes/bytes. Active /self resumes.
Control548764, Launcher22263, payload95294, app-server95373.
New-release diagnostic null; old same-release shell issue not repaired.
Candidate/actual source7883e7c63 and manifest fully equal including metadata.
Signature,entrypoint and binary hash PASS. R206 installed-effective.
Latest evidence: `pm-progress-archive/2026-11-06-closeout/round206-installed-delivery.md`.
The reproducible same-release supervisor_retry is tracked
separately below. Full evidence, migration history and isolated test limitations:
`pm-progress-archive/2026-11-06-closeout/fixed-writer-verification.md`.

## Build Cache Capacity

R206 complete Capsule delivery: available disk about31GiB; no clean/hydrate.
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

- id: `round208-turn-context-policy-ownership`
  owner: `owner_dev_2`
  checkout: `source_workspace-dev-2`
  branch: perf/round208-turn-context-policy-ownership
  task_type: ownership_allocation_optimization
  depends_on: actual harness review and R207 Cargo slot release
  files: thread-service/src/turn_context_item.rs private policy projection
  base_commit: `95653dc39`
  status: merged_pending_capsule_delivery
  next_action: complete canonical Capsule with R207, restart and strict installed
    verification; preserve caller snapshots/permissions.
  pending_capsule_delivery: bf4dc52ac Git merged in a80143859
  validation: fixed candidate GO; no custom Drop/guards/await. PM accepts pure
    std policy earlier release on omitted None branch. Full serialized fields,
    legacy omission, Path/Glob/order/depth and empty-entry zero-benefit controls;
    focused projection2/split rollout and appdebug planned after review.
    Actual harness/runner static PASS;12cases×32 full serialized field oracle.
    pgid RSS guard differs from R207 process-tree guard; no RSS benefit claim.
    Attempt1 Python3.9 lacks tomllib, no Cargo/phase; preserved launcher diagnostic.
    Attempt2 Python3.11 Cargo E0599 fixture NetworkAccess::Disabled, no oracle;
    original harness/log/meta retained. Real enum Restricted/Enabled, minimal
    Restricted fix awaits same reviewer then baseline-attempt3; products original.
    Superseding: corrected harness fixed PASS, baseline-attempt3 exit0/1test,
    12×32=384 rows stable (PM independently parsed). Four product line changes
    now under same fixed actual review before after; no permission/schema change.
    Superseding: actual product PASS, same-method after384 full outputs/deltas
    PASS independently parsed by PM; harness removed, projection2/rollout1 PASS,
    appdebug Finished37.02s. Await final sidecar/commit, no extra Rust required.
  pending_sync_from_main: preserve95653 baseline/phase attribution during R208;
    owner commit/acceptance then immediately Git ff after merge.
  commit: `bf4dc52ace56594864e80cfa4caf0fd050019a17` (Git merged)

- id: `round207-marketplace-ownership-audit`
  owner: `owner_dev`
  checkout: `source_workspace-dev`
  branch: perf/round207-marketplace-owned-fields
  task_type: ownership_allocation_optimization
  depends_on: fixed reviewer pre-edit and baseline harness review
  files: plugin-service/src/manager.rs installed Git metadata overlay only
  base_commit: `f86e22bf7`
  status: merged_pending_capsule_delivery
  next_action: batch full Capsule with R208 after its independent acceptance.
  pending_capsule_delivery: R207 owned overlay, ff17bb00c Git merged
  validation: archive screened including performance183 IO/freshness NO-GO,
    round99 error projections and retired configured reader075e9a6aa.
    Keep both manifest reads, diagnostics, firstwinner/restriction order,
    Some-empty precedence; complete output/errors oracle, focused live tests
    and app debug after review. No new DTO/cache or IO/snapshot optimization.
    Planned8cases×32 plus semantic controls; parser maps empty version to None.
    IO order/count preservation is static diff evidence, not syscall measurement.
    Baseline preflight hashes captured before run; actual harness hash
    76c4c287321a4941b0c28394de50e7bbd9bc2725806fead0961cb0f9bdbefa21.
    Raw evidence /tmp/round207-dev1-evidence; no product changes before baseline.
    Actual8×32/side and full outcomes PASS, PM independently checked256 deltas;
    nonempty field saves1allocation/len bytes, empty controls unchanged.
    Marketplace7/appdebug PASS; Cargo slot released. Full evidence in
    round207-marketplace-owned-fields archive; no online/RSS/latency claim.
  commit: `ff17bb00c15773496956438301477048508d648a` (Git merged)

- id: `round203-request-cache-hit-rate-design`
  owner: `ui_design`
  checkout: none
  branch: canonical design assets
  task_type: ui_design
  depends_on: captured Morpheus/dsh baseline, recovered fixed design reviewer
  files: `.morpheus/design/request-cache-hit-rate/review.html`, `assets/`
  base_commit: `d8283235c`
  status: reviewer_pass_corrected_b_load_closeout
  next_action: user rejected right-panel placement; redesign composer with dsh
    reference and integrated cache entry in same unique board. Fresh fixed
    reviewer PASS then explicit user approval required; no product dispatch.
  validation: actual installed baseline captured; dsh5788 authenticated, default
    DeepSeek-V4.1-Flash confirmed, no live request. Historical GLM session's real
    composer5% and token/turn dialogs captured. Credentials safely merged0600,
    existing entries retained, runtime external to read-only reference source.
    Both prior reviewer paths unrecoverable through tools; unique native fixed
    ui_design/reviewer_composer now reviews new16-state composer, old right-panel
    PASS invalid for revision. Ordinary browser/static PASS; installed host gates
    completed on a0927f46/source09d122c84 before restart, including canonical
    link/B/ZoomableImage toolbar/Escape and loaded/no overflow/no fallback.
    Original baseline remains a51d77ed; same fixed reviewer corrected B PASS,
    only designer static/load closeout and final authoritative commit remain.
    Usage presence/request ownership absent from current typed facts; unknown
    cannot become0 or be reconstructed from totals. No UI implementation.
  commit: `996be0485`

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
