# Round204 expired client key clones

Owner dev1 commit ce64f889678334df9bf22e4286ad323d0174a677, Git merged.
Only client_tracker.rs changes one then_some(key.clone()) to then(|| key.clone()).
ClientId/StreamId are derived Clone String wrappers. Alive keys no longer create
two temporary strings; expired owned tuples remain. No public API/schema/helper
or permanent mirrored test. Full fixed stage1/harness/product/final review PASS.

Unique websocket caller uses idle interval30s with immediate first tick and
MissedTickSkip. Preserve one now, predicate, collect-before-close, this map's
order, outer guard, legacy mappings/cancel/join/lifecycle and Stopped prefix.
Round71 outgoing DTO NO-GO is a separate boundary; full history/exclusions
checked, not reopened.

Actual same-module async helper A/B each18×32=576 report samples, exact1 PASS/
76 filtered, full oracle PASS. Extra shared2/warm1 calls are not counted as
reported samples. All-alive32 samples per case stable:

- short32:64 allocation calls/172 requested bytes →0/0.
- long32:64/131244→0/0; Unicode32:64/460→0/0.
- empty-client or empty-stream32:32/86→0/0.
- both-empty1 and empty map unchanged0/0.
- all-expired8 calls/requested/frees unchanged18/33376/32.

Mixed8 raw17/32992/24→9/16592/16 is only fixture distribution/semantic evidence;
HashMap order differs across sides, no paired difference or same scan claim.
PM independently checked all alive samples' calls=nonempty field count and
requested=sumalive lengths, after0. Phase comparison independently confirmed
only product file hash differs, toolchain/environment unchanged. Four execution
sidecars exit0/guard null.

Oracle checks retained full client fields/activity/sequence/watch/status/token,
legacy map/multistream, returned keys and ConnectionClosed order/IDs, cancel,
shutdown/join/server state, explicit timeout-1ns/equal/+1ns. Closed receiver
preserves first removal/cancel prefix; capacity1/three expired uses same pending
future through receiver-close/error, with first two removed and third retained.
Per-sample activity resets, current-thread/no-spawn fixture, window-external
channel/cancel warmup and yield control cooperative noise; no unconstrained.

Counts include alloc/zero/realloc attempts, cumulative size/newsize requested,
dealloc separately, not live bytes/RSS/latency. Real helper Vec/remove/cancel/
send/internal Drop and owned result costs included; fixtures/assertions/event
output drop excluded. False String clone/drop/OOM costs disappear, no generic
Clone/Drop equivalence or concurrency/network/recovery E2E assertion.

Existing4 client-tracker tests PASS/73 filtered; app-server debug exit0.
Focused tests had temporary allocator wired but measurement unselected.
Temporary233-line harness/wiring removed and cleanup reviewed; final clean
commit not rerun through Rust. No socket expansion/release/hydrate/clean.
Serial locked jobs2/incremental0/debug0, rustc1.97.1/cargo1.97.1/aarch64.
Executions155.03/14.51/4.13/57.88s; peak groupRSS1.97GiB/minfree33.77GiB.

Raw evidence /tmp/round204-dev1-evidence/: phases written before execution,
raw/comparison,4 logs/execution sidecars,harness,runner,patches,hashes.

- harness626a0b3c2b4b1fca6b72a1ec4441afaaf55648e0aa69a045fffdf53cacea43e7
- baseline9f7d14f6b89ab0a21accd8d30e4142bbd87f36b9ebe83a15cd9dbc37176e8ca7
- after8e2b1075bcd4e1a48df1e96f916746c3ccaba4f5af50aef8d15115d1e050f319
- baselinephase846210455caea902d68729f72d665a27ee8fe808cf7b0b272174a5dc271994be
- afterphase34de28a86be5f436dab9d4bf5e12d50bd2860d63c4a813da872e9ba9f32cd63e

Low-risk pending_capsule_delivery; installed a51d77ed/source98b40ae59 excludes it.
