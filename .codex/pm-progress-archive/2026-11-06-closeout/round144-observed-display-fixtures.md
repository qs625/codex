# Round144 observed display fixture lifetime

Owner dev2 commit 41335d12cf8e3611576457213b9c850445da80e2 accepted and Git
merged. Base04732009e includes Round142. Only context_and_history.rs and
runtime_features.rs, +61/-11, test-only; no production, dependencies or lock.
PM read full working diff and actual commit scope/results before merge.

Round142 baseline failures have distinct first failure points but both fixtures
construct AgentControl::default with an empty Weak, never a real manager.
spawn_task restart permit fails and returns before start_task/tokio::spawn.
Deferred subsequently appends and receives manager dropped; leftover's task
never runs, so outer display wait times out. Earlier suspicion of run panic or
swallowed JoinHandle was withdrawn after reviewer challenged the call chain.

Repair retains real test ThreadService and matching home/config/auth/provider
until task abort cleanup. Deferred uses existing optional control injection,
adds active_turn_id assertion. Leftover uses narrow home/control test helper;
default wrapper still supplies default control, services and HTTP mutator intact.
Production Weak prevents ownership cycles and permit remains unchanged.
Original timeouts, expected values, display ordering and raw-history exclusion
assertions preserved. No sleep extensions, ignored errors or lifecycle changes.

Fixed reviewer first found manager constructor's WebSocket provider constraint;
manager false assignment removed, original Session HTTP false retained.
Revised actual diff PASS before validation and final evidence closeout PASS.

Five exact thread-service lib tests each execute 1 PASS, 0 failed,
923 filtered, --locked CARGO_INCREMENTAL=0:
- deferred_command_exit_display_waits_for_request_construction_consumption
- leftover_command_exit_display_does_not_enter_provider_request_history
- pending_event_driven_tool_display_waits_for_request_construction_consumption
- poll_event_wakes_for_command_exit_notification
- poll_event_returns_immediately_for_existing_pending_command_output

First compile50.89s; test times0.43/0.49/0.34/0.36/0.36s.
app-server locked debug build exit0/21.97s. Leftover obtains real mock
responses.last_request and executes original provider body assertions:
raw item/id/message excluded, bounded async fact retains ID/exit/output/time.
Deferred active-task and pre/post consumption display ordering execute.
This is Round144 repaired-fixture evidence, not retroactive Round142 PASS.

Initial command preflight misplaced manifest flag, exit1 before compilation;
separate command-preflight logs retained, not counted as tests.
Evidence /tmp/round144-dev2-<full-test-name>.{stdout,stderr}.log,
build logs, reviewed-shas.txt and disk.log. Minimum free108187561984 bytes,
2s guards passed; source/branch/index/hash identity unchanged. Existing unused
Result warnings, linker __eh_frame and proc-macro-error2 future warning retained.
Tracked/index/untracked clean after commit.

Test-only repair needs no standalone restart; pending Round142 Capsule will
include source. Not production HTTP/auth/concurrency/provider recovery E2E.
