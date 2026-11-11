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
  status: installed_effective
  next_action: none; archive with current batch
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
  status: installed_effective
  next_action: none; installed User header hidden/explanation absent and Skills independent730px overflow observed
  validation: fixed review/focused16/tsc/Vite PASS; resource wheel/1000/410/390/End guards included; PM7path committed reviewed bytes match
  commit: dc846d6a8 (Git merged)

- id: R286-config-button-clarity
  owner: /self/ui_design_2
  checkout: no development checkout
  task_type: Config action button visual clarity
  depends_on: R285 copy/header overrides; preserve flat scope/section navigation
  files: .morpheus/design/config-button-clarity/review.html and assets
  status: design_revision
  next_action: user rejected gray-on-gray; white/blue action revision same board under fixed re-review, then user confirmation before CSS
  validation: old PASS superseded by visual revision; new HTML2d35ed21 under review; no live user-client control
  commit: abdd8dbf4 (old design only, not approved)

- id: R287-user-compact-scope
  owner: /self/owner_dev_2
  checkout: ~/.morpheus/source_workspace-dev-2
  task_type: User Compact source scope bugfix
  depends_on: R285 same-owner active tranche
  files: original User workspace read/Compact loader authority workspace.rs
  status: installed_effective
  next_action: none; actual User Compact userFile ~/.morpheus/compact/COMPACT.md observed
  validation: native workspace10/10 plus app-server debug PASS; original stack owner filtered Project/User cwdNone; same/different cwd/remote/profile/relative source tests
  commit: bfe406b6d (Git merged)

- id: R288-native-ui-assessment
  owner: /self/native_ui_assessment (temporary read-only)
  checkout: canonical read-only, no extra worktree
  task_type: GPUI/native client feasibility assessment
  status: completed_readonly
  next_action: none; PM reported recommendation retain Electron and measure hotspots; no native rewrite authorized
  validation: Browser main WebContentsView+DOM preload/CDP; App Annotate main DOM hit/descriptor/geometry needs native rewrite; official GPUI core no verified ready Chromium container; wry platform differences. Temporary researcher closed.
  commit: none

- id: R283-bilingual-i18n
  owner: /self/owner_dev (foundation/global); /self/owner_dev_2 (config/account after current closure); /self/owner_dev_3 (conversation/composer domain); /self/ui_design (unique design owner)
  checkout: three fixed dev checkouts, foundation first then disjoint domains
  branch: pending owner confirmation
  task_type: whole-client English/Simplified Chinese localization
  depends_on: R281 Config parity and R282 footer copy hotspots; language-entry design requires explicit user approval
  files: 170-path clusters ~/.morpheus/round283-evidence/clusters.json; unique design .morpheus/design/bilingual-i18n/review.html
  base_commit: a7aa93e4d
  status: implementing_domains
  next_action: foundation4e11427f3 merged42b147416 after16path reviewed-hash check; three fixed owners actively translating disjoint domains and validating dynamic updates/raw boundaries.
  validation: read-only 170-path inventory and fixed review PASS; final research SHA bfdeda104efddd1cf9dae529ddca69c9f03162adb8e910c1b7051d4740fc59fb. Design fixed review PASS (four states), HTML86d83c66. Future key parity/state preservation/native packaging/installed gates remain.
  commit: design17653be1d; product foundation in progress

## Installed

Complete Capsule420bf127bc42d166b258ad65f36037addb4976b7d65ceb98ff2cf2ab3b7f34cd.
Candidate sourced00747d4e, actual manifest3eb3838a2 (later design-only commit);
only source metadata differs,288 entries/launch/target identical and all hashes/
signature/control/process PASS, payload29357/app-server29364.
Two active i18n owner/reviewer records changed by real work; other six baseline
records equal, including two already absent.

Annotate render-loop/continuous Add and Config User header/copy/independent
scroll/User Compact scope fixes installed. Actual Annotate responsive61frames/
601ms, Escape/console0errors; no Add into user draft (two-batch fixture proof).
Actual User Compact=userFile ~/.morpheus/compact/COMPACT.md, no User thread
header/explanations; Skills list/detail730px each overflowauto confirmed.
No real config writes. Evidence: ~/.morpheus/analysis-artifacts/round284-delivery.
I18n foundation and domain translations are source-only, not this installed build.

## References and constraints

[Delivery history](pm-progress-archive/round280-completed-delivery-progress.md).
[Latest delivery](pm-progress-archive/round281-282-installed.md).
All three fixed dev checkouts actively implement approved i18n domains on
foundation42b147416; do not force-sync active work. Original untracked kept.
DeepSeek remains paused. Daily01:00 Asia/Shanghai cleanup already scheduled;
~/.sia explicitly preserved. No new checkout, duplicate schedule or active goal.
