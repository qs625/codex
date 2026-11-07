# PM Progress

## Current Priority

User-created active goal: 持续清理优化，减少冗余防御分支、重复校验与复杂错误处理。
第138/139轮两条冗余直接依赖已由第140轮完整桌面Capsule安装生效。
当前releaseb72900bb，实际/候选sourcef4b9f19a5；无待交付产品提交。
已知同release supervisor_retry保留独立门禁，本次新release无该诊断。
限定NO-GO排除证据已归档，保真实解析、阻断、事件与恢复边界。
既往完成项、失败原始记录与覆盖限制已归档，见archive/index.md。
继续以真实caller/测试接线选择有界闭包，不复活已退休authority。

DeepSeek is paused by user request. Preserve its saved branch; dev2 is available
for other work. Close non-DeepSeek bugs and recover incomplete design work.
Design review PASS never substitutes for explicit user design approval.

## Installed Runtime Verification

`e1ffd33d3` idle shutdown/goal scheduling and `ebee7b81e` cold listener fixes
remain included in complete signed Capsuleb72900bb, actual sourcef4b9f19a5.
Latest restart preserves all six full Completed statuses and task/input/abort
counts exactly. Active /self resumes. Control548688, Launcher22263,
payload54245, app-server54253. No lastDiagnostic in this new-release activation.
Candidate/actual manifest equal including source.
Signature,entrypoint and binary hash PASS. Round138/139 desktop installed-effective.
Latest evidence: `pm-progress-archive/2026-11-06-closeout/round140-capsule-delivery.md`.
The reproducible same-release supervisor_retry is tracked
separately below. Full evidence, migration history and isolated test limitations:
`pm-progress-archive/2026-11-06-closeout/fixed-writer-verification.md`.

## Build Cache Capacity

Round97 user-prioritized disk cleanup completed,available about144GiB.
All three idle dev Cargo targets cleaned with explicit target-dir; source and
historical assets preserved,canonical target and installed/rollback/candidate
Capsules untouched. Dev2 rebuilt debug cold for round98; dev3 rebuilt native
debug0 check/app target in round139 (~4.65GiB), now grows for round142 tests.
Dev1 rebuilt native debug0/testdebug0 in round143 (~5.71GiB);
round135 temporary measurement target/evidence retained separately.
Git ff does not restore caches.
Hydrate only for a concrete build task,per build skill,with both codex-rs paths.
Evidence: archive round97-disk-and-candidate.md.

## Active Queue

- id: `round144-observed-display-regression-diagnosis`
  owner: `owner_dev_2`
  checkout: `source_workspace-dev-2`
  branch: current branch, read-only diagnosis
  task_type: regression_failure_investigation
  depends_on: round142 baseline evidence
  files: thread-service two command display fixtures and manager/session lifetime
  base_commit: `72d1f7cbf`
  status: auditing
  next_action: independently prove each baseline failure's owner/drop chain,
    fixture versus product defect and minimal correct repair layer.
  validation: read-only, no Cargo or source changes authorized; fixed reviewer
    challenges diagnosis. No sleeps, weakened assertions or ignored errors.
  commit: none

- id: `round142-backend-projection-discovery`
  owner: `owner_dev_3`
  checkout: `source_workspace-dev-3`
  branch: chore/round142-observed-item-id
  task_type: bounded_behavior_preserving_refactor
  depends_on: round140 installed
  files: thread-service session/events_history.rs, session/mod.rs,
    session_capability.rs, session/tests/context_and_history.rs
  base_commit: `182d59bea`
  status: baseline_failure_investigation
  next_action: preserve full four-file diff and hashes, temporarily restore exact
    base files for one failed regression rerun, then restore and reviewer-verify.
  validation: owner/reviewer candidate GO and PM source inspection.
    Preserve eight variants, optional/empty IDs, Unknown operation, other
    variants excluded, registration/consumption ordering and locks.
    Direct table and three consumed-time regressions plus locked app debug.
    Actual review PASS; initial test compile E0599 fixed with incremental review.
    Retry direct table 1 passed; deferred-command test 1 failed with
    thread manager dropped. Remaining tests/build not yet run.
    Deferred and leftover baseline reruns reproduce their respective errors;
    baseline pending-event/Unknown each pass. Changed final validation pending.
    dev3 pending_sync_from_main while this isolated task is active.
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
  validation: latest same-release full rebuild/restart repeats at
    2026-11-07T15:57:41.277Z, supervisor_retry/exit-status-0.
    Control548655/payload78796/app-server78804; six Done snapshots unchanged,
    active /self automatically resumed. Evidence round67 API archive;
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
