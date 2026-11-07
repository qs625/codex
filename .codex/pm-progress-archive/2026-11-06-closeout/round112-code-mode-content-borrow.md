# Round112: measured code-mode content borrowing

Owner dev2, branch perf/round112-borrow-code-mode-content.
Base54736958fd282d237cbbed52e21b162108881c0c.
Commit641379e8d164e2d151a0cbb93d3423cfd55c3999, PM Git merged.

Full archive/exclusions exact helper/path/same-responsibility gate found no
complete prior NO-GO. Independent fixed reviewer audited actual producer,
override and module wiring. Nested dynamic multi-content/single-image results
reach FunctionToolOutput default ToolOutput→response conversion→private helper.
Single InputText folds to Text and bypasses helper. Trace can additionally
project only when enabled and actually recording the result. No runtime
frequency data. Message branch has no proven default concrete producer here.

Single file +89/-2: only product changes are two retained text/image_url clone
calls to as_str. Vec<String> becomes Vec<&str>, borrowing only until synchronous
newline join produces owned JsonValue::String. Upstream body.clone, Message
temporary conversion, Vec allocation and final owned join remain. Other output
implementers/fallbacks unchanged. Preserve Unicode whitespace filtering but
untrimmed retained text, image URLs, order/duplicates/newlines and empty String.
Two connected tests cover literal helper results and actual default trait
Function/Custom ContentItems response conversion, without mirroring join code.

## Measurement and gates

Temporary single-thread example includes actual product source and calls the
private helper through same-module wrapper, not copied algorithms.
Fixed reviewer actual harness PASS before baseline; PM separately authorized
baseline before product edits. Actual complete product+test Final PASS before
after measurement and tests. No later code edits/fmt.

Same harness SHA b858f2ea93b3650319de8b4083054212551a7cb1aceb689efcc26f4d9f524f0e.
rustc1.97.1 commit8bab26f4f68e0e26f0bb7960be334d5b520ea452,
aarch64-apple-darwin/LLVM22.1.6, System allocator, dev profile, same dependencies.
Fixtures/expected values prebuilt,10 warmups,100 measured helper calls per case.
Allocation includes alloc_zeroed; bytes are requested Layout sizes. Realloc
separate new requested size, not delta/peak/RSS. Hash/drop inside count window;
checks/assertions/output outside. Baseline source36f74acacf501dd9375ff3b559a32e0c401c100b974d3bd0635e187404818262,
after65e679ebf5f0e7fe8f18ecbdc12d44432cafb5c608267febcfd05b7c79369eb3.

| Case (100 calls) | Alloc before→after | Requested bytes before→after |
|---|---:|---:|
| empty | 0→0 | 0→0 |
| one filtered | 0→0 | 0→0 |
| all filtered | 0→0 | 0→0 |
| one image | 300→200 | 11,000→7,100 |
| mixed short | 500→200 | 14,600→9,000 |
| mixed large,64KiB×2 | 400→200 | 26,224,100→13,113,700 |

All realloc0, all6 literal outputs/hash/checksum equal. Savings agree with removed
retained payload copies and narrower Vec elements. Synthetic helper allocation
only, not full default-trait cost, online frequency, endpoint or latency evidence.

## Validation and delivery

Serial CARGO_INCREMENTAL=0, manifest codex-rs/Cargo.toml, --locked:

- run -p tool-types --example round112_alloc, baseline/after exit0.
- test -p tool-types --lib tool_output::tests:4 passed,24 filtered.
- check -p codex-tool-service-api --lib:exit0.
- build -p app-server --bin app-server:debug exit0.

Logs /tmp/round112-dev2-{baseline,after,tests,tool-service-api,app-server}.
{stdout,stderr}.log; toolchain /tmp/round112-dev2-rustc.log.
Harness moved unchanged to /tmp/round112-dev2-evidence/round112_alloc.rs, not
committed; self-created examples directory removed. Submitted checkout clean.
diff check passed, lock unchanged, two-second10GiB/lock/harness/diff guards passed.
No release/cache/fmt/metadata/all-target operations. No real nested product
hook/provider/persistence/recovery E2E claim.
Low-risk pending_capsule_delivery; installedc0f028ad/source5867ba2fb predates change.

Delivery closeout: round113 complete Capsule3db468ae/source93a31f238 installed
effective. Full manifest, signature, binary hash/process chain and fresh six
persisted Done snapshots PASS. See round113-capsule-delivery.md for exact evidence.
