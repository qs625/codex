# PM Progress

## Active — 2026-11-19

Goal active: actual CPU/GiB improvement and sustained-output gap unproved.
User expanded the active objective to optimize Morpheus end-to-end core
flows: cold/warm thread opening through readable history, Send through
local acknowledgement/backend admission and first visible text, and
streaming through visible updates and completion. Measure each boundary
plus CPU/memory under comparable installed workloads and retain the same-model
Codex comparison (TTFT, visible span, API usage). Use reviewed fixes and
installed before/after evidence; preserve skills/plugins/tools/recovery.
The runtime goal text cannot be edited by available tools; use this as the
updated execution objective while the existing goal remains active.
Shared cold-open → immediate-send baseline lives with dev2.
Five loopback-only runs measured median open 4818ms, send-to-ACK 496ms,
combined 5307ms, and late history 421ms. First delta was not measured.
Dev2 tracing send ACK; current turn/start invokes a full persisted read
in the normal loaded path, profile its share before changing repair.
Instrumented five-run loaded baseline: full-history store median 413.93ms
(83.9% median per sample), repair/clone/config/apply 26.78ms, ACK 493.19ms.
Dev2 now owns loaded-path optimization with archive/closing and fresh
config/role checks preserved. Natural n=17 wire-to-consumer first text
median3495.71ms is a different boundary, not end-to-end send latency.
Loaded-path d0e1eff12 merged. Five matched offline runs reduced median
ACK493.19→207.27ms and store413.93→198.67ms. Integrated Capsule build
failed before restart: merged recorder reference still used renamed
PreparedRecoveryEnvelope. Fixed and validated in 4309d1e3b, now installed
as 128075db, payload67170. Bootstrap selected only /self, one submission
succeeded and one recovery input persisted11:28:00.387Z, followed by
assistant output. Send and rendering performance still await installed
measurements.
First two installed root reads: handler854/827ms, auto-resume487/500ms,
with first request queued2913ms during recovery. No confirmed cold entry.
Dev1 source audit: bootstrap recovery submits ordinary turn/start; it shares
the process-wide per-thread FIFO with thread/read. Background subscription
restore holds only the inner resume lock and may extend the preceding RPC.
3271ms and 2913ms waits align with recovery; exact predecessors are unlogged.
Keep FIFO and live listener readiness semantics. Dev1 confirmed current spans
cannot recover predecessors. A bounded offline replay needs lane-local
enqueue/start/release and live/listener/submit boundary correlation. Dev1
checkout lacks the canonical inner lock wiring. Audit found no path collisions
with 4309d1e3b; authorized WIP-fingerprinted ff-only to current canonical after
rechecking the new commit, then existing loopback fixture before probes.
Installed loaded ACK has zero matched samples because timing and branch
markers are absent in the installed build. Dev2 opt-in trace 3c518996a passed
fixed review, mock trace and incremental app-server build, merged ff-only;
canonical Capsule built and installed as 5e135521, payload73444 and app-server73454,
signature verified. Restart tool reported aborted after successful switch.
Only /self selected and submitted once; durable input11:54:48.109Z and
assistant output11:54:55.451Z. No turn_start_completed row found at acceptance;
provider phases and two read timings present. Installed binary contains the
event; post-install threadless partition retained exactly 1,000 rows starting
11:57:22Z, after the 11:54:43–44Z startup ACK window. Historical emission is
unprovable. Dev2 isolated installed replay confirmed one persisted ACK,
loaded_projected, queue0.0185ms and handler25.685ms, threadless with no
raw identifiers or payload canaries. One mock POST and terminal turn.
Installed-binary A/B blocked: both preserved binaries are post-optimization.
Current pinned binary cold/loaded replay requested to establish a baseline
for future changes; do not use it to claim historical speedup.
Installed 5e135521 baseline complete: 28,181,743 B archive source,
three fresh interleaved runs per arm, one loopback POST each. ACK wall
median cold_full 792.13ms vs preloaded loaded_projected 25.96ms; handler
791.87/25.74ms and queue ~0.016ms in both. Warm excludes preceding read.
Evidence dev2-installed-ack-5e1355/bracket; use this exact fixture for the
cold send baseline. Native cold turn still uses the original history for
display after consuming InitialHistory; do not remove that clone blindly.
Dev3 assigned native explicit persisted resume only: move source history
into InitialHistory, preserve independent response_history and metadata.
Use real-archive thread/resume A/B for RSS, CPU and ACK. External turn
reactivation is separate and deferred. No installed pre/post version claim.
Dev3 draft moves the vector at the sole native resume call site; final
source review passed; build cache reuse unverified. Dev2 owns the exact
frozen-segment explicit resume RPC baseline and runner. Disk19GiB.
Native cold turn audit: late display projection warnings and manifest reads
cannot be moved ahead of successful restore. Existing Limited policy keeps
all TurnContext records; fixture has 27.6MB of those records. Dev1 assigned
standalone attribution for retaining just ordered display markers and
keeping the builder at its original point. Reviewed real-archive probe:
21.75→0.75ms median CPU, payload proxy28.17→1.12MB, no RSS or RPC claim.
Bounded cold-turn draft staged in dev1, three files, fixed review passed.
Dev1 focused compact-summary test passed, including the embedded absent,
empty, and nonempty context-ID parity assertions. Direct replay of the
same linked test passed offline (cold-turn-clone/direct-marker-parity.log).
Ordinary build and cold archive before/after comparison still pending.
Dev1 preparing a reviewed runner with identical build profiles and display
summary/resource checks while dev3 compiles. Dev3 will also compare the
candidate against a same-profile baseline; existing installed release data
alone cannot serve as a debug-binary control.
Dev3 guarded build stopped at 13 local compiles (188 fresh). Fork Cargo
routed artifacts to canonical source_workspace/target via its target
symlink. Stock Cargo correctly routed to dev3, but protocol source invalidation
fanned out; guard stopped that run at 13 compiles with ~18GiB free. Dev3 paused
while dev1 validates and is estimating the remaining build.
Dev3 estimates 4–6GiB additional peak for ordinary build. Reclaimed 6.8GiB
from idle dev2 incremental metadata only (786 files); free 24.31GiB at
receipt, no objects/symbols removed. Receipt disk-deep-clean-20261119/
dev2-metadata-evening.json. Dev3 may resume serially after dev1 exits and
free space is rechecked at ≥22GiB, retaining the 14GiB floor.
Dev3 resumed stock Cargo serially at ~24.08GiB free, with -j1 and a
110-unit guard. Ordinary candidate build passed (83 compiles, 2m42s);
same-profile control also built. Twelve real-archive RPC runs, zero mock
POSTs, same IDs and 16/0 turns. Peak RSS fell in all pairs: medians
552.16→540.75MiB with turns and 495.20→443.56MiB without turns. ACK/CPU
did not improve consistently. Evidence resume-paired.jsonl. Separate lib
test build hit its compile cap before assertions; the targeted real RPC
matrix passed. Reviewed single-file commit 3663a9a9a merged ff-only and
awaits batch Capsule and pinned installed retest. Dev1 resumed its separate
cold A/B with 3c518996a pinned as the comparison base.
Signed 5e135521 baseline independently preserved; installed-resume-ab/PROTOCOL.md
is ready. Resume-only Capsule 87a4d76c installed from 3663a9a9a; signature
verified, control revision549217, payload82459/app-server82470. /self alone
selected and accepted; one durable recovery input12:32:48.253Z and assistant
output12:32:57.483Z. Restart tool aborted after switch; no repeat needed.
Installed paired replay passed 12/12 with zero inference requests. Without
turns median peak RSS448.66→420.81MiB, all three pairs down27.00–40.52MiB;
with turns503.61→502.06MiB and mixed pair results. ACK medians439.80→425.26ms
without turns, 504.34→493.60ms with turns. No general CPU improvement.
Evidence installed-resume-ab/sample-20261119T123408Z.
Dev1 same-profile cold mock A/B passed 6/6 with identical ordered display;
median peak RSS down31.4MiB and ACK3292.89→3179.04ms. Dev1 committed
reviewed diff as 1233c0873, now Git-merged after resume-only comparison.
Merge delta matches reviewed patch. Signed Capsule 448c3a0b installed from
3dc5c1bad; revision549220, payload84714/app-server84726. One durable /self
recovery input12:43:55.121Z and assistant output12:44:03.671Z. Restart
tool aborted after activation; no retry. Signed cold A/B completed 6/6,
same ordered display and one mock POST per run. Median ACK779.78→717.37ms,
peak RSS596.45→458.09MiB, process CPU1336.61→1298.60ms. Evidence
cold-turn-clone/installed-ab-results.jsonl. Applies to the pinned archive.
Current 448c3a0b snapshot: app-server RSS ~2.63GiB, three renderers
~1.01GiB summed RSS (shared pages may overlap); app-server vmmap shows
1.0G empty-large and 393.6M empty-small resident. This is an unmatched
live sample; long-lived allocator retention remains open. Dev2 to pin
this release for the same-model comparison and check capture-route options.
Dev1 assigned an isolated repeated real-archive replay with quiescence
checkpoints to distinguish retained watermark from cumulative growth.
Protocol now specifies one persistent isolated process per arm/workload,
matched fresh archive copies, post-cycle quiescence and idle control.
Two-cycle pilot approved; halt full replay if loaded count fails to return
to baseline, because loaded sessions would confound allocator attribution.
Pilot passed: zero mapped threads after each unload and quiet checkpoint,
one loopback POST per cycle, clean exit. Quiet RSS rose 309.39→371.27MiB;
two points cannot distinguish a watermark from allocated growth. Full
matched series authorized after review with idle control and sparse vmmap.
Eight-cycle sampling started after checking the parser against saved vmmap
output. Four serial processes (cold and idle on each signed release).
Defer build, restart and other timing runs until the owner confirms completion.
Partial: baseline cold arm completed all eight unloads; final mapped=0,
RSS516.0MiB, default zone allocated8.9MiB, empty large/small resident
58.3/145.7MiB. These metrics use distinct accounting views. Candidate
and idle controls are required before release attribution.
Both cold arms now finished with zero mapped threads at the final checkpoint.
At matched age ~126s, RSS516→342MiB, footprint152→76MiB, default zone
allocated8.9→8.6MiB, empty-region resident204→124MiB. Both matched idle
controls finished near 39MiB RSS and 6.24MiB allocated; all four exited
cleanly. Supports an allocator watermark for this replay; one process per
release, not an explanation of multi-GiB desktop retention. Sampling window
released and Dev3 authorized to run client Map A/B and focused tests.
Same installed PID at age5m58s: footprint 4.1G, empty-large resident 1.3G
and zone allocated 2.5G. Both allocator retention and in-use allocations
need attribution; active snapshots alone cannot identify cumulative growth.
448c3a0b renderer trace filled 40,854 B. One complete item: 74 UTF-16 units,
38 deltas/11 commits; ingress span 793.9ms, first and final ingress-to-visible
lags 17.1/9.8ms. Second item censored before terminal commit. No matching
Codex cohort and no upstream inference from renderer timings.
Dev3 joined two items to passive reader/consumer records: send-to-first text
3.550/3.044s, upstream reader spans 817/2498ms with max gaps 259/243ms,
max channel-send await ≤11µs. Renderer newest-delta to commit medians
12.7/8.2ms (max22.4/26.6ms); second item censored after 97 of 119 ingress
records. No evidence for a batching/transport change. Assigned bounded
diagnostic aggregation and explicit truncation marker; coverage gain only,
not a throughput improvement.
Reviewed replay reduced capture 40,854→25,074 bytes and 178→86 rows,
preserving 43 layout/completion rows and per-item delta totals. Four focused
Node tests passed; exact cross-item interleaving no longer retained.
Two-file diagnostic diff de4de7141 merged; pending next batch installation.
Canonical 77d1ddc73 matches reviewed capture bytes; focused Node 4/4 rerun
on canonical passed. Signed 98c16280 installed from 77d1ddc73; revision
549223, payload91901/app-server91916. Bootstrap submitted one child and
one /self; durable /self input13:14:24.225Z, assistant13:14:34.271Z.
New capture observed a complete item with 36 deltas in 11 batches, 735ms
arrival span and 11.3ms final arrival-to-layout lag. A second item had
153 deltas in 51 batches across 3.52s, with completion not yet observed at
the 36,309-byte snapshot. Item-ID join confirms renderer coverage 36/36 and
153/175 deltas. Provider send-to-first-text 4.626/3.004s; max reader text
gap 245.3/242.2ms; renderer newest ingress-to-layout medians 10.5/11.3ms.
No correlated user-action start for end-to-end TTFT. Missing tail cause
unproven (no truncation marker). Dev3 measuring full-history entry flatten
cost before considering stable-tail reuse. No cross-client rate conclusion.
Dev3 to establish client process roles and a repeatable thread-switch
resource workload while the server retention series is prepared.
Root renderer identified; two sandboxed helper roles remain unmapped.
Dev3 preparing a one-pass previous-cell Map experiment with identity and
last-duplicate parity. Draft passed static review; compare long-thread
stream and switch workloads with sidebar-only control after dev1 sampling.
Protocol: dev3-renderer-output-trace-20261119/lookup-ab.md.
One-pass Map draft withdrawn: all five paired stream replays were slower
(median per-operation projection 2.321→3.646ms). All ten samples passed
replay checks, with unchanged final text, mounted rows and cell identity.
Focused identity tests passed; switch/sidebar workloads and settled heap
were not measured. Two-file withdrawal verified; H2 preserved.
Evidence: dev3-renderer-output-trace-20261119/lookup-ab-result.md.
Next app-server experiment: same signed 448c3a0b and same three archive copies
serial versus held concurrently at a loopback completion barrier. Measure
mapped-session overlap and separate in-use allocation from empty region RSS
before release, after completion and after verified unload. Dev1 assigned
Pilot serial arm passed; overlap request rejected before barrier, workers
retired before restart. No matched result. Dev1 to test unique fixture
agent paths under fixed review and capture allowlisted rejection codes.
First rerun stopped on serial request 1 (-32600); group retired. Synthetic
names with hyphens violated the production grammar. Corrected rerun authorized
only after grammar preflight and re-review. Corrected 448c3a0b pilot passed:
held serial/overlap mapped 1/3, allocated113.6/324.3MiB; after unload both
mapped0 and allocated8.4/8.8MiB, but RSS316.0/705.5MiB and empty-region
resident57.9/314.2MiB. Both groups retired. One bracket supports transient
overlap and allocator retention, not the live 2.5G allocated observation.
Evidence cold-turn-clone/retention-overlap-grammar-results.jsonl. Dev1
audited startup admission: background active-subscription restore cap8
is separate from desktop sequential ACK fanout and ordinary Thread FIFO.
Dev1 to qualify a full signed baseline bootstrap replay, with root,
children, at least three actual subscription restores and shared-lock
overlap. No cap change until baseline establishes readiness and memory
measurements; require root/child recovery parity and latency bounds.
First qualify the signed server subset: seed actual schedule_subscribe
records through loopback, verify durable Waiting/active state, restart the
owned isolated server, and require event delivery from three subscriptions.
Desktop isolation seam and dual eligibility remain unproven.
Signed server-only attempt stopped at the first thread/start (-32600);
no subscriptions were seeded. Owned process group retired cleanly.
The first rejection remains unclassified. Static audit found a separate
collision risk: legacy starts derive the same agent path from a shared cwd.
V2 uses three distinct explicit paths and passed schema preflight. One
signed server-only run passed after fixed review: 3 durable waiting/active,
3 loaded before attach, 3 scheduled completions with 3 loopback POSTs, owned
group retired. Evidence cold-turn-clone/subscription-baseline-v2-results.jsonl.
Dev1 verified shipped coordinator modules against the pinned ASAR and is
preparing one reviewed isolated Node + signed-server baseline. Require
genuine overlap between durable subscriptions and recovery IDs in the
first bootstrap list. One reviewed replay passed: same sole ID in both sets,
loaded before recovery send without prior attach, exactly one durable recovery
input and one completed loopback turn. Relaunch→first loaded observation
136.249ms, recovery ACK6.415ms. Next qualify three subscription restores
with separate delivery evidence and replicated readiness/memory checkpoints.
Full Electron lifecycle and renderer timing remain outside the fixture.
No cap change.
Client flatten attribution (6001 items, 24 deltas): median totals 3.0ms
flatten, 49.9ms grouping, 86.3ms projection. All five runs below 5% flatten
headroom; no fast path. Separate grouping probe found previous-cell index
construction 17.3ms of 59.2ms instrumented projection per 24 updates.
Dev3 to test bounded index reuse with unchanged reference semantics;
require ≥5% and ≥3ms/24 net gain plus bounded settled heap. The failed
one-pass rebuild stays withdrawn. Reviewed offline reuse prototype passed
all five timing pairs (55.9→42.9ms per 24 updates), with median post-GC
fixture heap +0.30MiB. Product draft blocked: App useMemo would advance
the shared index slot during render, including abandoned renders. Synchronous
parity does not prove React safety. Dev3 archived and withdrew the exact
four-file draft; PM verified no app diff remains. H2 hashes and offline
evidence were preserved. See index-reuse-withdrawal.md.
Next client tranche: measure the per-snapshot repeated turn lookup in
thread.ts on signed real-archive responses. If warranted, use a local
first-ID-wins index; preserve compaction and reference semantics, and
measure short-history overhead independently. No render-phase cache.
Timing order: Dev3 gets the first slot once its signed snapshot fixture
passes review; Dev1 holds three serial startup replicates until Dev3
confirms cleanup. No new timing underway at the coordination check.
Dev2 confirmed all seven adapter schemas and the app-server binary are
byte-identical between 448c3a0b and 98c16280. Repin release/path/source
without changing schema; no qualifying natural official export or clean
retirement receipt. Dev3 signed snapshot capture and cleanup passed:
45.8MB source yielded 16 turns per response. This fixture cannot validate
the proposed long-turn lookup benefit. Reviewed microprobe: lookup median
1.479→1.069µs for 16 turns; four-turn control 0.131→0.254µs. No patch on
this evidence. Dev3 confirmed process cleanup and released the timing slot;
Coordinator batch stopped on replicate 1 after recovery completion but
before matched-age RSS. All three durable subscriptions were observed
loaded before first read; only /self was restart-eligible. Wire read
165.258ms, first nonempty recovery delta268.447ms from relaunch. No valid
RSS, delivery or final durable count result. Group retired, replicates 2/3
not started. Preserve receipts; one separate reviewed replicate authorized
with named failure predicates and unchanged gates. Diagnostic replicate
confirmed first-list eligibility but stopped before the pre-send loaded
observation. RSS gates were never reached; original failure unclassified.
Both owned groups retired. Source audit confirmed background restoration
does not guarantee all three threads are loaded before recovery send;
the specific failed predicate remains unknown. One reviewed replay
authorized with immediate send after eligibility/payload validation and
loaded observations moved out of the send path. Keep durable delivery,
input counts and fixed-age RSS checks; no cap change.
Post-send replicate delivered one recovery: ACK10.5ms, first correlated
delta165.6ms, completion167.7ms from send. RSS identity gate stopped it;
PM reproduced macOS ps comm returning only `/Users/bytedance` for the
known live signed app-server. Verify identity via proc_pidpath and start
identity and query RSS separately. Reviewed procpath replicate passed this
gate: 100,384 KiB at 2.009–2.030s, all three threads loaded after send,
three distinct completion events. Final durable assertion failed; owned
group retired. Audit trigger schema and shutdown flush before any replay.
Confirmed fixture mismatch: the pinned serializer writes `task_started`;
the runner only recognized its read alias `turn_started`. Correct canonical
parsing and verify exact trigger-to-turn equality. Keep subscription removal
as an independent durable gate; wire completion does not certify its write.
Parser correction passed offline canonical/alias and exact turn matching
checks. One reviewed signed replay then stopped at the first-list gate,
after four seed inputs and restart abort, before any recovery send or RSS.
Owned group retired. Normal expiry ruled out: restore recompiles the
relative schedule at now+15s, and the first list was sent ~104ms after
relaunch. Exact first-list predicate remains unknown. Freeze timing reruns:
three subscriptions do not saturate cap8 and Node omits Electron lifecycle.
Retain the fixture for correctness only. Keep cap8.
Next server-memory audit: isolate prepared-history reads and live allocation
on a signed loopback dispatch. Current canonical already reuses the preloaded
prepared fact for the same ID; distinguish changed-ID lookup and post-flush
standalone Tools lookup before proposing any scan removal.
Dev1 confirmed the post-flush Tools lookup can scan the same segment again.
The reads are sequential, and the second lookup requires fresh persisted
state. Qualify one signed replay by verifying the standalone Tools fact
is durable before mock dispatch; only then compare serial and concurrent
memory. A held mock response is too late to attribute raw scan buffers.
Special Tools fixture held after review: native manual compaction writes
an initialization record and normally embeds Tools. No verified tools-free
lineage found. Dev1 to check ordinary prepared dispatch on the pinned real
archive and identify available pre-dispatch phase observability. Bounded
metadata check found a prepared reference on the pinned archive, but the
selected runtime ID and fold costs are not logged. Authorized one bounded
signed loopback replay for aggregate ACK-to-POST and resource checkpoints;
do not attribute that interval to the fold.
Signed real-archive replay passed: cold ACK 964.732ms, ACK→first mock POST
229.661ms. Default-zone allocated 6.22→110.00→7.36MiB before dispatch,
at completion and after verified unload; RSS 39.22→368.56→309.48MiB.
One POST, zero loaded threads after unload, clean process-group exit.
Evidence cold-turn-clone/ordinary-cold-dispatch-results.jsonl.
Original replay stderr excluded provider-phase events, so the 229.661ms
cannot be split retroactively. Dev1 authorized one reviewed replay with
the existing HTTP invocation event and numeric-only timing capture.
Report clock alignment uncertainty and leave prepared-history fold time
unattributed without a dedicated measurement.
Signed replay passed: ACK→mock arrival 90.206ms, of which 88.155–88.367ms
preceded HTTP invocation and 1.839–2.050ms followed it. Offset envelope
0.210ms; conditional on stable sampled offset. Prior 229.661ms remains
unsplit. Dev1 scoping test-only fold/flush attribution; no heavy build.
In parallel, Dev3 is locating a repeatable installed thread-switch workload
and checking which existing timings can separate root renderer CPU from server
and helper activity before proposing another client change.
Warm-switch diagnostics installed from `beb1babbd`, signed Capsule `0fc007d3`.
Restart acceptance: one durable `/self` recovery input followed by commentary
and final output. Startup capture recorded outgoing reads 1→4 and two layout
commits; warm workload still pending. Evidence:
`~/.morpheus/analysis-artifacts/batch-delivery-20261119/warm-switch-install-acceptance.md`.
Dev3 warm/sidebar benchmark blocked: Computer Use found no installed window,
no Accessibility trust, and no Screen Recording grant. Zero UI actions;
fast-read control, switch/sidebar blocks and their CPU/RSS samples remain
unrun. Passive read and layout rows are unattributed. Recheck with an
operable window and required OS grants before running the workload.
Receipt: `~/.morpheus/analysis-artifacts/batch-delivery-20261119/warm-switch-0fc007d3-preflight.json`.
Dev1's prepared-only flush timing delta passed source review, including the
negative control for unmarked flushes. Same-archive E2E wiring stopped before
code changes: cfg(test) timers are absent in the spawned binary, and two
task-spawn boundaries would require explicit propagation or a global collector.
Potential archive-backed thread-service lib test measures only the fold;
signed loopback evidence remains separate and cannot supply same-dispatch share.
No Cargo ran; no matching fingerprints in the 892 MiB target, 13 GiB free,
peak build disk unproven. Combined-fold gate (≥20 ms and ≥25%) undecided.
On `0fc007d3`, at app-server age ~4 minutes: RSS 3.14 GiB, footprint 1.8G
(peak 2.0G), default malloc allocated 906.0M, empty-large resident 942.2M.
This unmatched checkpoint shows both live allocation and retained pages;
object ownership and long-duration matched comparison remain open.
Same PID ~14:12Z follow-up: RSS 3.91 GiB, footprint 2.3G (peak 3.2G),
default zone allocated 1.2G, empty-large resident 1.0G, empty-small resident
442.5M. Natural activity between samples is uncontrolled. Dev3 found no
signed executables for the isolating `08492d623` → `dfe665b7e` source pair
for display projection `e54c5cb06`. Available pins already include the change.
Next: check fixture coverage and prepare a single loaded thread with repeated
ordinary completions vs an age-matched held idle thread, then compare allocated
and empty resident bytes before/after unload. This would classify remaining
growth in the workload, without attributing prior savings to the commit.
Reviewed `sequential-retention-card.md` in `thread-read-move-20261119/cold-turn-clone/`.
Seed has 17 prepared turn contexts; fresh ordinary durable Tools still
requires runtime qualification. Dev3 authorized for one signed pinned
qualification pair after exact harness review: one common cold turn then
three sequential work turns vs held idle, age-matched samples and unload.
Stop on coverage, age or retirement failure; no repetitions yet.
First qualification stopped before sampling: Python 3.9.6 `kqueue` lacks
the context-manager interface used by the supervisor. Owned group retired,
exit -9. Preserve `sequential-qualification.jsonl`; fix and review the
supervisor, verify inert normal exit and timeout cleanup, then run one
fresh qualification pair with a separate receipt.
Supervisor fix passed both inert checks (`sequential-supervisor-preflight-v2.jsonl`).
Fresh attempt sampled age 8, then failed `DurableToolsMissingOrInvalid`;
group retired on time, idle arm never started (`sequential-qualification-retry.jsonl`).
Failure does not distinguish missing Tools from predicate mismatch. Dev3
authorized a separately reviewed work-vs-idle pair for residual retention
with ordinary completion and unload gates; it will not attribute display
projection. Preserve both failed receipts.
Residual pair passed on signed `0fc007d3`: common cold turn, work +3 loaded,
one loopback POST/completion per turn, both unload and retirement gates pass.
Age-23-adjusted work-minus-idle at 36/47/58s: allocated +0.40/+0.40/+0.80 MiB,
empty resident +59.90/+177.16/+97.30 MiB. At unloaded age 75, allocated
8.15/7.33 MiB and empty resident 68.80/111.60 MiB (work/idle).
Receipt `thread-read-move-20261119/cold-turn-clone/residual-pair.jsonl`.
Both independent repeats passed with alternating order (`residual-pair-2.jsonl`,
`residual-pair-3.jsonl`). Across all three pairs at loaded checkpoints,
baseline-adjusted allocated work-minus-idle +0.4–1.1 MiB, empty resident
+3.17–220.8 MiB. After unload allocated 8.08–8.41 MiB work / 7.33–7.37 MiB
idle; empty-resident gap flips sign. No more identical pairs planned.
CPU correction: `ab-run.py` field `cpu_ns` is raw 24 MHz Mach ticks on
this host. Divide by 24,000,000 for seconds; preserve raw receipts.
Cross-checked against inert process CPU time and `ps`. Age 23→58 s
process CPU was 0.275–0.297 s work / 0.010–0.034 s idle across three
pairs. This is workload cost on one build, not a before/after speedup.
This cohort does not explain desktop GiB-scale live heap or measure display
projection.
Dev3 confirmed native explicit resume initializes both model and display
owners before any new turn. Preparing a reviewed signed 1-vs-3 idle
cardinality harness: same pinned archive, distinct typed lineages, no
inference, matched process ages, verify loaded set and unload. Run one
qualification pair after desktop late captures. Measures incremental
per-session cost for the fixture, not the individual owners.
Final harness review passed for `idle-cardinality.py` SHA-256
`be094dc436066a8347e998156f871e6f9549edd1de9ad32dd61873aec07ea3ed`.
Pinned archive audit found 580 identity fields at typed positions in five
event variants, with no foreign references under the checked keys.
Dev2 found no passive loaded-thread count in the desktop diagnostic paths
or two hours of retained logs. `thread/loaded/list` enumerates native and
external live registry entries but exposes no ages and has no production
desktop caller. Running turns and recovery counts are not residency proxies.
Dev2 designing an opt-in numeric registry snapshot without protocol or age
tracking; desktop PID joins must establish parent and process start identity
because isolated replay can execute the exact same binary.
Dev2 source implementation authorized after design review: require useful
time alignment, explicit coverage limits, no IDs or new protocol. Initial
two-file sampler passed independent source review; no Cargo or commit.
Startup window alone misses 40-minute growth. Dev2 authorized to add the
mutually exclusive delayed marker (38–43m), review the delta, then use the
warm debug target serially. `7daa564ab` passed independent review, serial
debug build (46.80s; minimum sampled free 11.47 GiB), and network-denied
startup marker checks. Exact two-file delta merged as `2f4ebc2f7`.
Canonical signed Capsule build started with ~12 GiB free and a 9 GiB
stop floor; log `batch-delivery-20261119/late-heap-capsule.log`.
Full 21-attempt and 38-minute checks started on the isolated, network-denied
debug artifact at 22:45 local; neither has issued a turn.
Immediate endurance passed: indices 0–20, final at 300065ms, no extra
rows through ~319s, clean retirement. Receipt
`/tmp/dev2-census-endurance.rtjNy5/immediate.json`. Original delayed arm
interrupted without a receipt by desktop restart; isolated retry PID12031
started 22:54:15 local with the same debug artifact.
Signed Capsule `9768859a` active at control revision 549229, payload
11834 (start identity 1795100014288267), app-server 11844 starting
22:53:38 local. Strict deep signature verified. Bootstrap fanout succeeded
2/2; `/self` recovery persisted at 14:53:45.455Z and assistant commentary
at 14:53:53.412Z. Do not repeat restart. Desktop delayed marker present;
age-matched capture armed by Dev2 in bounded job 44810 for 23:32:38,
23:33:38 and 23:35:38 CST. Full parent and server identities pinned;
accept only adjacent same-process successful brackets within 35 seconds.
Original isolated termination mechanism unobserved; PID12031 is the sole
isolated retry.
Isolated retry passed: first sample at 2,280,002 ms, valid vmmap bracket,
exit 0 and group ESRCH. Durable receipt under `dev2-native-census-endurance/`.
Installed age-39/40/42 receipts all joined adjacent registry counts 5→5,
with default-zone allocated 2.4/2.2/2.4G and footprint 3.4/2.6/2.4G.
At age 39, empty-large 1.4G and empty-small 116.0M resident. Counts only
describe observed endpoints and do not establish membership or ownership.
Signed idle-cardinality qualification passed after the reviewed generated
worker escape fix and compile preflight; preserve the original SyntaxError.
On `9768859a`, loaded allocated 146.60/413.50 MiB (1/3), equal 6.21 MiB
empty baselines; +133.45 MiB per extra Session for this fixture. After
verified unload allocated 6.80/6.98 MiB; empty resident 159.90/258.70 MiB.
Both arms retired cleanly with no provider POST. Reversed pair also passed:
age-58 allocated 146.60/430.20 MiB (1/3), then 6.80/7.23 MiB after
unload; empty malloc resident 162.50/238.30 MiB. Both groups retired
with exit 0 and zero POST. Receipt `idle-cardinality-reversed.jsonl`.
Installed executable and existing dSYM match arm64 UUID
`ADBF755D-B938-3E32-8B02-C66671B2D39E`; isolated allocation-origin preflight
authorized on the isolated signed cohort, with bounded collection and
matched stack-logging-off controls. Keep the canonical dSYM symlink and
its target; no desktop restart is required for this cohort.
Origin trial stopped after instrumented unload: 11,377,091 bytes, 2,756
groups; all initially rejected by an overly broad hex-address rule. Loaded
instrumented arm unrun. Offline exact-UUID symbolization resolved 24/24
sampled addresses. Reviewed offline pass named 1,991/2,018 unique in-image
addresses; 672 groups / 35,994,544 reported bytes matched history/context
origin, 271,925,824 reported bytes unassigned. This is address coverage
and allocation-origin evidence, not owner or heap-byte coverage. Approved
only the missing loaded arm, using the same caps and reviewed offline parser.
Loaded arm collected 17,186,314 bytes in 2.19s and retired. The report path
was redacted, so the original exact-path gate rejected it. Independent
offline review confirmed raw hash, PID and image UUID/base but no
contemporaneous executable identity bracket. Preserve as unqualified.
Dev2 authorized one corrected loaded capture with kernel executable and
start identity checks before/after collection, fixed review and inert
preflight, current caps and no desktop restart. Dev3 independently sizing
typed model/display archive payloads. Pinned explicit-resume archive has
34.60 MiB of decoded strings in initial display input, vs 2.84 MiB of
model suffix/summary strings before truncation (125 responses plus summary,
excluding reference context). These are input lengths, not heap capacities;
the fixture has no prepared snapshots for the e54 projection to strip.
At age 75, stack-logged vs plain loaded cumulative CPU was
3.786 vs 1.672 s (24 MHz ticks), and RSS 610.8 vs 601.1 MB.
Corrected loaded-only capture qualified with live executable brackets,
3 loaded and zero POSTs: `bound-loaded-symbolized-summary.json`. History-only
groups reported 254.1 MB loaded vs 36.0 MB unloaded, mixed groups 227.8 MB vs
zero; named in-image occurrences 97.7% vs 98.3%. Unloaded identity evidence
is weaker and runs are separate; these are descriptive stack origins.
Dev3 isolated 83.65 MiB of sampled origin bytes on the SessionConfigured
display clone path (178 groups with positive payload frames). Candidate:
omit nested initial_messages only in stored live display, preserving full
delivered event and durable semantics. Dev2 audit found display projections
do not consume nested initial_messages; rollback reloads durable history.
The separate CodexThread.session_configured owner remains unchanged.
Dev2 authorized to implement after byte-preserving ff-only sync of its
unrelated WIP, then independent review, focused parity tests and debug build.
Dev2 commit `0e40557f2` exact reviewed hash verified; serial debug and
owning unit test passed. Integration compile stopped near 9 GiB, no parity
result. Signed package deferred at ~9.05 GiB. Preliminary public parity
assigned using the pinned signed A and existing reviewed debug B; this
does not substitute for signed parity or internal event delivery tests.
Preliminary launch held: the build receipt records source and success but
not the output digest at build time. Dev2 is sharing retrospective provenance
with Dev3 for review. The stopped integration build exposed only ~109 MiB
of safely isolated partial cache; insufficient for signed packaging. Dev1
checking older incremental cache for a safely reclaimable subset.
Preliminary debug parity remains on HOLD after independent review of
retrospective provenance; no replay. Dev1 verified safe unused compiler
bookkeeping. Removed 268 single-link dep-graph/query-cache files only;
actual available bytes 9,728,872,448 → 13,701,378,048.
Canonical fast-forwarded to exact reviewed `0e40557f2`; signed B packaging
started with the 9 GiB guard. Log `batch-delivery-20261119/session-configured-capsule.log`.
Signed B `4f25e87f` built and strict signature verified. Candidate remains
in incoming; Dev3 running the reviewed isolated public semantic lane before
desktop activation. Signed memory A/B has not run.
Both signed pins and generated worker compile passed. Semantic replay
stopped on an unlabeled assertion in baseline A after archive normalization;
owned group retired, B never launched. Preserve first receipt and localize
the A assertion with reviewed stage diagnostics before retrying.
Staged A retry reached rollback successfully but failed the combined ID and
cross-surface visible-turn count assertion. Separate those checks and verify
durable rollback independently; rollback uses live projection, so establish
the same-surface invariant before requiring a count delta. B remains unrun.
Numeric A probe confirmed matching IDs and 16/16/16 visible turns
(pre-read, rollback response, post-read), intact durable prefix and one
num_turns=1 append. Same-surface prefix gate failed. Preserve the result
as baseline issue; Dev1 audits cause. Dev3 split the parity lane into
large-archive read/resume and a rollback-qualified fixture with full
ordered output and durable checks. No activation.
Split signed lanes ran and retired cleanly. Small fixture passed 2→1,
prefix and one durable rollback event in both arms; durable append digest
matched. Large read/resume and all four small public-response digests
differed across A/B. Dev3 is localizing fields with redacted evidence and
same-arm control as needed. Do not infer regression or parity yet; no A/B
memory execution or activation until resolved.
Signed same-arm control found the same differing field signatures as A/B:
generated thread/scratch tokens and rollback `updatedAt`. No B-specific
difference detected; exact path-limited normalization and strict digest
recheck assigned. Prior failures remain intact.
Exact normalized signed public parity passed A/A2 and A/B in both lanes;
all six groups retired with exit 0. Large rollback remains unresolved;
small fixture proves rollback and durable append without model response
items. Signed memory A/B authorized with exact incoming B pins.
Signed A,B,B,A passed: settled baseline-adjusted allocated heap fell by
84.20 MiB (20.67%) and 98.90 MiB (23.44%) on three-session archive replay.
All six settled comparisons improved; all arms unloaded and retired, zero
provider requests. Evidence `dev3-session-configured-signed-ab/receipts-4f25e87fb5194f83/`.
Activated signed `4f25e87f` at revision 549232; strict signature and running
app-server digest match the tested candidate. Payload PID 35205, start identity
1795108171017097; app-server PID 35215. Bootstrap 1/1, one durable `/self`
recovery input at 17:09:42.677Z followed by assistant commentary at
17:09:52.037Z. Restart tool disconnected after activation; do not retry.
New desktop at ~70s: footprint 1.5G, allocated 813.8M, empty-large
resident 761.7M; unmatched early sample. Existing capacity probe emitted
three partial first observations, all truncated; do not extrapolate.
Dev3 auditing the 133.55 MiB attributed display backing allocation and
whether the existing probe can quantify exact vector capacity in a
separate isolated lane. Audit found three bootstrap reallocs totaling
133.55 MiB; estimated spare backing ~66.8 MiB, unverified as savings.
Existing runtime probe mixes backing and nested capacities. Dev2's separate
append tail fast-forwarded to canonical `ac605f250`; both committed file
hashes match independent review. 13 display tests and debug build passed
(`dev2-packed-resume.3koahmf9`); unrelated dev2 WIP remains untouched.
Canonical release compilation passed; package staging hit the 9 GiB
guard and stopped before signing/incoming publication. Launcher control
hash unchanged; removed only this attempt's dead Electron staging and
generated resource staging (553 MiB reclaimed). Reclaimed another 1.55 GiB
from 51 idle, inode-verified Dev2 compiler metadata files; four Git statuses
unchanged. Guarded retry passed (9.65 GiB minimum), control unchanged.
Strictly verified signed B `f5f27dae56723ec547942e1dde923bf7eccbf17f3e31c28e6657f4aa73b13bd0`
at `capsule-1795109609962-6df3c9ab7f268181`; manifest and executable pins
handed to Dev3. Signed public A/A2 and A/B full digest parity passed in both
lanes (large resume/read; small rollback/post-read/durable append), with
zero provider calls and all six processes retired. Memory A/B/B/A passed:
all six settled comparisons improved, by 50.10 MiB (15.51%) and 48.10 MiB
(14.89%) in the two orders. Unload deltas below 1 MiB; cumulative CPU ticks
higher for B in both pairs. Four clean retirements, zero provider requests.
Receipt directory `dev3-session-configured-signed-ab/receipts-f5f27dae56723ec5/`.
Installed at revision 549235; desktop PID 42944/startIdentity
1795110181886081 and app-server child 42954 run from the selected signed
artifact. Installed manifest and executable hashes match B. Restart tool
disconnected after activation; no retry. `/self` persisted one recovery
input at 17:43:11.436Z followed by assistant output at 17:43:18.922Z.
Installed follow-up on the same child at ages 2:17/2:43/3:09:
840.6/842.7/966.8 MiB allocated; 734.9/816.0/843.3 MiB empty-large
resident. CPU +26.12/+18.63 seconds across two ~26s intervals.
Same installed child at age 10:22 reached 1.8 GiB allocated, 3.4 GiB
physical footprint and 1.4 GiB empty-large resident (2.93 GiB RSS).
Uncontrolled workload: no role, history membership, or A/B inference.
A short stack captured prepared tool audit rollout envelope and typed parsing;
another observed path is listener child lifecycle rollout loading. Neither
sample gives a full CPU accounting. Dev1 confirmed the three-file WIP is
test-only instrumentation and the prepared audit still needs complete
durable selection; keep WIP intact and defer that optimization.
Dev1's second audit found ordinary noncandidate rows already parse once;
inner-tag rejection would lose legacy/duplicate-key and malformed-row
diagnostics. Prior selective reader regressed compacted controls by
10.0% and 126.8%; close that candidate without edits.
Dev2 investigated the distinct lifecycle path. Broad skip on Some was stopped
before edits: local fallback can repair stale or missing SQLite metadata,
and Some(live) does not guarantee a live-writer path. Dev2 auditing a
storage-owned fast path that must preserve repair and existing authority.
Audit narrowed it to the initial local live-writer hit; a miss must retain
the original fallback including its later writer re-probe. Healthy hits
have no identified native metadata writes, but skipping them drops parse
and skills diagnostics; alternate backends must retain existing behavior.
Dev3 found a public parent `thread/read`
route to the same child lifecycle lookup and is qualifying it on signed A
with a reviewed private fixture, zero provider traffic, and a positive
stack gate. Signed `status-a-v2` passed: 25 parent reads Waiting(Child),
two loaded, zero POST, unchanged durable bytes, unloaded and retired.
The stack connects normalization to the local reader's initial writer
hit and full parse. v1 retired exit 1 on a harness NameError; diagnostic
only. No-stack A-only controls passed (64 reads per arm, four clean
retirements): 73.23–73.74 CPU ms/read with one loaded child versus
1.08–1.16 without. This measures the extra workload of the loaded-child
case, not isolated parse cost. Dev2 authorized to implement the narrow
native lifecycle-only branch; ordinary history APIs, cold/repair paths,
and alternate backend diagnostics stay intact. Dev3 preparing signed
parity and CPU A/B/B/A with zero-child and cold controls. Require at
least 20 ms and 25% loaded-case savings in both orders before activation.
Candidate `8aa9ccd31` matches static review (`265c28a0…`, excluding WIP);
three focused thread-store tests passed. Debug build stopped at 9 GiB;
no active compiler/lock found afterward, but exact PGID was not recorded.
PM reclaimed 1.56 GiB from 122 verified idle compiler metadata files,
with all four Git statuses unchanged (`dev2-live-status.jz8ev22q/pm-reclaim.json`).
Cold A confirmed parent-triggered unloaded-child history reads and repaired
the deliberately stale SQLite path before any direct child read. Both runs
failed a later direct-child terminal assertion; full lane remains unqualified.
Direct child `thread/read` can auto-resume; reviewed replacement checks
the parent result without that extra request. Guarded debug retry passed
(9.13 GiB minimum, PGID 48217 ESRCH). Fast-forwarded exact reviewed
`8aa9ccd31` to main. Reclaimed 3.75 GiB idle canonical debug bookkeeping;
guarded canonical build passed (9.85 GiB minimum, launcher unchanged).
Strict signature and manifest/binary hashes verified for incoming
`47f8715364e7c6b72dbf2c6f38319d82fc78cff7caddf412e6dbc4e885288b2f`.
Signed A/A2 and A/B full response and durable parity passed in loaded,
zero and cold lanes. All 12 CPU arms passed: loaded 70.93→1.23 and
74.57→1.06 ms/read; zero and cold within preregistered thresholds.
Receipts `dev3-session-configured-signed-ab/status-cpu-ab-47f87153/`.
Installed at revision 549238, desktop 53543/startIdentity
1795112842969396 and app-server child 53555. Strict signature and installed
manifest/binary hashes match B. Restart tool disconnected after activation;
no retry. Durable `/self` recovery input at 18:27:32.668Z was followed by
assistant output at 18:27:40.338Z.
Installed passive follow-up, same app-server PID/start: at age 1:55
physical footprint 2.1 GiB, allocated 1.2 GiB, empty-large resident
934.6 MiB; at 2:14 footprint 2.3 GiB, allocated 1.0 GiB, empty-large
resident 1.2 GiB. Uncontrolled workload; no cross-release inference.
At 2:51 footprint fell to 1.6 GiB and empty-large to 489.4 MiB while
allocated rose to 1.1 GiB. Dev3 advancing a same-release keep/unload
crossover with fixed process age and exact registry membership; it can
establish behavior for the replay workload, not attribute desktop owners.
Signed keep/unload/unload/keep completed; all four exited 0. At 75s
unload reduced allocated heap by ~274 MiB in both paired orders.
Empty-large residency moved in opposite directions: ~110→73 MiB and
~33→71 MiB. This rules out assuming a fixed residency reduction from
unloading this cohort. Receipts `empty-crossover-47f87153/`; timed
SSE replay now owns the measurement window.
Recomputed the same 75 s checkpoints: unload reduced zone allocation
273.9/274.1 MiB, RSS 80.8/64.8 MiB, and footprint 173.9/49.8 MiB.
Empty-small residency increased 146.3/113.8 MiB after unload in the two
orders. The receipts establish separate live-allocation and residency
responses for that three-session workload; empty-small there does not
explain the recent production sample's nonempty small-region swap.
First paced SSE arm stopped at initialize EOF, followed by EPERM from
failure cleanup. Exact PGID 55038 later returned ESRCH; stderr was
suppressed, so startup cause is unknown. No turn/SSE, burst, or timing
result. macOS log for exact PID identified SBPL compiler rejection of
the nested `subpath` filter, before app-server initialization. Dev2
preparing a newly reviewed equivalent rule and cleanup receipt, with
synthetic isolation and initialize-only gates before pacing.
Corrected runner passed both gates and both timed arms on signed
47f87153. All 588 prefixes (3,077 bytes) exact per arm, one local POST
each, clean retirement. Relay median/p95/max 0.585/0.973/3.169 ms
paced and 0.629/4.323/7.049 ms burst. Deliberate producer delay reached
953 ms; this validates separation from relay delay in this fixture.
Receipt `dev2-timed-loopback-47f87153/qualified-run.jsonl`.
Official strict inert failure is distinct: dyld CacheFinder aborted before
main, with no identified denied resource. Successful allow-default
loopback is not official isolation proof. Dev2 checking exact loader
diagnostics. Bounded review found no identified loader operation or
resource, so host inert launch is on hold. Offline macOS guest remains
the actionable alternative. Current inventory found no provisioned guest
or mounted alternative; 11.94 GiB free leaves 1.94 GiB for provisioning
after floor and staging/growth reserve. Verified guest capacity required.
Checklist `dev2-visible-preflight-20261119/offline-macos-guest-checklist.md`.
Installed age 16:38 on same PID: 2.9 GiB footprint, 1.7 GiB allocated,
1.2 GiB empty-large resident. Descriptive; Dev3 auditing passive
membership evidence: renderer's 10-minute unsubscribe grace and server's
30-minute idle-after-last-subscriber delay can stack. No same-process
bracket yet. Do not shorten grace without measuring actual unsubscribe,
unload and re-selection/hydration costs, with approvals and activity intact.
Three saved renderer and three census sets lack joinable deselection,
unsubscribe and return timestamps. Dev3 now preparing reviewed signed
scratch comparisons for still subscribed, unsubscribed but loaded, and
unloaded returns; use exact membership and normalized hydration parity.
This measures return cost at controlled ages, not desktop return frequency.
Six signed scratch arms retired cleanly with zero provider calls. Observed
wall times ~190–191 ms subscribed, 194–200 ms unsubscribed but loaded,
436–450 ms expired. Full response digests differed, so v1 is unqualified;
receipts preserved at `return-cases-47f87153-v1/`. V4 localization isolated
the exact threadId/runtimeSessionId aliases; pinned serializer and runtime
alias checks justified normalization. Fresh six-arm parity passed. RPC wall
208–212 ms subscribed, 197–212 ms unsubscribed but loaded, 447 ms expired;
CPU 202–205 / 191–206 / 494–495 ms respectively. Scratch unload delay 1s,
zero provider, no installed UI latency or production return distribution.
Receipt `return-alias-parity-47f87153-v1/`. Keep production grace unchanged
until the expected frequency of paying the cold penalty can be bounded.
The return harness forces includeTurns=true even when already subscribed;
fresh desktop cache can skip that RPC. Dev3 audited three costs: durable
resume preparation, live display clone/projection, and a second durable
read for runtimeRestartHistory. Dev2 auditing selective durable projection
and snapshot freshness; do not reuse an earlier read across listener or
resume work without proving no lost durable events. Dev3 independently
auditing includeTurns=false: init context, stats and activity items survive
clearing turns and must preserve parity.
Dev2 confirmed the existing phase trace exposes `persisted_history_ms`
and is preparing reviewed signed controls on the 28 MB archive. A
same-phase selective retention candidate can preserve typed parsing,
diagnostics and late freshness; any memory or CPU gain remains unmeasured.
Dev3 identified a separate conservative no-turn shortcut only when the
same display snapshot proves it cannot produce active commands; unknown
cases retain the existing projection. No implementation authorized yet.
The pinned display archive contains 1,504 command begins and 1,504 ends,
so a command-absence guard would not help this real workload. Defer it;
the shared reducer has no existing command-only mode. Filtering before
projection would affect turn binding, rollback, item IDs, and exit
reconciliation; filtering afterward saves no projection work. Close this
candidate and prioritize the measured durable history phase.
First signed phase baseline retired exit 1 after the no-turn warmup;
no full read qualified. Preserve `dev2-restart-phase-47f87153/baseline.jsonl`
and exclude its partial timing. Dev2 localizing the assertion before a
reviewed retry; keep the original archive for timing and a separate
fixture for positive restart interruption semantics. Second attempt
also retired exit 1 under a combined assertion. PM independently verified
15 canonical `task_started` and 15 `user_message` records in the pinned
archive; earlier oracle recognized only the `turn_started` alias and
therefore expected 15 instead of 30. Verify post-resume counts and
separate CPU monotonicity before admitting timing.
Corrected typed diagnostic passed: all 20 checks had monotonic CPU and
exact ordered event parity. Original and interruption derivative had 30
and 31 events respectively; post-resume durable hashes stayed unchanged
and both workers retired exit 0. `typed.jsonl` intentionally has no timing.
Qualified signed timing on the unchanged 28 MB archive, eight reads per
mode: full/no-turn RPC medians 159.39/89.95 ms, shared view 18.49/18.69 ms,
extra durable phase 59.57 ms (59.44–61.89), CPU 3819372/2161012 raw ticks.
Ordered parity, durable bytes, zero provider and retirement passed;
separate 31-event interruption derivative untimed. `timing.jsonl` in
`dev2-restart-phase-47f87153/`. Dev2 implementing bounded selective
retention at the same late read point; existing typed decode retained,
so no assumed CPU gain. Require signed peak reduction and parity.
Preregistered fresh A/B/B/A timing and a separate sampled-RSS pass.
Peak rise must drop at least 8 MiB and 10% in both orders; collect
at 5 ms target cadence, require RPC bracketing and at most 10 ms gaps.
Wall/CPU control tolerance max(5 ms, 5%); no-turn/cold RSS tolerance
max(8 MiB, 10%). Compare exact response and ordered restart facts first.
Dev3 preparing reviewed adapters pending exact B; initial review found
digest binding, RSS ending bracket, and cross-slot comparison gaps.
Candidate `8af245194` matches the independently reviewed diff; two
focused tests and serial debug build passed. Fast-forwarded to canonical
and compiled the release. Ordinary incoming copy hit the 9 GiB guard;
verified intact signed seed, removed only abandoned staging, and used an
APFS clone with full manifest/tree and strict signature checks before
publishing incoming `90a5cc06`. Launcher control unchanged. Exact B pins
sent to Dev3 for independently reviewed parity followed by comparison.
Signed comparison rejected B: exact semantics passed, loaded median RSS
rise was zero in all arms, and cold RSS rose 61.81/59.66 MiB in the paired
orders. Wall and CPU gains did not reach the speedup threshold. Reverted
by `d108e3165`; tracked tree equals installed source `8aa9ccd31`. No
activation or restart. Preserve the signed B and all measurement receipts.
Dev2 found no existing byte-version proof joining the early resume read
to the late restart-history read: path/owner/inode cannot rule out append,
trim, rollover or same-size edits, or preserve late lookup diagnostics.
Keep both reads independent. Next distinguish full typed read from config
loading and metadata application in the ~70 ms loaded auto-resume phase
using a separately reviewed signed A-only diagnostic on the pinned 28 MB
archive. Dev3 auditing the projected turn/start summary's contract versus
thread/read; the prior read-side port lost diagnostic parity.
Signed no-turn diagnostic qualified 31 loaded reads, zero provider calls,
exact response parity and clean retirement. Typed rollout decode appeared
in 514 of 641 sampled auto-resume stack observations; config loader
appeared in five. Counts show CPU stack presence, not wall-time shares.
Receipts `dev2-restart-phase-47f87153/early-phase.{jsonl,sample}`.
Dev2 authorized a bounded candidate after audit: existing projected
parser only for successful metadata refresh of the same loaded native
owner. Explicitly limited typed diagnostics for skipped non-event rows;
all ambiguous or repair cases fall back before apply; never retry after
apply begins. Preserve cold reads and independent late restart history.
Initial projected refresh static review passed. Before validation, Dev2
is adding a deterministic caller-level fallback/no-retry regression and
successful-route evidence to the existing read completion trace. Dev3
preregistered signed A/B/B/A with cold, malformed, explicit projection
rejection, and unknown-role controls. Primary no-turn gain must exceed
10 ms and 10% in both orders. Disk headroom is under 1 GiB above the floor;
Dev1 identified 202 idle Dev3 compiler bookkeeping files; PM verified
their identities and unlocked state and reclaimed 2.24 GiB. All four
Git statuses unchanged. Final static review passed (`c98ec464…`);
Dev2 authorized for serial focused validation and debug build with
the 9 GiB guard. Focused test and debug passed with clean process-group
retirement; canonical fast-forwarded to `a2a6d64de` with reviewed diff
unchanged. PM reclaimed another 2.55 GiB from 168 identity-verified
idle Dev2 compiler metadata files; all Git statuses unchanged.
Guarded canonical signing passed (minimum 9.54 GiB, launcher unchanged).
Strict signature and hashes verified for incoming `5d715bcb` from
`a2a6d64de`. Dev3 received exact binding for signed semantic and timing
controls; signed B static binding passed. The v1 unknown-role slot 1
supervisor exited 1 before spawning app-server: `wire_control` used
a slice endpoint computed before editing the phase text, causing
`IndentationError: unexpected unindent` at generated line 277. No other
slot or timing ran. v2 recomputes the endpoint, preserves the v1
window and receipt, and passed offline compilation for five lanes
on A and B (10/10). Fixed reviewer v2 PASS; gates unchanged.
v2 diagnostic generation then failed because `control` was shadowed.
Reviewed v3 fixed the binding and used its own receipt namespace. All
16 semantic workers retired; diagnostic, cold, and SQLite repair match.
Unknown-role typed checks passed, but full response digests differ in
both modes even between A/A. Timing remains blocked pending exact field
localization; no activation. Reviewed signed A/A found only
`$.thread.updatedAt` in both modes, equal to each scratch rollout's
mtime. Dev3 to run fresh reviewed A/B/B/A with sealed identical mtime;
keep the literal timestamp and full response checks. Receipts:
`dev2-restart-phase-47f87153/projected-localize-aa-v1/field-differences.json`.
V4 exact semantic PASS, then both signed timing orders passed: no-turn
wall −46.05/−48.64 ms, CPU −46.11/−48.47 ms; full wall −45.64/−48.12
ms, CPU −45.64/−48.11 ms. Cold within gate. See
`dev2-restart-phase-47f87153/projected-refresh-v4-score.json`.
Installed-effective: one restart, tool interrupted by actual switch.
Control revision 549241 selects `5d715bcb` (`a2a6d64de`), runtime PID
74484/start 1795118743393145, app-server PID 74493 from that Capsule.
Manifest and binary match pins; strict deep signature PASS; rollback
`47f87153`. Bootstrap fanout 3/0; live `/self` rollout contains one
post-start recovery input at 20:05:54.325Z and assistant output at
20:06:02.786Z. No restart retry or timing rerun. Installed timing on
ordinary desktop navigation remains unmeasured.
Passive installed log check retained one startup full read (1303 ms,
projection false); no qualifying warm read. The existing event logs
below 200 ms at INFO, so retained WARN rows cannot establish warm-path
coverage or speed. Dev3 found no current local read-only export for
the feedback ring; stderr startup filtering and OTel do not expose this
event. Shared DB time bounds are not a PID join. Do not duplicate scratch
A/B or upload feedback for this. Warm natural hit evidence remains open.
For natural memory, the same-PID desktop census at 39/40/42 minutes
shows RSS 4426720/3613072/3347488 KiB without attributable membership.
Existing renderer counts and the unload-start INFO cannot supply that
join. Evaluate bounded opt-in observation at the main RPC send/settle
and notification boundary: unsubscribe ACK, confirmed removal, then
return/read ACK and membership, with identity-pinned memory snapshots.
Brief review requires correlation from real selection intent (background
subscribe also reads), ready child identity and bounded pending cleanup;
ambiguous order is inconclusive. Reviewed conditions are incorporated in
`native-navigation-membership-memory-brief-20261120.md`. Dev1 checking
whether the existing call path can establish exact return correlation
without changing IPC, and whether a narrower unload bracket is feasible.
Static no-go for exact return: renderer generation never crosses IPC;
generic reads and cached returns are ambiguous. Existing installed
capture has no timestamped completed close, so no passive unload bracket
is qualified. Do not add IPC merely for this capture. Dev1 checking
feasibility of a narrower server-owned idle completion signal via an
existing opt-in sink, without extra RPC or selection claims. Verified
installed app-server stderr feeds Electron, whose stderr is `/dev/null`.
Candidate: one opt-in marker at successful idle removal and an allowlisted
adapter in the existing bounded sink; no IPC or registry query. Dev1
confirmed the shared renderer budget is insufficient for a 55-minute
acceptance run; reuse the writer only with an independent bounded budget.
Dev1 is 13 behind with no divergence, but holds reviewed test-only WIP
and unrelated preferences/assets. Keep intact pending clean sync.
Dev1's three-file draft has a verified external recovery patch against
`1233c0873` (`dev1-prepared-timing-recovery-20261120/receipt.json`);
forward/reverse checks reproduced exact reviewed and base file bytes.
No checkout changes. Fixed review rejected SQLite: WARN-only filter,
lossy shared retention, and PID/UUID without OS start-identity binding.
Only the bounded child stderr adapter is viable if the opted-in event
can reach it without changing global filters or severity. No implementation
yet. Fixed review requires producer provenance, no stderr stalls on the
removal path, and an emission-time interval for memory bracketing.
The consolidated brief now proposes a dedicated nonblocking diagnostic
pipe for exclusive writer provenance; shared stderr is not sufficient.
All three fixed worktrees have preserved WIP; implementation is pending
checkout disposition and launch-parity review.
Dev3 saved `dev3-5d715bcb-codex-01660-natural-pairing-run-card.md`;
15 synthetic scoring assertions passed. Official 0.166.0 supported
exports still lack a complete attempt ledger, returned model/tier, and
joined text/usage. NO_BASELINE. Response-average API rate includes
waiting; report it separately from visible text pace and TTFT.
Dev2 is preparing a reviewed short/long renderer replay with pinned
installed bytes and the same 588-chunk pacing. Natural captures cover
only prefixes (longest 3.73 s, renderer cap 255/256; separate join
153/175 with no completion). Report oldest/newest layout lag, backlog
and final drain; provider-rate comparison remains separate and blocked.
After restart the identical ASAR/schedule were repinned to `5d715bcb`;
no runner had launched. Fixed review HOLD on scratch isolation,
process retirement, disk guard and visible geometry; Dev2 addressing.
Final static re-review cleared isolation, geometry and safe process
retirement (exit observation without reaping, signals before sole wait).
Dev2 proceeds with the bounded replay under the existing authorization;
runtime evidence pending.
First guarded replay stopped with `__enter__` and cleanup EPERM before
any RSS sample; no timing accepted. Dev2 checking worker retirement and
will validate guard cleanup on a harmless canary before a reviewed retry.
Post-failure review found two uncovered cleanup paths: a receipt write
after spawn and a failure closing the exit monitor. Dev2 moved both under
unconditional process retirement; static review passed. Canary proved
network bind refusal and spawned its owned sleep child, but cleanup
returned EPERM and failed qualification. Exact PIDs 76404/76407 no
longer present. Reviewed canary 2 passed bind refusal, exit 0 and PGID
76500 ESRCH. Attempt 2 retired (76523 ESRCH) but the in-sandbox
`ps` could not validate the installed PID; no renderer result.
Dev2 evaluating supervisor-side identity checks with network denial intact.
Reviewed supervisor-side check verified Chrome 76673 in PGID 76671.
Chrome exited 21 at its AF_UNIX singleton bind under full network denial,
before any page or timing; supervisor confirmed ESRCH. No rerun with this
policy; Dev2 checking viable offline alternatives and will document any
proposed policy adjustment separately before execution. No installed
alternative preserved pinned renderer bytes and real layout under full
socket denial. Dev2 to independently review and test only the narrow
private scratch Unix socket policy with canaries; retain IP deny.
Reviewed scratch canary exit 0: owned bind/listen succeeds; alternate
paths, symlink escape, outside Unix connect and IPv4/IPv6 TCP/UDP probes
denied. Dev2 aligning the actual guard with the tested rule before a
reviewed minimal Chrome/fixture preflight. Actual canaries passed, but
Chrome used Darwin per-user temp rather than the scoped TMPDIR and exited
at singleton bind. PGID 78132 retired (ESRCH). Stop this Chrome policy
branch without expanding the exception; no renderer metrics.
Separate passive `5d715bcb` renderer trace `bb9ac888` yielded two
document/item-local prefix matches: 8 batches/27 deltas over 476 ms
(max ingress-to-layout 13.2 ms, matching completion length), and 46
batches/172 deltas over 3.51 s (max 27.8 ms, no completion). Existing
rows do not establish independent upstream coverage.
Follow-up on the same longer prefix: oldest-ingress-to-layout medians
by consecutive batch thirds were 11.20/10.40/10.85 ms (15/15/16).
No progressive widening in the recorded prefix; final drain unknown.
The same installed capture contains five `thread_read_count` increments
and three snapshot layout records (81.2, 8.9, 12.2 ms). Source binds the
counter to sends, without timestamps, request shape or handler phase.
No retained server `persisted_history_ms` record in the bounded recent
window; ordinary summaries may be INFO. This does not size natural
late-read frequency or prove duplicate server work.
Dev3 preparing a
reviewed single-item aggregate with bounded progress checkpoints to
measure sustained lag and final drain without per-delta trace rows.
Fixed review requested item-content revision binding, actual App
continuity coverage and Electron one-shot grant coverage; brief revision
underway. Dev2's unrelated one-file WIP has byte-exact verified recovery
(`dev2-server-request-recovery.6zo84N/`); owner authorized to park it on a
local preserved Git ref and return to clean canonical before handoff.
Parking verified: `park/dev2-server-request-clippy` at `57ca3828f`,
Dev2 clean at canonical `a2a6d64de`. Revised design passed fixed review;
Dev2 now owns implementation against the pinned
`dev3-renderer-long-item-implementation-brief.md` (SHA `51793947…`).
Before signing, Dev1 auditing peak build space and idle reclaim options;
last signing low-water was 9.54 GiB, current free about 9.7 GiB.
Capacity HOLD: earlier measured signing start/minimum 11.06/9.65 GiB;
warm recommendation 11.1 GiB with 9 GiB floor, more if Cargo is cold.
Standard renderer-only packaging still invokes Cargo. Initial safe
candidate inventory 0.57 GiB is insufficient; broader audit did not
verify additional reclaim. Keep signing on hold and preserve rejected
signed controls as evidence. Dev3 verified byte-exact recovery for all
three owned tool-service WIP files (`dev3-tool-wip-recovery-7d7tozfi/`);
checkout unchanged. Saved snapshots can show lower allocated heap with
higher empty residency; idle work differed by up to 220.8 MiB of empty
residency while loaded allocation changed only 0.4–1.1 MiB.
Dev3 ranked the whole-segment input buffer first, based on an older
50.6 MB file-read allocation group. No verified peak bracket on
`5d715bcb`; another unmodified replay would not establish ownership.
Older-segment streaming is also a no-go on this pin: the manifest
orders paths without sealing their bytes. Whole-file I/O and UTF-8
validation precedes parser effects. One metadata-only lineage has 51
older segments totaling 3.38 GiB (99.63% of bytes), largest 254.47 MiB;
verified sealed coverage is zero. Do not infer peak savings from size
or add a persistent seal without a separately justified design.
Mutable-head streaming and selective retention stay closed.
Broader cache inventory identified LarkShell, Firefox/Mozilla and
Codex runtime caches; audit found no verified idle/rebuildable subset.
Lark and Firefox are active; Codex runtime dependencies lack a verified
rebuild source. None deleted. Free 9.66 GiB; signing still on hold.
Verified `dist-seed-capsule` duplicates retained `5d715bcb` (~564 MiB
logical allocated size); `dist-app` has six unmatched files and stays.
Even optimistic recovery with known metadata gives ~10.77 GiB,
below the 11.1 GiB warm start recommendation. No supported Cargo skip.
Prepared recovery cannot stop once both facts are found: later segment
failure and winner replacement are observable. Dev3 is bounding a
separate `InjectedContext` copy that can become a scoped borrow at the
caller, preserving the owned display fact and all recovery behavior.
The staged plan changes only the borrowed sibling extraction and use.
Sealed fixture siblings are 254 serialized bytes each; the ~2 MiB
fixture value is the prepared item and does not qualify. No demonstrated
material savings; fixed reviewer passed the plan and confirmed HOLD on
implementation and WIP parking.
Renderer implementation review HOLD: bind layout evidence to the
rendered revision, reject conflicting starts before eligibility, and
avoid mounting markers when disabled. Dev2 revising with React and
window-caller coverage. Re-review cleared those three findings and
held on conflicting notifications for the tracked item (wrong thread,
turn, or terminal type). Dev2 added the repair for fixed re-review;
final continuity re-review PASS. Focused Electron 7/7, App/accumulator
4/4 and offline browser 6/6 passed; no new test processes remained.
Minimum free 10,084,124 KiB. Post-commit audit of `ffa6aca44` found
overwritten pre-existing clientPerformance tests. Dev2 restoring them
verbatim and repeating affected verification after fixed review; hold
integration and signing. No installation yet.
Restoration passed fixed review and final App/accumulator 9/9; the
Electron 7/7 and offline Chromium 6/6 results cover identical product
bytes. Minimum free 10,075,332 KiB; no new test processes retained.
PM verified all 12 file hashes and full-index binary diff `1c695c3f…`,
then fast-forwarded canonical to `79fe02582`. Signing remains on hold
for capacity, so installed `5d715bcb` has no new natural capture yet.
No other allocation candidate clears the 8 MiB evidence gate.
Dev3 checking collector support and signed dSYM for one isolated full
read: attribute simultaneous live bytes to response, input and decoded
late history. Post-response heap census is insufficient. Fixed preflight
verified strict signature and matching arm64 dSYM UUID, but found no
allocator-to-RPC phase clock join or hard bound on native stack-log
storage. No target run. Dev3 evaluating bounded in-process phase
counters; no stack-log collection. Three opt-in process-wide samples
can bracket the late history vector (before read, after return, after
drop), but cannot size decoder-internal peaks or individual objects.
Revised three-point brief passed fixed review; qualification remains
blocked on comparable RPC-free samples of the same app-server allocator.
Follow-up found no installed collector with verified task access,
all-zone coverage and comparable `size_in_use` sampling. Late-read
`Vec` capacity is O(1) but sizes only its slot buffer, excluding nested
payloads. Do not substitute either VM metrics or slot bytes for the gate.
No implementation or experiment. Installed PID 74493 at age 40 min
had RSS 2,977,904 KiB; no retained native-registry count rows or opt-in
marker directory were found, so the sample cannot establish membership.
No separate mounted build volume. New 1.19 GiB `~/.rustup/tmp` lead
under independent ownership and inactivity verification; no deletion.
At 9.48 GiB free even full theoretical Rustup reclaim reaches only
10.67 GiB; no entries cleared. Completed documentation comparison
found only partial exact matches (at most 0.24 GiB before deduplication);
the backup and three unmatched large binaries/data stay protected.
Dev1 checked 82 incoming manifests; 11 complete, only current and
rollback have exact separately retained manifests, and both stay.
No older incoming deletion. At 9.47 GiB, verified seed duplicate and
compiler metadata give at most 10.59 GiB free (11.1 GiB needed),
before accounting for shared APFS blocks. Nothing deleted.
Cross-volume audit closed: standard staging is under checkout;
`TMPDIR` cannot move it and `MORPHEUS_RUNTIME_LAUNCHER_HOME` only
redirects final publication. No alternate filesystem mounted. At
9.46 GiB free, warm signing shortfall is 1.64 GiB. Dev1 preparing
exact idle metadata allowlist to protect the 9 GiB floor. PM rechecked
48 single-link files, ancestor locks and idle process state, and removed
only the listed regenerable metadata. Actual free space
10,150,797,312 → 10,762,641,408 bytes (+611,844,096); four Git statuses
and launcher control unchanged. Receipt
`pm-idle-metadata-cleanup-1795121543651980000.json`. Warm signing still
below 11.1 GiB. PM then verified the untracked seed staging tree against
the retained selected Capsule (paths, bytes, symlinks and executable bits),
confirmed no open handles, and removed only that regenerable copy.
Actual free space 10,892,845,056 → 11,484,712,960 bytes (+591,867,904);
other Git status and launcher control unchanged. Receipt
`pm-duplicate-seed-cleanup-1795121656434791000.json`. Signing still held
at 10.70 GiB free (~0.40 GiB below the recommended warm start).
PM scratch forced-clone canary passed: Node `COPYFILE_FICLONE_FORCE`
preserved bytes, executable mode and symlinks with distinct inodes.
Canonical checkout and launcher incoming share APFS device 16777233.
Dev1 confirmed final copy can be overridden without changing verification,
but prior 1.409 GiB draw is only an overall peak, so no evidence cloning
reduces the peak. Keep 11.1 GiB threshold; no Capsule build started.
Targeted check of the remaining Dev3 debug incremental tree found zero
`dep-graph.bin` or `query-cache.bin` candidates. Preserve the remaining
outputs. Current 10.66 GiB free leaves about 0.44 GiB to the warm gate;
1 GiB of verified extra free space would give margin.
The narrow Electron/pip/Go follow-up found no eligible 0.45 GiB subset.
Keep the warm Electron ZIP; no pip cache found; Go downloads ~49 MiB.
Stop these scans until the disk state changes.
Dev2/Dev3 dependency-tree audit: matching pnpm lockfiles and package
manifests, but different Electron layout and local install metadata.
Exact offline restoration and physical reclaim were not established;
retain both trees. No deletion.
Passive installed check on PID 74493 (same start): six samples over
5.128 s showed +0.01 s CPU and RSS 2,472,544 → 2,472,816 KiB.
This short quiet interval is descriptive, not an allocator baseline.
Later `vmmap -summary` on bound PID 74493 showed 3.9G footprint (5.1G
peak) and 739.1M resident in 11 empty large regions, versus 77.5M
resident in nonempty MALLOC_LARGE. Bracketing `ps` RSS was stable
(2,244,928 → 2,244,944 KiB). These are different OS accounting views;
no thread lifecycle or allocation owner was established.
Same-PID 30 s VM pair `installed-vm-pair-1795124273042023000.json`:
empty-large resident 63,132 → 52,117 pages (−172.1 MiB at 16 KiB);
swapped 33 → 7 pages and region count 15 → 13. The observed drop did
not shift into swapped pages in that category. CPU rose ~8.35 s, so
this was not a quiet interval and cannot attribute the cause or owner.
Narrow package audit found 696 matching directories per dev checkout,
796,655,616 allocated bytes combined. This barely covers the nominal
gap and cannot account for APFS shared blocks; no reclaim allowlist.
Scheduled cleanup check: four full Git status hashes captured; no active
compiler/signing process observed, `~/.sia` absent, free about 10.62 GiB.
Two large Cargo targets contain zero of the previously approved
incremental metadata filenames. Preserve binaries, symbols and unknown
cache content. Independent audit confirmed zero eligible files;
the partial graph under a `-working` directory stays. Scheduled
check reclaimed zero bytes; 10.62 GiB available, below 50 GiB.
Packager audit identified ~289 MiB of resource staging overlap (mainly
app-server) with the packaged bundle. Staging can only be released
after Electron Packager consumes it; no proof the minimum is after that
point. Next eligible run should record free bytes by build stage.
Stage observation card ready: `canonical-signing-stage-observation-run-card-20261120.md`.
Stock child/log boundaries bracket frontend, Cargo and Electron. Keep
ambiguous subphases combined; do not infer which copy caused the peak.
Scratch observer v2 passed fixed review and four harmless arms
(normal, capacity guard, line cap, total log cap); all groups retired
with ESRCH. `canonical-signing-observer-proof-20261120-v2.jsonl`.
This qualifies the fixture only; no actual packaging or stage peak data.
Dev1 wiring a separate scratch supervisor to the stock canonical
command, with fixed review and read-only admission check. Only PM can
start packaging once the existing warm-space and identity gates pass.
Supervisor launch review HOLD: pin approved source and root build inputs,
verify effective Cargo and output paths, retire owned group before reaping
leader, and report the disk floor as sampled evidence. Dev1 revising;
default preflight passed independent review at SHA `cc25ba07…` and
cannot invoke packaging. Owner and PM both verified ineligible:
launch policy veto, stock Cargo mismatch, approved pins absent or
changed, canonical input check, and startup capacity (~10.41 GiB).
Receipt `canonical-signing-supervisor-preflight-20261120.json`.
Dev1 found the input rejection was due to PM notes and assets outside
the packaging source, and Cargo defaulted to the Morpheus wrapper.
Dev1 is revising scratch preflight to allowlist exact unrelated paths,
pin effective build inputs and toolchain, and verify both launcher
override aliases. Launch veto remains in place.
V2 read-only preflight passed fixed review and matched all 419 approved
inventory entries. PM verified that clearing both inherited aliases for
the command and selecting stock Cargo clears the launcher/Cargo gates
without persistent changes. Use Homebrew Python (`tomllib` required).
Remaining: launch policy, approved pins, and 10.40 vs 11.1 GiB capacity.
V3 passed read-only review and five mock checks. The two PM reports'
current hashes are recorded without gating their content; all paths,
statuses and other hashes remain pinned. PM reran V3 with per-command
aliases cleared: only launch policy, approved pins and capacity remain.
Warm-path assumption re-opened: canonical `codex-rs/target/release`
app-server matches installed SHA, but is an exported binary without
stock Cargo `.fingerprint` or `deps`. The dSYM resolves through the
Morpheus target alias into canonical `target/release`, which uses
`.out` and `build` directories. Offline stock metadata confirms it
targets `codex-rs/target`, cold for release. Dev1 matched the wrapper's
retained build unit, export bytes and dSYM; dependency freshness remains
unproven. V4 passed independent source review (SHA-256
`58cf9e34252da5ee5a7432ee20985bfe2aefedf5ad26e55562ef3634d7cf1500`).
The read-only `canonical-signing-preflight-v4-20261120-receipt.json`
matched all 419 inventory entries, resolved canonical `incoming`, and
recorded wrapper, fork, current root compiler, cache unit and export
separately. Cache and export digests match on distinct inodes; neither
dependency freshness nor the historical producing compiler is proven.
V4 explicitly vetoes launch. At 10.39 GiB vs 11.1 GiB, with no approved
pins and no qualified launch policy, no build, install or restart ran.
PM assigned `owner_dev` a separate scratch-only supervisor qualification
with fixed independent review and harmless fixtures; V4 remains veto-only.
At about 99 minutes, the same installed PID 74493 reported 4.3G physical
footprint (5.3G peak), 937 MiB empty-large resident, and 1.8G resident /
2.0G swapped in MALLOC_SMALL. This snapshot cannot identify allocation
owners. `owner_dev_2` is checking existing natural counters for a
timestamp join, without new turns or checkout changes.
Later read-only `vmmap -summary` (`installed-5d715bcb-vm.kLN6i4`)
on the same PID/start and unchanged launcher control: 6.3G footprint,
7.3G peak, 4.9G default-zone allocated, and 883.3M empty-large resident.
MALLOC_SMALL showed 1.3G resident and 3.9G swapped. RSS bracket was
2,439,536–2,439,584 KiB. Prior sample comparison is descriptive:
large empty regions did not grow with footprint; the older sample had
less small-class swap. No owner, leak, or reclaim benefit proven.
Same-PID follow-up `installed-5d715bcb-vm-followup.Cj6qZg` showed
6.1G footprint versus 6.3G, while rounded zone allocation remained
4.9G, allocation count increased from 29,942,710 to 29,988,930 and
small-region swapped size remained 3.9G. Dirty+swap fragmentation
estimate fell from 459.0M to 279.2M. This is an uncontrolled comparison
and does not identify the objects behind the retained allocation.
Later read-only `installed-5d715bcb-vm-later.hyRfqc` matched the same
PID/start and zone. Footprint rose from 6.1G to 7.6G, peak 7.3G to 9.3G,
zone allocated 4.9G to 6.3G, allocation count 29,988,930 to 38,951,259,
and small-class swap 3.9G to 5.4G. Increased allocated bytes and counts
show live allocation growth between uncontrolled checkpoints, without
identifying owners, workload normalization, or a leak.
Dev3's region comparison found the reported swap increase concentrated
in non-empty `MALLOC_SMALL` (3.9G to 5.4G), with resident size falling
from 1.3G to 1.2G. Empty small/large regions combined added about 147M
resident. Rounded region columns cannot reconcile footprint exactly.
Subsequent read-only spot measurement on the same PID/start reported
8.5G footprint (9.3G peak), 6.7G zone allocated across 41,792,905
allocations, and 6.0G non-empty small-class swap. Bracketed RSS was
2,435,232–2,439,152 KiB. These measures are not additive. This spot
measurement also lacks workload and object-ownership attribution.
The bounded lifecycle join for 08:27:10.987–11:01:20.509 (UTC+8)
found no matching lifecycle/compaction rows and neither checkpoint
had loaded-thread cardinality. Coverage is unknown, not zero activity.
Next matched pair needs PID/start, timestamps, zone bytes/count and
loaded-thread counts at both ends, plus interval load/unload/compaction
counts with explicit coverage. This stratifies workload, not ownership.
Dev3's checkpoint matcher `da245db4…04bc9` passed fixed review and
accepted one valid and rejected ten invalid synthetic receipts. PM
matched both file hashes. The installed capture adapter `8e49377f…12cd`
passed fixed review and PM's inert rerun. It bounds the verified launch
bucket before filtering and captures `vmmap` at nonbusy indices 4 and 16
with native identity and clock brackets. Actual capture awaits the next
planned activation and disk admission. No independent restart.
Dev1 confirmed identical installed/canonical Rust trees and identified
an ordinary unload lifetime candidate: canceling the native listener
does not join an in-flight handler that owns `Arc<CodexThread>`.
Dev2 is checking a test-only gate for weak liveness after registry
removal and final release after handler completion. Restart preparation
and archive timeout are separate conditions. No observed owner or leak.
User prioritized installed memory reduction. The server idle grace
change is parked: the ~274 MiB control forced unsubscribe and does not
establish that the installed cohort has passed the client's ten-minute
subscription grace. `dev2-idle-grace-ab-run-card.md` pins the follow-up
and approval/return/recovery gates. Dev2 resumed the narrower listener
lifetime regression on `test/native-listener-lifetime` at `a6cc4e22d`.
Dev2 committed `477d7a946` (test only); PM matched fixed reviewer PASS blob
`1988693c920ab8f96aec8edc24310dabfc794444`. The revised test gates status
publication without blocking startup notifications, and checks weak liveness
across direct fixture registry removal and final release. Cargo not run;
fixture does not establish real idle unload ordering or production retention.
Memory mitigation is first; pause CPU/output work. Dev2 closed earlier
desktop unsubscribe without edits: nonselected subagents, browser/workspace
threads and annotations share the same subscription set, and server removal
has no fence against a future approval/input callback with no recipient.
Keep both timers unchanged. PM redirected Dev2 to the signed history-copy
evidence: remove a simultaneous redundant owner only with a last-use proof
and unchanged replay/resume/tool behavior. Require signed A/B separating
peak from settled memory before calling it a benefit.
Dev2 closed the native clone tranche without edits: the original remains
necessary for model replay and token restoration; 116.47 MiB is allocation
origin, not measured steady duplication. External last-use move is separate
and held pending a representative workload. At user request PM removed the
idle temporary Go module cache under `/private/tmp/abparams-gopath/pkg/mod`.
Free space 9,446,988 → 9,720,024 KiB; four Git status hashes unchanged.
Cleanup receipt `/private/tmp/disk-clean-user.wLOsfC/receipt.txt`.
This remains below the 9.375 GiB isolated initialization admission.
Local Data volume had 9,448,288 KiB free, below build admission.
Same installed native PID 74493 (04:05:47 start) at ~11:32 CST:
`vmmap -summary` 9.0G physical footprint, 10.8G peak; default zone
7.2G across 44,389,302 live allocations; nonempty MALLOC_SMALL swap 6.2G.
These measurements do not identify the allocation owners.
No live unload or restart attempted.
That join matched the installed PID/start to one process UUID. The
30-second VM pair overlapped 63 phase rows and three analytics rows;
two retained `thread/read` completions were later (05:43:24 local).
Metadata lacks live small-class allocation totals, so neither the
handler nor allocator retention explains the measured change yet.
Dev2 ruled out a bounded aggregate-only small-class observation with
public tooling: vmmap reports VM-tag pages and live totals by zone, and
heap size bins cannot identify the VM tag and require a heap census.
PM assigned Dev3 to use the signed unload result to identify an
actionable ownership boundary and smallest controlled observation.
The scratch supervisor review notes that `pnpm dlx @electron/packager`
is unversioned and absent from the workspace lock; cached 20.3.0 alone
does not prove the next transitive execution closure. Owned PGID
fixtures do not establish production descendant retirement. PM asked
for the smallest path to close those gaps while retaining standard
signing and verification, and clarified that 9 GiB is an observed
floor with an advance stop, not a guarantee between samples.
Mounted APFS system volumes share the Data volume's capacity pool;
no suitable independent mounted staging volume was identified.
Fixed reviewer passed the source-only hold memo
`canonical-signing-supervisor-qualification-20261120.md` (SHA-256
`3a71b3385811b3cf08e2bc7eb7aa541714741158f98ffbc67cdb1a0ddc64ff44`);
single-child fixture retirement and V4 veto do not qualify production.
Dev1 found pnpm's dlx cache checks only the pkg symlink/age, and an
offline miss can rebuild from the local store. Dev2 (clean at `79fe02582`)
owns the separate exact workspace lock/local invocation change, with
build-only dependency and unchanged payload/staging/signing checks.
Dev2's scratch offline lockfile-only trial stopped on missing
`@types/react-dom` peer metadata in the workspace graph; no install or
checkout changes. Because the packaged app uses `--no-prune`, PM asked
Dev2 to qualify an isolated build-tool lock and explicit CLI path outside
app input; the isolated scratch lockfile was generated without install.
Dev1 verified on Darwin that `waitid(WEXITED | WNOWAIT)` observes a
harmless leader twice before final reap. `NOTE_TRACK` is unsupported;
polling cannot prove escaped descendant retirement. `eslogger` requires
Full Disk Access per local manual; no permission change or capture.
Dev1 found no nonprivileged recursive lifecycle feed on Darwin;
snapshot identity checks cannot detect descendants missed before
reparenting. Group absence proves only group retirement. Historical 11.06 → 9.65 GiB
observations lack stop/retirement timing, so the 256 MiB advance margin
is still uncalibrated. The Electron archive also needs a separate pin.
PM fast-forwarded canonical to independently reviewed `bc45975b3`.
The isolated lock matches the 49 historical dependency records,
including optional `undici`; frozen offline lock-only and five focused
tests passed. PM reproduced the sole broader-suite lifecycle assertion
failure on `79fe02582` before merge. The missing-CLI preflight preserves
existing outputs. Dependency install remains held; cached and uncached
Electron acquisition and actual payload parity remain unverified.
Dev1's trusted-tool audit found awaited writes
on audited paths; zero exit plus drained output, group retirement and
stock verification can qualify success under that assumption. An abort
with unknown retirement blocks retry and activation. Dev1 owns a
scratch-only supervised prototype using a provisional 9.7 GiB stop.
Fixed review and seven harmless fixtures passed, including leader-exit
with an inherited pipe and unknown-retirement rejection. Production
veto remains; synthetic values do not calibrate teardown writes. Keep
9 GiB observed and 11.1 GiB warm admission. Installed acceptance card
now binds `bc45975b3` and its cumulative diff; renderer/Electron source
is unchanged. Dev1 matched the 419-path inventory and identified the
Electron 37.10.3 arm64 ZIP (110,225,719 bytes, SHA-256
`24529be1f2f87c587d06c7474607f1b57d1184b3f45d916cac33791de3a70014`),
independently rehashed by PM. Cache presence alone does not prove
offline checksum acquisition: retained Packager passes `opts.download`
to `@electron/get`, and the current invocation supplies no checksums.
The getter validates even a cache hit; without explicit checksums it
fetches `SHASUMS256.txt` in cache-bypass mode. Dev1 is comparing explicit
checksums with a separately verified local ZIP before any policy change.
Store metadata estimates 27.9 MiB of
rounded package files, excluding bootstrap overhead; not a measured
peak. Read-only V5 independently passed source review at SHA-256
`333cc199764a8439b117be724daa91d706c899191cb8cda24123481102d5c453`;
its receipt matches all 419 paths and confirms the archive checksum.
Launch remains vetoed: local CLI absent, installed tree and acquisition
unqualified, no approved pins, capacity 10.29 GiB. Dev1 recommended
Packager's local ZIP option with a caller-side SHA-256 check as the
smallest offline path; the option itself performs no checksum check.
PM fast-forwarded canonical to reviewed `33fa03165`; its opt-in
`MORPHEUS_ELECTRON_ZIP_DIR` verifies the local archive and preserves
default acquisition. Focused packaging 5/5 and Capsule fixtures 5/5.
No bootstrap, signed build or restart.
PM confirmed an empty `codex-rs` diff from installed source
`a2a6d64de` to `bc45975b3`. This rules out tracked Rust source changes
as a cache invalidator, but not environment, generated inputs or
fingerprints. Dev1 found no supported zero-write freshness check in the
pinned Cargo fork: unit-graph returns before the freshness decision and
can refresh rustc metadata, and fingerprint tracing requires a build.
Keep `dependency_freshness_proven=false`. PM independently checked the
retained Packager parser maps both offline ZIP and Electron version flags
to the intended option fields without running Packager.
Fixed review accepted the trusted-directory contract. Packager reopens
the archive by path; supervisor must pin stable archive and ancestry
and exclude concurrent same-UID writes through Packager exit.
Dev1 checked archive identity and non-writable ancestry through `/Users`
for `33fa03165` and specified an allowlisted child environment. PM
assigned the independently reviewed bootstrap-only run card (offline
frozen lock, scripts disabled, exact store and bounded writes); prior
hold on dependency install stays in effect pending that review.
Draft `macos-packager-bootstrap-run-card-33fa03165.md` binds the
current tree and 419-path inventory and proposes isolated environment,
offline frozen lock, and post-install tree attestation. Shared-store
bookkeeping/write scope is unresolved; Dev1 is checking exact pnpm
behavior before any execution. Fixed review held the shared-store
path because pnpm can delegate to an existing store server outside
the owned group. The private-store addendum pins 49 indexes and 1,160
unique blobs; estimated private seed plus installed files is 54.1 MiB
before overhead. PM independently rehashed all 1,209 source files
against the sorted pinned manifest (24,266,944 logical bytes). The
addendum passed plan review only; Dev1 owns bounded runner review and
harmless fixtures, with execution still held.
The draft runner has no production CLI route. PM requested canonical
HEAD/inventory admission, exact private server discovery checks, and
comparison of installed bytes to the pinned pre-install CAS baseline
before the draft can qualify as more than a candidate manifest.
Fixed review independently regenerated all 1,209 CAS paths and verified
their hashes, approving only the veto and fixture route. A subsequent
draft adds HEAD/inventory checks and package payload comparison; generated
pnpm link topology and lock metadata still need separate validation.
The revised fixture-only runner passed source review; real execution
remains held on retirement, write scope, and partial receipts. PM
requested a two-phase path: scratch-only evidence collection, followed
by independent topology/lock attestation before any signing use.
Dev1 produced the lock-derived topology manifest (49 units, 65 edges,
66 links) and exact CLI pin. Scratch outputs are not eligible for
signing. Dev1 is implementing the bounded scratch runner for fixed
review, including no delegation and receipts on abort.
Phase-one runner exists and remains veto-only. Fixed review requires
rechecking 10.25 GiB immediately before pnpm spawn after seeding.
The gate now runs immediately before spawn. A sample one byte below
10.25 GiB rejected the spawn after simulated seeding. The reviewed
Node canary allowed scratch writes, denied the outside write, and
denied loopback with EPERM while the control connected. These tests
do not prove Mach service isolation or descendant retirement; real
bootstrap remains held and current free capacity is below its gate.
The independently reviewed AF_UNIX canary also passed: its live
listener accepted the control, while the sandbox returned EPERM
and no connection was accepted. This covers the tested pnpm store
socket transport. The trusted route still requires a fresh private
store with no server state and confirmed process-group retirement.
Fixed review held real execution: a `waitid` failure must invalidate
earlier exit observations. The revised inert fixtures passed for early
exit, inherited pipe and unknown inventory. Production review still
now passes the signal closure invariant for the held runner
(`5e0cef979a3285439741c8460e8a5c239585c2dc946fffc47d8a541dc227191c`).
Three receipt arms show signaling closes before reap, including the
inherited pipe timeout and unknown inventory. Leader disposal never
upgrades unknown retirement. These are fixture results; the real
installer remains held, with capacity below 10.25 GiB.
Dev2 ruled out reclaiming 1 GiB from the historical fixture lint runtime:
all four major subtrees are referenced by the sealed warm-run binding.
No live owner was found, but exact reconstruction and unique APFS
reclaim are unproven. Preserve the tree and its execution evidence.
Dev2 found no saved official 0.166.0 receipt at the comparable text
boundary; the historical receipt uses 0.167.0-alpha.4.1. Dev2 is
prepared `dev2-codex-01660-offline-boundary-run-card.md` for a
provider-free matched loopback control using the same 588-chunk
schedule. Strict host canary aborted in dyld; no qualified guest.
Initialization and EOF/retirement under isolation are prerequisites;
no replay ran and natural same-model API baseline is still missing.
Dev2 checked the newer Node canary against the official Codex gate.
Its allow-default reads do not isolate host credentials or Keychain;
there is no hard scratch quota and prior Codex EOF required TERM.
Keep the replay parked pending credential isolation, quota and an
inert loader check under the exact proposed policy.
Model replay and display history coexist after resume and apply different
retention rules. Dev3 identified an exact duplicate of recovered instruction
strings (2,881 and 11,975 decoded bytes in saved fixtures), but the signed
274 MiB unload does not split the owners and the shipped capacity probe
excludes the reference context. No memory patch is justified by these
receipts. An ordinary resume plus a held session could compare slot
buffers only if existing same-PID observations qualify. Display spare
capacity remains parked. A bounded read-only lookup found one installed
PID 74493 model capacity record (04:23:55 local): 510 entries and
151,552 bytes of nominal vector capacity; nested sampling was truncated
after 16 roots. No matched display or held-session control was found in
the same lookup. This does not quantify live payload or retained heap.
Installed 5d715bcb PID 74493, 06:16:24–06:31:24 local: 128 observed
WebSocket attempts joined uniquely to completion, reader and model
consumer summaries; 53 carried text, 75 did not. Reader→consumer
first/last/terminal median delays 0.131/0.007/0.046 ms; p95
4.601/0.920/0.243 ms. Consumer text span median 0.112 ms shorter.
Coverage applies to observed attempts and these two server layers only;
stdio, renderer, complete retry ledger and Codex comparison remain open.
A separate rolling 15-minute read on installed PID 74493 found 107
observed attempt keys; 104 uniquely joined send and completion tier
rows, 3 lacked a unique pair. Of the 104, 96 requested no explicit tier
and 8 requested `priority`; all 104 reported returned `default`.
29 had an observed nonempty model-consumer summary. Requested tier
alone does not establish service-tier parity for a Codex comparison;
this lookup does not attest retry coverage or returned model.
Fixed UTC epoch window `[1795129635,1795130535)`: 99 observed keys,
96 uniquely joined WS reader, consumer, wire and completion facts;
3 excluded for nonunique tier pairing. For requested gpt-6.2-sol/low
with unspecified request tier and returned default, 28 text attempts
had median pre-send-to-reader-first-text 3,437.35 ms, attempt text span
1,017.93 ms, and 28.05 output tokens/s over pre-send-to-reader-completion.
Four priority-request text attempts returned default and had medians
3,137.21 ms, 898.12 ms and 26.83 tokens/s respectively. The send
clock starts before stream_request: the rate includes local and upstream
waiting and does not qualify as actual-wire API rate. No single-item
coverage, returned-model identity or Codex counterpart is proven.

The WebSocket pump separately calls usage `send_started()` immediately
before `inner.send`. The usage observer combines this clock with a
model consumer's typed completion (not reader completion). The UI rate
is total reported output tokens divided by total eligible elapsed time,
including reasoning where counted by the provider. Session snapshots
expose aggregates, not a per-attempt join; retained diagnostics cannot
reconstruct this exact rate from the earlier caller timestamp.
Dev2 committed `39d3cc416cb21000b29a0d10e178677cdde17c31` atop `63047da22`: capture the
provider request send instant in the pump, return it only in the
existing successful ACK and attach it to the same attempt's reader
summary. Fixed static review passed; PM reproduced both reported diff
hashes and confirmed a clean checkout and clean `git diff --check`.
Reviewed full-index SHA-256:
`d09f0a4911784bcdb9a452862109e798e6e6e66a8423f0e850558fae3b2229ac`.
Validation pending on build capacity: run the two-attempt loopback and
control ACK/send-error fixture with the Dev2 focused tests and debug
app-server build. No Cargo, merge, or restart yet. Installed Computer Use inventory returned no
window with Accessibility unavailable; no live UI rate was read.
Later re-read of that window: 33 retained completed consumer summaries
with both timestamps had median 2,124.61 ms from before `stream_request`
to consumer first text (73 retained completed summaries total). This
includes send and upstream waiting; it is not user-facing TTFT or a
matched decomposition of the original 53 attempts.
Additional installed read-only window `[1795130790,1795131690)`:
89 unique WS reader/consumer pairs in one process, 20 with matched
first/last text and completion clocks, three passing the attempt-level
5 s / 32 delta / 2,048 B floors. Median first/last/terminal relay was
0.087/0.011/0.052 ms; maxima 7.974/0.040/0.271 ms among those 20.
Twenty session first-visible markers present, but no exact key join or
single-item continuity in this installed schema. No provider requests
were initiated for this analysis.
Later installed window `[1795135499,1795136399)` contained 89 attempt
keys, 86 unique WS reader/consumer/wire/completion joins, 26 reader
rows with ordered text clocks and numeric API output usage, and two
long attempt-level text windows. None had returned identity. This
establishes usable same-attempt data coverage for the installed arm,
not single-item, client receipt, or same-model comparison eligibility.
The earlier `[1795130790,1795131690)` window had 59 `provider_completed_tier` records and zero
`returned_model` fields. The common SSE/WS completion observer already
correlates accepted terminal events. Dev2 is scoping a bounded,
privacy-safe terminal `response.model` projection there, separate from
header-based model warnings. Read-only audit passed; PM assigned a
separate fifth commit `297abbdf2` atop `39d3cc416`, exact allowlisted
identities (`gpt-5.2-codex`, `gpt-5.4`) or unknown on accepted typed
terminal events. Fixed review passed and PM reproduced the diff digest;
compiled validation is pending. A matching alias alone does not
prove the same deployment or qualify Codex comparison.
Separate 30-minute overlap analysis: 175 joined attempts, 68 with
text. First-text reader-to-consumer p95 was 2.016 ms with observed
overlap (38) and 4.105 ms without (30); for 13 spans of at least 5 s,
maximum first/last delays were 0.494/0.033 ms. Maximum individual
send awaits were 0.230 ms at reader and 0.621 ms at consumer. This
does not support targeting this relay for the sustained-output gap.
In the same 06:13:49–06:43:49 local window, a bounded read-only
lookup found 161 retained successful `ws_preflight` elapsed records:
median 1,053 ms, nearest-rank p95 1,990 ms. This phase starts when
preflight begins polling the stream and ends on the first nonmetadata
event. The elapsed record has no attempt key; the separate keyed
marker has no elapsed duration, and the TRACE timing was absent.
Do not subtract these unpaired aggregates from send-to-first-text.
Dev2 confirmed the sole preflight caller already owns the attempt key
and reuse flag. Assigned a separate reviewed change on top of
`5cd492283` to key the existing elapsed scope and remove its redundant
marker, preserving retry, warmup, and TRACE behavior. Committed in clean
Dev2 as `001c07333f3c1068d0f83959992b85906ae1ad75`; fixed source review
PASS and PM verified full-index SHA-256
`d226285f1a6dc714b06b98b23556d4a2a4b199d6d850e9eab3db8cd38c125ffb`.
Both diagnostic commits await Rust validation; no merge or restart.
Dev3 isolated the remaining durable read in loaded full `thread/read`:
32 signed non-warmup reads put the late phase at 59.3–66.7 ms wall
including I/O and decode. Selective retention saved 5.9/8.5 ms whole-RPC
CPU, below its gate. A bounded installed log lookup found no phase
sample; sub-200 ms summaries use INFO, so absence cannot bound natural
frequency. Do not reopen selective retention or claim parser CPU.
Canonical recheck: unloaded `read_thread_view` already carries its
persisted items into `ThreadReadResponse`; the loaded view carries only
the live display projection. The earlier loaded-resume pass intentionally
retains only metadata and latest run config, while the later response
requires ordered durable restart events and user messages. Moving more
rows through the early pass alone would neither preserve late read
authority nor eliminate that read. Keep this avenue closed until there
is an authoritative freshness proof and a measured natural workload.
PM traced the late read to the public `runtimeRestartHistory` field:
it projects ordered restart interruptions, turn starts, and user text
from durable rows. `thread_read.rs` asserts full-read history and an
empty summary response; Electron preserves the field. Dev3 is auditing
ordinary navigation for an existing request shape that avoids the read
without changing the public response or recovery authority.
Consumer audit: Electron already skips fresh subscribed selections and
uses no-turn reads for subscription metadata. Native transcript replay
and exec backfill require turns. No-turn reads cannot hydrate a transcript
or prove that it stayed fresh across unsubscribe; the unsubscribe response
contains status only. Keep the full read on reattach unless the existing
server authority can prove no missed events across listener attachment.
Dev3 ruled out reusing an in-flight A read on A→B→A with current facts.
The fixture proves a second send is possible, not actual duplicate
late-history work. Equal renderer epochs do not prove continuous
listener coverage across unsubscribe or safe ownership transfer to
the latest selection. Keep the existing hydration and recovery rules.
Installed PID 74493 natural 3 s / 10 ms sample at 06:57:42 local
(`installed-5d715bcb-cpu.MKt4Yg`) caught serde envelope parsing under
`persist_initial_tools_before_dispatch`. This is distinct from the late
`thread/read` phase. Dev3 matched the installed image UUID to its dSYM
and resolved four caller PCs to `prepared_dispatch_display_facts`.
The combined scan already shares one ordered durable pass; later
segments can change results or surface read errors. The Tools lookup
uses a different ID beyond a flush boundary. Do not skip either pass.
The sample contains both envelope and typed decoding, but cannot join
them to the same row or quantify CPU. Dev3 is checking parser reuse
with existing duplicate-key and malformed-record semantics intact.
Follow-up installed sample `installed-5d715bcb-cpu-followup.VTODlP`
(07:34:04 local; same PID/start; 3 s/10 ms) again caught envelope and
typed rollout stacks in pre-dispatch. Process CPU rose 1.60 s across
the command; footprint 5.4G, peak 7.3G, without allocation attribution.
At ~11:34 CST the same installed PID (2 s/10 ms natural sample) again
showed 20 stack observations passing from `persist_initial_tools_before_dispatch`
into `serde_json::from_str<RolloutEnvelope>`. This corroborates pre-dispatch
parsing, not a CPU share estimate, live allocation attribution or evidence
of a sustained output-rate penalty. Data volume fell below the 9 GiB floor;
no Rust build or signed activation attempted.
Separate `built_tools` stacks show schema clones at startup-catalog
listing and again in exposure construction. Dev3 is auditing whether
the second clone can be removed by ownership transfer without changing
tool availability, ordering, cache/freshness, or routing. Stack
presence is not a cost estimate; no implementation or provider run.
PM verified `built_tools` owns the vector from `list_all_tools`.
Connector discovery borrows it before the last use at `build_tool_exposure`;
the production exposure call then clones retained definitions into its
result. Compare an ownership transfer at that last use, without changing
catalog snapshots or removing any connector inputs. Deferred exposure
must retain every direct Computer Use entry in order and still suppress
any eligible deferred entry with a matching (namespace, name), including
cross-server collisions. Prior `c89255f23` measured the startup catalog
clone separately; its owned listing still cloned and its timing cannot
serve as this exposure baseline.
Dev3 read-only audit confirmed identical scoped installed/canonical source
and matched the installed image UUID to its dSYM: `rmcp_client.rs:120`
is the listing clone; `tool_exposure.rs:55` is the deferred exposure
clone. Candidate: move the Vec through the single production service
trait seam, preserve the borrowed public helper, and reuse the existing
order/collision fixture for typed parity. Implementation awaits a
reproducible baseline and clean fixed checkout. Dev3 is checking a
signed baseline using the existing loopback harness plus a fixed local
MCP catalog. Dev3 verified the installed app-server signature and scoped
source equivalence, then received the scratch-only implementation brief
in `mcp-exposure-signed-baseline-33fa03165.md`. Fixed review and isolation
canaries precede any signed A run. Existing Dev3 WIP matches its recovery
manifest and stays in place. No product candidate, build, provider
request or installed benchmark result yet.
Fixed reviewer held the first harness revision on home isolation,
scratch limits and process retirement. PM also flagged signaling an
old process group after the inherited helper might reap its leader.
Dev3 is revising this before any launch; preserve scratch if retirement
is unknown. A sampled disk/usage threshold is not an enforced quota.
The subsequent fixed review cleared profile and binary binding but
retained the retirement blocker and identified incomplete stderr drain
and unbounded scratch traversal. The fixed reviewer subsequently
passed exact runner `52510421…bedd` and fixture `dfd63886…a87f`.
Single reserved signed run consumed: home/network/write canary and
pinned initialization retired cleanly. A1 failed awaiting `thread/start`
before the harness sent `turn/start`, with no typed cause retained.
Read-only inspection of preserved scratch found a session rollout
with turn context and an injected-context completion. This proves
some server-side initialization persisted, not delivery of the
`thread/start` reply. The readable log DB had no rows. Owned kill exit -9 and
ESRCH were recorded. A2 did not start. No search, echo or CPU baseline.
Scratch and `mcp-exposure-a-5d715bcb-v1/result.jsonl` preserved; active
control unchanged. No retry per user.
Packager preflight: independently rehashed the pinned CAS against the
live pnpm v10 source. All 49 indexes and 1,160 blobs matched as regular
files within the store (24,266,944 bytes total; no missing or mismatched
entries). No copy or pnpm launch. This verifies source availability at
read time, not scratch install, descendant retirement, or topology.
Dev1 read-only preflight refresh for `33fa03165` passed fixed source
review and matched 419 inputs, the four-file ZIP delta, Node/pnpm/lock
pins, and Electron 37.10.3 local archive metadata. PM reproduced both
hashes (`d6f2a81e…ffcb5` script, `464224b2…8072` receipt).
`canonical-signing-preflight-33fa03165-receipt.json` vetoes launch:
10.12 GiB vs 11.1 GiB, no attested Packager tree, no approved launch
pins/environment, freshness unproved, and retirement/early-stop checks
unqualified. Preserve ZIP custody through Packager exit. V5 remains
unchanged; no bootstrap, build or activation.
Dev1 audited all eight Dev2 debug app-server units (8.75 GiB reported
allocation). All retained unit fingerprints and dep-info; two are
referenced by recovery/restart receipts and unique symbol evidence
was not excluded. No verified safe reclaim. Preserve these units;
do not infer physical savings from reported APFS allocation.
Incoming audit: stripping the `sha256:` manifest prefix identifies
two duplicate payloads among eleven large capsules. Dev1 verified
full tree and manifest parity for `capsule-1795117945075-e48382d01ca47b58`
with current `5d715bcb`, and `capsule-1795112344893-7889aea9f70d5f9d`
with rollback `47f87153`. No control/process references; historical
packaging logs and signed A/B receipts directly cite both incoming
paths. The completed reference scan found at least one retained log
or receipt naming each of the eleven incoming paths. The other nine
have no verified complete artifact copy. Retain all eleven; no files
changed. Duplicate pair allocation is 1.10 GiB; actual APFS reclaim unknown.
Exact canonical Node rerun (renderer capture plus the two macOS packaging
files): 23/24 passed. The existing lifecycle assertion at
`package-mac-app.test.cjs:416` expects `app.exit(0)`, while the production
adapter uses `CAPSULE_SWITCH_EXIT_CODE` and the two behavioral relaunch
tests passed (including observed code 1 after cleanup). Dev2 assigned
a one-file test-only correction from `33fa03165` on a separate branch
in its fixed checkout. Preserve the pending `297abbdf2` Rust stack.
First test-only commit `0dd75920` passed review and corrected the exit
assertion, exposing a stale startup-readiness assertion in the same test.
Dev2 verified the readiness handoff and committed the second test-only
correction `a6cc4e22d`. Both changes passed fixed review; owner ran
26/26 selected tests. PM matched the combined reviewed patch digest
`f3744c81964756b9b2de46f56f206762897830b0e96eafc31c033fa64d59b405`,
fast-forwarded canonical to `a6cc4e22d` and reran 24/24 Node tests.
Runtime sources are unchanged. The `33fa03165` signing receipt is
historical. Dev1 refreshed read-only pins for `a6cc4e22d` /
`1ea40465473bb067cce3e4a7ec42fe59673be253` with fixed review. All 419
inputs matched. Receipt `canonical-signing-preflight-a6cc4e22-receipt.json`
(`0b5acce1…c7b5`) keeps the launch veto at 9.93 GiB; provisioning and
supervision gates remain. No restart.
Dev3 found only a narrow typed-first candidate for proven canonical rows;
prefix matching cannot establish duplicate-key parity. Prior selective
controls regressed, and the installed sample cannot size prospective
savings. Dev3 verified all nine frozen segment hashes. Narrow prefix
matches cover only 9,543 bytes (0.0455%) in each S/F fixture: retire
the typed-first shortcut for those workloads. R matches 100% lexically
but was not formally timed and is not established as representative.
Byte share does not prove parser parity or CPU savings.
Separate allocation hypothesis: canonical `RolloutEnvelope` still owns
timestamp and type. All 19,996 lines in sealed fixture `719137b7…bf`
matched the unescaped scalar prefix (684,354 scalar bytes total).
This bounds bytes in the fixture, not parser calls or saved allocations.
Dev3 confirmed pinned Serde can borrow both unescaped fields and still
decode escaped fields into owned strings. The selected fold would reach
12,753 envelopes (up to 25,506 scalar allocations / 445,335 bytes)
if all 7,243 usage-prefix rows take the existing typed shortcut.
The full bound applies only to the writer's metadata lookup with
`skip_other_types=true`; summary gates and budgets limit other callers.
Reviewed scratch A/B completed (`dev3-envelope-cow-ab-v1`). Full fixture
removed 39,992 allocation calls / 684,354 requested bytes; lexical recovery
subset removed 25,506 calls / 445,335 bytes. Parser-only median CPU was
22.723→22.426 ms and 17.765→17.525 ms, respectively, with no material
escaped-control change. Parity passed in harness scope. No production
typed shortcut, full app-server CPU, or retained memory claim; defer
product integration until it can be compared on a signed runtime.
Pairwise recheck: recovery subset saved 0.212–0.259 ms per scan in
six of six pairs (median 0.239 ms); full envelope lane saved
0.286–0.305 ms in six of six. Keep as a lower-priority allocation
candidate; do not spend a dedicated signed build on this result while
the six reviewed Rust changes and estimator A/B are blocked.
Next CPU audit: `send_thread_context_usage_event` builds category
usage and computes the compaction budget under the same session lock.
Both project model history; the budget only serializes items after the
last-usage boundary and eligible prior opaque reasoning. The same two
projections occur in `usage_snapshot(Include)` on explicit resume,
which gives a provider-free validation route; its category builder
uses the history-only wrapper rather than turn-time skill detection.
Dev3 confirmed the two consumers each build the indexed projection
under one lock. Share that projection first if a signed resume baseline
shows material cost; preserve raw indices, skill detection and reasoning
coverage. The sealed raw suffix has 125 response rows; only six
(one function output, three command notifications and two messages)
fall past the fallback usage boundary, totaling 2,278,801 on-disk bytes
before replay filtering and truncation. Do not count all 42 tool outputs
as duplicated budget work or infer serialization savings from disk bytes.
Source follow-up: each call builds an intermediate indexed borrowed
vector, then a second indexed `Cow` vector; only quarantine notices
are owned in the result. Sharing the final projection would remove
one traversal and allocation sequence, not duplicate the raw payload.
Keep any shared value inside the current lock scope and drop it before
event delivery. Score projection-only separately from serializer changes;
neither design establishes retained-memory relief.
Dev3 matched the installed binary and verified two distinct allocations:
16 bytes per intermediate element, 304 bytes per final element. A
private iterator removes the smaller vector but forfeits exact-size
collection for the larger one; growth could erase savings. Prioritize
sharing the existing exact-size projection under the session lock.
Use sealed resume and a quarantine-heavy control; require usage and
budget parity and measure CPU and temporary allocations independently.
Signed CPU gate: `a6cc4e22d` vs the same source plus projection sharing
only, using the sealed `719137b7…bf` rollout and a separate quarantine
control with known/unknown reasoning coverage. Fresh network-denied
explicit resume A/B/B/A; require live nonzero tool-output usage,
identical normalized response and durable bytes, and one projection in B.
In both orders require CPU reduction ≥5 ms and ≥5%, greater than A/A
spread; quarantine-control regression must stay within max(5 ms, 5%).
Existing runner cannot measure peak temporary allocations; report CPU
and wall separately and make no memory claim. No signed pair yet.
Fixture reachability confirmed on installed `5d715bcb` under isolation:
`dev3-signed-resume-budget-v1/receipt.jsonl` recorded 433,034 live budget
tokens, a 258,400-token window and 1,471,408 tool-output bytes with a
bucket digest. Native CPU was 599.449 ms; the preceding 612.396 ms
trial lacked live budget evidence. Neither represents the exact A pin
or its repeatability. The reviewed native sampler is ready for repinning.
Dev2 assigned independent implementation from canonical `a6cc4e22d`
in its fixed checkout; keep `c9b07cdd` and its six-commit stack pinned
separately. No estimator, serialization, or persistence change in this
tranche. `a7b313ff` passed fixed static review; PM matched the committed
diff digest `d6c994a7…5939`. The focused test and signed CPU gate are
recorded in `shared-history-projection-signed-ab.md`. No Cargo or merge.
The read-only scorer in `dev3-shared-projection-score-v1/` passed fixed
review (score.py SHA `4de412ae…55530`). PM matched all three reviewed
file hashes and reproduced synthetic PASS plus three wrong-source
rejections. Real scoring remains blocked on independently verified
signed A/B pins and collector evidence for both serial ABBA lanes.
Dev3 owns the collector follow-up in its fixed checkout: reuse the native
resume runner, independently bind capsule and fixture pins, emit raw
timing and parity evidence, and obtain fixed review. Exact signed arms
remain blocked; do not launch a substitute workload.
Dev2 confirmed the cache has library artifacts but no context-usage
test executable or unit-test fingerprint. After free space briefly
reached 10.45 GiB, Dev2 rechecked at 10.27 GiB: ~786 MiB remained for
compile/link after the 9 GiB floor and 512 MiB stop reserve. No measured
peak bound or matching executable; no tests ran. Qualify the same-config
context-usage test build on a sufficiently provisioned target first.
Collector `88f625f3…f1f954` passed fixed offline review and owner inert
validation: 302,039,064-byte sparse input streamed in 1 MiB chunks,
signing-mode rejects, response aliases/roots, eight synthetic scorer
slots. PM matched all three reviewed file hashes.
Dev1 traced `SessionState.history` as a falsifiable ownership boundary:
test whether distinct live raw history owners retain at least 1 GiB at
one quiet deterministic replay checkpoint. Existing probe is sampled
and cannot falsify that threshold. Require nonoverlapping exact or
bounded capacities and explicit omitted-owner/field coverage paired
with a same-process allocator reading. No retention fix is justified yet.
Dev1 bounded the existing three-session `empty-crossover-47f87153`:
at 75 s the keep arms had ~281 MiB live default-zone allocations, a
conditional upper bound for raw history in that zone. The ~274 MiB
paired unload delta is cohort-wide. Do not repeat without per-instance
checkpoint capacity coverage and detection of histories surviving unload.
Dev1 proposed a disposable census: weak handles identify histories still
alive outside the registry; a bounded typed walk counts backing capacity
from its current owner. At 75 s, compare the keep-minus-unload interval
against 137 MiB (half the cohort delta), keeping requested capacity and
allocator bytes separate. Dev1's draft
`dev1-three-history-checkpoint-design.md` found no existing signed RPC
seam for weak `Session` identities or a quiescent checkpoint barrier.
An in-crate fixture can qualify the census mechanics, but cannot furnish
the signed replay measurements. Fixed reviewer passed the design
(`ef55019b…d4276`); keep signed replay stopped.
Dev2 committed the test-only census as `6a78d4842` on
`test/three-history-checkpoint`, directly atop canonical. PM matched the
reviewed blob `7d0f7df0…a9d0f`. Once capacity qualifies, run
`cargo test --offline --locked --manifest-path codex-rs/Cargo.toml -p thread-service --lib session::payload_capacity_probe::tests::three_history_checkpoint_measures_logical_capacity -- --exact`
and require one match. Projection and budget oracle refs are unchanged.
No Cargo or merge; the fixture validates accounting, not installed retention.
PM found installed bundle and app-server are both ad-hoc signed with no
Team ID. Canonical `signRuntimeBundleWithComputerUseHelper` uses
`codesign --force --deep --sign -`; collector supports explicit
local ad-hoc mode with independently pinned seals. PM verified strict
deep bundle and strict nested signatures on installed `5d715bcb`
separately; this establishes neither exact A/B identity nor a run.
Dev2 confirmed fresh resume restores token counts but not exact
boundary, local projection flag, or known reasoning coverage. The
run card now separates the OFF/PRE/POST observable fallback control
from the full gate, which remains closed pending state-producing proof.
Dev2 found the shared-helper parity test reuses both estimators and its
old opaque reasoning contributes zero. Independent test-only oracle
`ee1a7a68d` passed static review (committed blob `106501cb7a…`);
run `shared_live_projection_budgets_quarantine_at_exact_boundary`
when capacity qualifies. Uncompiled, unmerged; signed A/B pins unchanged.
The projected notice contributes to `user_messages`; Dev3 will use
that bucket in the fallback fixture's independent expected values.
Dev3's `dev3-fallback-fixtures-v1` passed static fixture review and PM
offline checks. The reviewed isolated `5d715bcb` canary passed all three:
budgets 520/520/592, survivor output 72/19/19 B, exact expected buckets,
durable hashes and clean retirement. Receipt:
`dev3-fallback-fixtures-v1/installed-fallback-receipt.jsonl`.
This establishes installed fallback reachability only. Exact A/B pins
and the full exact-boundary/known-coverage gate remain open work.
Dev2 confirmed the sealed official Codex v0.166.0 stdio schema supports
client receipt timing but lacks the physical-send/terminal provider join.
PM verified the public tag peels to `6ff1e1ca3b30fc8b914720681fcf5fe62e95f856`.
Dev2 verified the HTTP dispatch (`execute_without_request_logging`) and
terminal SSE intake hooks at the exact commit (bounded source in
`/tmp/codex166-hooks.EzMNNx`). A scratch probe must account for failed
dispatches, redirects and lower-level replays and join an explicit ordinal
to raw terminal identity/usage. It requires a pinned offline build and
loopback qualification; no official same-model baseline exists yet.
Shared stdio receive collector `dev2-client-receipt-offline` passed
independent source review and six offline tests on PM rerun. It handles
split UTF-8 and coalesced lines, binds the completed item, and excludes
first-delta bytes from visible pace. PM and Dev2 independently matched
the seven source schema blobs at installed `5d715bcb` source
`a2a6d64de` (digest `ad2f57e9…2cda`); Dev2 passed six inert checks
with distinct official and Morpheus schemas. No runtime schema export.
Per-capsule binding `f1d12c49…82f` passed fixed review and PM's nine
offline tests. It verifies the selected manifest, executable and schema
bytes while keeping the historical adapter untouched. Two-arm capture
remains blocked on a changed confinement setup and clean initialize/EOF
on both binaries; prior dyld failure and TERM retirement do not qualify.
Morpheus-only paced replay is also held. Inert scratch canary
`dev2-client-receipt-offline/scratch-canary-udif-once.jsonl` verified
120 MiB fixed UDRW, ENOSPC after 122,683,392 B and two outside write
denials, but detach exited 16. Dev2 subsequently verified exact image
ownership and detached normally; PM confirmed the mount is absent.
Backing image and both receipts retained. Initial failure cause remains
unproven. Reviewed fresh inert reservation
`scratch-canary-retirement-once.jsonl` reproduced the capacity and
outside-denial checks, but both normal detach attempts returned EBUSY.
Both exact images were later detached normally and are preserved with
their original receipts; PM confirmed neither is mounted. No owned
holder was observed before EBUSY. Later detach changes both elapsed time
and supervisor lifetime, so the cause remains unknown. Do not repeat
fill or launch signed workloads. Candidate next design: seal the
worker receipt after group retirement, then let an independent bounded
reaper verify exact image identity, detach normally and prove absence.
The reaper policy passed fixed review and nine PM-reproduced mock cases
(`retirement_wip.py` SHA `aca8428c…1165`). Dev2 is implementing the bounded
OS adapter passed fixed review and one inert end-to-end reservation
(`dev2-client-receipt-offline/retirement-os-once.json`): worker retired,
normal detach exit 0, attachment and mount absent. This qualifies the
inert retirement path only. The exact `5d715bcb` initialize/EOF checklist
passed static review and uses the signed Capsule read-only to avoid a
288 MiB executable copy. Launch remains blocked on a qualified loader
and IPC confinement backend and 9.375 GiB admission (PM: 9,781,244 KiB).
Dev2 verified the boot's direct system dylib/cache mapping. Reviewed
`loader-true-once.jsonl` then recorded unconfined exit 0 (5.9 ms) and
default-deny SIGABRT (25.0 ms) on build `25G83`, with both groups
retired. The exact PID/time/boot crash report locates the abort in dyld
`CacheFinder`; the bounded sandbox/kernel query surfaced no matching
denial. The failed operation is unattributed. Park the host profile
until attributable evidence or a qualified macOS guest is available.
Dev3's bounded natural `5d715bcb` screen after 06:31:24 UTC+8 inspected
134 of 1,180 retained rows before the 64 KiB cap, with 33 verified
completed attempts and 10 matched reader/consumer text spans. Zero of
those 10 met 5 s/32 deltas/2,048 B; unread rows remain unassessed.
The earliest comparable text clock is WebSocket-reader first delta.
Attempt-wide trace cannot establish a single visible item or client receipt.
Scheduled cleanup `hourly-clean-20261120.uSdQSU` preserved all files:
no newly qualified cache; free 10,309,352 → 10,228,540 KiB.
Keep the existing estimator A/B isolated. The apparent
triple serialization in `get_total_token_usage_breakdown` has no
production callers in this tree and is not this hotspot.
Keep mutable-file and typed-first decisions unchanged.
Dominant S bytes are messages (79.96%) and turn context (19.99%),
already excluded after one syntax-checking envelope pass. F includes
39.99% duplicate-envelope rows requiring fallback and 19.99% compacted
rows that can affect recovery. No safe additional pass was identified;
close this shortcut pending materially different natural evidence.
The same installed stack independently caught context-usage accounting
serializing a tool result into a temporary JSON buffer solely to count
bytes. Dev3 is checking a counting sink for exact serde, image adjustment,
and error parity; one observed stack establishes reachability, not impact.
Dev3 confirmed the same compact serde formatter can count without the
temporary output buffer. Dev2 owns the separate implementation atop
`001c07333`. Final two-file commit `63047da220def0b2b19fef5669b8c98853bdd2d8`
passed fixed source review; PM verified full-index diff SHA-256
`436a9b5f9eb72a98314d1a4e2345df6ef754cd0002e8797a813eb59217290314`.
Differential tests cover byte counts and image adjustment; the unchanged
zero-on-error behavior was reviewed statically. No dependency changes.
Rust checks, merge, and installed CPU/allocation measurements remain open.
The standalone exact-helper validation is blocked: cached protocol
archives predate protocol source changes and their compiler provenance
is unbound. The serde_json version matches, but that does not qualify
the dependency closure. No compilation ran.
The configured GitHub origin is public and no approved private runner
was found. The exact stacked Rust checks are in
`dev2-rust-validation-63047da22.md`; the delivery suite filter is
`phase_trace::delivery_tests::`. No publish, dispatch, or build ran.
Exact estimator A/B requires signed `001c07333` and its estimator-only
child `63047da22`; neither exists. The installed `5d715bcb` proves
reachability but differs from the parent in 21 files. Use one explicit
resume per fresh scratch process in A/B/B/A order on the same sealed
history containing a retained tool output. Verify that live usage
is computed rather than served from a persisted snapshot, require equal
normalized results and zero provider sends, and compare bracketed CPU.
RSS checkpoints cannot measure the eliminated transient buffer.
Fixture qualification must check live estimator execution separately
from response provenance: persisted composition selects
`IncludeIfTokenUsagePresent`, which still computes live usage when
token info exists. A persisted response alone cannot prove or rule
out execution. Dev3 qualified the input shape of the sealed 45.8 MB
`dev3-128075-memory-20261119/frozen-segment.jsonl` (SHA-256
`719137b730a20e8145de1478237b9a46df0c1db82c89d75e32bf1b309673dbbf`).
It contains 42 tool output rows after the last compaction/rollback,
totaling 1,798,582 on-disk bytes before replay truncation. Its legacy
usage rows lack authoritative tool metadata, so explicit resume asks
for live computation. Require matching live usage with a nonzero
tool-output bucket on both signed arms before scoring CPU.
Installed Electron main PID 74484 at 07:18:20 local: 250 main-thread
samples all reached `kevent64`; footprint 67.4 MiB (peak 75.4 MiB).
Receipt `installed-5d715bcb-electron-main.B5xE8r`. This short interval
does not cover renderer workers or qualify output-rate behavior.
Renderer PID 74502 sampled separately at 07:19:45 local (3 s/10 ms):
0.33 s process CPU across the sampling command, footprint 182.2 MiB
(peak 329.8 MiB); 232/249 main-thread samples ended in Mach receive.
Receipt `installed-5d715bcb-renderer.MrugFH`. No exact document or
long-output join, and no identified JS hotspot.
The fixed-window re-read retained 117 attempt triplets, 48 with text.
Only one met the duration, delta and UTF-8 floors at attempt scope;
the trace does not track subsequent item identity, so single-item
qualification is unknown. No exact join to the first-visible session
marker or client exists in the retained records. See
`dev2-installed-delivery-join-aggregate-20261120.md`. Dev2 found the
provider-to-display identity mapping in session `OutputItemAdded` and
the actual submission boundary; an exact future join needs the physical
attempt identity carried on its existing in-process stream. Start with
the independently useful upstream single-item continuity and first-delta
byte fields on the existing summary (Dev2, clean `33fa03165`). No new
log rows, raw identifiers, protocol or durable state. Fixed review
before Rust checks; low-space limits apply. Session/renderer join remains open.
Canonical source check: WS passes `Some(attempt_timing)` to
`map_response_stream` after successful preflight; HTTP passes its latest
HTTP attempt context after stream open. The separate `attempt_context`
already extracted by session `turn.rs` is the provider/auth-bound
auxiliary invocation handle, not that physical diagnostic key. If
needed after installed acceptance, review handing off the optional key
at the mapped stream boundary; do not make image invocation context a
diagnostic authority or join by timestamp. Plan-mode seeded and
provisional items must be attributed at actual emission, after mapping.
Dev2 finished the read-only audit on `a6cc4e22d` and was assigned a
separate implementation atop `297abbdf2`: carry the optional immutable
physical-attempt key through `StartedModelResponse` to the existing
first-visible submission marker. Use the per-attempt latch; provisional
or plan emissions alone do not qualify assistant throughput. No public
protocol, persistence, renderer or usage changes. Fixed review and
capacity-gated Rust checks pending. Fixed static review passed and Dev2
committed `c9b07cdd`; PM matched reviewed full-index SHA
`f9c839c52f0a9650c8ba9f6c48c4725b17f137bbe3f83b8d356789c380333112`.
Missing or inconsistent keys stay absent. Full reconnect/fallback and
session cancellation/retraction are not covered end to end. No Cargo,
merge or restart. Natural consumer window
`[1795132722,1795133622)` retained 36 ordered text clocks: caller start
to first text median 2,640.73 ms, text span median 1,185.65 ms, waiting
longer than text in 22 cases. Neither clock is client receipt or pump send.
Fixed source review passed for the two-file Dev2 diff; PM matched plain
diff `c712d18140722872ee28df101893b606ddcffa0741d6fc7d8ad57b8ea5bd6f7a`
and recorded full-index binary diff `83542db5ef6714bdd683461b2de2a32b4a3c6ca6c82edfa2309955ae9d955737`.
Eligibility requires positive text bytes after the first delta. Dev2
committed the exact reviewed diff as `5cd4922835cd5e28d27398d68fcbdc406112e663`;
PM verified the committed digest and clean checkout. Rust validation
is blocked: there is no cached model-service test executable fingerprint
and no matching peak-space evidence within the ~1.18 GiB above the
9 GiB floor. No build or merge; canonical stays `33fa03165`.
Rust CI exists but no remote-tracking ref contains `5cd492283` and
no approved compilation runner was found. Local offline locked
`cargo check -p model-service --tests` avoids linking the test binary
but can still rebuild build scripts/proc macros; no matching peak
receipt fits the ~1.16 GiB currently above the floor.
Direct metadata-only rustc replay also remains unqualified: Dev2's
fingerprint lists dependency facts, not the full original invocation
and environment. The retained Dev3 verbose command is for a different
checkout and cannot bind Dev2's compiler or extern paths. No compile ran.
Dev3 found the strongest isolated memory owner in signed display backing
A/B `receipts-f5f27dae56723ec5`: 48–50 MiB across three loaded sessions,
under 1 MiB difference after unload and matching recovery. This saving
is already installed, not additive to the ~274 MiB multi-owner unload.
No-go on a spare-slot cap: normal one-for-one canonical replacement
adds no net slack at fixed total capacity; provisional retraction can
remove multiple preview records per item but saved runs count neither
matching entries nor before/after slots. Historical bootstrap growth
does not size either removal. Reopen only with metadata from both
retain and destination append, stable untouched-vector control, and
at least 8 MiB attributable excess above the proposed allowance.
Empty-large residency remains separate.
Latest installed check: still `5d715bcb`, no renderer trace newer
than `bb9ac888`. Same app-server PID 74493 at age 53 min had RSS
2,226,048 KiB; no attributable registry count. Free 10.64 GiB,
0.46 GiB below the signing gate. No build or activation.
Prepared `renderer-summary-installed-acceptance-79fe02582.md` with
the pinned diff, signature/recovery checks and natural-sample rules.
Verified installed startup flag is exact legacy byte `1`; unchanged.
The install card now covers an optional native registry count and RSS
window on the same restart, using the shipped delayed marker. This can
correlate native count and RSS, not attribute individual removals.
Same installed PID 74493 at 44:30 had RSS 2,174,944 KiB, down
802,960 KiB from age 40 min. Descriptive only: no membership or
allocation attribution.
Scheduled cleanup reclaimed 183.6 MiB from an idle Go build temporary
directory; four Git statuses unchanged; ~9.74 GiB free, below 50 GiB.
Receipt `dev2-live-status.jz8ev22q/installed-47f87153-passive.txt`.
Dev2 repinned 47f87153 and official 0.166.0; seven schemas still match.
Saved records lack the physical attempt/send/completion/usage join and
returned tier. Provider throughput remains NO_BASELINE.
Dev2 preparing an independently reviewed signed 47f87153 loopback SSE
replay of the existing 588-chunk synthetic schedule, with a deliberate
burst control and prefix-matched flush-to-stdio timing. Existing replay
starts at the renderer callback, leaving relay and stdio unmeasured.
Coordinate serial timing with Dev3's keep/unload experiment. Loopback
establishes local pacing only; official isolation/EOF and actual attempt
usage gates remain open.
Reviewed comparison plan and scorer are ready; Dev3 qualifying the signed
A cold fixture. Dev1 incremental metadata sweep found zero eligible bytes.
Evidence:
`batch-delivery-20261119/f5f27dae-{desktop-passive.jsonl,cpu-filtered.txt}`.
Dev3 observed two Node children at ~399 MiB footprint each with near-zero
CPU over 25s; identity stable. Follow-up found no owner PID/start
association (0 of 3 attributable). An isolated single-role reproduction
can validate attribution mechanics but cannot label the installed cohort.
Defer lifecycle changes until role and same-workload costs are established.
Dev2 repinned both binaries and seven unchanged adapter schema files.
Official pairing still lacks clean EOF inside independently isolated macOS;
prior official initialization retired with TERM, strict inert canary
aborted in dyld. No provisioned guest found or new model requests.
Dev1 independently checked VM feasibility: arm64 hardware virtualization
available, but just 0.89 GiB above the 9 GiB floor, no local guest/restore
image, and no verified built-in isolation. Guest gate requires measured
space and offline staging, no NIC, mounts or credentials, then only
initialize/initialized notification/EOF and clean owned-group retirement.
Receipts: `batch-delivery-20261119/packed-resume-*`.
Binary source delta SHA-256
`5223c87b839ffbb1c0226351873dcb70d9750db0c2311c68de4a941b05d970de`.
For signed A/B, use exact current capsule and candidate differing only by
this patch; balanced fresh processes, same archive/age/count, zero POST,
settled allocated bytes as primary and an uninstrumented measurement lane.
Separate 133.55 MiB backing growth and 116.47 MiB
bootstrap display clone origins are not claimed as savings.
Dev2 mapped the latter ownership across configured delivery, MCP startup,
prewarm scheduling, and consuming model replay. Defer wholesale move or
borrowing across awaits. Only consider projected cloning of already-proven
redundant sections if a representative fixture shows material startup
allocation traffic; preserve original history for all existing consumers.
Origin receipt `cpu_ns` also uses raw 24 MHz ticks: unloaded plain vs
instrumented cumulative CPU 1.764 vs 3.814 s before collection.
Removed the experiment-created empty delayed-marker directory after desktop
capture completed so subsequent startups do not opt in.
This per-fixture cost cannot explain the heterogeneous desktop heap by
extrapolation. Existing capped origin stacks do not establish ownership.
Current signed desktop PID3040 at age ~31m: default zone allocated 2.8–2.9G
in two nearby samples, footprint 3.7G (peak 4.3G) at first capture,
984.0M empty-large and 192.6M empty-small resident. Confirms GiB-scale
live allocation on this release under uncontrolled activity, unjoined to
registry counts; not an A/B or an attribution.
Capture contract: `batch-delivery-20261119/desktop-late-heap-card.md`.
Use same-desktop-PID samples near ages 39/40/42m, reject missing or busy
brackets, and distinguish observed endpoints from stable registry membership.
Current signed 98c16280 app-server at age40m: physical footprint 3.5G
(peak 6.3G), default malloc zone allocated 3.0G, empty-large/small resident
722.4/131.0M. In-use allocation is materially above the isolated cold
replay; this unmatched snapshot does not identify object owners.
Dev2 pinned installed explicit-resume baseline, 45,836,136 B, three per arm:
includeTurns true/false ACK541.28/499.82ms, process CPU0.82/0.80s,
peak RSS503.56/460.52MiB, 16/0 turns. No model requests.
Evidence dev2-explicit-resume-5e1355; run-pinned.py independently reviewed,
hash verified, and shared with Dev3. Candidate execution still pending.
New process age3m16s vmmap: 954.6M empty large resident, 33.9M empty small
resident, 988.0M zone allocated. Unmatched sample; no version inference.
At age5m39s–5m48s, RSS2.63→2.38GiB, CPU +4.48s, and vmmap within the
window showed 916.0M empty-large resident and 1.3G allocated. No matched
workload or release estimate.
New renderer trace (5e135521, 40,920 B): one complete 54-unit item with
31 deltas/8 commits, first ingress→commit 11.5ms and final 7.1ms; second
item incomplete at cap. Old complete item 40 units/20 deltas; unmatched.
Server response enqueue attempt is distinct from
renderer RPC resolution. Disk21GiB after validation.
Next install preflight: provider-phase marker already has exact byte `1`;
no configuration change needed. Capture natural ACK events only from the
new app-server PID; exclude bootstrap from ordinary loaded samples, and
record branch/queue/handler separately. Recheck exactly one durable /self
recovery input before accepting the delivery.
Installed output capture: one complete 40-unit item, first visible commit
20.1ms and final15.5ms after corresponding ingress. File near cap, remaining
item incomplete. CPU0.884 cores over10s and RSS2.43→2.50GiB in a later window;
no matched comparison. A newer PM vmmap on the same installed PID67218 saw
1.4G empty large-region resident, 1.7G zone allocated and ~10.47M allocations.
Dev3 age7m bracket measured 7.00 CPU seconds over 10s and RSS4.13→4.12GiB,
with 1.5G empty-large and 383.7M empty-small resident and 1.7G allocated.
No matched older sample. See dev3-128075-memory-20261119/REPORT.md.
Deferred Cow scalar optimization; investigate full-file buffer ownership
and overlapping decode before selecting a real-archive A/B.
Canonical source confirms read_fold_segment still allocates one String for
the whole file, held while fold_prepared_recovery_items decodes lines.
The snapshot reader separately keeps a full String alongside decoded items.
This establishes possible overlap, not attribution of allocator retention.
Dev1 ff-only to 3c518996a preserved all 24 WIP fingerprints/modes/status.
Actual installed 128075db loopback replay: same-thread start ACK1264.75ms,
read response1466.48ms, one mock POST. No lane phase fields; the response
gap cannot identify the queue/handler split. Offline prototype withdrawn:
last enqueue can name an already released request and omit a shared blocker.
Reviewed patch retained under thread-read-move-20261119/fifo-prototype.
Dev1 traced a distinct first full load in read's resume path, followed by
a separate late history load for restart facts (installed samples 189/173ms).
Read-side draft withdrawn after review: projected reader can skip typed
failure traces and change accepted item counts. No cheap caller-side proof
restores parity. Archived at thread-read-move-20261119/loaded-read-draft;
paired fixture retained. Prior ~215ms send-side store reduction is headroom
context, not a measured read improvement.
Dev3 file-buffer-attribution.md confirms the old 50.59MB stack lacks caller
and path. Frozen real-archive comparison authorized for loaded narrow only;
production still needs equivalent EOF, fatal-tail and diagnostic semantics.
Reviewed standalone frozen-archive A/B (45.84 MB, three pairs): peak RSS
58.05→15.77 MiB, CPU615.06→625.55ms, wall611.61→620.91ms, mixed pair
directions. No RPC ACK or installed data. Active-file EOF/cancel/exact
diagnostics are unproven; do not merge. See loaded-experiment-result.md.
Dev3 source audit confirmed ordinary loaded resume opens the mutable current
head, not a sealed segment. Manifest and flush provide no frozen byte boundary;
keep whole read. Standalone boundary fixture passed source review only.
Dev1 reconfirmed the production loaded-resume metadata path reads the current
segment; archive relocation/status does not seal it. A validate-then-parse
two-pass variant is unmeasured and has no qualifying production caller.
Hold this change pending a proven immutable-file contract.
Decoded history ownership audit found cloned restored instructions in
ContextManager and SessionConfiguration. Pinned ordinary and frozen-resume
archives bound decoded duplicate text to 2,881 and 11,975 bytes per eligible
context respectively (17/121 rows; actual survivor and allocator overhead
unmeasured). Deprioritize on these fixtures. No steady full-history cache
found in listener or startup fanout; model and display overlap remains open.
Prepared recovery has explicit zero callbacks on invalid UTF-8 tail and
dispatch durability barriers; no streaming change there. Preserve H2 WIP.
Loaded-read compaction-boundary clone elision retired for the pinned
45,836,136 B lookup and 28,181,743 B cold-dispatch fixtures: both matched
their pins and have zero eligible boundary events after upstream filtering.
The proposed clone removal saves zero payload copies on these workloads.
Latest Codex-side run lacks confirmed tier/attempt
and has no Morpheus dispatch pair. Dev2 confirmed official 0.166 schema
and observed stdio expose effective/requested knobs but no upstream returned
tier or physical attempt join; archived UNKNOWN cannot distinguish omission
from non-projection. Morpheus wire facts are asymmetric. Separate client
turn comparison from physical provider throughput; neither is yet verified.
Dev2 verified `0fc007d3` can replace the run-card release/source/path while
preserving the app-server hash and all seven schema pins. Historical Nov 17
stdio first-to-last delta window (exclude first 4 B): Codex 170.26 B/s vs
Morpheus 99.24 B/s, one pair on old releases with different input/cache loads.
This is a historical byte-rate observation; no current comparison or provider
token-rate claim. Official 0.166 receipt has no Morpheus arm and failed
retirement; isolation canary also remains unpassed. No new dispatch.
For installed `9768859a` at `2f4ebc2f7`, all seven schema files still match
their individual recorded hashes, but the installed app-server hash changed
to `4e7cea6454080ecf377e8975f47b03e2d3668920a52f5f4cef3bef71da5b9877`.
Use the new executable binding for a future run card; leave historical
receipts unchanged. Isolation and retirement gates remain open.
On installed `9768859a`, the startup renderer capture has 125 rows / 36,113
bytes and no truncation marker. Two items matched all 9/52 batch-to-layout
pairs by cumulative text length (28/165 deltas). Latest ingress-to-layout
median 13.6/9.8 ms, max 26.9/22.6 ms; ingress spans 0.621/3.727 s.
Natural short samples; no action origin, paint, provider join, or official
comparison. They do not support a large local layout backlog in these items.
Capture coverage caveat: renderer has a separate silent 256-marker limit
per document before main-process batching. The 193 raw deltas, 61 visible
commits and one completion account for 255 markers across the observed
items. Main-process headroom does not establish ongoing renderer coverage.
One-shot source exhaustion marker queued after cardinality. Dev3 is blocked
on the explicit clean-and-synced gate: three preserved H2 files at
`beb1babbd` versus canonical `2f4ebc2f7`. No edits or cleanup.
Read-only startup-window join on desktop PID11844 found two first-visible
emit rows and 14 delivery summaries, but neither renderer item ID matched.
Do not substitute timestamp proximity or sample order for identity.
Dev2 offline classifier preflight passed; official binary and schema pins
match, original Morpheus binary path is absent. Do not substitute silently.
Inert no-turn retirement passed (exit 0, owned group ESRCH). Official 0.166
was not started under the first profile: it allows external file reads.
Default-deny inert canary aborted without results; official CLI not started.
Old EPERM remains unknown. Current 448c3a0b pin and bounded pilot in
dev2-448c3a0b-pair-run-card.md. Dev2 to bind current schema and independently
review a private offline adapter copy. Binding validated; historical receipts
remain failed. Strict canary aborted in dyld before assertions; inert-only
isolation diagnosis reproduced the startup abort across three inert profiles.
Independent local audit: Podman is Linux and cannot run the pinned native
Mach-O; no provisioned macOS guest was found. The strict inert receipt proves
startup SIGABRT, not the specific denial. The looser inert EOF receipt
establishes clean retirement only, not credential isolation.
Disposable offline macOS VM proposed; official binary was not launched.
Live pair remains gated on official
isolation/clean EOF and the separate pilot budget. No live dispatch.
See dev3-128075-natural-20261119/REPORT.md.
Dev1's selective late retention design preserves parsing and error
semantics. Experiment withdrawn: retained 198→30 items and serialized
proxy28.17MB→5.3KB, but process peak RSS stayed flat (~367MB) and median
late phase432→458ms in three interleaved runs per arm. Do not ship based
on retention proxy. Evidence native-substages/late-retention.
Dev1 verified that the healthy SQLite history path validates identity in the same full
snapshot and found no extra full read attributable to missing-row repair.
The late persisted-history pass cost423–434ms in matched offline runs.
Writer initialization split confirmed latest SessionMeta scan245–252ms,
head resolution0.048–0.068ms and append open0.077–0.079ms. Scan skips
197 nonmetadata envelopes and typed-decodes one but still reads to EOF.
No writer change shipped; next investigate scan internals using existing
evidence. Report native-substages/writer-init.
Dev3's renderer pruning change fe3e9e97f is merged, pending installation.
The 6001-cell fixture eliminated 24 duplicate maps (6ms total) across
24 deltas with identical final text. Pending send built no duplicate maps
in either arm. Send-to-admission optimization remains separate.
Grouping allocation change 6c46b0769 is also merged, pending installation.
Same 6001-cell/24-delta offline fixture: grouping38.4→33.8ms and total
projection63.1→58.4ms, preserving 6000 cell identities per delta and
identical final text. Single fixture pair, no installed impact claim.
Preserve skills/plugins/tools/recovery. User requires continuous source-proved
fixes, aggregate independent review/necessary tests/installed validation;
no per-point benchmark frameworks, repeated builds or paid trial loops.

### Versions and delivery

- Installed ea3fabc, source 3df26302b, payload57013/app-server57072.
  Real /self recovery passed this restart: canonical abort10:46:19.573Z,
  backend eligible, one startup candidate and successful attempt, one
  durable recovery input10:46:48.230Z, assistant output10:46:59.875Z.
  Evidence batch-delivery-20261119/active-root-install-observation/.
  Historical failures retained below; performance goal remains active.
  Initial installed root full reads 673/733ms, auto-resume 400/435ms,
  late persisted history 173/189ms. Both overlap startup recovery and
  cannot establish cold-read speedup. Dev3 collecting age/load-aligned
  process samples. Skill implicit-index alternatives had no reliable
  gain on same archives and were withdrawn.
  Early ea3 sample at 2m06s: vmmap footprint 953.3M, peak 1.3G,
  resident 2.0G, empty large malloc resident 503.5M. Compare only
  once matching age and activity are captured; footprint and RSS differ.
  At 4m00–4m10, ea3 used 6.04 CPU s/10.071 s, RSS2.79→2.77GiB,
  footprint1.6G, with three consumer completions. Older e1ccd ~4m RSS
  3.81GiB lacks matched activity. First root read queued3271ms alongside
  recovery; handler733ms, repeat673ms, cold branch unconfirmed.
  Evidence dev3-ea3f-natural-20261119/REPORT.md.
  Cold skills deferral held: reconstruction requires effective turn
  policy and early return would shift setup to immediate send. Next
  paired cold-open/immediate-send admission baseline and store-read audit.

- Installed e1ccd (18:11) still missed /self. Durable restart abort at
  10:11:29.768Z; startup at 10:11:51Z saw one root, state Active, explicit
  backend eligibility false. Server recorded `self_marker` count1 decision
  `lifecycle`; client selected zero. First later DB snapshot Waiting. Dev2
  tracing stale Active origin and building real stale Active/new turn regression.
  Installed binary with copied actual root and Active slots reproduced empty
  eligibility. Startup-only compatibility under review; exact original writer
  of Active remains unknown. Reconstruction ownership move 5ba7f27a5 merged;
  focused/handler/build passed, installed allocation/latency effect pending.
  Listing now planned without holding foreground admission mutex. Review
  identified accepted input invisible between native channel and scheduler;
  dev2 implementing private scoped admission token across that handoff.
  Need deterministic enqueue/dequeue and real Active-root fixture before install.
  Revised native handoff passed source review; debug candidate build running.
  Startup provenance scan uses process-local admission revision to reject
  overlap (including unrelated native submissions); real-root replay and
  timing still pending. No installation.
  Current e1ccd ~10m RSS2.90GiB after earlier 3.81GiB at4m; no matched
  baseline. One logged full read handler1547ms, auto-resume1252ms.
  Aligned 10s e1ccd active sample: 0.89 CPU cores, RSS2.90→2.96GiB,
  vmmap footprint3.4G/peak4.4G, 705M resident in empty malloc regions.
  Peak has no simultaneous category breakdown. Older runs differ in load
  and age. Evidence dev3-e1ccd-memory-20261119/REPORT.md.
  Matched offline cold resume fixture shows skills_for_config at415–545ms
  across three runs, versus1.5–2.3ms on later calls. Roles/instructions/
  exec policy each below0.3ms in this fixture. Owner breaking down discovery,
  parsing and inventory construction before editing.
  Skill-cache miss inventory build 387–398ms; roots 0.43–0.62ms, cache
  lookup/insert sub-ms. Next profile loader traversal, parse, eligibility.
  Renderer capture works on installed app. Two completed items paired all
  77 accepted deltas by cumulative UTF-16 prefix to 30 visible layout
  commits; both final lags11.2ms. Third item first visible commit coalesced
  14 deltas (oldest692.4ms, newest11.8ms); no completion and capture near its
  byte cap. Visibility gaps and cause unknown. This is not a Codex comparison.
  Offline replay of identical 588-chunk schedule through actual App callback
  and plain DOM control matched final text. App actual-ingress→DOM median by
  thirds 1.1/1.5/2.4ms, max6.9ms, final2.0ms. Schedule jitter was measured
  separately. Synthetic text and DOM observation do not cover production
  Markdown, paint, or cross-client model rate. Evidence
  dev3-renderer-output-trace-20261119/replay-result.md.

- Installed 4aec failed root recovery again, with durable abort at 09:48:54Z,
  Waiting in first saved snapshot, zero startup candidates. Exact installed
  binary on copied real root head cut at bootstrap returned eligible for all
  three Waiting variants, and rejected the root after the next actual turn
  start. Extracted client replay selected a positive backend decision. Original
  wire and live watch state remain unknown. Dev2 removing duplicate client
  eligibility checks; 424197139 merged after review and focused tests.
  Warm installed-binary replay after subscription restore also selected root,
  including all Waiting subtypes and Interrupted. No reproduced backend
  mismatch; original incident remains open. No restart solely for cleanup.
  Client root decision receipt b2606acf1 merged, pending delivery. Dev2 adding
  at most one fixed stage summary per opted-in list page for literal self
  markers, with ambiguity reported; no protocol or eligibility change.
  Renderer diagnostic capture 2f27afa27 merged, pending delivery and opt-in.
  Validated per-record origin, strict fields, 256 records and 40KiB caps.
  4aec passive five
  matched 6.2-Sol WS attempts showed first reader→consumer lag4–566us and last
 5–14us. Installed renderer opt-in lacks supported enable/persistent capture.
  Keep cross-client speed and end-to-end rendering unverified.

- 17:17 installed 4ed23eaf. Startup found three non-root recovery candidates,
  all three submissions resolved and durable user messages verified, but
  all three were under other project roots. No /self child recovery message
  found in bounded startup window. Root was present and excluded despite the
  09:17:15.072Z canonical restart abort. Earliest saved root DB snapshot had
  Waiting in both slots. Current list eligibility filters Waiting before
  looking up abort provenance. Reproduce outgoing old-version Waiting plus
  canonical abort with isolated regression before adjusting eligibility.
  Evidence batch-delivery-20261119/unified-exit-install-observation/.
  Root manifest head/identity verified, no newer task before manual input
  09:18:20.700Z. Electron also filters Waiting even with positive provenance.
  Dev2 correcting both startup-only filters with manual/newer-turn negatives.
  Installed cold/full reads 3492/3999ms; auto-resume3155/3512ms and late
  history172/172ms. Natural samples are unmatched; no speedup conclusion.
  Root-specific read was 3492ms, with 3155ms in auto-resume. At roughly
  4 minutes, app-server vmmap showed footprint6.1G, resident4.4G, and
  empty large allocations1.7G. Startup recovered three children, so this
  is a high-memory observation under concurrent recovery rather than
  a matched comparison. Dev1 tracing resume cost; dev3 sampling actual stacks.
  Aligned 4ed 4s sample caught items-only clone and repeated prepared-recovery
  envelope scanning, with 1.68 CPU cores and RSS falling 4.10→3.30GiB.
  Cold-read requests predate this sample by minutes. Dev1 identified redundant
  typed decoding in recorder resume's latest SessionMeta lookup and now
  implementing narrow resume-only reader with identical direct-serde semantics.
  Narrow metadata reader merged (10b2e07cd); fixture confirmed fewer typed
  decodes, no measured speedup. Three isolated cold reads on the same 28.7MB
  archived-derived fixture measured 2.88–3.21s in auto-resume, of which
  2.14–2.46s was native resume. First store read 464–650ms, config 1.2–1.6ms,
  recorder writer setup 216–277ms. Next bracket reconstruction, display and
  presentation inside native resume. Evidence thread-read-move-20261119/offline-attribution/.
  Dev2 reproduced root Waiting candidate selection. Immediate turn/start then
  hit -32600 already being resumed during subscription restore. Keep that
  regression and fix backend admission before redeployment.

- Canonical f8a33eb08 batches common EOF exit, ordinary Interrupted with
  durable restart provenance, cold read and prompt snapshot optimizations.
  Recovery isolated two-process tests passed; combined Electron tests 88 pass.
  Cold subscription fallback now 2 full + 1 narrow scan, no demonstrated
  latency change. Prompt projection focused equivalence passed; broader suite
  had one unresolved /tmp vs /private/tmp path expectation failure.
  Disk cleanup restored 26.39→51.19GiB, preserving executable/debug objects.
  Next Capsule install: observer PID33130, evidence directory
  batch-delivery-20261119/unified-exit-install-observation/.

- Canonical8169111e9 includes reviewed b89ccda8c prepared recovery usage
  event optimization, pending Capsule delivery. Three focused rollout cases
  and ordinary app-server build passed. Installed benefit remains unmeasured.
- Cold read current installed retained samples (3 distinct threads): 272ms,
  283ms, 4013ms handler; auto-resume 222ms,225ms,3128ms. Slow sample secondary
  history pass331ms. Dev1 first change moves original typed history to resume
  and stages only existing display projection, rather than keeping full clone.
  Merged as 0228d36d8 after review and handler validation. The fixture still
  reads history 4/2/1 times for cold-full/warm-full/warm-metadata; no measured
  speedup. Owner now tracing the four reads to remove duplicate decoding.
  Found unconditional session-bootstrap load_history whose result is discarded
  in Resumed. 2ee200d39 removes only this read and is merged. Handler fixture
  confirmed cold/full 4→3, warm counts unchanged, same display content.
  442931 fewer logical bytes per fixture cold read. Single offline samples
  481→432ms do not establish installed latency improvement.
  Preserve run-config and role repair, watch lifecycle, and late read freshness.
  Dev2 owns startup opt-in listing separately. Dev3 investigating same-window
  DeepSeek vs OpenAI tool metadata and unknown reasoning projection.

- User asked to parallelize optimization alongside recovery. Dev2 owns shared
  exit code and ordinary Interrupted recovery; dev3 owns installed CPU/GiB
  attribution and history work; dev1 owns passive same-model output comparison
  (TTFT, visible-text window, API usage). No new paid inference or restart for
  measurement. Three paths run concurrently.
  Installed dev3 sample at ~30m: aligned 1.41 CPU seconds/2.565s, RSS
  ~2.36GiB and footprint3.4G. Runnable stack includes serde_json skip_to_escape
  under PreparedRecoveryEnvelope before tool dispatch. Earlier 11s measurement
  ~99% core is a separate window. Older df7 footprint4.2–4.6G is unmatched
  workload/age, no savings claim. Approved bounded streaming reader hypothesis
  subject to review of UTF-8/errors/order/durable semantics; preserve complete
  durable scan. Evidence dev3-7c51-natural-20261119/.
  PM installed vmmap at 35m: footprint3.3G/peak4.0G/resident2.3G vs older
  df7 4.6G/3.1G resident. Large-empty1.1G vs1.2G, so most observed footprint
  difference lies elsewhere. Removed duplicate retained display payload is
  a plausible contributor; magnitude cannot be isolated across workloads.
  UTF-8 regression requires zero callbacks on invalid tail. Evaluate staging
  only selected facts until EOF; reject if memory benefit disappears.
  Dev1 passive measurements:130 matched Morpheus reader→consumer items,
  first/last p95 .707/.155ms; renderer commit correlation unavailable. Historical
  6.1-sol pair visible spans18.049s Codex/31.087s Morpheus for similar bytes,
  input19337/25374 and cache5120/0, effective service tier unknown. No causal
  or matched current Codex rate conclusion. Audit repeated skill injection
  without dropping any distinct instructions or capabilities.

- 16:05 installed release7c51f193, control549196/payload11852. Installed cache
  refreshed08:05:03Z, contains6.2Sol/Astra and6.1Sol500000/max872000/95%.
  Recovery FAILED: 08:04:40.919Z canonical abort, bootstrap08:05:01.529Z
  listed115 rows, root present, zero candidates. First saved DB snapshot
  08:05:06Z (after list and read) has Waiting in both slots, subtype omitted.
  Writer unknown. Owner_dev_2 reproducing with snapshots after full outgoing
  shutdown and before/after incoming init/list/read. Evidence under
  batch-delivery-20261119/audio-install-observation/. No additional restart
  until reproduction identifies the write and a correction is validated.
  Isolated command-wait baseline reproduced both slots changing from Restart
  after prepare to Waiting(Command) after full EOF shutdown. Child-wait passed
  the same stages. Subscription retained Restart through first list, then hit
  a separate read/restore race. Owner fixing confirmed command teardown
  overwrite and verifying desktop-equivalent SIGTERM before delivery.

- CONFIRMED catalog protocol break: independent authorized HTTP200/12 response
  fails real ModelsResponse serde at model index0/input_modalities. Local enum
  supports Text/Image only; official new cache index0 includes audio. Remaining
  11 parse. Body and temporary integration test removed, product diff clean.
  Owner_dev authorized minimal Audio enum compatibility + exhaustive consumer
  audit, no audio-input feature activation.427002b7 reviewed/serde/schema/debug
  passed; PM checked reviewed commit bytes and Git merged (canonicale64b45d69).
  Formal debug isolated list10visible incl6.2Sol/Astra, cache0.169,6.1Sol500000/
  max872000/effective95 (budget475000). No extra hidden-count RPC.
  Real installed500K/6.2 still pending. One centralized Capsule request next.
  Before receipt recovery-before-audio-install.json; one-shot read-only observer
  PID10943 captures first120s after control child switch, no RPC/input injection,
  under batch-delivery-20261119/audio-install-observation/.

- Latest actual installed bbcb84aa8f9647a4b6702cad86694bdee29db9d41753aa678285953efbbdcab7,
  source08492d6, control549193, payload99950/start1795072025739334,
  appserver99960, launch15:07. Restart tool aborted but activation happened;
  do not retry. Recovery acceptance FAILED again, with no dedicated recovery
  input before manual input. This outgoing version already included80d5.
  No further restart until an actual execution breakpoint is established.
- Shipped binary isolated initialize+model/list succeeded:9 models/no6.2,
  no isolated cache created. Same ChatGPT auth, no API_KEY override; isolated
  process cleaned up, real process/cache untouched. Scoped model_service logger
  proves client_version0.169.0 and5.002s online refresh timeout→bundled list;
  not an old binary constant. No HTTP/auth failure proven. Compare direct GET
  vs Rust transport/elapsed; default_client disables proxy for
  CODEX_SANDBOX=seatbelt, so isolated-vs-installed env parity must be checked
  before treating isolated network failure as installed root cause.
  Later boolean-only env check: installed payload/server and probe all
  non-seatbelt/no proxy env/no customCA env. Direct GET headers/body finish
  ~1.3s/2.4–3.4s HTTP200/12; do not just extend timeout. TCP connects fast,
  no request-bound TLS/header/body phase yet. Owner running single-variable
  isolated SSL_CERT_FILE system bundle probe to exercise explicit rustls path;
  no installation/config mutation, no trust-root cause claim yet.
  Rustls probe also failed; sequential same-process list twice both fallback9,
  no cache, both request_error. No UI retry/timeout enlargement. Existing
  map_error drops reqwest source and conflates send/body. Approved dev1 local
  temporary flag-only safe cause/stage probe; reviewer PASS, one debug build
  pending. Only fixed classifications/booleans/status, no raw errors/content.
  Preserve patch/evidence then restore temporary product bytes before formal fix.
  First probe produced20 send/is_connect=true/statusNone failures, not body or
  reqwest timeout; source_classOther is heuristic only. Approved one reviewed
  incremental refinement with io raw_os_error numeric/fixed ErrorKind and
  fixed tls_handshake category, one isolated list. No network strategy change.
  CORRECTION: route probe binds all10 errno61 to local provider probes
  localhost1234/11434, NOT OpenAI. Earlier OpenAI-connect-error inference
  withdrawn. OpenAI https chatgpt.com443→172.64.155.209443 has no bound cause;
  actual catalog may still5s timeout. No baseURL override/system proxy found.
  Temporary transport bytes restored/diff-clean. Owner now separating
  provider-specific manager results, not changing local networking/TLS/h2.
  Latest manager errors all stream_disconnected, first before local probes;
  endpoint decoder also wraps deserialize failure in ApiError::Stream with
  fixed "failed to decode models response" prefix, so NOT proof of network
  disconnect. Owner now safely classifying exact decode prefix and, if confirmed,
  reproducing ModelsResponse parse against authorized GET metadata. No broad
  enum relaxation/timeout/protocol change without specific field evidence.
  Old cache rejection→bundled272K source chain confirmed. Cross-version disk
  fallback rejected: cache lacks account/endpoint identity and would make stale
  full catalog current authority. No schema/cache workaround; solve network.
- User flags unauthorized500K→258K context change.272000×95%=258400 is an
  established backend budget path. Prior archive snapshot:197/247 proves
  actual backend500000/effective475000/threshold450000, not only UI500K.
  Owner_dev now checks catalog failure→bundled272K fallback as shared cause;
  not yet established. Do not conflate budget and window or dismiss regression.
  Current real cache still0.159.1 with6.1-sol500000/max872000/effective95;
  cache was not rewritten to272K.

- Canonical `e64b45d69` (Audio compatibility + display/delta fixes + recovery log).
  Subscription8fb9b860a merged; five reviewed hashes match. Enhanced real
  subscribed restart1P, ordinary restorebarrier1P, latecount/teardown2P,
  final debugexit0/13.77s. No frontend changes since43629PASS.
  Capsule request completed; actual acceptance failed (see latest above).
  Before receipt saved to
  batch-delivery-20261119/recovery-before-subscription-fix.json.
- Installed df7b163b8d25efd2d2b528df0ee5f93e7f77e52bb0d310692c4ed6b5bc13d138,
  manifest source2738076498fb19f00ea6733001893fa7697ec14c, control549190,
  payload93355/start1795069804549847, appserver93368, launch14:30.
- Includes first recovery80d5, compact coverage/budget, allocation gates,
  renderer traversal/MCP/lazy logging/narrow rollout fixes, Responses client
  0.169.0-alpha.11.1. No overall performance claim. MSL absent/capture consumed.
- Installed recovery acceptance FAILED: root abort14:29:49→manual input14:40,
  no recovery input. Actual app.asar main/bootstrap match source. Outbound14:29
  ran old9102/source352b9b: this does not prove new outbound fix failed.
- Prior delivery/testing receipts below remain historical evidence, not proof
  of successful recovery or model availability.

### Recovery — owner_dev_2

-15:07 snapshot preserves21/self thread states and last4MiB safe projections:
  dev2-installed-recovery-failure-20261119-1507/SAFE-SNAPSHOT.json +control.json.
  Root thread/read07:07:16Z include_turns=true succeeded before manual input;
  does not prove bootstrap candidate success. Client stdout/err both/dev/null,
  no retained console recovery failure logs. Actual bootstrap starts recovery
  before returning to renderer; later renderer setError cannot cancel fanout.
  Trace actual IPC/ensureDefaultWorkspace/listThreads/ensureSelfProject and
  untouched children; absence from partial logs is not absence of request.
- Actual asar six recovery entry files match08492d byte-for-byte; remaining
  child snapshots Completed/root manuallyActive cannot recover initial candidates.
  Existing fatal evidence has no15:07 entry. No persistent sink currently
  distinguishes ensure/list reject, synchronous picker throw, zero candidates
  or turn/start rejection. Approved dev2 minimal bounded startup-only safe log
  at existing main/bootstrap/recovery edges: fixed stage/count/boolean/rpcCode,
  no identities/content/raw errors, failures swallowed, original semantics kept.
 32ec4959d reviewed and validated, four reviewed commit hashes verified by PM,
  Git merged, pending centralized delivery. Throwing warn/concurrent cap findings
  fixed; startup-truncated0600 bounded fixed-offset fd. Observation is not itself
  a recovery fix; turn/start resolve is not model output/recovery success.

- Installed80d5 fixes restart→Interrupted mapping, confirmed durable ack→watch
  observer barrier, generic teardown specificity, existing transition lock.
  Ten reviewed hashes matched;17distinct cases/debug59.41s. No new client ledger,
  durable state or IPC schema; stale terminal without turn ID remains bounded.
- Inbound source gap: passive subscription Waiting overrides confirmed Restart.
  Four entries: cold start, watch count, listing overlay, ops teardown.
  Same-priority invariant source/entry audit PASS; true new turn/Error/Completed
  still take over. Do not rewrite current active DB or scan all rollout history.
- Real root has persistent subscription and early14:30:12 read before manual
  message. Snapshot: dev2-installed-recovery-failure-20261119-1430/SAFE-SNAPSHOT.json.
  Other inspected children completed before restart, not missed-recovery proof.
- Enhanced actual subscription suite PASS: old exit DBRestart→new early read
  Restart/items1→metadata-only Restart→one input→subscription Waiting.
  Ordinary startup subscription suite initialFAIL Completed vsWaiting retained;
  later fixture used existing loaded+metadataWaiting restore barrier and passed.
  Late-count/teardown/debug completed;8fb9 was installed inbbcb and actual recovery
  still failed. These prior tests cannot substitute for installed acceptance.
- Native UI unavailable (0windows/accessibilityfalse/screenrecordingfalse).

### Catalog — installed refresh failure under investigation

- eddcacd0f merged, two reviewed hashes match, manager33/33 PASS.
  Catalog0.159.1→0.169.0, existing online cache invalidation; no cache rewriting.
- Same auth/account/UA/originator, only GET query differs: old200/10/no6.2,
  new200/12/6.2Sol+Astra list/APItrue. No inference requests.
  Evidence CATALOG-0169-20261119.md. Actual installed picker still missing6.2;
  isolated shipped-binary failure facts and next cause probe are above.
- Responses0.169.0-alpha.11.1 remains separate; actual GPT App desktop
  26.1111.71025/build28661 and bundled Codex established distinct version facts.

### GiB/CPU — owner_dev_3

- Normal appserver RSS3149680KiB/CPU195.2% instantaneous, not stable averages.
  New sample appserver-installed-df7b-20261119.sample.txt complete but sparse
  39roots×2 observations: cannot rank CPU/compare29→2 as savings.
- vmmap appserver-df7b-vm-summary-20261119.txt: footprint4.6G, resident3.1G,
  dirty2.8G/swap1.8G; zone allocated2.5G/14.6M allocations/frag986.3M(29%);
  large-empty resident1.2G. Different accounting, no direct summation.
  Stack resident2640K/maps336K exclude stack/maps as primary GiB explanation.
  No retained-owner/leak proof from summary.
- Source proves display_rollout_items accumulates per-turn InitContextSnapshot
  with two owned section/schema/text payloads; reference only replaces current.
  Consumers need identity, not proven-safe payload. Retained optimization active.
- Approved path②: use existing install_canonical_prepared_display_fact and its
  existing retain scan, fullEq proof then release redundant snapshot payload.
  Ordinary initial clone remains (accepted), but long-lived growth must be covered.
  Resume/batch can project before clone. Preserve TurnContext instructions and
  all metadata/identity; invalid/legacy/conflicting/no-proof paths unchanged.
  No extra O(N²) scans/index/cache/ledger/schema. Durable/ref stay complete;
  display never flows back to them. Owner submittede54c5cb06 with independent
  review/focused tests/debug completed; PM checked exact reviewed commit bytes
  and merged via Git. Pending Capsule delivery, uninstalled. Consumer source+
  exact metadata/event equality reviewed; no actual build_turns execution test.
  No real GiB reduction claim; ordinary initial clone remains.
- Not blocking urgent recovery/catalog delivery. Original3WIP protected.

### Output rate — no new paid requests

- Gap unproved. Priority authorization withdrawn; consumed failures stay failed.
- Source found appendAgentDelta→normalizeThreadCompactionState scans all
  historical turn/items after changing one text; not deep-cloning all strings.
  Whole-reducer bypass rejected: initialized/item existence does not prove
  canonical input.84746a173 only3-line no-marker return after complete first
  scan saves2scans+Map, stillO(N). Actual diff reviewed, commit SHA matched,
  Git merged; uninstalled/no measured output benefit. Thread suite369P/1baseline
  FAIL reproduced on c86d70a93; no scope expansion. tsc/build passed. Four logs/
  exact commands and failure: dev3-delta-normalize-20261119/README.md.
- normal-delivery-safe-20261119.json:825 observations; max channel await645us
  total/234us single; completed-text224 subset645/224us. No dedupe/pairing/token
  rate inference; timing excludes consumer/IPC/renderer processing.
- Source: no full tool/history rebuild per text delta; normal delta filtered
  before durable append/fsync. Clone/display locks, frontend turns/items scans
  and text concat are candidates, not established main bottlenecks.
  SOURCE-NOTES-output-delivery-20261119.md. Minimal target-item traversal
  candidate deferred until recovery delivery; server light-send not prioritized.

### Resources and boundaries

- Three fixed dev checkouts, no reset/fourth checkout/normal compiler slots.
  Preserve dev1 prefs/untracked, dev2 server_request SHA433917…f76,
  dev3 lib/display/measurement WIP. Git merge integration only.
- External stable replacement1.97.1→1.100.0 recorded; explicit matching absolute
  RUSTC/RUSTDOC and existing local targets, no metadata copying.
- Space dropped43.19GiB; removed18 unreferenced old incoming payloads only,
  retaining capsule manifests/current/rollback/all symbols/evidence/work.
  Full4checkout git status and no-open-incoming check saved; control unchanged.
  After51.96GiB; receipt disk-deep-clean-20261119/incoming-receipt.json.
  Hourly50G cleanup threshold. PM prior idle-cache cleanup+3.17GB
  receipt disk-deep-clean-20261119/cache-receipt.json. Earlier shared-target
  disappearance source unknown, not credited. Protect evidence/sessions/unique
  symbols/current+rollback versions and all active outputs.
- Search fixture7668abd59 merged/exact1PASS, no production change; prior34/1
  and repeatfail retained. Cause stable-title contract mismatch in old fixture.

### Archives

### 2026-11-20 batch — 429 retry, compact guard, skills reference scan

- 429 retry delivered and installed: eca6b7d15 merged, Capsule 469662d8
  activated (release sha256:469662d8…, sourceCommit d51c393bf). All providers
  now retry 429; generic schedule 2/4/8/16s capped at 30s (MAX_RATE_LIMIT_DELAY
  60→30s), ark 480s cap / 60s floor preserved, permanent_quota_error exclusion
  kept. transport-client 32P, model-service-api 84P. Pre-fix behavior was
  0 retries for traex/deepseek/openai, and the error text "exceeded retry limit"
  was misleading for a non-retrying 429.
- Skill reference scan: d43f81ca6 merged. collect_reference_files drops
  per-file double stat + realpath in favor of entry.file_type() and one
  canonicalize per directory. Measured on the real skill tree (2942 files,
  247 dirs): 477.6ms → 128.0ms, identical file set (legacy oracle test).
- Tilde regression found by owner reviewer and fixed in 26350e47e/fb9edffcc:
  AbsolutePathBuf::join("~") expands to $HOME (utils/absolute-path/src/lib.rs:93),
  so `references/~` was never indexed and $HOME was mapped to that skill. Fixed
  by Path::join then try_from; file_type() Err now falls back to is_symlink().
  skill-service-api 78P, skill-service 54P.
- Compact summary contamination: root cause is compact sampling deliberately
  exposing no tools (compact.rs:408 expose_model_visible_tools:false,
  compact.rs:852 tools: Vec::new()) while base instructions still invite tool
  use; DeepSeek serializes the call as text `<｜｜DSML｜｜ calls>…` (closing is
  plain `>`, not `｜｜>`). 42364ce7e was reverted (d51c393bf) because its guard
  tested `｜｜>` and was therefore always false. 33c5df2c3 fixed the guard
  (contains("<｜｜"), ASCII token allowlist, ItemDone fallback), but
  compact_falls_back_when_sampled_summary_contains_tool_markers still fails:
  the ordinary compact path (run_sampling_request) emits the raw delta as an
  AgentMessage from turn.rs:3378 before compact.rs can replace it. Assigned.
- Pre-existing baseline failures on canonical, NOT caused by this work and not
  to be fixed here: compact::tests::ordinary_compact_retries_websocket_once_then_uses_http,
  compact_hidden_http_fallback_failure_retries_http_until_success,
  ordinary_compact_keeps_retrying_http_until_success,
  ordinary_compact_succeeds_when_tool_capture_is_unavailable,
  standalone_compact_emits_unrecoverable_invalid_model_input_once,
  session::tests::compact_task_continues_pending_input_with_regularized_metadata,
  and a stack overflow in compact_trigger_trace_real_context_window_recovery_with_persistence.
- Turn/start ACK cost (dev1, installed evidence, 12/12 samples): handler
  213–454ms, of which plugin/skills reload is 133–318ms; queue_wait ≤19.7ms.
  Root cause: apply_persisted_resume_metadata unconditionally clear_cache()s
  skill_service and plugins_manager (session/mod.rs:1946-1947). Proposed
  "skip clear when config unchanged" REJECTED: cache keys use
  version_for_toml(effective_config()) only, so editing SKILL.md would never
  take effect. mtime-fingerprint variant also rejected after measurement:
  directory mtime does not change on content edit (APFS verified), and a full
  tree re-walk costs 106ms (~/.agents/skills, 742 dirs), so a fingerprint
  would give back most of the gain. Redirected to removing redundant syscalls
  in the loader BFS first.
- 245ms reader text gap remains unattributed: ruled out mpsc backpressure
  (channel await max 24µs) and renderer (10ms级), but existing trace has no
  frame-arrival or reader-poll timestamps to separate provider pacing from
  local scheduling. No change made on speculation.
- Skills loader: the real high-leverage cost was not redundant syscalls
  (dev1 measured only 12–20ms there) but scanning the wrong tree. 684 of 742
  directories under ~/.agents/skills live under a `references/` path and
  contain zero SKILL.md. loader.rs now skips a skill directory's direct
  `references/` child (only when that dir itself has a non-symlink SKILL.md;
  non-skill dirs still recurse). Measured with the real loader (skill-service
  bench, release, 3 runs): cold 748.5→128.4ms, warm 371.2→38.3ms and
  144.2→20.1ms, skills=39 identical. Merged da8d6b49b (7db2357b7).
  skill-service 57P (3 new: prune, non-skill-dir still recurses, symlinked
  SKILL.md does not prune).
- Compact contamination delivered: 0361f90c8 (36de91ed7). Root cause was the
  ordinary sampling path emitting the raw delta as an AgentMessage from
  turn.rs before compact.rs could replace it; fix adds CompactSummaryStreamGuard
  plus display-text replacement gated on assistant_message_display_id being
  present, so non-compact turns are unaffected. compact_falls_back_when_sampled
  _summary_contains_tool_markers passes; the remaining 6 compact failures are
  the pre-existing baseline set recorded above, verified identical on canonical.
- Capsule a01b2a4e installed from 7db2357b7; entrypoint executable and adhoc
  signature verified; app-server running from the new artifact path.
  Post-restart only a recovery turn was observed, so no new turn_start_completed
  sample exists yet; the 133–318ms ACK claim for the skills fix is measured at
  the loader level, not yet re-confirmed end-to-end in the installed app.
- Installed 429 evidence before the retune (logical_request_id=4): ordinals 1→5
  at 22:26:10/12/16/24/38, i.e. 2/4/8/14s waits matching the 2/4/8/16 schedule.
  So retries were already firing; the user still saw 429 because the budget
  ran out after 4 retries (~30s total). Retuned per user instruction to
  10/20/40/80/120s with a 2-minute cap; DEFAULT_REQUEST_MAX_RETRIES raised
  4→5 so the 120s rung is reachable (4 retries would top out at 80s).
  Shared budget also raises 5xx/transport retries; explicit provider overrides
  and ark's 480s cap / 60s floor are unchanged.
- Compact stream guard merged as 9fed07313 (6 commits, +515/−63). Key point:
  the leak was on the ordinary sampling path in turn.rs, not compact.rs, so the
  guard is gated on assistant_message_display_id being present and non-compact
  turns never enter it. 32-byte constant holdback covers per-character,
  single-slash and multi-slash token splits; no "emit then retract" path.
  Verified: compact_summary 11P, falls_back 1P, isolated 2P,
  stream_events_utils 17P.
- Skills references prune merged (da8d6b49b + test-only 799488d84). Real loader:
  ~/.agents/skills 127.22ms → 7.6–11.1ms; skill-set FNV hashes identical across
  all three roots (36/3/51 skills). Only a directory that itself holds a
  non-symlink SKILL.md prunes its direct `references/` child; non-skill dirs and
  symlinked references still recurse. skill-service 58P.
- Capsule 382dfb88 installed from 18c808328; entrypoint executable, adhoc
  signature, app-server running from the new artifact. Post-restart only the
  recovery turn had run, so the new 10s-first backoff has not yet been observed
  against a real 429.

- [First batch and installed recovery failure](pm-progress-archive/2026-11-19-first-batch-and-installed-recovery-failure.md)
- [Allocation/diagnostic preparation](pm-progress-archive/2026-11-19-allocation-and-diagnostic-preparation.md)
- [Index](pm-progress-archive/index.md)

- Installed-log attribution (2026-11-20 late): parsed all 77 persisted
  `thread_read_completed` rows from `~/.morpheus/logs_2.sqlite`. Real
  distribution is far worse than the small sample: handler p50 910ms, 34/77
  over 1s, max 7692ms; auto_resume p50 498ms, p90 3536ms, max 7317ms;
  persisted_history max 487ms; view p50 94ms, p90 442ms, max 701ms.
  `queue_wait_ms` p50 is 0.057ms, so the 2277ms first-read queue was a
  restart artifact, not a general problem.
- Grouped by `projected_resume_applied` (25/75 rows carry the field):
  projected=true auto_resume p50 183ms / max 416ms; projected=false p50
  1855ms / max 7317ms. Same 66MB thread 01a1f83b: projected reads 141/160ms,
  non-projected read 7281ms. The >1s class is the cold full-restore fallback.
- dev3 lock hypothesis was disproven by timeline: the turn/start on that
  thread finished at ts=1795170250 while the slow read's auto_resume window
  was ts≈1795170296–1795170304; queue_wait 0.015ms. dev2 later measured the
  projected-path lock wait directly, so both findings are compatible.
- Root cause of the reconcile loop (PM, verified in state DB + rollout):
  `01a1f83b` state has model=DeepSeek-V4.1-Flash while run_config.model=
  deepseek-flash. In the rollout, run_config appears once and is *older* than
  the last turn_context (32 turn_contexts, 1 run_config; run_config before the
  final turn_context). The user switched provider deepseek→traex, and only
  turn_context records later turns. `reconcile_thread_metadata_with_run_config`
  treats run_config as sole truth, so every read marks reconciled=true,
  Declined on the projected path (→ 66MB full restore), and would write the
  stale value back on the cold path. Of 6 rollouts that contain a run_config,
  5 have turn_context last — i.e. stale run_config is the common case, not an
  edge case. 394/400 scanned rollouts have no run_config at all.
- dev2 measured auto_resume internals with production-scale fixtures: on the
  projected path the read's own work is only 3.4–4.1ms; the other 169–183ms is
  `settings_update_lock` wait. The lock is held by `user_input_or_turn_inner`
  across `new_turn_with_sub_id_locked` → `new_turn_from_configuration` →
  `skills_for_config`, a cold build of 171–198ms. Deleting all references/
  dirs drops `build_implicit_skill_path_indexes` 120–139ms → 2.8–3.1ms and
  hold time to 31–59ms, closing the causal chain. Scale alone is not the
  cause: 600K skills + 31M plugins with no concurrency still reads in ~7ms.
  `apply_persisted_resume_metadata` clearing caches every time re-pays this.
- dev3 measured view: `to_vec()` is only 19.5–33.3ms (6–11%), turns projection
  is 0.1–0.8ms net (earlier 58ms was a wrong-input artifact), context_usage
  rebuild is 27.9–34.0ms. The 679ms outlier is mostly state-lock wait inside
  `live_thread_snapshot()` plus `active_in_progress_turn_snapshot()` cloning a
  whole in-progress turn when callers only need `.is_some()`.
- Verified `has_active_turn()` is exactly equivalent to
  `active_in_progress_turn_snapshot().is_some()`: snapshot returns Some
  whenever current_turn exists, and None otherwise.
- Disk: free space hit 6GB after three parallel cargo runs. Removed canonical
  `target/debug/incremental` (15G, regenerable); free is back to 19GB.
- Cargo sharing was silently broken and is now fixed. `cargo` is the
  huacnlee/cargo fork (0.102.0-9), which keys one shared build directory per
  project at `~/.cargo/targets/<name>-<hash>/` (hash from origin remote or the
  main `.git`), puts binaries in `./target` as links, shares registry deps in
  `~/.cargo/targets/shared-deps/`, and deliberately ignores `--target-dir`,
  `CARGO_TARGET_DIR`, `build.target-dir` and `build.build-dir`.
  The defect: `~/.cargo/targets/source_workspace-50c3ce8f` had been replaced by
  a symlink to canonical `./target`, so the fork could not create its own
  directory. Evidence: dev-3's rlibs were independent inodes (links=1) absent
  from `~/.cargo/targets`; dev checkouts used the stock layout (`deps/`,
  `incremental/`, `build/`) with no `.out/`; canonical `.out` held 1188
  dangling links pointing back into itself; building codex-arg0 in dev-3 took
  33s and recompiled 5 workspace crates.
  Fix: removed the symlink, removed the three dev `codex-rs/target` trees and
  canonical `./target` (all stale stock-layout output, 66G), then rebuilt.
  After: `~/.cargo/targets/source_workspace-50c3ce8f` is a real directory with
  the fork layout; the three dev checkouts keep only ~4K–836K of binary links;
  first build 33s, second worktree 6.1s, repeat 1.4–2.3s. Disk 92G → 148G.
  Note: the fork serializes builds that share a project directory, so
  parallel worktrees now queue on the same build lock instead of duplicating.

- Merged three thread/read slices and shipped Capsule b85414a9 from 871a50672:
  - d211de2f9 (A): loaded reads use a narrow `read_restart_history_items`
    scan (envelope + payload pre-filter, order-preserving) instead of parsing
    the whole rollout. Non-local stores keep the `Unsupported` default and fall
    back, so only the live branch changes.
  - 7f3b69457: `ContextManager::record_items` split into pure `prepare_items`
    plus lock-only `record_prepared`; lock-internal work for 66KB items drops
    118.5–140.3ms → 0.04–0.15ms with identical output (oracle tests).
  - 17183bb27 (B): reconcile no longer treats the run config as sole model
    truth. Cold restores use the last model fact in file order; projected reads
    use the live `ThreadConfigSnapshot` and write nothing when they agree, so
    steady-state reads stop touching the DB. Root cause confirmed on
    01a1f83b: run_config (deepseek-flash) predates 32 turn_contexts
    (DeepSeek-V4.1-Flash), so every read "repaired" the correct model back to
    the stale one and the projected path declined into a full 66MB restore.
    Rollback is a plain revert; the projected path returns to declining.
- Installed evidence after the restart: `persisted_history_ms` went from
  p50 169ms / max 488ms (n=57 before) to 27.1ms on the first post-restart read.
  That first read was `projected_resume_applied=false` (cold fallback), so the
  reconcile fix itself is not yet proven installed — need projected-path
  samples on a large thread before claiming it.
- Test state after merge: rollout recorder 40P, thread-store read_thread 32P,
  context-manager history 92P, app-server thread_processor_behavior_tests 101P
  (needs RUST_MIN_STACK=32MB; the default-stack overflow is pre-existing), and
  the new end-to-end thread_read model-fact test 1P.
- Installed proof for the reconcile fix (Capsule b85414a9, sourceCommit 871a50672):
  drove `thread/read` against the live 105MB thread 01a1f87f through the new
  app-server binary with `RUST_LOG=app_server.performance=info`. Steady-state
  reads now report `projected_resume_applied=true` with handler 184–187ms,
  auto_resume 113–116ms, view 39ms, persisted_history 29ms, and
  `model=DeepSeek-V4.1-Flash` / `provider=traex`. Before the fix this same
  shape declined into a full restore; the reconcile comparison against a stale
  run config was what triggered it.
  The archived thread 01a1f83b still holds model=DeepSeek-V4.1-Flash against
  run_config.model=deepseek-flash and was NOT rewritten by the read, which is
  the intended steady-state behaviour (no DB write when live config agrees).
- persisted_history_ms: p50 169ms / p90 407ms / max 488ms over the 57 samples
  before the change, vs 27–29ms on every post-change sample (1 from the real
  desktop session, 3 from the driven probe).

## Active queue — 2026-11-21

Three parallel owner tranches from canonical `cfd2dc3fe`; dev1 and dev3 were
fast-forwarded to it, dev2 stays on its own WIP base `1fcaa2dd9`.

- dev2 (in review loop): the settings-snapshot rework (10 files, +661/−29,
  diff sha256 ef11273a…, HEAD 1fcaa2dd9) is a two-counter design —
  `settings_revision` is bumped inside the same `state.lock()` critical section
  as the config assignment, `settings_commit_revision` is published after the
  in-lock side effects, and `settings_snapshot_is_current` requires both to
  agree. The fixed reviewer's previous verdict was against the older +583/−29
  tree and is superseded: I ran all five contention tests with a watchdog and
  each really passes (`session::tests::<name>`, not
  `session::tests::runtime_features::<name>` — `tests.rs` uses `include!`), so
  his blockers 1–3 do not hold on the current tree. Real defect found instead:
  `events_history.rs:3284` (`replace_compacted_history_with_context_fact`)
  bumps only the assignment revision and never the commit revision, so after any
  compact `settings_commit_revision < settings_revision` forever and every
  later turn build runs two wasted unlocked builds plus the locked fallback.
  `mod.rs:2129` and `mod.rs:2325` ptr_eq-miss branches can leave the same stuck
  state. Sent back for an in-place fix plus a test asserting a post-compact turn
  hits the first unlocked attempt.
- dev1 (task C): the turn/start projected path still calls
  `merge_persisted_resume_metadata_from_history` and returns `Ok(false)` on a
  reconcile, so a loaded thread with a stale run_config falls back to a full
  66MB-class re-read. thread/read already fixed this via
  `merge_persisted_resume_metadata_from_live_config`; dev1 reuses it, hoisting
  the live config snapshot ahead of the reconcile, keeping the `ThreadNotFound`
  decline and the cold path unchanged.
- dev3: view-stage attribution for loaded `thread/read` (view p50 94ms / p90
  442ms / max 701ms). Measure first: state-lock wait vs clone in
  `live_thread_snapshot`, repeated `active_in_progress_turn_snapshot` clones
  (`has_active_in_progress_turn` already exists), and the lock-held
  `build_thread_context_usage` in `send_thread_context_usage_event`. Target is
  ≥15% repeatable view reduction with byte-identical read responses; report
  anything judged not worth changing.
- Disk 107GiB free; shared cargo fork target, serial builds.

### dev2 merged: settings commit fencing (2026-11-21)

`5902cf667` (reviewed diff sha256 acdcd814…, 10 files +1073/−53) merged as
`cf82c976c`. Turn start now applies settings under `settings_update_lock` and
builds the per-turn snapshot outside it, with a two-counter fence:
`settings_revision` bumps inside the same `state.lock()` critical section as the
config assignment, `settings_commit_revision` publishes after the in-lock side
effects, and `settings_snapshot_is_current` requires assignment unchanged,
commit == assignment, and commit unchanged. Conflicts retry unlocked twice,
then fall back to building under the lock.

- Every `session_configuration` writer joined the protocol: compact and rollout
  reconstruction take `settings_update_lock` at entry before
  `state.lock()`; the three `Arc::ptr_eq` miss branches publish a commit so no
  path is left permanently "assigned but uncommitted"; `thread_name` no longer
  bumps (presentation-only).
- MCP policy sync left the shared build path so a discarded unlocked attempt
  cannot rewrite shared MCP approval state; it now runs only on the published
  build, the locked fallback, and `new_default_turn_with_sub_id`
  (compact/rollback/goal/prewarm/tasks).
- `load_agent_role_for_next_turn` registers root agent metadata before writing
  fields, so a registration failure no longer leaves "config changed, revision
  unchanged".
- Owner-measured on the production-scale fixture: `apply_persisted_resume_metadata`
  lock wait 169–183ms → 0.0012–0.0018ms.
- Merge conflict in `state/session.rs` was structural only (canonical had
  `record_prepared`, branch still `record_items`); resolved keeping canonical
  history API plus the two-counter methods. Re-verified on the merged tree:
  8/8 targeted tests pass, `cargo build -p app-server --bin app-server` ok,
  `thread-service` build ok.
- Known residual (accepted, non-blocking): between the currency check and the
  MCP sync on the unlocked path there are two awaits, so a concurrent settings
  update can complete and be briefly overwritten by the older snapshot's MCP
  policy. The turn itself is self-consistent and the next build corrects it.
  Repeated contention still falls back to a full locked build.
- `r301-reviewed-products-for-baseline` stash was found dropped from the shared
  stash stack; owner located commit e3f94acb and restored it with
  `git stash store`. Verified: stash@{0} hash matches, 4 worktrees unpolluted.

### dev1 merged: turn/start projected reconcile (2026-11-21)

`62130237a` (3 files +297/−10, diff sha256 78b02a50…) merged as `704e4a46a`.
The turn/start projected path no longer declines into a full rollout restore
when the stored run config is older than the last `turn_context`: it reads the
live `ThreadConfigSnapshot` once (only on the projected path, only when
persisted metadata exists) and reuses `merge_persisted_resume_metadata_from_live_config`.
`ThreadNotFound` during that read returns `Ok(false)` so the caller falls back
to the full read; every other error still surfaces. The cold path keeps
`_from_history` byte-identical. No new schema or persisted state.

- Test now asserts the real path: `turn_ack_test_budget` + `TURN_ACK_EVENTS`
  pin `turn_path == "loaded_projected"`, and the owner verified bidirectionally
  that reverting to the decline branch fails with `left: loaded_full`.
- Regression coverage kept: unloaded thread still declines, an explicit caller
  model is not overridden, and `reconciled == true` still writes back.
- Verified on the merged canonical tree: the path test, the two
  `projected_resume_*` classifier tests, and the explicit-model test all pass.
- Bounded A/B on a real 69MB / 4160-item archive (release, parse only):
  full `load_rollout_snapshot` 155–168ms vs head-only
  `load_loaded_resume_snapshot` 61–62ms. Not an installed end-to-end claim.
- Accepted non-blocking risks: a DB write can still happen before the owner
  recheck (corrected by the next full path); `reasoning_effort: Some→None`
  does not converge and the projected path no longer rewrites the DB
  `run_config` column — both are pre-existing cross-layer gaps.

### dev3 merged: context-usage serialization without allocation (2026-11-21)

`e4cf46d51` (2 files +107/−3) merged as `f02d0b78b`. Attribution on a real
310MB / 2598-line / 532-ResponseItem archive (release, idle loopback, zero
provider requests) overturned the original hypothesis: `live_thread_snapshot`
is only 2.0–2.1ms with ~0.0003ms state-lock wait, and
`active_in_progress_turn_snapshot` is no longer on the view path at all
(`e9d2a4ed9` switched it to `has_active_in_progress_turn()`).

The real view-stage split (p50 ≈134.5ms): `to_vec()` deep clone 44.7–64.8ms,
`usage_snapshot` 52.0–56.4ms, turn projection 33.8–78.5ms. Inside usage, the
lock wait is microseconds and `projected_model_input_items` is 0.01–0.02ms —
essentially all of it was `serde_json::to_string` on every item purely to
measure its byte length (15.9MB serialized per read).

- Fix: `estimate_response_item_model_visible_bytes` now counts with
  `serde_json::to_writer` into a counting sink (`serialized_json_len`); the
  error path still returns 0 and reasoning/image adjustments are untouched.
- Equivalence test covers 10 real shapes (escapes/unicode, image data URL,
  Reasoning+encrypted, long tool output, ContentItems with Original image,
  CustomToolCallOutput, FunctionCall, Compaction, Other).
- Idle three-way interleaved A/B (3 reads per arm per round): warm view p50
  143.8 → 124.1ms (**−13.7%**), handler p50 491.6 → 447.9ms (−8.9%). Per-round
  −15.5% / −11.5% / −12.3%. **The 15% target was not met** and was reported as
  such; the residual is the `to_vec()` deep clone.
- Response equality: identical leaf-for-leaf within one binary (cold vs warm);
  across A/B only the per-process random `sessionId`/`runtimeSessionId` and
  `updatedAt` differ.
- Verified on the merged tree: `cargo test -p codex-context-manager history::`
  93 passed. Full crate: 141 passed / 1 failed (`builds_permissions_from_profile`,
  macOS `/private/tmp` vs `/tmp`, reproduces on baseline).
- Next candidate (explicitly out of this tranche): `DisplayRolloutItems` Arc
  snapshot, which requires changing the `thread-service-api` field type.
  dev3 pre-grepped `live_thread_display_snapshot` consumers for the future
  brief (re-verify each at brief time): `bespoke_event_handling.rs:922`,
  `thread_processor/start.rs:1287`, `listing.rs:1007 / 1161 / 1202`,
  `thread_lifecycle.rs:1461`, and the `mcp_refresh.rs` test double. Note that
  `listing.rs:1161 / 1202` are the thread/turns/list history loads: they share
  the snapshot type but do not go through the view path.

### Capsule 04e2f045 installed (2026-11-21)

Full Capsule built from canonical `f02d0b78b` and installed as release
`sha256:04e2f0456eddc652d46dd31c951d2733d960040628cf205c8271acea606c1f6f`
(activation `capsule-1795209851100-9a787f6986a3ac8b`, previous `b85414a9`).
Verified: entrypoint executable, adhoc signature on the outer app, app-server
and computer-use helper both signed, `capsule.json` schemaVersion 2 with the
expected releaseId and sourceCommit.

Installed acceptance: control revision 549284, `externalCurrent` == `selected`
== direct child `04e2f045`, app-server running from the new artifact path.
First post-restart reads show `projected_resume_applied=true` with
handler 162.4ms / auto_resume 123.8ms / view 23.0ms / persisted_history 13.3ms
(queue 1594.9ms during startup recovery, the known restart artifact), plus one
`cold_full` 1617.6ms. No new errors beyond the pre-existing REA MCP schema
warnings and analytics-context drops.

Housekeeping: `debug/incremental` (24G, regenerable) was removed when free space
hit 49GiB; free space went 49GiB → 71GiB before the Capsule build and 69GiB
before the build finished. Release artifacts and the previous Capsule were kept.

### Backlog candidates confirmed by owners (2026-11-21)

- `run_config` column split (dev1): the projected path should be able to write
  only the `run_config` column without deriving model/provider/effort. Today the
  store's run_config patch overwrites all three columns, which is why the
  projected path no longer repairs the DB `run_config`. dev1 will first confirm
  the store patch semantics before changing anything; no cross-layer schema
  expansion.
- `to_vec` / Arc COW (dev3): see the consumer list above.
- MCP policy window (dev2): two awaits between the currency check and the MCP
  sync can let a concurrent settings commit be briefly overwritten by the older
  snapshot's policy. Self-corrects on the next build; handle together with any
  MCP-policy tranche.

Measurement discipline now required for end-to-end numbers: state whether
cargo/rustc was running during the sample, or wait for quiescence. Rounds where
the build itself was the load source must say so explicitly.

### Round 2 dispatch (2026-11-21, from installed 04e2f045 evidence)

Re-parsed the installed log DB after the restart. The picture changed from the
pre-fix baseline:

- `thread/read` projected=true (n=11): handler p50 423ms, view p50 120ms,
  auto_resume p50 164ms, persisted_history p50 49ms.
- projected=false rows are all from 2026-11-20 and older (latest 18:27), i.e.
  **no new full-restore declines** after the reconcile + projected fixes.
- `turn/start` is 100% `loaded_projected` (n=12): handler p50 368ms, p90 414ms,
  max 454ms; queue_wait p50 0ms, max 20ms.

So the remaining user-facing cost on send is our own handler time, not
queueing — and that handler has no sub-phase instrumentation at all. Three
tranches dispatched from canonical `c0d3185e7` (all three checkouts
fast-forwarded to it first):

1. dev1 — instrument turn/start sub-phases (opt-in, off by default): lock wait,
   `SessionConfiguration::apply` clone+plan, `resolve_turn_environments`,
   contributors/shell/proxy/MCP side effects, commit bump,
   `build_fresh_per_turn_config`, `get_model_info`, `list_models`, plugin agent
   roles, skill roots, `skills_for_config`, `build_hooks_for_config`,
   `make_turn_context`, git enrichment, spawn_task→return. Then fix the largest
   item (target ≥20%). Must not weaken the assignment/commit fence, must not
   reintroduce MCP sync into discarded builds, must not add a config-hash cache
   (APFS directory mtime does not track SKILL.md content).
2. dev2 — `run_config` column split: `ThreadMetadataPatch.run_config` currently
   overwrites model/provider/effort (`update_thread_metadata.rs:305-320`), which
   is exactly why `persist_reconciled_thread_run_config` gives up and repairs
   only the model columns, leaving the DB `run_config` stale forever. Needs an
   explicit "don't derive" mode with default behavior unchanged, plus a
   documented precedence rule when a patch carries both run_config and model.
3. dev3 — `to_vec()` Arc COW: the deep clone is 44.7–64.8ms of a ~134ms view.
   Root cause is `project_legacy_init_context(&mut [RolloutItem])` needing
   mutation. Mandated first step: measure how many TurnContexts actually need
   the legacy upgrade on a real archive; if it is ~0, Arc + `make_mut` gives
   zero-copy on the common path. If most items need upgrading, stop and report
   instead of shipping a no-op.

All three briefs require an explicit statement of whether cargo/rustc was
running during any end-to-end measurement.

### dev3 correction: the to_vec root cause is not legacy compat (2026-11-21)

My brief claimed `project_legacy_init_context(&mut [RolloutItem])` was why the
deep clone exists. dev3 measured it and I was wrong: on 40 largest archives,
818 TurnContexts needed legacy upgrades in only 8 cases (0.98%), all from two
October sessions; recent archives need zero. **Do not treat legacy compat as
an optimization target again.**

The real reason the clone cannot simply be borrowed is different: the
projection consumers (`compact_display_projection_owned_rollout_items`) do
`retain`/`retain_mut`/in-place folding and need an owned Vec, and
`DisplayRolloutItems` stores `Vec<Group>` (Items / ResumedPrefix /
Checkpoint{compacted, suffix}) that must be flattened before it can cross the
`thread-service-api` boundary as a contiguous slice.

dev3 then measured the thing that actually matters — lock hold time, not total
time:

| read | lock wait | lock held | of which `to_vec` | share of view |
|---|---:|---:|---:|---:|
| 1 | 0.0002ms | 70.6ms | 70.6ms | 35.4% |
| 2 | 0.0002ms | 55.0ms | 55.0ms | 41.4% |
| 3 | 0.0003ms | 44.0ms | 44.0ms | 36.2% |

Lock hold time is 100% `to_vec`, and it blocks `append_display_rollout_items`.
During one read the append count is p50=2 / p90=3 / max=7, so the naive
`Arc::make_mut` fix would be a net loss: each collided append pays 59–70ms
(1 flat group) or 40ms (3 groups), i.e. 120–140ms of write latency versus the
44–70ms blocked today. **Rejected on measurement, not on taste.**

Also measured: `RolloutItem` is a 736-byte enum, so move-flattening 3 groups
costs 0.10–0.13ms versus 127.9ms for a deep clone — three orders of magnitude,
because move only memcpys the struct and never touches the 310MB of heap
payload.

Design page: `~/.morpheus/analysis-artifacts/dev3-thread-read-view-cost-20261121/DESIGN-d-prime.md`.
Chosen shape is `Vec<Arc<RolloutItem>>` payload sharing (≈62KB pointer table,
no second 310MB copy), with identical snapshot semantics (built inside the same
lock, so a read still sees the tail at lock acquisition).

Rulings: (a) `Group::Checkpoint` materializes as it does today rather than
changing `protocol`'s `replacement_history` — protocol is a cross-client
contract; (b) the 0.02–0.05ms pointer-table estimate must be measured before
implementation, abort if >1ms; (c) scheduled **after** dev1's turn/start work,
since 368ms of send latency outranks 44–70ms of view.

dev3 measured the pointer-table build and it passed the gate by a wide margin:
no-checkpoint shape median **0.0040ms** (max 0.0080), one-checkpoint shape
median **0.6466ms** (max 2.2915 on the first allocation) versus **65.42ms** for
today's deep clone. Because only `replacement_history` materializes, a
checkpoint thread does not degrade to today's cost — my "checkpoint falls back
to today's cost" assumption was conservative and wrong.

Since dev3's files (`display_history.rs`, `thread-service-api`,
`thread-history`, `bespoke_event_handling`, `thread_processor/start.rs`,
`listing.rs`, `thread_lifecycle.rs`, `mcp_refresh.rs`) do not overlap dev1's
(`turn_processor.rs`) or dev2's (`thread_processor.rs`, `thread-store*`,
`state/`), the "wait for dev1" scheduling decision was reversed and the
implementation is running in parallel.

### Baseline flake found while triaging (2026-11-21)

`thread-service` `agent::control::tests::root_external_followup_resolves_target_within_sender_scope`
is **flaky on canonical** `c0d3185e7`, not caused by any in-flight branch.
Measured across three batches (6 + 4 + 10 runs): 4/6 pass, 1/4 pass, 6/10 pass —
roughly a third to two thirds of runs hang. A `sample` of a hung run shows the
test parked on a tokio current-thread runtime `park` waiting for a wakeup that
never arrives. My first single run passed, and I briefly told dev2 it was a
regression — corrected after sampling. Worth a separate slice: if the flake
reflects product behavior, external followup resolution can occasionally drop a
wakeup, which would affect inter-agent delivery. Not blocking the current
tranches.

Also note for merge planning: dev3's `thread_processor.rs` touch is a single
re-export at line 28 while dev2 edits the `merge_persisted_resume_metadata_from_live_config`
and `persist_reconciled_thread_run_config` bodies (570–870); dev2 touches
`request_processors.rs:424` and dev3 touches `:671`. Hunk ranges are disjoint,
so both branches should merge without manual conflict resolution — verify with
an actual merge rather than assuming.

### dev3 merged: pointer-table display snapshots (2026-11-21)

`49ac384c5` (14 files +762/−96) merged as `bbadbe10f` with no conflicts.

- `DisplayRolloutItems` now stores `Arc<RolloutItem>`; `snapshot()` copies only
  the pointer table. Checkpoint groups materialize `replacement_history`
  virtually as before — `protocol` was not changed.
- `LiveThreadDisplaySnapshot.items` is `Vec<Arc<RolloutItem>>`; consumers that
  need owned data call `materialize_display_items` explicitly.
- Two read-only probes (`legacy_init_context_needs_upgrade`,
  `display_projection_requires_owned_rewrite`) let the view take a borrowed
  projection (`build_turns_from_rollout_item_refs`) whenever no in-place rewrite
  is needed; 8 differential tests pin the borrowed and owned paths to the same
  output.
- Measured on the real 310MB / 2598-line archive (release, idle loopback, 3×3
  interleaved, zero cargo/rustc/app-server during sampling):
  **view p50 124.9 → 48.5ms (−61.3%)**, handler p50 451.9 → 388.1ms (−14.1%).
  Target was ≤85ms, so this overshot.
- Response equivalence: zero leaf differences across arms apart from
  `sessionId`/`runtimeSessionId`/`updatedAt`; same-binary cold vs warm also 0.
- Verified on merged canonical: `display_history` 16P,
  `thread_read_activity_projection` 59P, `bespoke_event_handling` 39P,
  `app-server --bin` build ok.
- Known limits: the `external_live_threads` path in `thread/manager.rs` still
  deep-clones (unchanged behavior, no gain) and is a legitimate `thread/read`
  route — separate slice if external threads are common. Per-item Arc means
  2598 small allocations; RSS impact not measured.

### dev2 merged: run_config column-only repair (2026-11-21)

`c66704f71` (12 files +1338/−36) merged as `6bb174111`. The store now has
`RunConfigPatchMode { DeriveModelColumns (default), RunConfigColumnOnly }` on
`ThreadMetadataPatch`, so a patch can write `run_config` without overwriting
model/provider/effort. Default mode is field-for-field identical to the old
`if let ... else` behavior.

Scope grew beyond the original 7 files, and the growth is justified: without
it the repair is undone by rollout re-extraction. `prefer_existing_reconciled_run_config`
(`state-api/src/thread_metadata.rs`, called from `rollout/src/metadata.rs` and
`state_db.rs`) keeps a reconciled run config when re-extracting an older
rollout, and `state/src/runtime/threads.rs` gained the column-only write path.

Verified on merged canonical: `thread-store` `update_thread_metadata` 38P/1
ignored, `thread-store-api` 16P, `state --lib threads` 55P. `app-server --lib
thread_processor` gives 240P/2F — both failures
(`cold_list_projection_emits_only_semantic_lifecycle_statuses`,
`runtime_restart_outcome_allows_new_terminal_and_runtime_facts`) reproduce
identically on a clean worktree at baseline `4f3500319` (230P/2F), so they are
pre-existing and not caused by this change.

### Disk pressure recurs under parallel builds (2026-11-21)

Free space hit **16GiB** mid-round with three owners building concurrently.
Cause: the fork-cargo layout keeps one `debug/build/<crate>/<hash>` directory per
compilation hash — `app-server` alone had 93 directories / 27G. Reclaimed by
deleting `debug/incremental` (18G) and pruning each large crate's build
directories down to the newest 7 (≈28G), restoring 57–73GiB.

Operational rule going forward: check `df` before building, stay serial, and
prune `debug/build/<crate>` to the newest handful of hashes rather than assuming
incremental is the only growth. Owners were told to report if free space drops
below 40GiB instead of starting a build.
