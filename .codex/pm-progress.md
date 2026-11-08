# PM Progress

## Current Priority

User-created active goal: 持续清理优化，减少冗余防御分支、重复校验与复杂错误处理。
第173/174轮analytics无用指纹计算及整config clone已退休并安装交付。
第176轮exec-server私有process facade及严格重复测试已退休并交付。
第177轮analytics认证头改用既有API adapter，concrete依赖边已退休并交付。
第181轮realtime无consumer的tokio-util[rt]依赖边已退休并安装交付。
第182轮tool-service-api无consumer的serde直接依赖已退休并安装交付。
第183轮tool-service-api无consumer的connectors-api/string两依赖已退休并交付。
第184轮code-mode无consumer的serde依赖已退休并完成默认Capsule交付；
sandbox验证受既有V8 artifact404阻塞（改后/exact baseline同失败），未修。
第185轮command-service-api三条无consumer直接依赖已退休并安装交付。
第186轮approval-service无consumer的command-service-api依赖已退休并安装交付。
第187轮skill-service-api无consumer的serde直接请求已退休并安装交付。
当前installed releasedf0e6da5/sourcef03ef12f1（R187）。
第190轮完整构建/重启已将188/189收口为installed-content-equivalent；
候选sourcec1f7f2539，实际manifest仍sourcef03ef12f1，metadata外相等。
第191/192轮未消费测试断言/压缩直接依赖已合并，低风险待批量交付，尚未安装等价。
旧same-release supervisor_retry本次复现，保留独立shell门禁，未修。
限定NO-GO排除证据已归档，保真实解析、阻断、事件与恢复边界。
既往完成项、失败原始记录与覆盖限制已归档，见archive/index.md。
继续以真实caller/测试接线选择有界闭包，不复活已退休authority。

DeepSeek is paused by user request. Preserve its saved branch; dev2 is available
for other work. Close non-DeepSeek bugs and recover incomplete design work.
Design review PASS never substitutes for explicit user design approval.

## Installed Runtime Verification

`e1ffd33d3` idle shutdown/goal scheduling and `ebee7b81e` cold listener fixes
remain included in complete signed Capsuledf0e6da5, actual sourcef03ef12f1.
Latest restart preserves all six full Completed statuses and task/input/abort
counts exactly, including full rollout hashes/bytes. Active /self resumes.
Control548746, Launcher22263, payload72261, app-server72270.
Same-release supervisor_retry/exit0 repeated; old shell issue not repaired.
Candidate sourcec1f7f2539 versus actual sourcef03ef12f1: metadata-only difference.
Signature,entrypoint and binary hash PASS. R188/189 installed-content-equivalent.
Latest evidence: `pm-progress-archive/2026-11-06-closeout/round190-dev-batch-delivery.md`.
The reproducible same-release supervisor_retry is tracked
separately below. Full evidence, migration history and isolated test limitations:
`pm-progress-archive/2026-11-06-closeout/fixed-writer-verification.md`.

## Build Cache Capacity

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

- id: `round192-transport-compression-dependency`
  owner: `owner_dev_3`
  checkout: `source_workspace-dev-3`
  branch: refactor/round192-transport-compression-dependency
  task_type: dependency_ownership_audit
  depends_on: round191 merged
  files: codex-rs/transport-client/Cargo.toml, codex-rs/Cargo.lock
  base_commit: `9e5a8ef73`
  status: merged_pending_capsule_delivery
  next_action: batch with R191 in next complete canonical delivery; installed
    actual sourcef03ef12f1/R190 candidatec1f7f2539 exclude both graphs.
  validation: actual/final PASS; lower7/concrete3 tests/alltargets/appdebug exit0,
    concrete16 filtered and CA10 compiled only. Candidate GO only for concrete;
    R79 lower compression/API/dependencies NO-GO retained. Mandatory lower
    body-compression still requests same zstd version/default features.
  commit: `8aa0b592486d78f9cb1ebfd6a05b179879ba0312` (Git merged)

- id: `round191-unused-test-assertion-requests`
  owner: `owner_dev_3`
  checkout: `source_workspace-dev-3`
  branch: refactor/round191-unused-test-assertions
  task_type: dependency_ownership_audit
  depends_on: round190 delivery closed
  files: memory-service-api/agent-roles/tool-service-api Cargo.toml, Cargo.lock
  base_commit: `d95223f08`
  status: merged_pending_capsule_delivery
  next_action: batch low-risk dev cleanup in next complete canonical delivery;
    actual sourcef03ef12f1/R190 candidatec1f7f2539 exclude this graph.
  validation: per-edge history/root/macro GO, actual review before 3/17/2 tests,
    three alltargets checks and app debug exit0, then final commit PASS.
    PM accepts unused default std request narrowing; all tests/std macros stay.
  commit: `5f628a6f8e4b280690465507f870f367eb4ebcc3` (Git merged)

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
