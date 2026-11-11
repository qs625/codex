# Round114 tool runtime contract audit and log borrowing candidate

Owner dev2, branch audit/round114-tool-runtime-contract, clean basefcf85d353.
Full archive and exclusions searched by three paths, crate, symbols and
responsibility. Round51 extension alias/marker/blanket/default/domain closure
already has complete NO-GO; no new evidence, history gate only.
Fixed reviewer independently agrees with the new limited log-chain audit GO.

ToolExecutor/Future remain the single runtime contract, with real memory and
file-subscription executors; three orphan event-command files are not counted
as executed. ToolExposure modes preserve distinct direct/discovery/nested
responsibilities. All three ToolPayload variants have response/nested producers
and execution consumers. FunctionCallError preserves RespondToModel durable
item/quarantine/follow-up vs Fatal terminal classification, distinct Display
and default Error source. No deletion closure identified for these contracts.
No standalone tests for these modules; real ToolCall and stream-utils test
wiring does not prove Display/Error or recovery E2E coverage.

New candidate is exactly two product lines:
tool_payload ToolSearch Cow::Owned(query.clone()) → borrowed query;
stream_events_utils preview drops into_owned(). Only changing helper moves
the clone; whole closure avoids one preview clone for all three variants.
Unique repository consumer synchronously formats tracing info before the next
persist/execute await; no borrow escape identified. Real Rust/Send compilation
remains required. Signature/text/gate/location and downstream execution stay.
Public Cow variant Owned→Borrowed is externally observable; PM accepts this
Rust API cost, without claiming full external behavioral compatibility.

Audit performed without product/test edits or Rust/Cargo/fmt/build/cache runs.
No measured benefit yet. PM authorized temporary harness preparation only:
actual source and same preview/info expression, System/dev, prebuilt
empty/short/large fixtures for three payloads, enabled/disabled subscriber,
exact event text/fields and disabled no-event assertions. Independent actual
harness review precedes PM baseline authorization; baseline precedes product
edits; actual product review precedes after/test/build. Synthetic log fragment
measurement cannot establish actual stream E2E, frequency or latency.

Implementation and validation completed:
owner160e53c993f7b8026339a3d7ac10398c2bf18096, Git merged by PM.
Exact two files +38/-2, two product lines and one connected payload contract
test. No review-after source change or formatting. Harness actual Final PASS
preceded baseline; baseline exit0 preceded edits; product actual Final PASS
preceded after/tests/build. Both independent reviews used fixed reviewer.

System/dev/rustc1.97.1(8bab26f4f68e0e26f0bb7960be334d5b520ea452),
aarch64-apple-darwin/LLVM22.1.6. Same 18 cases, 100 calls each:
three payloads × INFO on/off × empty/11-byte short/64KiB.
Empty alloc/bytes0→0; each nonempty case alloc100→0;
short bytes1100→0, large6553600→0. All realloc/new-requested bytes0.
Enabled100 events and exact message/thread/hash agree; disabled0 events and
empty buffer, disabled hash is expected fixture identity only.
Preallocated custom subscriber is not the production sink; no timing/RSS claim.
Fixture/expected/hash/dispatch and10 warmups outside counter; preview drop inside.

All commands CARGO_INCREMENTAL=0, --locked, same workspace manifest, serial:
example baseline/after exit0; payload focused1 passed/28 filtered;
ToolCall12 passed/17 filtered; app-server debug exit0/35.77s, proving actual
stream borrow/await/call move/Send compilation, not recovery behavior.
Diff check and lock unchanged. Two-second10GiB/source/harness guards passed.
Baseline disk132.57→129.46GiB, about3.1GiB new artifacts vs2GiB estimate;
final available129.29GiB, no cache cleanup/hydration.
Only existing linker/future-compatibility warnings; no all-target/fmt/release.

Original logs /tmp/round114-dev2-{baseline,after,payload-test,tool-call-tests,
app-server}.{stdout,stderr}.log and rustc.log; temporary source moved unchanged
to /tmp/round114-dev2-evidence, not committed.
Main harness SHAc188d3c14e94903355360d49eabf553696ac0fad50eed017d5c2dd43685f9e92;
extract eb6ca8d82bc49d833a3bf6da0b71f807646eecac668f5d3e85c25d88acafa0be.
Caller regenerated from actual source, only into_owned removed:
a23f751a073ab24a4eb09e4d14bb8d105ed447af25b01392ff35ef5440d000eb →
5bead3c67080123d5e64920ae8ac20ff25a9272457ced8f0b2dfde69cea6095c.
Pending complete Capsule round115; installed source93a31f238 predates change.

Delivery closeout: round115 full Capsule eeca21bb/source28382c7cd installed
effective. Actual manifest including source, strict signature, binary hash and
process chain PASS; fresh six persisted Done snapshots unchanged. Exact evidence
and coverage limits in round115-capsule-delivery.md.
