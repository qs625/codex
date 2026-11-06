# Restore real exec approval regression coverage

2026-11-07 dev3 commit `07f17fffccb4e3a211971de2939121352ce02b18`,
base67586f46a; single target test in session/tests/context_and_history.rs.
Pure test repair, 36 insertions/5 deletions; PM full diff acceptance and Git merge.

Prior candidate/base failure at expected RespondToModel was caused by the bare
fixture's DisabledToolServiceForTests returning Fatal without dispatch. No policy
decision had been tested. Local setup now assembles real ToolService using
existing services/production implementations, correctly wires session/turn Weak,
and asserts exec_command model visibility. No shared fixture/dependency/product
changes. Exact error variant/text, grants None and subsequent same-session
UseDefault -> manager Skip assertions all retained.

After dispatch Arc::try_unwrap checks strong uniqueness and takes back the same
turn despite self Weak; remaining code only changes profile/reads fields, never
uses lifecycle/self_arc. No make_mut, copied evaluator or relaxed rejection.

Fixed reviewer complete PASS before tests:
- exact session::tests::rejects_escalated_permissions_when_policy_not_on_request:
  1 passed, 917 filtered. /tmp/exec-approval-production-focused.log.
- permissions-service: 82 passed. /tmp/exec-approval-production-permissions.log.
- debug app-server and diff check PASS. /tmp/exec-approval-production-build.log.

Pure tests require no Capsule/restart; installed production61073fe6 unchanged.
Remaining related old Disabled fixtures are coverage debt, not claimed fixed:
guardian_allows_exec_command_additional_permissions_requests_past_policy_validation,
strict_auto_review_turn_grant_forces_guardian_for_exec_command_policy_skip,
guardian_allows_unified_exec_additional_permissions_requests_past_policy_validation,
exec_command_allows_sticky_turn_permissions_without_inline_request_permissions_feature.
