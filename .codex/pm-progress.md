# PM Progress

## Active

- id: R283-bilingual-i18n
  owner: /self/owner_dev (read-only audit); /self/ui_design (unique design owner)
  checkout: ~/.morpheus/source_workspace-dev (audit only)
  branch: pending owner confirmation
  task_type: whole-client English/Simplified Chinese localization
  depends_on: R281 Config parity and R282 footer copy hotspots; language-entry design requires explicit user approval
  files: inventory pending; unique design .morpheus/design/bilingual-i18n/review.html
  base_commit: a7aa93e4d
  status: design_complete_awaiting_user_approval
  next_action: user approval of bilingual-i18n/review.html before foundation/domain implementation
  validation: read-only 170-path inventory and fixed review PASS; final research SHA bfdeda104efddd1cf9dae529ddca69c9f03162adb8e910c1b7051d4740fc59fb. Design fixed review PASS (four states), HTML86d83c66. Future key parity/state preservation/native packaging/installed gates remain.
  commit: design 17653be1d; no product implementation

- id: R281-config-design-parity
  owner: /self/owner_dev_2
  checkout: ~/.morpheus/source_workspace-dev-2
  branch: pending owner confirmation
  task_type: approved-design parity bugfix
  depends_on: existing R272 design; R273 implementation
  files: ConfigWorkspace.tsx/css and focused browser regression (final scope pending)
  base_commit: canonical ffcbeff11; owner baseline pending
  status: implementing
  next_action: compare installed baseline with original design; fix concrete parity defects, fixed independent review, merge and Capsule delivery
  validation: installed ca88f0cd at 1728x1085 confirms boxed vertical navigation and 889px defaults section; resource preview and conflict/dirty gates under source audit
  commit: none
  constraints: selectedThreadId remains sole context; no directory chooser or redesign; preserve config ownership/safety. No real user config writes in acceptance.

- id: R282-footer-popup-copy
  owner: /self/owner_dev_3
  checkout: ~/.morpheus/source_workspace-dev-3
  branch: pending owner confirmation
  task_type: user-requested product copy simplification
  depends_on: R279 installed footer; delivery batched with R281
  files: ComposerUsageFooter.tsx and focused assertions/fixtures
  base_commit: ffcbeff11 (owner verifying)
  status: pending_capsule_delivery
  next_action: batch complete Capsule with R281; verify concise installed popups
  validation: fixed review PASS; 29 focused/tsc/Vite PASS; PM committed hashes match reviewed bytes
  commit: 2a9d8bf7f (Git merged)

## Installed

Complete Capsule ca88f0cd37a733ad04062a79aafceb036573a76f48ae6aefc168fdc2662380ec,
source c62839352cd7144d5c077e4f4dbd1602d7ce30f1.
Full manifest/signature/app-server hash/control PASS; payload13945.
Six present baseline thread IDs unchanged; two obsolete IDs were already absent.

Config: Settings/⌘, opens one tab; User defaults/current-thread context,
Provider controls, Instructions/Compact/Skills loaded. Actual cwd/target and
shared-file impact shown. No config edited/saved; race/CAS/write safety tested
in isolated native fixtures, not against user files.

Metrics: actual independent samples/checkpoint observed; sample TTFT7.9s,
Out50.1tok/s, Partial with explicit independent counts. Footer36px/no overflow,
bounded details294×160; keyboard open/Escape return PASS.

Prior installed items: flat Init Context/new icon, complete native tool item
coverage, Tool Inspect typed image and JS highlighting, Thread Analysis hierarchy.
Final471px Thread Analysis no overflow/Upcoming after Skills and actual command
navigation to Terminal PASS. Original view restored; all test sessions detached.

Evidence: ~/.morpheus/analysis-artifacts/round280-delivery/verification.json.
Owner evidence: round273 / round274 / round278a / round278b / round279 artifacts
and logs preserved. No broad live/provider/OS-clipboard or noncooperative-writer
CAS guarantee claimed.

## References and constraints

[Delivery history](pm-progress-archive/round280-completed-delivery-progress.md).
All three fixed dev checkouts idle and synchronized, original untracked kept.
DeepSeek remains paused. Daily01:00 Asia/Shanghai cleanup already scheduled;
~/.sia explicitly preserved. No new checkout, duplicate schedule or active goal.
