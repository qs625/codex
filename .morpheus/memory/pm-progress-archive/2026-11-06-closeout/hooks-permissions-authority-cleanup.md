# Hook ordering and permissions request authority

2026-11-07; both fixed owners based on 04b7c86fa.

- dev2 `7fe6a3c522f7a4515bd40a127c22ba32de70c13e`: four files,
  46 insertions/29 deletions including one necessary real-stack regression test.
  Delete hooks-only unused ordering enum/export/parameter/reverse branch. Two
  callers retain low-to-high order and true/false include_disabled respectively.
  Config adapter and independent config/skill/plugin enums unchanged.
- dev3 `8272f73bb4699164ee66034fc07975492763a9da`: two files,
  3 insertions/24 deletions. permissions-service reexports API's identical
  seven-field ExecPolicyApprovalRequest and passes it directly. Duplicate nominal
  type and field-by-field move removed; original Box::pin async timing retained.
  API fields/lifetime/trait and security evaluator/loader/manager/gates untouched.

Fixed reviewers independently PASS before validation. PM inspected complete
diffs and Git merged. Workspace public surface/type identity changes accepted;
unknown external consumer nominal compatibility is not claimed.

Validation:

- hooks-api exact real-stack test 1 PASS; config_rules tests 4 PASS; discovery
  tests 9 PASS. The added test proves precedence and disabled-layer inclusion/
  exclusion using actual System/User/SessionFlags entries. It does not claim full
  end-to-end execution event-order coverage. Debug app-server, diff and hidden
  old enum inventory PASS. Logs /tmp/dev2-hooks-ordering-{api,rules,discovery,build}.log.
- permissions-service 82 tests PASS; debug app-server/diff PASS.
  Focused rejects_escalated_permissions_when_policy_not_on_request fails at
  context_and_history.rs:6826 expected error result, before manager call at 6850.
  Same fixed checkout temporarily detached to clean base04b7c86fa: identical test
  again fails at the same assertion, 1 failed/917 filtered. Owner restored branch
  and exact commit clean. No test weakened or production scope expanded.
  Logs /tmp/permissions-request-{focused,baseline,build}.log.
- Total 96 passed, one focused failure confirmed present on base (candidate
  repeated once only to capture full log). Existing warnings not expanded.
  No new schema/dependencies/cache/trait; Bazel not run.

Renderer send-message conversion audit NO-GO is archived in exclusions round 11.
Typed draft-to-IPC projection and separate IPC input validation, in-flight and
post-accept protections have real consumers/independent authority and remain.

Installed-effective: complete canonical frontend/release build and deep/strict
signature PASS. Capsule
`sha256:61073fe68e9a24f63662832185a6fee52a486b16dba62bc6b533950eaf83378c`,
source `ad45fe1eb67262fb2dd994c19ae3b53e8862df8c`.
Full restart resumed /self; control548522 current/selected/directChild agree,
diagnostic absent. Launcher22263 -> payload98454 -> app-server98466.
Installed signature and app-server manifest hash PASS:
`f07ae4348abbe528ead3faf74c1519cf4de04c10f8f60dd63618722f855f6317`.
Six full developer/reviewer statuses and task/input/abort counts exactly match
baseline captured after all closing followups. Evidence:
/tmp/morpheus-hooks-permissions-{capsule,before,after,control}.json.
