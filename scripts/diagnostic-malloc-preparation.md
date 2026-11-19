# Diagnostic malloc preparation (not live authorization)

This tranche enables only an explicitly selected diagnostic native executable.
Normal app-server launch remains unchanged. No Rust main, user configuration,
thread protocol, allocator, or durable state changes are involved.

## Capsule and symbols

`package-mac-app.cjs --diagnostic-malloc` creates an opt-in diagnostic Capsule
using ordinary release by default. Its own fixed resource pin names only
`bin/app-server` and its final SHA256. Nested binaries are deep-signed first;
the pin is written next, the outer payload is shallow re-signed without changing
nested executables, deep verification and unchanged binary hash are required,
then the Capsule manifest includes the pin and signed payload. This avoids a
hash/signature cycle. The pin has exact Capsule-required mode 0644; "read-only"
means runtime only reads it and signing/manifest protect it, not filesystem mode
0444. Ordinary Capsules reject any leftover pin.

Installed AppServerClient reads only the fixed resource in its own
process.resourcesPath, supplied by the verified selected Capsule. Invalid,
symlinked, escaping or hash-mismatched pins fail closed. Environment pins cannot
override a Capsule pin. It never reads a user config or changes Launcher policy.
Selecting the diagnostic Capsule enables MSL for that artifact's lifetime;
normal handoff back to an ordinary Capsule removes the pin and disables it.
The two environment variables below remain manual dev-only inputs; Launcher
env_clear does not forward them into an installed payload.

Root `.cargo/config.toml` already configures ordinary release line tables,
strip=none and packed dSYM. An exact sealed dSYM may suffice; do not require
profiling based on Cargo.toml's strip default or on a full-DWARF check not run.
Prefer exact existing symbols or a normal release build and its matching dSYM.
`package-mac-app.cjs --diagnostic-profiling` optionally selects the existing Cargo
`profiling` profile and `codex-rs/target/profiling/app-server`; no argument keeps
the existing release command/path. The runtime launcher stays release. This
entrypoint builds a complete Capsule and is for PM in canonical only. Owner
must not invoke it. The existing manifest creation and signing path is retained.

Before PM builds, resolve the actual Cargo toolchain/output routing (the local
Cargo fork may route shared artifacts differently), hash build inputs and ensure
the selected artifact really came from that invocation. A successful ordinary
debug build is not a diagnostic Capsule or evidence of exact symbols.

The source profiling profile inherits release with full debug and strip=false.
Retain its unstripped executable and matching dSYM when produced. Before launch,
bind built executable UUID, staged Capsule executable UUID and exact symbols
UUID, Capsule release ID/entrypoint and SHA256 of the final signed native binary.
Signing/staging can change the hash; pin the final binary, never an earlier copy.
Verify symbol resolution for admitted source frames before claiming coverage.
Never use new symbols for old PID 5364. Do not patch current/rollback in place.

Observed dev1 filesystem: available 10,511,316 KiB; local debug 913,604 KiB;
no local profiling or release directory. These are observations, not an estimate
of a fresh full-symbol build's peak size. Shared-dependency reuse and incremental
link output costs remain unknown. PM must inspect canonical/shared outputs and
reserve build + staging + symbols + rollback + 256MiB diagnostic-log costs.
Fresh free-space checks before any compile are mandatory; no evidence/symbol
deletion to make space. Abort if the budget cannot be supported.

## Explicit launch input

For manual development only, PM may set ephemeral process environment:

- `MORPHEUS_DIAGNOSTIC_MALLOC_BINARY`: absolute real path to final native binary.
- `MORPHEUS_DIAGNOSTIC_MALLOC_SHA256`: lowercase SHA256 of that exact binary.

Both are required; custom APP_SERVER_CMD/CODEX_APP_SERVER_CMD is rejected.
The selector is not persisted. It selects structured direct spawn, shell=false,
with existing stdio/mobile args, cwd, normal environment and token decisions.
The selector is removed from child env; MSL=1 overrides the older lite flag.
NoCompact/directory overrides are removed for this diagnostic branch.
Parent environment is unchanged. Descendants may inherit MSL; their costs/logs
must be identified separately and included in the tree's soft resource budget.
Keep the pinned binary immutable through spawn; hash validation is not an
OS-level race-proof executable handle. PM must verify actual PID/start/UUID.

The pre-existing allocation-stack-trace.flag → lite behavior is preserved on
normal launches, including its existing shell chain; it is not used to establish
this diagnostic branch's exec or complete-allocation capability.

The installed SDK malloc(3), lines 240–262, specifies that MSL=1 defaults to
lite: current allocation stacks are recorded in memory, not to files, and
malloc_history can consume them. `full` is the separate disk-history mode;
MallocStackLoggingDirectory applies to file output. Thus a missing stack-log
file is not a capability failure or a prerequisite for invoking malloc_history.
Use lite for this current-live question; do not expand into full history merely
to create files. Runtime in-memory logger overhead still has no hard bound.

## Collector preparation and remaining capability

`diagnostic-malloc-capture.cjs` is importable, has no CLI/live default, and invokes
only `/usr/bin/malloc_history PID -allBySize` when explicitly called. The caller
must first verify exact PID/start/executable identity, symbols, recovery, private
log isolation and tree budget from the approved design. No live call is made by
tests. It writes at most 8MiB raw, combining stdout/stderr in one private
exclusive-create 0600 file; raw is never printed. At 30s or truncation it stops
the owned collector group while the leader is still live with bounded TERM/KILL
wait and reports STOP. After leader exit/close no PGID signal is sent.
`leaderReaped`, `pipesClosed` and `cleanupUnknown` distinguish observed retirement
from an elapsed cleanup deadline; signals are never treated as reap proof.
Group retirement is not certified by pipe closure or leader exit. Unknown
cleanup requires PM inspection and forbids retry/rearm.
Nonzero exit, errors and missing completion cannot be promoted to complete.
Target app-server is never signalled by the collector.

The corrected toy produced one private 8223-byte actual capture. The bounded
adapter recognizes its report-v2 group syntax (`N calls for N bytes: frames`),
sums the group section once and rejects unsupported/truncated group syntax.
Empty frame segments are rejected. Parsing reads at most the captured byte count
from the original exclusive read/write FD, verifies path inode/size before and
after, and matches a digest of the bytes actually written; changed raw evidence
returns STOP rather than numeric output.
Sanitized mock tests use this observed grammar with synthetic addresses/modules.
Group totals remain tool-reported bytes, not exact requested/usable bytes.
The adapter distinguishes explicit malloc/VM frame evidence conservatively;
mixed or absent markers stay unclassified. Headers and binary image contents
are not semantically interpreted and metadataAndImagesInterpreted stays false.
Thus successful collection still returns UNKNOWN/allocationCoverageComplete=false,
even when groupSectionParsed is true. Do not call group accounting full coverage.
Before reporting owner GiB, the same reviewer must review exact-symbol and
per-stack source ownership admission. malloc/anonymous VM/RSS stay separate;
caller snapshots, moved-in, shared, unresolved and construction retain the
design's UNKNOWN boundaries. Raw-format validation is a concrete remaining
capability, not permission for owner to run a probe.

All real MSL startup, collector calls, complete Capsule builds, installation and
restarts remain PM-only and require a concrete run arrangement. Ten minutes of
durable resume cannot guarantee recreation of old transient/long-lived state.

## Small native capability fixture

The separately authorized `diagnostic-malloc-fixture.py ARTIFACT_ROOT` compiles
only its adjacent C fixture and starts only that owned child. One explicit
allocation is 1MiB; an alarm limits child life to 15s. Compile is bounded to 10s;
the single malloc_history call to 5s/128KiB. It does not launch app-server.
All ordinary STOP paths write private result.json, print a small receipt and
exit nonzero; cleanup wait failure sets cleanupUnknown and still seals result.
Source, executable and raw capture remain for actual review, no retry.

The 128KiB cap covers capture output only. child.raw has a lifetime limit,
not a proven hard byte limit; runtime/logger allocation overhead is additional
to the explicit 1MiB. The fixture records logging_mode=IN_MEMORY and
logger_file_bound=false. It does not set MallocStackLoggingDirectory or claim
a private on-disk logger store. Its private TMPDIR is only for ordinary temporary
artifacts and does not bound in-memory logger cost.
Source PASS and PM's immediate dev3 window/resource check precede this single
native run. A toy raw capture is not parser PASS or actual owner/GiB evidence.

The original unique run stopped before malloc_history because its initial
source incorrectly required a private log file. Actual review PASS covers the
STOP interpretation only. The corrected source removes that unsupported gate;
the consumed run is not rearmed. PM separately authorized a new corrected-lite
scope after fixed source review and a fresh no-CPU-window/compiler guard.
The corrected unique run subsequently completed with CAPTURED_TOY_RAW;
its source/actual review and parser checks do not infer current owner GiB.
