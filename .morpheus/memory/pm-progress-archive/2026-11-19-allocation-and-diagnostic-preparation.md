# PM Progress Snapshot — allocation and diagnostic preparation

## Active — 2026-11-19

Goal remains active: solve actual CPU, GiB memory retention and sustained-output
differences while preserving skills, plugins, tools and recovery. Local benchmarks,
diagnostics, commits and installation integrity do not establish completion.

### Installed and observed

- Canonical: `050e1eb6561a68584b422bd9360f1a3844c2602d` (diagnostic capability
  merged ff, not installed). Installed source: `1ed16368731cfc3294eb607ae08f9318f69f0af6`;
  new release `dd08f4fb17d16376d41519ea24e0dd9e61a336840dd58793b488cd4e8ce16670`.
  Capsule32180 exit0/release6m29; PM independently verified288entries,
  release/source/deep-strict signature. Binary SHA1ec2914e4bc2f3ec5caea654484ffa97e44537a437ab7fad47497a71ad9a3c09;
  UUID33D80CBC-77B9-3753-8AAE-A6E9FE933D84. Real binary+dSYM copy sealed,
  4files1198384734B/export SHAb21ffdba… in
  `ephemeral-root-delivery-1ed163-20261119/symbols/33D80CBC-77B9-3753-8AAE-A6E9FE933D84`.
  Sole restart aborted, but fresh control/process confirmed activation; do not retry.
  Control549179/SHA09642759…; Launcher34086→payload5353/start08:41:28/
  startIdentity1795048888162066. Rollback b25/source10a.
  owner2 core actual112checks/28helpers exit0, receipt SHA5adc59ca7769aa7d64197d35940478a558bea56a315a62a1ba8d13a8f4dc037a,
  fixed actual review PASS, CORE-ACTUAL SHA42db86f4…; scope consumed, no rerun.
  Thirteen codesign stderr records independently accepted as diagnostics;
  no claim of empty stderr. Overall/symbol/fullDWARF UNKNOWN_NOT_RUN.
  New schema7file raw export frozen/export SHA570688c9…; e9fd aggregate unchanged.
  M-only startup gates passed then warning caused overallFAIL/0turn/no metrics;
  consumed diagnostic scopes are [archived](pm-progress-archive/2026-11-19-warning-diagnosis.md).
  Limited archive sole actual15checks/3helpers exit0/limitedPASS,
  receipt2374dacd…; fixed actual review PASS (small receipt/source only,
  no repeat field verification). Scope consumed; fullDWARF/source/inline/range
  UNKNOWN_NOT_RUN, top overall UNKNOWN. No extra process-group cleanup claim.
  Typed-context discarded-clone guard and fe6 prewarm abort/join remain installed.
  Superseded b25 bindings are [archived](pm-progress-archive/2026-11-19-space-recovery.md).
- Installed OS window: +5.95 CPU seconds over about5.017 wall seconds, ending
  RSS2307440KiB≈2.20GiB, unchanged control/PID/parent/start. Uncontrolled workload,
  no causal before/after benefit. Main problems remain.
- Current vmmap bound to b25: OBSERVED2029ms, identity before/after, complete/no
  timeout/truncation/cleanup issue. Current allocations13042830, allocated2.2G,
  dirty+swap fragmentation1.1G/35%, footprint4.4G/peak5.2G. Empty LARGE resident1.1G
  is not additive to fragmentation. Cannot distinguish long-lived retainers from
  transient live parsing allocations or attribute them to JSON/Rust owners.
  Receipt1111af8c…/RESULT822050ca… actual fixed PASS; no repeat capture.
- Delivery/evidence root:
  `/Users/bytedance/.morpheus/analysis-artifacts/typed-legacy-clone-delivery-20261119/`.
  Detailed runtime numbers:
  `vmmap-b25-preparation-dev3-20261119/RESULT.md`.

### Current owner queue

- `/self/owner_dev`, fixed dev1, safely ff-synced1ed163 with original dirty/untracked
  preserved. Writer candidate closed NO_MERGE: actual-result fixed review
  independently recomputed72batches/all gates. large -61.62%, near -20.88%,
  small improved, but over +46.392306% violates original≤10% control gate.
  All semantic/IO/retention/stability gates passed; no reruns or retuned gates.
  rollout11/11, metadata1/1, Session2/2, recovery13/13 passed before rejection.
  Candidate patch/source/binary/raw sealed; exact restoration fixed PASS:
  20 tracked files equal base10a, two new files absent, original work preserved.
  No product commit/build/install. OVER-CAP-AUDIT fixed PASS/NO_ACTION:
  rejected admission adds disposable full planner + request/fact clones while
  retaining32 reads; this does not quantify the47.46ms regression by hotspot.
  Evidence `writer-authority-implementation-20261119/RESULT.md`,
  restoration-proof.json, rejected-writer.patch SHA53edcdb3…, sealed-after-binary.
  Independent stage-local audit fixed PASS/NO_ACTION: combined recovery already
  reused on canonical, rejected candidate's disposable planner is absent.
  Budget hints cannot skip required recovery. DESIGN-AUDIT SHAc2a1ee38…/
  FF-PROOF.json in `writer-stage-local-design-1ed163-20261119/`.
  Retention proposal fixed PASSdb068638…: display/checkpoints, modelhistory/ref,
  unreceived native event queue; actual bytes/backlog/GiB attribution UNKNOWN.
  New independent natural schema1 numeric clue collector preparation authorized:
  bounded read-only/no raw IDs/body/history output/forced snapshot/turn/rearm.
  PM permits DB-internal body/ID parsing/filtering with numeric-only SQL projection
  (no raw Python projection), explicit current PID/start/lifetime window + unique
  logger prefix correlation, not externally verified UUID provenance.
  Fixed review/syntheticmock toREADY only; no DB actual/profiling/Cargo/optimization.
  Collector428b0729…/33mocks/readiness fixed PASS. PM root owner digest matched;
  unique actual exit0, receipt640d96bd… UNKNOWN_IN_FIXED_WINDOW/32candidates/
  qualifying0/selected0/samples0. No rerun/expand/rearm; no “no retention” claim.
  Numeric actual small receipt/source fixed review PASS, ACTUAL-RESULT
  SHAffccbbe1b8b9582e6c283c3f0e98a83ed62bddf9184c3652f5a60f65912801dc.
  Ops work now priority:
  hardlink explicitly violates Capsule nlink1 and is NO_ACTION; independent
  APFS COW helper frozen source整体+ABI fixed PASS (helper d97589d…).
  Unique puremock command63806d exit0/12tests PASS (0.007s).
  Scratch final411aaf1c… fixed source PASS; unique command9ea91b consumed STOP,
  exit1/0.0429s (owner-transcribed exit), stdout0abe9711… only Stop/error_type,
  stderr empty. Fixed actual review PASS; SCRATCH-ACTUAL ec9f8b12….
  No stage/errno, primitive attribution/nativeABI/metadata/swap PASS unsupported.
  Current preparation NO_ACTION/helper not executableREADY; not permanent APFS
  infeasibility. No retry/fallback/runtime guard/hash/clone/replacement.
  New lightweight source-only audit authorized: static Stop guard families and
  exact historical incoming reference/producer/GC/reproducibility cleanup proposal;
  no inventory/largehash/deletion. Resource work paused during sole Pair window.
  SOURCE-AUDIT78b2cdcb… fixed PASS: source/control-flow inference narrows Stop
  to ACL extraction/serialization guard family only; FD/branch/errno unknown.
  COW implementation stopped. Window ended; owner authorized to prepare reviewed
  read-only finite preflight of few exact historical incoming roots: metadata,
  small manifest/control/references/producer/open handles/retained binary-symbol
  evidence. Unproven non-unique roots HOLD. No Framework body/largehash/deletion;
  actual small receipt fixed review precedes PM finite deletion decision.
  Finite preflight source review pending ff644869…: first3 exact roots only,
  aggregate≤2048 metadata entries/depth20/same-device, retained artifacts shallow
  ≤16, bounded3s lsof/control/small manifests/importstate. SourcePASS permits
  unique read-only actual+review; no deletion. If only byte equality missing,
  report finite candidate/retained path+size for separate bounded hash decision,
  not permanent HOLD by policy. Producer exclusivity residual must stay explicit.
  Preflight review found output cap checked only after capture_output plus
  independent lsof+D traversal; owner correcting to live bounded output/deadline,
  separate traversal limits and HOLD on timeout/overflow before source PASS.
  Runner now frozena346d3a3…/PREREG synced, final byte review pending:
  existing state.lock nonblocking,20s whole batch, per-lsof3s/live64KiB+4KiB
  caps/owned-child0.5s reap, no swallowed deadline.
  Unique preflight e25b7e exit0, receiptc95bac40…/all3 HOLD: unique-or-unproven
  appservers/launch/CodeResources, ps bytecap/lsof counters inconclusive.
  Separate targetedcheck512eb2 exit0/receipt4cb8eeef… fixed actual PASS:
  lsof exit1/no file records, ps still capped UNKNOWN. No deletion certificate.
  PM chose preserve unmatched materials by future same-FS rename, but incoming
  hash/move/delete now paused in favor of larger temp cleanup; none executed.
  User urgent disk request: fresh≈2GB, no builds; PM found Chrome sign-clone
  logical38.6GiB and Go temp archives≈10.3GiB. User explicitly ordered Chrome
  direct deletion; PM45454 exit0, exactroot dev16777233/ino254900106 removed,
  free2257342464→3830571008B (physical gain only1.57GB).
  Receipt `chrome-sign-clone-cleanup-20261119/receipt.json`; no kill/restart.
  dev3 owns fresh exact2 Go temp cleanup (1316590352/151280002) after fixed
  source review/fresh guards, autonomous actual+review. Third1469271646 HOLD:
  domain.test may be unique, source missing. No incoming/Chrome further actions.
  Exact2 Go cleanup fixed source/manifest PASS, unique actual exit0:
  5555 generated files+2707 build dirs removed,2roots empty/devino preserved,
  thirdroot/domain.test untouched,stderr0/ownedgroupclean. Real free
  3765768192→14747566080B (+10.98GB), receipt df1cdfdb…/boundedb8c191be…/
  stdout697252df… in go-build-temp-exact2-dev3-20261119. Fixed actual review
  PASS; original H2 workflow resumed under fresh guards. Capacity blocker removed.
- `/self/owner_dev_3`, fixed dev3, safely ff-synced1ed163 from clean10a;
  old83d67 WIP remains on its existing branch. H2 immutable tool inventory sharing.
  Six production files/three crates approved, no writer semantic changes.
  Old before82152 exit101 in get_goal awaited fixture; no valid before, Arc or after.
  Negative actual review/restoration PASS, RESULT54088f…/17 sealed hashes retained.
  New untimed94022 proved original missing persisted DB; enableGoals/non-ephemeral/
  requireDB fixture returns typed no-goal. Framing synthetic3inputs24labels passed;
  actual/restoration PASS, RESULT28ecef….
  New before-v2 method/framing fixed PASS: fix only fixture dependency and
  libtest newline framing; retain24cases/CPU-only/IQR15%/drift10%/≥15%benefit/
  N0≤5%regression gates. Unique run34616 exit0, 24cases/360batches completed,
  but analyzer exit1/before_valid=false: seven cases fail drift, one also IQR.
  Negative actual/restoration fixed PASS; 25 current +17 old seals matched;
  clean10a restored. Final BEFORE-RESULT SHA36b7330bc1d152054932404b3a397dfa7fcddd25fc952e8b755da8ba85d46c41.
  No rerun/Arc/after or causal explanation. Independent read-only thread CPU
  method audit fixed PASS, final REPORT SHA9ac8d8a866d780c3dad96b7dc9c4b7e62c6db489c1528cd856a50cd067d6472f.
  New independent test-only preparation authorized: synchronous caller
  prep/firstpoll/drop, native clock16, outside-interval same-thread guard and strict
  method-tag parser; original inputs/24cases/gates preserved. Preparation source
  fixed PASS + pure parser mock actual/fixed PASS. Final PREPARATION SHA89910a2ed41f76ab2b45b8936939a8b63708f8fdda034b9d15b09227d147815a;
  manifestd84ff129…/patch1ae2d8b3…; dev3 has three reviewed temporary test files
  dirty. Unique native untimed exit0/1pass, fixed actual review PASS:
  receipt89a00afd…/logcd686c04…/preflight5549a4fb…; finite native clock/monotonic/
  work advancement/same-thread contract only, not stability/baseline.
  New independent caller-thread BEFORE workflow authorized: unique scope,
  frozen inputs/24×15/gates, fixed binding review→releasebuild→sealedbinary→one
  run→original analyze→fixedactual. Two SPACE_STOP assessments occurred before
  build, no samples. PM explicitly accepted finite ENOSPC risk and changed only
  build-start resource guard3GiB→3000000000B (~7% lower); peak UNKNOWN, not
  proof of safety. Performance/profile/env/gates unchanged. Guard increment fixed
  PASS; unique build exit0/147.8704955s, start3055927296B/compiler[]/frozen
  toolchain-env guards PASS. Build receiptc0e35a29…; sealed before binary
  SHA5b6672bac9510c997895224b36c8b0af3f8ab176a1b54798dc103b6348faa86c,
  manifest e69548b6…. Unique caller-thread run exit0/82.871s; original analyze
  before exit0/before_valid=true, all24 valid/maxIQR6.12557%/maxabsdrift9.91756%.
  FreezeN0/16/128=125/500/3166ns. Fixed actual review PASS.
  Before receipt6fc5352b…/summarycb71a51f…/BEFORE-RESULT466aa01f….
  Original6file/3crate Arc candidate implemented, fixed source review PASS
  (patch82eb89c8…,8 tracked hashes including tests): exposure/filter then freezeArc slice, preserve
  snapshot/reload/await/drop/Weak and N0 semantics, fixed review→focused+debug
  app-server build→unique same-method after/all original gates. Supported results
  only may commit; failSTOP/no rescue. No allocation/GiB claim from CPU-only.
  Candidate tests cover snapshot/owner/drop, not real built_tools rebuild
  integration or token-trigger cancellation; do not overstate coverage.
  After temporary SPACE_STOP, new redundant staging cleanup restored≈3.96GB;
  focused/build/uniqueafter resume autonomously with fresh3GB/no other compiler.
  Focused actual131pass/0fail/3ignored fixed PASS; unique targeted thread
  compact case1pass fixed actual PASS. Debug-appserver preflight562933760B
  correctly STOP, no debugbuild/after/commit. Fresh incremental cleanup23387
  exit0,549617664→2031718400B; no linked/symbol outputs removed.
  PM checked17 guarded direct-entry identities matching removal records,
  terminal root-preserved marker and stderr0. Post-Pair fresh2687221760B<3GB/
  compiler[]; SPACE_STOP maintained. Eight candidate source hashes match,
  measurement85ad1f frozen/after receipt absent; preflight27a4ba56….
  After disk recovery debugbuild68465 exit0/48.61s, receipt51a93c2e…/
  logd41510d6… fixed actual PASS. AFTER plumbing binding increment fixed PASS;
  unique candidate release build71064 now running, no remaining capacity blocker.
  Success→independent seal→real finalbinary/provenance review→one AFTER/original
  24case gates. Before measurement window notify PM; no live/hash/native overlap.
  Release71064 exit0/171.7089s and seal exit0, binary7419e926…/
  finalspec e0d63713… fixed binding READY PASS. Unique AFTER now running under
  original method/gates; PM/other owners paused mocks/hash/native/live/cleanup.
  AFTER exit0/74.599s; originalcompare_v2 exit1/acceptedfalse:
  before/after valid, after maxIQR4.3763%/absdrift7.6007%.
  All16 N16/128 charged ratios≤.85 PASS, but3 N0 raw controls fail≤1.05:
  tool_searchK1unpolled1.0598014347/pending1.0572256382,
  get_goalK1pending1.0719080334. Other5 N0 PASS/emptyfreeze125ns.
  NO_MERGE_CONTROL_GATE_FAILED, no retry/retune/variant/commit/install.
  Afterreceipt d4c3ea37…/summary0ba30e30…/comparison3b01378b….
  Owner sealing all source/binary/24case evidence, then exact candidate restore
  to prior3 test-only WIP hashes404f86/7dfae/85ad1f; fixedactual review pending.
  Final negative actual+withdrawal fixed PASS: FINAL-RESULT189da39b…/
  sealed36files defc7b76…/rollbackd52363d5…,8tracked match original,
  only original3testWIP remain/no candidate commit/install.
  N0-SOURCE-AUDIT fbcb5cbe…fixed PASS: Someempty two inventories cause2 Arc
  increments+2 decrements per future, None no clone; cannot normalizeSomeempty
  toNone, freeze outside raw. Mechanism not complete causal attribution.
  New independent source-design brief: empty no-refcount/nonempty sharing,
  preserve semantics within original3crates/no general framework, branch overhead
  needs new independent baseline/after+original gates; no implementation approved.
  Debug incremental readonly1,444,024KiB/release0, no use in that snapshot,
  no deletion authority inferred; INCREMENTAL-READONLY retained.
  INDEPENDENT-DESIGN6b542952… fixed PASS: outerOption+publicopaque/private
  Empty|Shared/deriveClone within3crates. PM explicitly accepted limited type/API
  complexity and authorized new `h2-empty-shared-dev3-20261119`: reviewed bindings
  then new baseline samples first (sealed binary reuse only if provenance exact),
  validbefore→implementation/source review/focuseddebug/newafter/all original
  gates/actualreview; supports only commit. No old samples/reopen/retuned gates.
  CPU window notification coordinates dev1native/build and dev2mocks pauses.
  Subsequently PM/user prioritized direct source hotspot: EmptyShared experiment
  paused before any samples. New domain-gated hypothesis uses samecrate Vec/API:
  dynamic onlyDiscovery|Function, discoverable onlyDiscovery, MCP inventories
  onlyDiscovery|Mcp, eager snapshots retained beforefuture. Actual4-init diff in
  tool-service/lib.rs implemented; PM independently inspected, fixedactualsource
  review pending before focused/debug. New samples bind originalsealed source,
  not modifiedsource.24case retained: Goal charged≥15% target, Discovery≤5%
  control/N0≤5%/original stability; Mcp/Function semantic tests only, no timed
  claim. Gates frozen prospectively; no oldsamples/Arc revival. User repeatedly
  asked concrete code work over process; PM explicitly removed design-only delay.
  Fourinit sourcePASS, toolservice129PASS/3ignored+debugexit0; new tracked real
  dispatchtest1PASS coversMcp/Function inventories/snapshot/Noneempty.
  Newbefore63544 exit0 but analyzeexit1/beforevalidfalse:4cases drift>10%,
  max16.7866%;no candidate release/after. Sealednegative review pending/no rerun.
  PM keeps uncommitted minimal patch; authorized new test-only System allocator
  wrapper/threadlocal counts (GoalN0/16/128+Discovery,K1) after source/prereg
  review, new compile eachphase/onecount each. Goalnonempty alloccalls/bytes
  strictly reduce,Goalempty/Discovery noextra; same inputs/source except4init.
  No productionallocator/untrackedmeasurement dependency/retainedbytes inference.
  Allocation source/runner/analyzer fixed PASS, metadata prepare exit0,
  real baseline/candidate sourcebindings submitted review; then two newdebug
  no-run compiles/seals and one count each, no timing or oldsample reuse.
  Actualbefore/after count and compare acceptedtrue, bothvalid;3reps exact:
  GoalN0 16alloc/7143B unchanged,N16 1618/217279→16/7143,
  N12812818/1688623→16/7143;Discovery allN0/16/128 exact unchanged,
  all0live/awaitoutputs same. Cumulative requestedbytes, notRSS/retained/CPU.
  Fixedactualreview/ownercommit pending; PM instructed immediate bounded
  productioncommit4init+trackedtest only, no allocator/measurement harness.
  Window ended; no delivered CPU/GiB benefit. Source-only N0 work audit only
  after closure, cannot revive rejected candidate or claim synthetic savings.
  Provenance-v2 correction fixed source/mock actual PASS: phase-specific exact
  source/binary/runner pins, only intended invariant build fields equal.
  Original before bytes/statistics/gates untouched;45identity+5numeric negatives.
  Final candidate binding remainsUNBOUND, debug/after capacity blocked.
  Any compile/run/validity failure STOP; no rescue/reuse old samples. No after yet.
  While SPACE_STOP, dev3 assigned lightweight source-only plan for one strongest
  retention candidate numeric owner/count/bytes/lifetime measurement using
  existing counters if possible; fixed read-only review, no candidate changes,
  Cargo/native/DB query/new capture or snapshot. H2 remains primary/frozen.
  Draft PLAN07bf0896… selects existing schema1 kind0 display capacity sample:
  attributable positive partial lower bound/groupcount only, no Session total,
  GiB/lifetime/currentness proof. Fixed review pending. No new collection approved;
  require information gain over consumed qualifying0 collector or NO_ACTION.
  Source-only missing owner/session/checkpoint-sharing/release facts to be explicit.
  PLAN-v2 c5f123c1… final fixed PASS/NO_ACTION: no new live information over old
  qualifying0 collector, no new scope/DB query/activity/implementation. Four gaps:
  live Session count, full display owned capacity, checkpoint sharing/clone
  deduplication, actual Drop/age; same-epoch allocator denominator also absent.
  Retention source-only task closed; GiB attribution remains UNKNOWN.
- `/self/owner_dev_2`, fixed dev2@1ed163, original dirtyserver_request.rs
  SHA433917…c76 preserved. Ephemeral root bug independently RED→GREEN;
  four-file commit1ed163 merged/installed/core and limited archive fixed PASS.
  Consumed diagnostics/proofs are [archived](pm-progress-archive/2026-11-19-warning-diagnosis.md);
  all old actualFAIL/0turn/no metrics remain, old RPC cause UNKNOWN.
  Chronicle audit and narrow new Pair contract fixed PASS22d2e049….
  New independent literal-priority Pair implementation/review/puremocks toREADY
  authorized, no live yet. Only M once canonical exactset{chronicle} advisory,
  confirmed ownthreadID/pre-Mturn; other/official/late/duplicate warnings STOP.
  Must move existing official retire once before M turn; failure prevents M turn,
  finally only retires remaining scopes, no duplicate signals/new budgets/grace.
  Retire-return deadline boundary fixed and fixed review PASS: resample time at
  return and guard every business dispatch against original110s absolute deadline.
  Full puremocks61tests/1.179s/OK/exit0; final writerqueued-clock-jump negative
  increment fixed PASS; full61 mock rerun1.267s exit0/final READY review PASS.
  Official descendants/pending/signals/errors/closefailure/late/read-late/duplicate/
  afterabort covered. PM independently matched runner e5e2c03e…/PREREG94bc3409…/
  mockreceipt a6c0c05c…/READY6a93f5f1…/HASHES841d3dd6…, absent receipt/cwd.
  No active build processes; other owners acknowledged resource pause.
  PM sole actual command10060 exit1/FAIL, scope consumed. Official effective
  model/effort/tier/provider matched M; MCP_STARTUP_OUTSIDE_STARTUP after O turn
  dispatch caused interrupt/abort. M PAIR_ABORT/no turn; exact Chronicle advisory
  accepted once. Both text0/no qualified TTFT/rate/usage. Top primary null does
  not override arm failure. Both cleanup group_retiredtrue/pendingfalse/no
  signals/errors/finisherrors. Resource window ended. Owner2 to seal receipt/
  ACTUAL and fixed actual review; no retry. New source-only MCP lifecycle and
  adapter startup-boundary audit/proposal authorized, preserving tools/plugins;
  no live, feature removal, unexplained waiver or old-data rewrite.
  Fixed actual review PASS: receiptf552ca964307c32a1de1a5b7aeabeee884583875e07f39df6556dfd0d5217739,
  ACTUAL-RESULT8815921baa91adfe32dd6e10ec14f8f39c06df1a0ec21664a8de003095b60101.
  Source audit in progress: official pinned schema has no turn ID or aggregate
  MCP ready barrier; thread response cannot prove all MCP ready. Exact1ed manager
  asynchronously spawns startup aggregation and waits required MCP only;
  official implementation source equivalence remains unproven.
  MCP lifecycle proposal fixed PASSd50b58ef…: prospective known-schema starting/
  ready, no error, owned singlethread bounded session/drain only; preserve foreign/
  fail/cancel/unknown/otherMCP/tool STOP. Owner authorized independent new Pair
  preparation/source review/inherited61+new mocks/finalREADY, no live. No roster,
  FSM/barrier/extra wait, tool disablement, parity claim or old-data rewrite.
  New `dev2-mcp-lifecycle-pair-dd08-20261119` minimal implementation/PREREG/
  CHANGE.patch sent fixed source review; runner only new scope label, adapter
  only known MCP status bounded owned-session phase change. Inherited61+7 new
  methods68 passed1.688s/finalREADY fixedPASS; PM matched6small hashes/no builds,
  owner1 paused. Sole actual4260 exit1/FAIL consumed: O UNAPPROVED_EVENT
  hook/started model_turn, M PAIR_ABORT/no turn; both text0/no qualified metrics.
  MCP statuses accepted; bothcleanup retired/pendingfalse/no signals/errors.
  Fixedactual PASS receipt28c6e801…/ACTUAL653b6b82…; no retry.
  Owner2 now source/schema-only complete normal-turn notification inventory/
  hook semantics and minimal prospective observer contract; no implementation/
  live, hook-body/config reading, feature disabling or old-data rewriting.
  Full normal-turn CONTRACT f74a3ba4…/INVENTORYe200f19f…/
  ITEM-INVENTORYe46db3c1…/NEGATIVE-MATRIXef7e48e6… final fixed PASS:
  92methods/36items classified,9 bounded observers/67 deliberate method STOPs.
  PM read contract, accepted model-initiated-tool-free with normal configured
  automation (hooks may command/context/block/permission/external effects).
  Authorized new independent preparation only:9 named observers+hookPrompt/plan
  metadata, strict peer schema, bounded private correlation64/64KiB/no body,
  inherited68+full inventory/negative/multiplex mocks/finalREADY fixed review.
  No live, new framework/FSM/barrier/wait, capability removal, approval/action,
  changed caps/gates/cleanup or context/provider/physical-wire parity claim.
  User explicitly dissatisfied with absent CPU/memory reduction: prioritize real
  H2 results and direct GiB attribution; Pair preparation parallel secondary,
  not another sequence of diagnostic-only “optimization” results. Current small
  schema helper ~100lines for11 entries, pending source review/mocks, no metrics.
  User corrected PM's unsolicited priority selection: future actual must use new
  independent no-tier/default scope, omit all explicit thread/turn tier overrides
  on both peers, record actual effective tier rather than assume default=Fast.
  No priority live authorized; old priority samples unchanged. Owner2 to prepare
  minimal no-tier prereg/gate delta + fixed review after in-flight adapter source
  review, mocks paused for H2 window. Unequal returned tiers cannot support
  same-tier causal comparison. PM explicitly owns prior experimental-choice error.
  New source audit finds M session-local thread/start null disables inherited
  local priority via config optout; string default/standard is not typed provider
  support (Fast/Flex only, later dropped). Official per-turn default documented
  standard. PM selected prospective M explicitnull+O perturn default, mechanisms
  differ; no user prefs/runtime changes. Source review→new contract/gates/mocks/
  READY only, no live. Verify no local fast/priority; provider physical/billing
  UNKNOWN, absence of request priority is not fee guarantee.
  SOURCE-AUDIT53197da1… fixed PASS verifies full null→configoptout→turn filter
  chain, no None refill. Owner2 preparing Mnull/Odefault contract + tests;
  no new model request or user preference edit.
  Direct memory design dd7a92df… fixed PASS: exact native structuredargv
  shell:false diagnostic spawn, normal resume, MSL once allBySize; descendants
  may log, target PID attribution/tree soft budgets separate; main env mutation
  removed. PM authorized dev1 minimal implementation/tests/bounded collector+
  puremock/profile build feasibility only; source review before focused/build.
  Actual diagnostic launch/capture/Capsule/restart remains PM decision, not run.
  Existing packaging hardcodesrelease; PM authorized narrow explicit profiling
  parameter + matchingcargo/artifactpath (defaultrelease unchanged), same fixed
  review/test tranche. Actual fullCapsule build onlycanonicalPM, not owner;
  peak disk unproven/current≈10GB, no profiling build yet.
  Dev1 actual7file first draft sent fixed source review: appServerClient+test,
  package-mac-app+test, diagnostic-malloc-capture+test/preparationdoc. No tests/
  build/live yet. Collector30s/8MiB realtime cap/private0600, parser currently
  UNKNOWN without real grammar. PM authorized separate reviewed tiny owned native
  fixture≤1MiB allocation/≤15s + one malloc_history≤5s/128KiB private to establish
  output format and parser tests, not realserver/GiB proof. READY precedes PM
  immediate window check; no overlap with dev3 CPU. Real diagnostic not launched.
  Ninefile fixedsourcePASS; focusedappclient/collector59166 exit0, profileargv/
  path focusedtest exit0. Fresh9.598GB/no compiler, no CPUwindow; reviewed toy
  fixture unique execution started at malloc-grammar-fixture-1ed163-20261119-once,
  ≤1MiB/15s/singlemalloc_history5s128KiB, realserver untouched.
  Toy terminalSTOP/exit1 before malloc_history: private-log-evidence-missing,
  compileexit0/childREADY/cleanupUnknownfalse/childexit-9, no grammar capture.
  Actualreview pending; PM source read found speculative pre-call anyfile gate,
  requested MSL directory/current logging capability evidence, no scope retry.
  Ordinarydebug42020 running after focusedPASS, no fullCapsule; dev3 timing
  waits compilerterminal. No real appserver diagnostic initiated.
  No-priority80puremocks passed1.665s/exit0 after fixed source increments;
  finalREADY/evidence review pending,19filemanifest aeb7063a…, no live/metrics.
  No-priority finalREADYfixedPASS; PM6hash matched, ownerspaused/nocompiler,
  sole29618 exit1/FAIL consumed. Oeffectivedefault/Mnull gatePASS,
  O INVALID_AGENT_ITEM at itemstarted/Mabortnoturn,34deltanotices butcounts0/
  noqualified. Bothcleanup complete. Receipt00aa1b80… actualreview pending.
  Source audit proves adapter phasebug: O commentary/partial_answer/final_answer,
  M commentary/final_answer, both optionalnullable; current commentary/final
  check rejects valid/admits invalid. Actual phase unsealed, cause unproven.
  PM authorized new minimal peer-phase/UNKNOWN_PHASE contract+code+mockREADY,
  no live/oldscope rewrite; singleitem/byteclock/costgates retain.
  Correctedlite mock2PASS; dev3focusedtest40530 terminal1PASS/132filtered,
  beforebinding review pending. Dev3 granted toy first; PM notified dev1fresh
  noCPU/compiler then unique correctedtoy, terminal releases dev3baseline.
  Preserve all provider/model/tier/safety/cwd/one-turn/abortcleanup caps.
  Client-visible comparison only; context/featureparity/providerwire/hiddenrequest
  UNKNOWN. No feature toggle/suppress/config edits/private-body disclosure.
- Production scopes do not overlap: writer persistence vs H2 six files vs manager.
  Shared turn_flow.rs only adds independent tests; H2 empty-input construction
  updates around2344/5058 are not overwritten by writer. Correct canonical paths
  are `/self/owner_dev`, `/self/owner_dev_2`, `/self/owner_dev_3`.
  Owners implement themselves; children review/read only. Independent checkouts
  and ordinary Cargo are autonomous; PM integrates with Git and builds Capsules.

### Sustained-output measurement

No qualified model-output sample yet. All consumed pair scopes had zero turns.
Do not report throughput improvement or infer actual failed values retrospectively.
Strict fast comparison was unsupported by available official contract; separate
literal-priority experiment requires exact priority responses on both arms, never
normalizes fast/priority, never claims UI Fast or physical provider-wire equivalence.

Per-arm remote/account/MCP/thread-status schema differences were fixed in offline
adapters with independent review and mocks; model thread/turn, safety/provider,
one-turn/arm, official clean-before-M, output/time caps remain.
Latest full pair failed M RPC_ERROR. Separate M-only initializer accepts only
initialize→initialized→thread/start, no official/Pair/turn. Sole live diagnosis
consumed FAIL: THREAD_START/ERROR_OBJECT/INTERNAL_ERROR/appInfoNOT_DEFINED/
sourceUNKNOWN; cleanup no signals/wait0/retired/pendingfalse.
Receipt28fc2748…/ACTUALed31770d… actual fixed PASS.
This motivates the static ephemeral bug investigation, not proof of its live cause.
After product delivery, bind fresh binary/core and re-evaluate M-only then full pair.
TTFT, visible UTF-8 byte windows and API last/total usage must remain separate.
Context/tools/provider resolved route/hidden retries/physical join remain UNKNOWN.

### Preserved failures and operating constraints

- Domain-inventory optimized candidate db7f326b6 failed Discovery16 control
  (+7.9516% >5%); NO_MERGE. Selective recovery v2 failed S validity, R/F not run;
  WIP83d67be9c preserved/unmerged. Reference-local provenance audit NO_ACTION.
  Old writer NO_ACTION977050… applied only to superseded every-dispatch external
  fault detection contract; new bounded writer design is separately approved.
  No rescue reruns, retuned gates or reused partial data.
- Three fixed dev checkouts maximum, no destructive reset or unrelated cleanup.
  Dev1 B5c9/original dirty/untracked, dev2 dirty4339, dev3 old WIP stay preserved.
  Active checkouts are not force-synchronized mid-task; pending sync after new
  canonical merges is handled at owner closure. UI design threads remain reusable.
- Disk remains tight; only real capacity conflicts justify temporary coordination,
  never routine Cargo slots. Completed cleanup scopes/space deltas and superseded
  holds are [archived](pm-progress-archive/2026-11-19-space-recovery.md).
  Nested fork build outputs may carry unique OSO/DWARF: do not delete blindly.
  Preserve source/dirty/untracked/personal/evidence/unique symbols/current/rollback;
  `.sia` absent. Active browser caches retained; no safe50GB scope established.
  Hourly cleanup remains, every deletion requires fresh guards; never replay scopes.
- New generated redundant-staging scope12741 exit0:
 3 roots (dist-seed + incoming dd08 + incoming b25) each288 entries/manifest/source/
 release matched still-preserved installed current/rollback roots before deletion.
 All6 direct-child identities matched, roots retained/stderr0/controlunchanged.
 Available2178244608→3955683328B; current/rollback/symbols/evidence preserved.
 Evidence `redundant-capsule-staging-space-20261119/`, validation356c0ac7…,
 stdoutfc9700ea…. Physical reclaim per inode UNKNOWN; no old scope replay.
- Full historical snapshot, older installed/UI/Cargo records and all superseded
  process bindings: [archive](pm-progress-archive/2026-11-19-performance-progress-snapshot.md).
  Existing archive index and `scripts/cargo-trial.md` retain earlier references.
  Historical statuses are not fresh authorization or current runtime evidence.
