# R244 non-MCP function output historical gate

Dev1 base169abd14cae3fa349048c8c5f6dec79997071400; fixed reviewer limited NO-GO,
no open issue. Only FunctionToolOutput::to_response_item/post_tool_use_response
to private function_tool_response in tool-service/src/output.rs.

Full exclusions/archive path, symbol and broad output/ownership screening found
R125's explicit retained ownership contract. That round already retired the
owned single-text final clone via as_mut_slice/mem::take; current source matches.
Remaining &self body/JSON copies supply independent owned results for repeated
reads and other projections. No new producer/consumer or ownership retirement
fact permits deleting them. Consuming the trait or migrating callers exceeds
this closure. Before/after responsibility unchanged; deletion set empty.

R112/R110 and previous preview retirement contracts remain. R148 concerns thin
adapters in other domains, not a complete NO-GO for this helper or whole file.
This is historical gate confirmation, not a new current caller-complete audit.
MCP/resource/into_text were not expanded; no second candidate.
PM read R125 and current helper markers; fixed reviewer read the historical
contract and current non-MCP closure.

Zero owner source/tests/docs edits; zero Rust/Cargo/fmt/build/test/bench/probe/
A-B, new checkout, clean or hydrate. No new regression budget, performance or
recovery E2E claim. No merge or Capsule delivery required.
