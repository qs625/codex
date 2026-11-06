# LogEntry and exec environment authority cleanup

2026-11-07. Fixed owners based on14a18ca7e; fixed independent reviews PASS
before validation. PM inspected complete diffs and Git merged both.

- dev2 6967f1e21 / merge04e9bed19: two files,2+/35-. state reexports
  state-api LogEntry; remove duplicate 11-field DTO/converter/temp Vec.
  Trait bridge directly boxes inherent insert_logs with original slice.
  Public paths/derives/borrow/Send/Result/poll timing preserved.
  LogRow/LogQuery and SQL/retention/feedback/queue unchanged.
- dev3 5abb26366 / mergea441fe6b3: turn_runtime_capability.rs only,26 pure
  deletions. Direct inherent resolver replaces same-DTO projection and
  same-trait identity wrapper. Core environment owner, cross-trait adapter,
  sandboxing-api and policy/path/error semantics unchanged.

Review then state log_db6/runtime logs23, three exact thread-service focused
tests (real dispatch permission rejection/unknown environment/primary choice),
sandboxing-api70: total102 PASS. Both debug app-server builds, diff/scope/old
symbol checks PASS. Logs /tmp/dev2-log-entry-{log-db,runtime-logs,build}.log and
/tmp/sandbox-bridge-{dispatch,unknown,primary,api,build}.log.
Existing log queue tests traverse actual trait bridge. Unknown/primary tests
do not directly cover exec resolver Err/None; structural review establishes
equivalence. No platform sandbox/patch dynamic integration, Bazel or performance
claim. Existing build warnings retained. Workspace nominal identity unification
accepted; no unknown external consumer compatibility promise.

Installed-effective: complete canonical frontend/release producer PASS;
source5dd1261ecb14cb630c5b4ef8b62b4f0fa7cb22fd, release
sha256:8eb51099a999beee1f919ad020d72f9a6e283993472558b487582cc059907bad.
Incoming/installed deep-strict signatures and manifest app-server hash PASS:
b55ff202f0b1b05c0707e93e9327d6f492def1686f35348e67a81e063812651b.
Restart tool aborted during process handoff; /self resumed. Control548531
current/selected/directChild agree, diagnostic absent.
Launcher22263 -> payload22124 -> app-server22135 use new artifact.
Six full developer/reviewer snapshots and task/input/abort counts exactly equal
baseline captured after final acknowledgements. No rerun needed.
Evidence /tmp/morpheus-log-environment-{capsule,before,after,control}.json and
/tmp/morpheus-log-environment-processes.txt. No user assets/cache deleted.
