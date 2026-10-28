---
name: performance-optimization
description: "Measure, implement, review, and validate focused performance improvements. Use for profiling, benchmarking, latency or allocation reduction, hot-path optimization, cache or dataflow performance work, and performance regression protection."
---

# Performance Optimization

Deliver one measurable, explainable, reversible optimization at a time.

## Workflow

1. Define the user impact, performance target, measurement method, and non-goals.
2. Establish a reproducible baseline before editing.
3. Locate the hotspot through profiling, benchmark data, call paths, allocation evidence, or equivalent direct evidence.
4. State one optimization hypothesis with expected benefit and risk.
5. Apply the smallest change that can validate the hypothesis.
6. Add correctness coverage and the smallest useful regression protection.
7. Obtain independent code review before running Rust/Cargo tests, builds, formatting, lint, or final benchmarks.
8. Address findings through the same reviewer until no blocking issue remains.
9. Run focused correctness validation and repeat the baseline measurement with the same method.
10. Keep the change only when the result supports the hypothesis; otherwise revert or narrow it.

## Constraints

- Distinguish measured benefit, candidate benefit, and unverified hypothesis.
- Do not combine unrelated optimizations or change multiple variables without separate attribution.
- Prefer removing local work from the hot path over adding frameworks, cross-layer state, or complex cache-coherency protocols.
- Pause and request direction if the work requires a materially larger file surface, new persistence/schema/state machine, or cannot be measured reliably.
- Preserve unrelated worktree changes and stay within the assigned checkout and branch.

## Validation

After review passes, run the smallest relevant test/build set. For app-server, runtime, protocol, or Root Worker backend paths, include:

```bash
cargo build --manifest-path codex-rs/Cargo.toml -p app-server --bin app-server
```

Add heavier benchmarks or profiles only when required by the stated measurement contract.

## Delivery

Report:

- performance target and non-goals;
- baseline and hotspot evidence;
- hypothesis and change summary;
- same-method before/after results;
- correctness and regression protection;
- independent review outcome;
- commit, residual risks, and merge recommendation.
