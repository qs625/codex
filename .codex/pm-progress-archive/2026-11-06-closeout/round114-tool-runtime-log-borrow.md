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
