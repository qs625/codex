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
Canonical complete frontend/release app-server producer exit0 and restart PASS.
Installed-effective release
sha256:2c9be2f98e453d1770402943b8a3f67d71cbfce9cb1f20e3fb4bf2264c5e7a57,
actual/candidate sourcebbfe3725a98d27c1504bf531a357d95306fcc07e.
Manifests exactly equal including metadata; entrypoint/release authorities and
deep/strict signature PASS. App-server SHA256
1ea55c45c37dbe718cb7032e8ca95b86433bc2f007cc1323a5ca537bc5487458.
Control548729; unique Launcher22263→payload50490→app-server50504.
lastDiagnostic null; old same-release shell issue remains independently blocked.

Restart tool aborted at normal handoff; /self resumed. Six Done full persisted
statuses/model/path, rollout SHA256/bytes and all typed counts exactly equal
before/after. Baseline followed all owner/reviewer final followups.
No repeat checks/build/restart needed. Evidence /tmp/morpheus-round183-
{build.log,capsule.json,before.json,after.json,control.json,verification.json};
round167 snapshot/verifier reused with round183 paths.
Progress compacted; final docs synchronized to idle dev checkouts.
