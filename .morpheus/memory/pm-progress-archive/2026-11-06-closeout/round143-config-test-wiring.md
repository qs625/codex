# Round143 explicit web search configuration regression

Owner dev1 commit a9bb3292a729d19b246d64bb3be3d748ff83f4ae accepted and Git
merged. Two test files only, 27 additions/27 deletions. Original 26-line test
block moved unchanged from orphan runtime/config_tests.rs into connected
runtime/config_tests/workspace_and_profiles.rs.
Block SHA256 86032efa768ce601ed5bf9780c81a7254450c1d9d37788900528f9d78af92ffe.

Live graph is config-service default lib → runtime cfg(test)/path
config_tests/mod.rs → workspace_and_profiles. Historical f3ac0601b5 added
the test after the split graph already existed. Full archive/exclusions checked;
Round44 restoration principle and code-health92 other precedence fixes preserved.
No whole-monolith connection, unrelated test deletion or product modification.

Three unique assertions now execute against real loader: default explicit flag
false; base explicit Live flag true; effective mode Live. Original test body,
imports, expectations, production, dependencies and lock unchanged.
Fixed reviewer actual diff and post-validation closeout PASS; PM read exact
commit diff and validation report before merge.

Native aarch64 dev1, stable, --locked --jobs 4, incremental0/devdebug0/testdebug0:
- Exact full new test path: 1 passed, 0 failed, 502 filtered; 105.15 seconds.
- Adjacent web_search_mode_ filter: 7 passed, 0 failed, 496 filtered; 2.09 seconds.
- app-server debug build: exit0, 153.70 seconds.
- diff check PASS; tests no warnings. Build retains linker __eh_frame warning
  and proc-macro-error2 future-incompatibility warning.

Cold ordinary target from zero to 6129922048 bytes (~5.71 GiB), 128 capacity
samples, minimum free 110494855168 bytes (~102.91 GiB). No hydrate/copy/fmt.
Evidence /tmp/round143-validation with commands, stdout/stderr/results,
capacity, frozen hashes and summary.json. Reviewed/validated/committed diff hash
bc613e9ec0e5ab104135ffa8c755db7a28d0b04387e3741976b572633d698661.
Tracked/index clean and both historical untracked assets preserved.

Test-only change needs no Capsule restart. Not full config suite or
profile/override/constraint/provider/recovery E2E coverage.
