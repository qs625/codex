# PM Progress

## Active

- id: R296-app-annotate-all-frames
  owner: /self/owner_dev_3
  checkout: fixed dev3
  branch: existing owner branch
  task_type: App/Browser unsent annotation behavior parity
  depends_on: composer draft collection as sole source; R284 continuous Add contract
  files: AppAnnotation.tsx and isolated browser regression/harness (3 paths)
  base_commit: 7430fefad
  status: pending_capsule_delivery
  next_action: complete Capsule and installed acceptance
  validation: fixed review4path/hash PASS then Git merged; old-source expectedFAIL and repaired browser3/focused54/tsc/Vite PASS; final main tsc and combined Annotate/model browser4 PASS. No user draft Add or native changes.
  commit: 861c1d8f3 (merged)

- id: R295-provider-config-integration
  owner: /self/ui_design (unique design owner); dev1 read-only capability input
  checkout: no development checkout for design
  branch: none
  task_type: unify Provider/model/auth and Account/Connector within Config
  depends_on: existing Config behavior; R293/R294 remain separate approved fixes
  files: .morpheus/design/provider-config-integration/review.html and assets
  base_commit: current merged Config source
  status: design_complete_awaiting_user_approval
  next_action: user confirmation of12state board including minimum advanced same-ID typed field patch, then implementation; no fake Connector navigation
  validation: fixed reviewer final PASS; HTML8677dab5 and18assets manifestfb9de028;28marker/static checks PASS; actual fixture/historical baseline/reference gaps disclosed; no product or installed claims
  commit: f77723d14 (design only)

- id: R293-R294-user-config-default-model-select
  owner: /self/owner_dev
  checkout: fixed dev1
  branch: pending confirmation
  task_type: explicit Config default wording and model dropdown correction
  depends_on: merged R283/R290; no Cargo during R292 migration
  files: Config frontend and focused tests, exact scope after source inspection
  base_commit: 7430fefad intended
  status: pending_capsule_delivery
  next_action: installed acceptance with next Capsule
  validation: fixed review9path PASS; unit7/browser3 serial/tsc/Vite PASS; PM matched manifest digest and9committed hashes then Git merged; no backend/R286 changes
  commit: 814cbe335 (merged)

- id: R292-adopt-fork-cargo
  owner: /self/owner_dev_2
  checkout: fixed dev2; authorized user-level installation/cache migration
  branch: pending confirmation
  task_type: fixed fork Cargo trial for all builds including Capsule
  depends_on: R291 successful A/B experiment
  files: build environment resolver and packaging/update entrypoints; user wrapper; root target ignore
  base_commit: 7430fefad
  status: user_setup_effective_pending_capsule_delivery
  next_action: PM full canonical Capsule after R296; no further owner builds
  validation: fixed review11hash PASS/Git merged; focused73/metadata/18750entry migration/alwaysGC PASS; ownerrelease507s PASS; PM independently verified wrapper/metadata/shared root and main debug45.66s PASS, integrated build-entry tests PASS. Evidence ~/.morpheus/round292-evidence/RESULT.md. Idle-project GC skips symlink; project GC verified. Stock explicit fallback retained.
  commit: e5689b930 (merged; desktop not yet installed)

- id: R290-config-resource-actions
  owner: /self/owner_dev_2
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: pending owner confirmation
  task_type: explicit resource-page interaction correction
  depends_on: main b3b98ae2a; shared ConfigResources behavior
  files: ConfigResources.tsx; necessary CSS and focused tests/catalog only
  base_commit: b3b98ae2a
  status: pending_capsule_delivery
  next_action: installed acceptance with i18n Capsule after Cargo experiment
  validation: fixed review PASS; browser2/2 serial, tsc/Vite PASS; PM independently matched committed5path set and all reviewed hashes then Git merged; roots/ready gate/keyboard/scroll preserved, R286 unchanged
  commit: eb80848d416af6ad24b3509417677595250254f8 (merged)

- id: R289-cargo-worktree-disk-research
  owner: /self/owner_dev_2 (read-only)
  checkout: fixed dev2 unchanged; public sources only, no new checkout
  task_type: huacnlee/cargo implementation assessment
  files: https://github.com/huacnlee/cargo public README/source at verified HEAD
  status: completed_pending_archive
  next_action: archive R289/R291 evidence; R292 now owns trial adoption
  validation: fixed HEAD/release9 parity; R291 cold137.236s/hot26.657s, B addedtotal1.896GiB/inc0.534GiB with7crate rebuilds; oldcache cleanup112.22GiB separate from fork benefit; no stock control. ~/.morpheus/round291-evidence/RESULT.md
  commit: none

- id: R286-config-button-clarity
  owner: /self/ui_design_2
  checkout: no development checkout
  task_type: Config action button visual clarity
  depends_on: R285 copy/header overrides; preserve flat scope/section navigation
  files: .morpheus/design/config-button-clarity/review.html and assets
  status: design_complete_awaiting_user_approval
  next_action: white/blue revision same board fixed-reviewed; user confirmation before CSS
  validation: old gray scheme rejected; white/blue fixed-review PASS, HTML2d35ed21 reviewed content; no live user-client control
  commit: 3eb3838a2 (revised design only, not approved)

- id: R283-bilingual-i18n
  owner: /self/owner_dev_3 (remaining Conversation/Composer); /self (integration); dev1/dev2 completed owned scope; /self/ui_design (unique design owner)
  checkout: three fixed dev checkouts, foundation first then disjoint domains
  branch: pending owner confirmation
  task_type: whole-client English/Simplified Chinese localization
  depends_on: R281 Config parity and R282 footer copy hotspots; language-entry design requires explicit user approval
  files: 170-path clusters ~/.morpheus/round283-evidence/clusters.json; unique design .morpheus/design/bilingual-i18n/review.html
  base_commit: a7aa93e4d
  status: pending_capsule_delivery
  next_action: final audit acceptance and cross-domain browser integration; full Capsule using adopted fixed fork after R296 closes
  validation: read-only 170-path inventory and fixed review PASS; final research SHA bfdeda104efddd1cf9dae529ddca69c9f03162adb8e910c1b7051d4740fc59fb. Design fixed review PASS (four states), HTML86d83c66. Future key parity/state preservation/native packaging/installed gates remain.
  commit: foundation4e11427f3; dev1 through5e0971d0c; dev2 bcd66fd4f; dev3 through2ea9a8939 all merged, not installed. Final main tsc/Vite exit0; dev3 manifest digest and26/26 committed path hashes independently PASS.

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
[Recent corrections](pm-progress-archive/round284-288-closed.md).
Dev1/dev2 source scopes complete; dev3 active R296. R295 design remains separate and requires user confirmation. All i18n/R290/R292/R293/R294 source merged; desktop not installed.
Do not force-sync active work. Original untracked kept.
DeepSeek remains paused. Daily01:00 Asia/Shanghai cleanup already scheduled;
~/.sia explicitly preserved. No new checkout, duplicate schedule or active goal.
