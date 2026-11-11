# PM Progress

## Active

- id: R295-provider-config-integration
  owner: /self/ui_design (unique design owner)
  checkout: no development checkout
  branch: none
  task_type: Provider inline editing/models/auth and Account within Config
  depends_on: explicit user confirmation; existing R293/R294 preserved
  files: .morpheus/design/provider-config-integration/review.html and assets
  base_commit: current merged Config
  status: design_complete_awaiting_user_approval
  next_action: user confirmation including advanced same-ID safe-field typed patch, then implementation
  validation: fixed reviewer final PASS; HTML8677dab5/assetsfb9de028;12states/18PNG/28markers static checks PASS; no product or installed claim, reference gaps disclosed
  commit: f77723d14 (design only)

- id: R286-config-button-clarity
  owner: /self/ui_design_2
  checkout: no development checkout
  branch: none
  task_type: Config action visual clarity
  depends_on: user confirmation; preserve flat navigation
  files: .morpheus/design/config-button-clarity/review.html and assets
  base_commit: R281 Config baseline
  status: design_complete_awaiting_user_approval
  next_action: user confirmation before CSS implementation
  validation: rejected gray scheme replaced by white/blue; fixed review PASS; no live user-client control
  commit: 3eb3838a2 (design only)

- id: R297-memory-understanding-size
  owner: /self/owner_dev
  checkout: fixed dev1
  branch: existing owner branch
  task_type: pure documentation maintenance
  depends_on: user memory skill limits and R283–296 installed evidence
  files: memory/project-understanding.md; historical archive and index
  base_commit: 459adfb81
  status: implementing
  next_action: preserve current constraints/evidence while reducing understanding to<=300lines; archive detail; fixed read-only review and commit
  validation: pending; no product/build changes
  commit: none

## Installed

Complete Capsule `3f178439cd2696cb8e69c5b964272d32c4653543fd2421e028bb07e23d405ae8`,
source `459adfb812b484562d9597ad36d2f70c26a384cf`, built with adopted fork Cargo.
Manifest exact288entries/signature/control/process PASS, payload89296/app-server89307.
R283 desktop bilingual, R290 resources, R292 build entrypoints, R293/R294 User
defaults/model select and R296 all-unsent Annotate boxes installed.
Live locale switch preserved textarea identity/value, Config corrections confirmed,
Annotate active/Escape and console0errors verified; no real config write or user
draft Add. Continuous two-Add behavior remains isolated regression evidence.
31 historical record snapshots unchanged. Evidence:
`~/.morpheus/analysis-artifacts/round296-delivery/`.

Cargo trial active: fixedv0.102.0-9 persistent wrapper, shared project entity in main
`target/`, compatible cache symlink; shared-deps stays user cache. No auto-upgrade or
new schedule. Rollback/limitations: `scripts/cargo-trial.md`.

## References and constraints

[Latest delivery and Cargo experiment](pm-progress-archive/round283-296-installed.md).
[Earlier delivery](pm-progress-archive/round281-282-installed.md).
[Prior corrections](pm-progress-archive/round284-288-closed.md).

Dev1 active only R297 docs; dev2/dev3 idle and synchronized459adfb81. Preserve
original untracked and stash backups. No forced synchronization of active work.
Three fixed development checkouts only. DeepSeek paused. Existing daily01:00
Asia/Shanghai cleanup retained, `~/.sia` preserved. No active goal.
