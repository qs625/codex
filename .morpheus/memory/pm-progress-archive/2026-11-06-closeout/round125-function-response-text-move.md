# Round125 owned function response text candidate

Dev2 clean baseedd264e49, perf/round125-function-response-text-move.
Owner/fixed reviewer limited audit GO, not actual implementation/measurement PASS.
Full archive/exclusions/pre-delivery symbol/path/crate/same-responsibility gate
distinguishes Round112 default code-mode content joining, Round110 JSON constant
success and older typed output adapter retention. No complete prior NO-GO for
owned single InputText folding; old authority decisions remain.

Private helper has three concrete callers: FunctionToolOutput, ApplyPatchToolOutput
and ExecCommandToolOutput to_response_item. Function body producers span real
tool domains and dynamic/code-mode contents; trait default code-mode projects
through response, whereas ApplyPatch/Exec have separate overrides.
Upstream &self clones remain necessary for repeated use and other projections.
MCP/JSON/image output implementations and post-tool-use response contracts stay.

Candidate only output.rs three product-line changes: mut owned body,
as_mut_slice match, mem::take single text instead of clone. Empty/multi/image/
mixed directly retain ContentItems(body), no Vec reconstruction. Custom routing,
name None, call ID and all success Option facts retained. No trim/join, public
API/dependency/schema/state/helper addition. Nonempty single text should save
one final clone, empty should not regress; not an established benefit yet.

PM authorized temporary actual source include + same-module private wrapper
harness preparation only. Separate helper and concrete counting, independent
full response expected, routing/metadata/empty/Unicode/large/multi/image/mixed,
retained input/hook/default code-mode checks. No algorithm copies/new product
API or framework. System/dev, prebuilt fixtures/expected, fixed hash/drop;
helper input cloning outside, concrete upstream cloning inside the counter.
Independent actual harness PASS then PM baseline window before Rust; product
edit and actual diff review require separate authorization.

Implementation closeout: ownerb5d09c83e96e1083ce2c55b00c1bf958f1f939bb
Git merged by PM, only output.rs +138/-3. Three product changes as proposed;
two connected tests cover72 helper golden assertions including whitespace and
actual Function repeated source/hook/default-code-mode. No public API change.
Independent actual harness and actual complete product diff Final PASS before
Rust baseline and after/tests/build respectively; no review-after drift/fmt.

Temporary211-line harness includes actual output.rs with same-module wrapper;
no algorithm copies or product API. Ninety paths: helper63, Function21 and
ApplyPatch/Exec3 routes each. Fixtures/full independent expected prebuilt;
helper110 owned inputs prepared outside counter, concrete upstream clones inside.
System/dev N100+10warm, actual call+serde FNV writer digest+result drop counted;
full object/assert/printing outside. Wire hash does not serialize success/None
name; independent full PartialEq verifies internal metadata. Fixed Exec250ms/
chunk/hello golden and override JSON; Function source/hook/code-mode verified.
alloc/zeroed separately, combined requested Layout bytes; realloc separately new
requested bytes, not delta/peak/RSS. Same toolchain/profile/harness before-after.

| layer/case | alloc before→after per100 | requested bytes before→after |
| --- | --- | --- |
|helper empty/single-empty/multi/image/mixed|100→100|700→700|
|helper single Unicode10B|200→100|1700→700|
|helper single64KiB|200→100|6554300→700|
|Function empty|100→100|700→700|
|Function single-empty|200→200|3900→3900|
|Function single Unicode|400→300|5900→4900|
|Function single64KiB|400→300|13111100→6557500|
|Function multi|400→400|7700→7700|
|Function image|300→300|6500→6500|
|Function mixed|500→500|13500→13500|
|ApplyPatch fixed|400→300|5700→4800|
|Exec fixed|1200→1100|52000→41200|

Each row applies to all relevant payload/success routes. All zeroed0; Exec
realloc100/new requested19200 unchanged, other realloc0. Every nonempty single
saves exactly one allocation and text.len requested bytes per call; all empty/
non-single unchanged. Upstream clones/Vec/call ID/format/serde/final outputs stay.
Synthetic results do not prove online frequency, latency, whole adapter/hook or
recovery E2E, nor zero allocation.

Serial CARGO_INCREMENTAL=0 --locked commands passed: example baseline/after,
codex-tool-service lib output::tests2 passed/121 filtered, app-server debug14.50s.
Only selected tests ran although full lib-test target compiled5.07s.
Existing linker/future-compat warnings; no all-suite/CLI/cache/hydrate/fmt.
Source/harness/lock/HEAD/diff and2s disk>10GiB guards passed; final123.96GiB,
shared252MiB change not fully attributed to build. No execution failures.
Logs /tmp/round125-dev2-{baseline,after,tests,app-server}.{stdout,stderr}.log,
comparison/rustc/hash/disk same prefix. Harness moved unchanged to
/tmp/round125-dev2-evidence/round125_alloc.rs, not committed, SHA
fb840a7d9c92edb5ef2d7dd37924aae713a314b8d687e44b7f1ea69cd64e7de4.
Owner checkout clean. Low-risk pending_capsule_delivery; actual installed
3151ded4/source4fecdce4c predates this change; no restart requested.

Delivery closeout: round126 complete desktop Capsule30467259/source8993c2f5b
installed-effective. Actual full manifest, signature/hash/process chain and fresh
six Done snapshot equality PASS; see round126-capsule-delivery.md.
