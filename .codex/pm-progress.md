# PM Progress

## Current Priority

User-created active goal: 持续清理优化，减少冗余防御分支、重复校验与复杂错误处理。
第96轮tool-types未消费string直接依赖退休，第97轮完整Capsule已安装生效。
第97轮按用户先清磁盘要求清空三个idle dev可再生Cargo target，约11→144GiB。
第97轮release7dfb5866已激活，实际source7f70a4f8b，候选sourceba0a07e86仅metadata不同。
第98轮memory未消费features直接依赖已merge，pending_capsule_delivery；无在途restart。
限定NO-GO排除证据已归档，保真实解析、阻断、事件与恢复边界。
既往完成项、失败原始记录与覆盖限制已归档，见archive/index.md。
继续以真实caller/测试接线选择有界闭包，不复活已退休authority。

DeepSeek is paused by user request. Preserve its saved branch; dev2 is available
for other work. Close non-DeepSeek bugs and recover incomplete design work.
Design review PASS never substitutes for explicit user design approval.

## Installed Runtime Verification

`e1ffd33d3` idle shutdown/goal scheduling and `ebee7b81e` cold listener fixes
remain included in complete signed Capsule 7dfb5866, actual source 7f70a4f8b.
Latest restart preserves all six full Completed statuses and task/input/abort
counts exactly. Active /self resumes. Control 548644, Launcher 22263,
payload 59238, app-server 59246. New-release switch has no lastDiagnostic.
Candidate/actual manifest differ only source metadata; content/launch equal.
Signature,entrypoint and binary hash PASS. Round96 cleanup is installed-effective.
Latest evidence: `pm-progress-archive/2026-11-06-closeout/round97-disk-and-candidate.md`.
The reproducible same-release supervisor_retry is tracked
separately below. Full evidence, migration history and isolated test limitations:
`pm-progress-archive/2026-11-06-closeout/fixed-writer-verification.md`.

## Build Cache Capacity

Round97 user-prioritized disk cleanup completed,available about144GiB.
All three idle dev Cargo targets cleaned with explicit target-dir; source and
historical assets preserved,canonical target and installed/rollback/candidate
Capsules untouched. Dev2 is rebuilding debug cold for round98; dev1/dev3 remain
empty. Git ff does not restore caches.
Hydrate only for a concrete build task,per build skill,with both codex-rs paths.
Evidence: archive round97-disk-and-candidate.md.

## Active Queue

- id: `round99-error-boundary-discovery`
  owner: `owner_dev_3`
  checkout: `source_workspace-dev-3`
  branch: fixed dev3 branch; read-only
  task_type: bounded_read_only_discovery
  depends_on: none; round98 merged
  files: concrete service error adapters; exact closure to be proposed
  base_commit: `c1adb85b1`
  status: auditing
  next_action: history gate each candidate, propose at most one new bounded
    responsibility reduction; no edits/Rust/cache operations.
  validation: complete history/exclusions check before caller-complete audit;
    fixed independent reviewer required before implementation decision.
  commit: none

- id: `round98-memory-features-dependency`
  owner: `owner_dev_2`
  checkout: `source_workspace-dev-2`
  branch: current fixed dev2 branch
  task_type: bounded_dependency_cleanup
  depends_on: none
  files: memory-service codex-features manifest/lock edge and exact targets
  base_commit: `70ffbb5e5`
  status: pending_capsule_delivery
  next_action: batch with next low-risk tranche for complete canonical Capsule.
  validation: exact two-line actual diff Final PASS before Rust; cargo-cow has
    no profile selector and clones whole target, so PM selected cold debug build.
    Owner/reviewer audit GO; mandatory API paths retain features supply.
    No memory startup/feature sampling/lease/retry/recovery source changes.
    Cold lib locked check and app debug locked build exit0; no tests run.
    Evidence: archive/2026-11-06-closeout/round98-memory-features-dependency.md.
  commit: `d12b9ecd3987ed814bdc0bb150a63d28100b6cc1` (Git merged)
  pending_capsule_delivery: true; installed source remains `7f70a4f8b`.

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
    2026-11-07T10:28:31.103Z, supervisor_retry/exit-status-0.
    Control548611/payload2541/app-server2549; six full Done snapshots unchanged,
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

- 第四十五/四十六轮已merge并完整Capsule安装；三个dev已同步de551a2f4；
  没有新的未归档产品改动。unique untracked assets 全部保留。
- dev1 debug cache已清；后续构建前独立评估hydrate，Git同步不恢复缓存。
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
