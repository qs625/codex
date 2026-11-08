# Round183 tool API remaining dependency batch

Owner_dev_3; baseline8545532b0 plus pure dispatch2166a8d84.
Retire only tool-service-api direct codex-connectors-api and codex-utils-string
edges plus matching lock package memberships: two files/four deletions.
Public nominal reexports/source/API/wire and all lower edges unchanged.

Three Rust sources/hidden-non-Rust files/macros/derives/targets/build/includes/
features/init/test wiring inventoried by owner and independent fixed reviewer.
No direct consumers. all_requested_connectors_picked_up is tool-types reexport;
AppInfo/connector policy remains in tool-types and thread-service-api.
String truncation/token conversion stays in protocol with its mandatory edge.
Full exclusions/archive/later Git found no complete retention gate for these
edges. Round96 tool-types→string and public find_uuids gate are distinct and
remain respected. No tracked Bazel target found; no Bazel verification claim.

PM accepts unused default request narrowing; mandatory lower edges do not prove
all external/global feature combinations equivalent. No package elimination,
download/compile saving or runtime gain claim. No serde/R181 scope reopened.
Fixed candidate/actual review before Cargo, final commit review PASS.
Commit2d7dbd141b56cfd7ea887188b753cbf99751b687 Git merged; diff check PASS.
Serial jobs2/incremental0/devdebug0/testdebug0 locked lib check2.06s,
all-target check0.96s,app-server debug40.56s,all exit0.
Logs /tmp/round183-tool-api-{lib,all-targets}.log and
/tmp/round183-app-server-build.log. Check no warning; app existing ld __eh_frame
and proc-macro-error2 warnings retained. No tests executed; not connector HTTP/
string behavior/dispatch recovery E2E. Free64→63GiB/debug31→32G; native target
reuse, no hydration/clean. Final owner/reviewer followups Done.
Canonical complete delivery pending.
