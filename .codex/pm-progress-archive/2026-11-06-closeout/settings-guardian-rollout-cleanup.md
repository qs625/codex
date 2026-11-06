# Settings, guardian and rollout cleanup

2026-11-07 bounded behavior-preserving tranche, fixed owners based on f7a76831d.

- dev `ad1d7c9e3df271a78c1cf05b07d26df74253305d`: two files, six lines
  removed. Delete unconsumed SettingsConfigState.globalSections and duplicate
  snapshot assertion. SettingsPanel still derives sections from current editable
  fields using the same helper/memo; no Panel production change.
- dev2 `6614475ff77d2b90df0f9e5e8011b1cf57c1864e`: guardian.rs only,
  43 lines removed. Delete unused OS-thread/Tokio-runtime/oneshot spawn API and
  unused rationale forwarding wrapper/imports. Actual async review, shared
  run_guardian_review, cancellation, policy and API rationale authority remain.
- dev3 `e64d2dbcfec3446b76c903e528e57f4f687a077d`: three files, four lines
  removed. Delete unused rollout Config alias/reexport chain; RolloutConfig/View,
  config module, reconstruction and durability boundaries unchanged.

All fixed reviewers PASS before validation; PM inspected complete diffs and used
Git merges. Local public Rust API removal risk accepted based on complete
workspace consumer inventories; no claim about unknown external consumers.
No new tests, dependencies, abstractions, schema or persistence state.

Validation:

- Settings: 28 focused configSettings/SettingsPanel tests, tsc zero diagnostics,
  Vite build and diff check PASS. Covers draft/reset/helper execution and static
  load/save source contract, not full UI clicks. Logs
  /tmp/owner-dev-settings-snapshot-{tests,tsc,vite}.log.
- Rollout: rollout-api lib 38/38, debug app-server build, exact qualified/multiline/
  wildcard old-alias inventory and diff check PASS. Logs
  /tmp/rollout-config-alias-validation/. No new durability E2E claim.
- Guardian: timeout test 1 PASS; rejection test 1 FAIL at unchanged fixture
  guardian_internal_tests.rs:1444 Arc::get_mut session ownership assertion, before
  seed history and review_approval_request at 1461. Test has no diff or reference
  to deleted APIs. No baseline rerun; actual review/rationale assertion remains
  unverified. Fixed reviewer reconfirmed isolation; PM accepted coverage gap for
  dead API deletion. Debug app-server and static/diff checks PASS.
  Logs /tmp/dev2-guardian-{timeout,rejection,build}.log.

Total 67 passed / 1 fixture failure, never reported as all tests green.
Existing warnings retained; Bazel not run. DeepSeek untouched. Further audit
NO-GO evidence is in code-health-audit-exclusions.md, tenth round.

Installed-effective: complete canonical frontend/release producer and deep/strict
signature PASS. Capsule
`sha256:1a4882ad4cb7ec371fe55f6fb0f527b85341b54ec841788cf6aa0582a097336b`,
source `b4b17c0cf7f16feba290f33886a34c6b75d37fac`.
Full restart resumed /self; control revision 548519, current/selected/directChild
agree, diagnostic absent. Launcher 22263 -> payload 93555 -> app-server 93567.
Installed deep/strict signature and app-server manifest hash PASS:
`b8595c0a07c336712129962ff1dceb47730e6ba2bf6f5e542218c509d3f40bc5`.
All six developer/reviewer full statuses and task/input/abort counts exactly
unchanged from baseline captured after final owner acknowledgements.
Evidence: /tmp/morpheus-settings-guardian-rollout-{capsule,before,after,control}.json.
