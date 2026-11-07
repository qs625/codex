# Network/TUI authority cleanup

2026-11-07 merged, pending_capsule_delivery. Installed625c6382 precedes this
batch. Continuous goal active. Both owners based on865e683b9; independent fixed
reviewers Final PASS before validation. PM integrated using Git merge.

## Network

dev3 branch refactor/network-pattern-authority,
commit4617913b1b1642ef2f518a16f65e9b71f1dafba6, three files +133/-100.
API retains four original algorithm bodies as doc-hidden pub; concrete policy/
state retire validator, normalize/global predicate/expand and DomainPattern
duplicate cluster. API enum stays private. Four public functions are an accepted
visibility cost; doc-hidden does not remove that cost. No dependencies changed.
API constraints parse_for_constraints/allows, glob Reject/seen/GlobBuilder/errors,
socket→domain→deny/allow compile order and typed→anyhow placement unchanged.

70 tests PASS: API13 including2 new exact-output/error tests; policy27 (initial
static estimate18 corrected); state1 new three-stage first-error/downcast case;
runtime compile_globset9/build_config_state4/constraints16. API/proxy cargo check
and CARGO_INCREMENTAL=0 debug app-server build PASS1m30s.
Logs `/tmp/dev3-network-pattern-{fmt,api-tests,policy,state,glob,config,constraints,check,app-server}.log`.
No full proxy suite or live network socket security E2E. Output/error/order tests
do not imply full dynamic network security verification.

## TUI

dev branch refactor/tui-linked-mention-parser:

- a2467dc3936f7a89441453bbfc39f56190c08499: independent baseline compile repair,
  resume_picker/transcript.rs +7/-1. Wire/core both already carry same optional
  provenance; bind and clone original value into initializer, never invent None.
- 4e425819a5c997a1ded2c888f77705d9c7d8d92b: two files +32/-58. mention_codec
  owns strict parser pub(crate); chatwidget/skills imports it and retires full
  duplicate. Two scanner predicates remain live. API colon grammar unchanged;
  identical parser text had different predicate dependencies, so three-way reuse
  was rejected. No mode/helper/DTO/dependency changes.

18 tests PASS: codec5 (4 existing+1 exact tuple test with13 inputs), skill1,
plugin1, transcript5, API extract6. CLI debug build final retry PASS6.13s.
rustfmt check and diff check PASS. Logs `/tmp/tui-linked-{codec-unblocked,skills,plugin,transcript,api,cli-retry,rustfmt}.log`.
No full TUI suite, live-model or full interactive E2E. No independent app linked
extraction case found; API colon test covers plain names, not full linked-colon
matrix. Transcript tests are existing rendering cases, not a new Some-provenance
assertion; original-value forwarding reviewed.

## Failures and exact capacity recovery

Original `/tmp/tui-linked-codec.log`: dependency ENOSPC, zero tests executed.
PM reclaimed only canonical target/debug/incremental (du21G), not release/source/
artifacts; free1.3GiB→16GiB. Owner Cargo then retried with original incremental
configuration. `/tmp/tui-linked-codec-retry.log`: E0063 in previously unchanged
transcript adapter, zero tests; independent repair above unblocked tests.

Original `/tmp/tui-linked-cli.log`: final codex linker write errno28, not a
successful build. No Cargo remained in flight. PM removed exactly seven own
completed, control-unreferenced incoming staging directories:
runconfig-mcp-1794011264530, chat-aggregate-1794012398001,
duplicate-root-1794012950600, review-formatter-1794014068586,
analysis-network-1794010417403, panel-projection-1794009561958,
notification-retirement-1794008749162. Current/previous/Seed untouched.
Free641MiB→3.8GiB; original-config CLI retry passed. Passed tests not repeated.
Owner did no cache deletion. All original failure logs retained. Network owner
paused for capacity coordination and had no ENOSPC. Existing linker/future
incompat warnings remain.

Stable rules persisted. Config helpers rejected despite exact-body match:
alias-aware config-state merge is not raw overlay; adding cross-domain helper
surface alone did not justify sharing. Full round31 evidence in exclusions.
Untracked user/design assets preserved; no owner release/restart.
