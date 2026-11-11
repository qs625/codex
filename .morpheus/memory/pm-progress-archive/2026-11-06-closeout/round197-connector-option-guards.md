# Round197 connector metadata guards

Dev3 baseline27aaad983; 597a60be7965676a26ff555c5097779bfd7c374c Git merged.
One file+4/-4, only four incoming.is_some predicates removed from description/
logo_url/logo_url_dark/distribution_channel missing-destination branches.
No assignment/order/other merge step/API/test/dependency change.
Option<String> and AppInfo have no custom Drop hook: destination Some including
empty stays; destination None/source Some moves same buffer; None/None new
assignment has no payload resource. Remaining fields retain normal drop/move
order. Not a rule for arbitrary custom Drop types, no performance claim.
Duplicate ID/name/accessibility/plugin names/URL/sort/filter/other clones stay.
Full caller closure includes API wrapper, chatgpt wrapper and downstream app/TUI/
MCP paths; no public signature/nominal path change. History/exclusions retain
R12 DTO/HTTP/cache, R118 slug/merge and R195 constructor responsibilities.

Fixed candidate GO (old added-test suggestion withdrawn), actual PASS before
Cargo, final commit PASS. No new/modified tests per low-impact scope.
Jobs2/incremental0/devdebug0/testdebug0 serial locked:
merge2PASS/10filtered wall3.78/Cargo2.67s;
chatgpt loaded exact1PASS/5filtered wall59.32/Cargo58.55s;
chatgpt loading exact1PASS/5filtered wall1.55/Cargo1.46s;
app debug exit0 wall68.23/Cargo1m08s. All tests0failed/ignored.
PM read actual diff/native results and final review.
Evidence /tmp/round197-connector-option-guards/{results.json,merge.log,loaded.log,
loading.log,app-debug.log}. Existing None→Some and None→None paths executed;
Some-empty priority dedicated dynamic case absent, supported by truth/drop
static proof only, not full combinations executed.
Merge ts-rs file_id/user_prompt alias warnings; chatgpt no warnings; app existing
__eh_frame compact-unwind and proc-macro-error2 future-incompat retained.
RAM36GiB/disk48→47GiB free/memory-pressure free67→68%, no guard triggered.
No CLI/TUI/network/fullworkspace/fmt/cache/hydration/clean/release/new checkout.
Local4 tests not UI/recovery E2E/dynamic Bazel/cross-platform/installed proof.
Low-risk pending batch delivery; installed R196 sourceb46f52a5a excludes this change.

R199 update: installed-effective in complete Capsulebfa047db/sourcea70b7592b;
manifest/signature/process chain and six Done persisted snapshots PASS. See R199
delivery archive. R198 temporary oracle additionally exercised Some-empty
description/logo priority; no full permanent four-field combination coverage.
