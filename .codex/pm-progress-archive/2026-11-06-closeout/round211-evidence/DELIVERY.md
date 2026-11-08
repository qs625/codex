R211: finalize single Text borrowing

Checkout: /Users/bytedance/.morpheus/source_workspace-dev
Branch: perf/round211-finalize-single-text
Baseline: ad5665d52e3b981f564215c50b3eb7e690634512

Only finalize_agent_message_content changes. Single Text borrows the original
String into the existing synchronous parser. Multi/empty keep the original
separator-free owned collect, with the combined String still scoped to function
end. Content assignment, citation priority, facts and callers are unchanged.

Actual baseline/after: same runner, harness, inputs, configuration and effective
nested toolchain. Each side 48 reports x 32 samples = 1536 samples. Full typed
message/facts assertions and retained input checks PASS per sample; serialization
assertions run outside counting. Reports contain literal expected contracts,
not a raw actual-output dump. All counts stable within each group.

Savings per finalize and pair call (calls / requested bytes / frees):
s_plain_short 1/8/1; s_unicode_long 1/3584/1; s_whitespace 1/8/1;
s_valid_citation 1/175/1; s_existing_citation_priority 1/175/1;
s_malformed_citation 1/43/1; s_eof_citation 1/23/1;
s_plan_off 1/52/1; s_plan_on 1/52/1; s_artifact_literal 1/79/1.
All facts, single-empty, multi and empty-vector controls: zero difference.
8 bytes for short/whitespace reflects actual collect allocation capacity,
not the text length. Counters combine alloc/alloc_zeroed/realloc requests;
requested bytes are not RSS, CPU or online latency.

Commands run serially through run.py:
baseline/after: cargo test --manifest-path codex-rs/Cargo.toml --locked -j 2
  -p codex-turn-items --lib
  response_item_policy::round211_measurement::actual_finalize_facts_pair
  -- --exact --test-threads=1
  => each 1 PASS, 53 filtered.
focused: cargo test --manifest-path codex-rs/Cargo.toml --locked -j 2
  -p codex-turn-items --lib response_item_policy::tests::
  -- --test-threads=1 => 12 PASS, 42 filtered.
appdebug: cargo build --manifest-path codex-rs/Cargo.toml --locked -j 2
  -p app-server --bin app-server => PASS.
All runner and child exit 0, guard/error null. Monitoring is a sampled
best-effort safety guard; RSS/wall times are not optimization evidence.

Temporary harness and instrumented after policy archived here and removed from
checkout after validation. No new permanent oracle test. Local validation is
not full runtime recovery E2E. Removed single temporary allocation/Drop/OOM/
address observation costs are accepted, not arbitrary custom observation
equivalence. No release, Capsule, restart, hydration or broad tests performed.

Final source SHA256:
0629a81eeb41f252d886767e151edf9b9232ec9cba99c907237328cd12a2d2c4
