# Round200 pending request filter ownership

Dev1 basec51999714286a84a757883afeb3221a10ae39d85, branch
perf/round200-pending-request-filter, product
e3c922e3e03d707caf81ee73174680933ebd2047 Git merged by PM.
Only outgoing_message.rs +2/-2: pending_requests_for_thread and drain_for_thread
use then(|| clone) instead of eager then_some(clone). No API/DTO/dependency,
permanent tests, registry or state-machine changes.

False complete ServerRequest/request-id temporary clones are retired; matching
owned output clones remain. One lock.await and guard scope, HashMap iteration,
pending ID sort, drain remove order, callback, analytics, send-failure cleanup,
cancel and replay behavior retained. Current ServerRequest/RequestId/owned
payloads use derived Clone/Drop; false allocation/drop/OOM points are removed,
not claimed observationally identical or generalized to custom Clone/Drop.
Production request IDs are Integer, so drain has no heap allocation benefit
there; String key benefit is only synthetic support for the nominal type.

Pending helper → wrapper → production replay (lifecycle/start), drain → cancel
→ scoped abort/lifecycle/ops. Registry extraction02d0c55a7 remains authority.
R126 fan-out NO-GO remains binding: send/error/empty/Broadcast/partial-prefix/
fairness/channel contracts were not reopened. No false-clone complete NO-GO
found in bounded full archive/exclusions screening.
Other leads stopped at R116 git errors and R26 role-spec full historical gates;
memory SearchMatcher::new clone remains rejected under its historical
materiality gate. Those stops are not new caller-complete audits.

Fixed reviewer stage1/candidate+measurement GO, actual harness PASS before
baseline, actual product PASS before after/checks, final commit PASS/Done.
PM read actual269-line harness, diff, raw counts, logs, execution/hash evidence
and final review. Temporary cfg(test) child called actual private helpers;
no algorithm copy or exported measurement API. System allocator const TLS
window excluded inputs/runtime/expected/serde/assert/output drop; retained real
Mutex/Vec/sort/owned costs. Call count combines alloc/alloc_zeroed/realloc;
requested bytes sum sizes/new_sizes, not net live/RSS/peak/lock time.
Internal key frees separately counted.

Each A/B side:24 cases×32=768 samples, every case stable across repeats;
independent full serde-field/ID-order ledger, retained registry and callback
Empty→send/receive checks PASS. Nine request variants small warmup/oracle matrix
does not prove all nested payloads/concurrency/recovery E2E.

Pending calls/requested bytes:
- file pure miss51/790758→0/0; Dynamic JSON147/807654→0/0
- mixed file52/792422→18/263885; JSON148/809318→50/269517
- empty/allmatch controls unchanged
- Integer pure-other drain0→0; String miss drain3/4098→0, synthetic only

Same unchanged harness SHA256
162e611138a09b1e8ad2176fff17b2b623f6c6724a59dc223d4015c4caa6e910;
Cargo.lock7689d219acc088da1f3f3b0817bd2c98923bca36274340070b468d060ac6b477.
Hash observations occurred before baseline and after; hashes.json was written
after validation, honestly records single archived harness, not phase copies.
rustc/cargo1.97.1 aarch64-apple-darwin; serial locked jobs2/incremental0,
devdebug0/testdebug0. Baseline99.14s/exact1PASS, after33.45s/exact1PASS;
existing outgoing20PASS/580filtered, app debug exit0/wall53.66s.
Focused run excluded temporary test but still linked inactive counting allocator.
Removing test-only wiring was final reviewed, no final-HEAD rerun claim.
Existing linker compact-unwind/proc-macro-error2 warnings retained.
Peak process-group RSS baseline4.07GiB; minimum disk44.02GiB, guards untriggered.
No hydrate/clean/release/new checkout.

Evidence /tmp/round200-dev1-evidence/: baseline/after.json, comparison.json,
*.log, *-execution.json, environment.json, product.patch, with-harness.patch,
round200_measurement.rs, run_guarded.py, hashes.json. No online invocation
frequency/latency benefit inferred from synthetic allocation results.

Low-risk pending_capsule_delivery. Installed R199 sourcea70b7592b excludes this
product commit; Git merge is not installation proof.
