# Round107: session initialization diagnostics retained

Owner dev3 at abf731bd6, clean. Fixed reviewer independently agreed limited
NO-GO, not deletion PASS. No source edits, Rust/tests or cache operations.
Full archive/exclusions exact-path/symbol and generalized session/rollout I/O
diagnostic gate found no complete prior audit of this exact closure.

Real wiring: lib.rs:71 module→rollout.rs:1 crate-private reexport→session/mod.rs:291
import→child codex_runtime.rs:473 consumer. Session::new failure first logs full
{e:#}, then maps and returns before session_loop starts. Persistence guard and
local_rollout_path are example sources, not proof all init failures are rollout.

map_session_init_error owns chain traversal/downcast and first mappable cause
priority; unmapped I/O kinds do not stop later-cause search.
map_rollout_io_error owns7 named ErrorKinds in5 path-hint groups and selected I/O
Display. Other kinds return None. Fallback owns full {err:#} Fatal diagnostic.
No removable closure or independent duplicate authority. Do not create helpers
for syntax or delay a path join as an unrelated micro-optimization.

Mapper reads real anyhow source chain but produces Fatal(String), not a typed
source wrapper. Caller full-chain log, fallback chain and mapped selected-I/O
text/path hint have different existing responsibilities. Fatal nonretryability
and init failure timing are retained; no startup/recovery behavior change.

Hidden exact references and parent/child imports checked; no target test caller.
Session test module is connected but does not prove mapper coverage.
This is a limited live init diagnostic boundary audit, not session-init global,
persisted replay/model-context or recovery E2E.
No validation needed without changes. Future authorized changes require actual
review and priority/unmapped-to-later-mapped/fallback/7-kind diagnostic regression
coverage plus app debug build.
