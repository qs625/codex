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
  status: pending_capsule_delivery
  next_action: combined integration check then full Capsule with R284/R287
  validation: fixed review/focused16/tsc/Vite PASS; resource wheel/1000/410/390/End guards included; PM7path committed reviewed bytes match
  commit: dc846d6a8 (Git merged)

- id: R286-config-button-clarity
  owner: /self/ui_design_2
  checkout: no development checkout
  task_type: Config action button visual clarity
  depends_on: R285 copy/header overrides; preserve flat scope/section navigation
  files: .morpheus/design/config-button-clarity/review.html and assets
  status: design_complete_awaiting_user_approval
  next_action: user confirmation of config-button-clarity/review.html before product CSS
  validation: fixed reviewer all8images/contract PASS; HTMLd6be5fdd; no live user-client control
  commit: abdd8dbf4 (design only)

- id: R287-user-compact-scope
  owner: /self/owner_dev_2
  checkout: ~/.morpheus/source_workspace-dev-2
  task_type: User Compact source scope bugfix
  depends_on: R285 same-owner active tranche
  files: original User workspace read/Compact loader authority workspace.rs
  status: pending_capsule_delivery
  next_action: full Capsule and actual User/thread source sanity check with R284/R285
  validation: native workspace10/10 plus app-server debug PASS; original stack owner filtered Project/User cwdNone; same/different cwd/remote/profile/relative source tests
  commit: bfe406b6d (Git merged)

- id: R288-native-ui-assessment
  owner: /self/native_ui_assessment (temporary read-only)
  checkout: canonical read-only, no extra worktree
  task_type: GPUI/native client feasibility assessment
  status: researching
  next_action: assess actual Annotate DOM and Browser Chromium/CDP dependencies against official GPUI embedding facts; recommend costs/benefits and alternatives, no implementation
  validation: repository call-chain and official source links, performance claims bounded to evidence
  commit: none

- id: R283-bilingual-i18n
  owner: /self/owner_dev (foundation/global); /self/owner_dev_2 (config/account after current closure); /self/owner_dev_3 (conversation/composer domain); /self/ui_design (unique design owner)
  checkout: three fixed dev checkouts, foundation first then disjoint domains
  branch: pending owner confirmation
  task_type: whole-client English/Simplified Chinese localization
  depends_on: R281 Config parity and R282 footer copy hotspots; language-entry design requires explicit user approval
  files: 170-path clusters ~/.morpheus/round283-evidence/clusters.json; unique design .morpheus/design/bilingual-i18n/review.html
  base_commit: a7aa93e4d
  status: implementing_foundation
  next_action: user delegated i18n design confirmation to PM; PM approved17653be1d. Dev1 foundation contract/fixed review/merge first; dev2/dev3 FF and implement owned domain catalogs after API brief.
  validation: read-only 170-path inventory and fixed review PASS; final research SHA bfdeda104efddd1cf9dae529ddca69c9f03162adb8e910c1b7051d4740fc59fb. Design fixed review PASS (four states), HTML86d83c66. Future key parity/state preservation/native packaging/installed gates remain.
  commit: design17653be1d; product foundation in progress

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
