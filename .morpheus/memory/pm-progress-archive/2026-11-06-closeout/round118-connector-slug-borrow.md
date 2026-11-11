# Round118 connector mention slug borrowing

Dev2 clean base80799d070, perf/round118-connector-slug-borrow.
Owner54f63bedfc9aa27fa84c469b7e8c9d555f70bf1b Git merged by PM.
Single metadata.rs +50/-1: one product line borrows connector.name directly;
two contract tests preserve seven slug boundaries and independent owned label.
No public signature, private algorithm, dependency or other responsibility change.

Full history/exclusions path/crate/symbol/responsibility gate: Round12 directory/
DTO/cache/Apps-ready/network, connector-analysis policy/sanitizer, Round61
discovery wrappers and Round136 cache schema visibility are different closures.
No previous complete NO-GO for this temporary display-label clone.
Eight production slug callsites: skill-service-api app_mentions four and TUI
skills/composer/input four. Four external owned label consumers retained.
HTTP/normalization/accessible/plugin/merge AppInfo producers, eligibility,
conflicts, install URL, sanitize, cache/network and recovery remain.

Independent fixed reviewer actual harness PASS preceded baseline; actual
complete product+contract Final PASS preceded after/tests/build. No later
source change or formatting. Harness calls actual crate/private algorithm,
no duplicated slug implementation or new dependency.

System/dev/rustc1.97.1(8bab26f4f68e0e26f0bb7960be334d5b520ea452),
aarch64-apple-darwin/LLVM22.1.6. Seven prebuilt independent expected fixtures;
one warmup/assert outside each counter,1000 calls with byte equality/hash/drop
inside, final assert/printing outside. alloc/zeroed separately counted,
combined requested Layout bytes; realloc separately new requested bytes,
not delta, peak or RSS. No latency measurement.

| case | allocation before→after | requested bytes before→after |
| --- | --- | --- |
| empty |1000→1000|3000→3000|
| ASCII |3000→2000|54000→36000|
| mixed Unicode |3000→2000|23000→12000|
| Unicode only |3000→2000|15000→9000|
| punctuation |3000→2000|29000→18000|
| punctuation only |3000→2000|11000→7000|
|64KiB|3000→2000|196608000→131072000|

All zeroed/realloc/new requested bytes0. All literal/length/hash and full per-call
bytes agree. Every nonempty invocation removes one name-length clone; empty
does not regress. Normalization and final owned slug allocations remain.
Synthetic actual-method evidence does not establish online frequency, latency,
TUI installation or recovery E2E.

Validation serial CARGO_INCREMENTAL=0, --locked, same workspace manifest:
example baseline/after exit0; metadata tests3, merge2, app_mentions17 passed;
app-server debug PASS36.49s. No redundant lib check/TUI/CLI build/cache work.
Existing ts-rs alias, linker and future-compat warnings only.
Diff/lock/source/harness guards passed, >10GiB disk guard passed.
Preflight initially checked absent root Cargo.lock and stopped before Rust;
that guard failure is preserved, not reported as baseline/Cargo failure.
Correct codex-rs/Cargo.lock SHA
f142bb52cad65d0191922c8de0f9392194fd156709cb2db301b471308036a011.
Baseline disk ended128.76GiB; final128.54GiB, shared disk delta not fully
attributed to build. No hydrate or cleanup.

Logs /tmp/round118-dev2-{baseline,after,metadata,merge,app-mentions,app-server}.
{stdout,stderr}.log, rustc/hash/process/disk records same prefix.
Harness moved unchanged to /tmp/round118-dev2-evidence/round118_alloc.rs,
SHA968904dfe3b9210c9c693ddb269d09c6dc19056e77eaece45373cef2b054b7ad;
not committed, self-created empty examples directory removed, checkout clean.

Low-risk pending_capsule_delivery, batch with next tranche. Actual installed
releaseeeca21bb/source28382c7cd predates this change; no restart requested.

Delivery closeout: round119 complete desktop Capsule fcf0ecee/source628435791
installed-effective. Actual full manifest, signature, entrypoint/hash/process
chain and fresh six Done snapshot equality PASS. TUI/CLI binary installation
not included; exact evidence in round119-capsule-delivery.md.
