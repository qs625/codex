# PM Progress

## Active

- id: R284-app-annotate-freeze
  owner: /self/owner_dev
  checkout: ~/.morpheus/source_workspace-dev
  branch: owner confirming after clean FF to c6094a00f
  task_type: intermittent renderer hang bugfix
  depends_on: installed9b1ee169; R283 implementation remains unapproved
  files: lib/markdown.tsx stable renderer identity; AppAnnotation/controller and focused harness
  base_commit: c6094a00f
  status: pending_capsule_delivery
  next_action: batch full Capsule with Config corrections; installed response/continuous-add acceptance
  validation: fixed review PASS; annotation2/Markdown12/Config1/tsc/Vite PASS; PM4 reviewed path hashes match commit. Baseline hit101 callbacks within300ms; fixed40-block Markdown idle0 at300/600ms. No live user-client mutation.
  commit: 4bbd503b5 (Git merged)

- id: R285-user-config-no-thread-header
  owner: /self/owner_dev_2
  checkout: ~/.morpheus/source_workspace-dev-2
  branch: owner verifying
  task_type: user-corrected Config scope presentation and concise resource copy
  depends_on: installed R281; no shared Markdown edits
  files: ConfigWorkspace.tsx/ConfigResources.tsx/css and focused regression
  base_commit: 9e1fe68c5
  status: implementing
  next_action: hide User thread header; all Config pages concise copy/source paths; independent source-list/content scroll in Skills/Instructions; retain errors/decisions/authority
  validation: pending fixed review/focused/tsc/Vite; batch Capsule with R284
  commit: none

- id: R286-config-button-clarity
  owner: /self/ui_design_2
  checkout: no development checkout
  task_type: Config action button visual clarity
  depends_on: R285 copy/header overrides; preserve flat scope/section navigation
  files: .morpheus/design/config-button-clarity/review.html and assets
  status: designing
  next_action: fixed-reviewed small button-state storyboard then explicit user approval before product CSS
  validation: pending; no live user-client control
  commit: none

- id: R287-user-compact-scope
  owner: /self/owner_dev_2
  checkout: ~/.morpheus/source_workspace-dev-2
  task_type: User Compact source scope bugfix
  depends_on: R285 same-owner active tranche
  files: original User workspace read/Compact loader authority workspace.rs
  status: implementing
  next_action: User Compact uses original config stack filtered Project and cwd=None; Thread original resolver unchanged. No user source -> Missing, absolute User override retained.
  validation: User/thread/no user file/explicit user override/remote scope regression; native debug if backend touched
  commit: none

- id: R283-bilingual-i18n
  owner: /self/owner_dev (read-only audit); /self/ui_design (unique design owner)
  checkout: ~/.morpheus/source_workspace-dev (audit only)
  branch: pending owner confirmation
  task_type: whole-client English/Simplified Chinese localization
  depends_on: R281 Config parity and R282 footer copy hotspots; language-entry design requires explicit user approval
  files: 170-path clusters ~/.morpheus/round283-evidence/clusters.json; unique design .morpheus/design/bilingual-i18n/review.html
  base_commit: a7aa93e4d
  status: design_complete_awaiting_user_approval
  next_action: user approval of bilingual-i18n/review.html before foundation/domain implementation
  validation: read-only 170-path inventory and fixed review PASS; final research SHA bfdeda104efddd1cf9dae529ddca69c9f03162adb8e910c1b7051d4740fc59fb. Design fixed review PASS (four states), HTML86d83c66. Future key parity/state preservation/native packaging/installed gates remain.
  commit: design 17653be1d; no product implementation

## Installed

Complete Capsule9b1ee169d92e782e4c960cf78fc8ebe8359598a0b375b6921e85fbf030e48814,
source1b1801ef7e5c156aba341efb1a19740e6c3d8848.
Full manifest/288 entry hashes/signature/control PASS; payload18650.
Six present baseline thread IDs unchanged; two obsolete IDs were already absent.

Config parity and footer simplified product copy installed. Actual Config
pane783/no overflow, compact Defaults167.5px/Provider first screen/footer47.5px;
Skills selected source same-page Markdown loaded. User layout changed during
acceptance: detached, no user config write or layout restoration claim.
CAS/dirty/narrow fixture and fixed review PASS; not full installed E2E.
Footer live popup not repeated; full Capsule bytes integrity verified.
Evidence: ~/.morpheus/analysis-artifacts/round281-delivery/verification.json.

## References and constraints

[Delivery history](pm-progress-archive/round280-completed-delivery-progress.md).
[Latest delivery](pm-progress-archive/round281-282-installed.md).
All three fixed dev checkouts idle and synchronized, original untracked kept.
DeepSeek remains paused. Daily01:00 Asia/Shanghai cleanup already scheduled;
~/.sia explicitly preserved. No new checkout, duplicate schedule or active goal.
