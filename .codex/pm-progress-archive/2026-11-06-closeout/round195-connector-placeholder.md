# Round195 owned connector placeholder construction

Dev3 baseline0b0eaf564; 2c8241715117bd09896a22576b1b4f776fbd8c7e Git merged.
Only merge.rs constructor+4/-4: build URL borrowing owned input, clone once for
final name, move input into final id. Three clones become one; two final owned
fields/URL remain. No signature/DTO/helper/cache/dependency or other clone edits.
Two production consumers (direct/function item), two local tests and MCP fallback
test; API/concrete public paths preserved. All13 AppInfo fields/raw URL/placeholder
canonical replacement preserved, no merge/filter/sort/dedup policy changes.
Full history/exclusions retain DTO/HTTP/cache/R118 slug boundaries, no same
temporary clone complete NO-GO. No tempfile dependency cleanup.

Fixed candidate/measurement-plan GO; actual temporary harness PASS before baseline
Cargo; baseline before product edit; actual product PASS before after/tests/build;
final commit PASS. Temporary example calls actual public helper/real URL/AppInfo,
not copied business algorithm. TLS Cell allocation counting region excludes inputs,
output Vec, assertions, formatting/printing/drop; complete independent literal
field/URL oracle and name mutation independence checked outside counting.
8cases×1000calls, explicit jobs2/incremental0/devdebug0/testdebug0, rustc1.97.1,
dev/test unoptimized. Same harness SHA256
c2b0e04cdc70ccf11780fb8d79eb2a09239a021ac151a80098d470ce4d135e7c,
same lock hash7689d219acc088da1f3f3b0817bd2c98923bca36274340070b468d060ac6b477.
Explicit env recorded, not proof of every ambient environment variable.

| case | alloc before→after /1000 | requested allocation bytes before→after |
| --- | --- | --- |
| empty | 2000→2000 | 55000→55000 |
| ASCII | 6000→4000 | 107000→85000 |
| Unicode | 6000→4000 | 79000→67000 |
| mixed | 6000→4000 | 80000→68000 |
| raw special | 6000→4000 | 83000→69000 |
| 64KiB | 6000→4000 | 327732000→196660000 |
| spare | 6000→4000 | 107000→85000 |
| empty spare | 2000→2000 | 55000→55000 |

All fields/literal URL/ownership equal in all cases. Nonempty per call saves2
allocations/2×ID byte length requested; zeroed0, long realloc2000/new requested
196683000 unchanged. Spare input cap4107 now retained in id versus11; empty
spare4096 versus0. Final name unchanged. PM accepts owned capacity reuse; not
retained-memory/peak/RSS reduction, online frequency/latency or full allocator
observability equivalence. Pointer reuse diagnostic is not API guarantee.

Existing merge2PASS/10filtered, metadata3PASS/9filtered, MCP exact fallback1PASS/
148filtered, no failed/ignored. MCP expected also calls helper, so path coverage
only; independent oracle and existing merge assertions establish value behavior.
App debug exit0. Baseline wall6.17s; after3.25/merge1.78/metadata0.65/fallback74.66/
app68.48s, not performance latency comparisons.
Evidence /tmp/round195-connector-placeholder: baseline/after JSON, hashes,
environment, command/results JSON, logs/stdout and moved round195_alloc.rs.
PM read actual harness, baseline/after values, hashes, diff and test summaries.
ts-rs file_id/user_prompt alias warnings on helper/test runs retained; app linker
__eh_frame/future proc-macro-error2 retained; fallback no warning.
Disk50→49GiB free/memory-pressure free67→65%, no guard triggered.
No new tests/fmt/cache/metadata/release/new checkout. Final tracked clean.
Local synthetic actual-helper proof not recovery/UI/Bazel/cross-platform E2E.
Pending batch Capsule delivery with R194; installed R193 source98f1efddb excludes
both source changes. No installed-effective/equivalence claim.

R196 closes historical pending boundary: complete build/restart verified
installed-effective actual sourceb46f52a5a/releasec817397f. See round196-batch-delivery.md.
