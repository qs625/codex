# Round206 validation checkpoints

Merged implementation945f58d74; final scope/results in round206-native-cold-followup.md.

Evidence /tmp/round206-completed-agent-followup. Dev3 base8ed6c25b0.
Actual incident: designer twice received AlreadyExists following up Completed
reviewer_recovered; PM read/list and one durable sqlite row confirmed identity,
not its live registry state. No real reviewer received test input. New reviewer
path is workaround only. Old external tombstone not attributed to this cause.

Isolated source defect: native subagent cold resume unconditionally reserves
new spawn/path even if registry retains same thread ID. Fix uses existing atomic
registry/path-reservation owner, not ignore-conflict or recreate identity.
Control-only draft was stopped for TOCTOU and early guard demotion cleanup.
PM authorized existing guard/commit_for_parent signature change (&mut self),
explicit Rust source compatibility cost, no new public method/schema/ledger.
Existing token map guards admission; distinguish owned count increment.
Failure must clean resumed runtime before count rollback, retain ordinary
existing identity, never undo typed close/deletion.

Scope A: followup tool rejects roots. Native subagent repair only; root original
path preserved. Root-retained adjacent candidate neither proven nor fixed.
P1 review blocked same-ID cross-path movement bypassing token; fixed original
identity path gate under registry lock and added rollback/retry negatives.
P2 review blocked weak new-turn proof; now pre-send durable boundary, actual
submission ID linked to new TurnStarted and typed communication consumption.
Actual full review PASS; all later fixture corrections reviewed before Rust.

Chronology retained without overwriting:

1. baseline.log exit0/0 tests: wrong exact module, not validation.
2. baseline-exact.log one test, exit101 accurate AlreadyExists after
   manager-cold/retained assertions; coarse manager-only cold proof.
3. registry.log43 PASS/1 fail: old test allowed same-ID move during guard.
   Reviewed test now requires rejection during guard, original identity intact,
   legitimate migration and quota recovery after Drop. registry-after44 PASS.
4. cold-after failed random nickname fixture assumption before resolve.
   Oracle now uses actual original nickname and strict equality after.
5. cold-after-nickname failed live writer held after manager-only removal.
   Real cold fixture now normal shutdown, exact ThreadStoreError::ThreadNotFound
   for same ID on old writer, manager removal, durable Completed and registry.
6. baseline-writer-stopped one actual test reproduces accurate AlreadyExists
   with real cold fixture and products byte-equal HEAD. Stash
   b10a669f96d408c03e48e3d76b69daf0e7d1211e applied by object,4 hashes and
   two-product binary patch equal before/after; tests remained in checkout.
7. cold-after-writer-stopped compiled then stack-overflow SIGABRT, not PASS.
   LLDB frames/stack-layout show bounded resolve→resume→session init→ConfigToml
   deserialize chain, no observed repeated recovery frames. Test poll~349KB,
   resolver~288KB,resume~147KB. One debugger setup log never ran; debugger
   exit0 never counted as test success. No RUST_MIN_STACK increase.
8. Reviewed pure-test boxed resolver yields default-stack correct exact1 PASS:
   same ID/path/count/nickname/role/mode/last-task preserved, new typed turn
   and durable followup after boundary. No production boxing change.
9.18-case safety matrix:15 distinct tests PASS including new4-combination
   parent/target close race (not4 extra tests). Selected targets span live/
   registry-loss/quota/roots/global/external. First batch abort preserved; remaining tests
   independently executed so abort did not hide them.
10. Three failures each independently reproduced with products byte-equal HEAD:
   root-level restore SIGABRT, old registry-loss restore SIGABRT, repeated live
   resume second call missing persisted state at control_tests7666. Each ran1,
   exit101 and matched modified failure stage/error. Source/stash/restore
   proofs retained in safety-baseline*/source.json/safety-stash-restore.json.

Current acceptance: registry44 PASS, new real-cold positive PASS, safety15/18
PASS with3 exact-base failures. Counts overlap; no additive total. Not full
suite, provider success, process-restart E2E or original incident proof.
Formatting re-review/app-server debug/final committed review now PASS;
complete installation PASS: see round206-installed-delivery.md.
