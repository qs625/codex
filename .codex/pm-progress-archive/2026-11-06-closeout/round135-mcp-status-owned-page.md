# Round135 MCP status owned page allocation candidate

PM actual-source observation: into_response consumes inventory yet clones selected
tools/resources/templates from its maps, then drops original maps. Candidate is
mut self plus three remove lookups; names remain cloned and auth remains read as
before (Copy, not an allocation benefit). R134 type-boundary NO-GO retained.
Dev1 base562b8daa2; owner and fixed reviewer conditional candidate GO, no actual
implementation or measured benefit yet.

Real collector produces four owned maps, RPC owns the snapshot, from_snapshot
builds names from five sources through BTreeSet then into_response sends an owned
wire response. Payload types are the actual protocol types with String/JSON/Vec.
Only production inventory constructor ensures unique sorted names; two inline
test constructors also unique. No actual duplicate-name consumer contract found.
If real duplicate inputs appear, stop/reassess rather than adding guards to hide
remove's second-read default behavior.

Keep window errors before lookups, page slice order/range/default limits,
empty/default payloads, auth fallback/conversion, next_cursor and tools-only
exclusion from names. No await/lock/callback in helper, no custom payload Drop.
Moving inner HashMap can change iteration/wire byte order: typed unordered map
equivalence is the contract, not exact serialized bytes. Upstream collection,
name clone, response Vec and cursor costs remain.

Full history gate covers concrete and old MCP status/owned clone/allocation
responsibilities; prior fixture/preflight, refresh/fileParams and other-page
audits do not constitute this closure's complete NO-GO. No broad MCP re-audit.

PM authorized only temporary actual-helper A baseline harness preparation:
mechanically extracted contiguous Page/window/Inventory/names code with actual
protocol/app-server-protocol/mcp-service types, source hashes and independent full
typed expected fixtures. Single-thread System counter, allocations/realloc and
requested bytes; count actual call plus remaining inventory drop, response drop
outside. Input preparation/clones/serializing/assertions outside. Cover empty,
missing, invalid cursor, small/8KiB nested payloads, one/multiple/full selected
pages and large offpage controls. No Rust execution before actual harness
reviewer PASS and PM baseline window. No product/test edit authorized yet.
No production latency/frequency/RSS/peak/provider/recovery E2E claim.

Actual A-only harness fixed reviewer Final PASS; PM read full main273 lines,
prepare132 lines, README/audit/manifest. Contiguous actual block507–636 SHA256
f6a9bcf7e0f5d77f7c6458334657b14b5b55feba788569c3cefddeb0e942a807;
main6cda973d125ff580f3656c74ff51e6586b00bc3eb99ed245e1d3f89d47c5f6ce.
Seal and full identities in /tmp/round135-mcp-status-baseline/reviewed-files.json.
18 warmups outside counting,18 cases x4=72 measured windows, not100 samples.
PM authorized offline seed-derived lock resolution/audit then locked A-only run,
only if resolved identities remain exact source subset plus temporary root.
Read/report retained dependency edges and prune differences, freeze resolved lock
and actual toolchain identity for after. Separate temporary empty target,
dev opt0/debug0/incremental0/jobs2; max20GiB added and free>=90GiB,2s guards.
No fetch/hydrate/product edits/B authorized. Baseline outcome pending.

Execution attempt: preflight first stopped on du of absent target; corrected to
zero only after PM authorization. No Cargo occurred before that correction.
Then generate-lockfile --offline exit0 but exact identity audit rejected152 new
identities (first aho-corasick1.1.5 versus seed1.1.4). Seed1308 packages,
generated641 including root;820 pruned. Failed lock SHA256
77186aa3e4545ae1d68bd7797bfa5c7148107980af86cf1f50beae1f9c6e3b9c,
not an accepted baseline lock. No lock-audit.json success report, build/run,
72-row baseline or product edit. Five unused-patch warnings retained.
Logs/window.sh and logs/lock-drift-readonly.json preserve failure evidence.
Target remained absent, minimum free124353572KiB. Frozen toolchain rustc/cargo
1.97.1; actual versions/paths/binary hashes in preflight/before-lock logs.

Cause: generate-lockfile recomputes compatible versions rather than conservatively
retaining the seed. Proposed limited recovery restores seed and uses offline
cargo metadata resolution, retaining original exact-identity audit without new
pins/versions/fixture changes. Static reviewer command review pending; no
metadata execution authorized at this checkpoint. Product hypothesis unresolved.

Finite recovery command reviewed and authorized, stage exit0. Failed lock
archived unchanged; seed-preserving offline metadata resolves633 packages:
632 exact seed identities plus temporary root,676 pruned. Lock SHA256
77d589bb3ab63deb020055242438b689f03a805df5daa487f1716e66a1845fbe.
156 textual dependency-edge changes normalize to68 disambiguation-only and88
semantic prune changes,175 removed edges,0 added/replaced. Owner inspected full
lists; PM independently normalized all edges and confirmed counts. Not a claim
of full-workspace feature equivalence. No fetch/compilation, target0KiB.

Initial lock audit passed and wrote report, but repeat audit falsely failed:
removed_seed_identities was list[tuple] in memory versus JSON-loaded list[list].
Lock unchanged, JSON-normalized report equal. Owner stopped without deleting
report or changing seal. PM authorized one JSON-native list conversion at report
construction, preserve old audit/seal and report/lock, fixed reviewer re-review
and two repeated Python audit passes before A-run authorization.
Real helper/fixtures/profile/toolchain remain unchanged. No A baseline yet.

Single audit correction reviewed Final PASS: sorted tuple identities converted
to lists when constructing report. Other eight sealed inputs and existing lock/
report bytes unchanged; old audit/seal archived. Two repeated Python audits
exit0 with identical stdout. New audit SHA256
b92dd7e4b00ac4a8a8e8a2d32fedf783cb52c1b0e91e4fb8878b863badf58757;
seal acf4902cc941cb679dfb4bab44854ae22295a7b2cb5a3f83dd9b16618a000ea3.
PM now authorized locked/offline A-run with frozen identities and original
disk/semantic guards; no product/B edit authorized.

A baseline established exit0,18 cases x4=72 rows with full typed expectations,
4-batch counts identical. Cold compile2m10s is build time, not helper latency.
Target1,736,492KiB, minimum free122,752,108KiB (~117.07GiB),65 capacity samples.
Unused patches5 and original extracted error-code dead_code8 warnings retained.
All identity/lock/seal/toolchain gates pass. Summary and actual logs in temporary
directory baseline-a-summary.json, baseline-a.stdout/.stderr.
Per-call alloc/requested bytes: full-small284/41221, full-large284/155461,
one-rich128/67662, middle-multi146/78453, last-multi139/19752,
last-one13/1111, offpage-small/large both128/18702.
Empty/equal-total0; missing2/135; default-first3/138; invalid1/32;
range errors1/68. All realloc/zeroed counts zero.
These are baseline costs, not savings.

PM accepted baseline and authorized only mut self + three payload remove changes,
single-file minimal inline contract, and B extraction/pair audit preparation.
Names/auth/page/sources remain unchanged. Preserve original A fixture/main/lock
and assert B comes from current product with exact white-listed changes; A is
checked against Git base, B against current reviewed source. Independent actual
product/tests/B harness review required before after/tests/build execution.

Actual single product file +103/-5 (including manually wrapped inline rich
from_snapshot paging test), reviewer Final PASS. Pair seal
bee8c51c62f6a7e0a7d55c8f9c47eb0c411dc0334ebcd28677c376c6766094ae;
product source fefa64583a9d4a06ee1a93d4e86c0a364e277a0d9fd91941dd7bd36ebc344007.
PM read product/tests, pair instructions/audit/window and exact projection/main
diffs. B only changes module adapter/variant label outside frozen fixtures/
counter/expected; A preserved against Git base, B against current actual diff.
Both manifests/locks/error source byte-identical, actual types unchanged.
Final serial window authorized: B72 rows/semantic+benefit/no-regression controls,
then inline mcp_status_4, real RPC suite::mcp_server_status::3, actual app-server
debug build. Product native dev/test debug0/incremental0/jobs2/locked/offline,
separate ordinary target; both targets combined<=20GiB and free>=90GiB,
2s monitor. No CLI/release/hydrate/fmt/full suite. Results pending.

First B attempt: actual Cargo exit101 before compilation, zero stdout rows;
nested after/ crate requested lock update despite byte-identical manifests/locks.
No lock change permitted, no tests/build started. Preserve after-b logs and
logs/after-b-exit-code as authoritative failure. Runner incorrectly printed
success/shell0 after Cargo101; outer row assertion rejected it. Do not report
this as B semantic failure or measured benefit. Pair/source/locks unchanged,
combined target1.656GiB, minimum free122736224KiB, ordinary product target absent.

PM authorized preparation only: freeze original A main in explicit archive with
same SHA, use active B main/actual_b in the original A Cargo root while retaining
manifest/lock/cwd/profile; update pair authority mapping transparently. Preserve
nested-root failure files. Runner failures must explicitly exit, not depend on
errexit, and require Cargo0 plus72 typed output rows before any next stage.
Independent actual method/runner/seal review required before retry. No Cargo or
product changes authorized by this repair step; product diff already reviewed.

Same-root method plus explicit runner failures reviewed actual Final PASS,
seal19808c88d7496ba982f45e59aba8c9e0dc4da2bef1515a435391dc0500e2473d.
A main frozen under frozen-a/src/main.rs with original hash; active B main and
actual_b exact reviewed adapters. Original lock/manifest/profile/Cargo root/cwd
preserved. Retry still actual Cargo101 before compilation, zero rows, lock
update rejected. Monitor0 and both inner/outer runner101 correctly propagated.
Known nested-root variable is therefore not a demonstrated cause. No weakening
of locked, metadata re-resolution, dependencies, fixtures or profile.

All product validation remains unexecuted: inline4/RPC3/app debug never started.
Pair/source/index/locks unchanged, combined target1.656GiB, minimum free
122698620KiB (~117.01GiB). A baseline remains valid; B comparison absent.
No allocation benefit or performance NO-GO can be inferred.

PM ended the bounded attempt as measurement-method-blocked, not optimization
accepted/rejected on performance. Authorized only exact owned diff archive and
precise mcp_processor.rs restoration, preserve historical assets and all
experimental files/logs/targets. No unvalidated product commit or merge.
Reviewer read-only rollback/evidence closeout pending.

Termination complete, fixed reviewer read-only closeout PASS. Exact owned patch
archived unmerged-product.patch SHA256
d0be66c4f3173e6c9dd1e9a36fbd5e1d28872a5f8857d8058ed3b7c0caba725a,
byte-identical reviewed diff. Only mcp_processor.rs restored to HEAD; restored
source SHA256 ac40984978de6905ccd03ec7dc3b28f57722c47a0f9a86bc7904a9e60b7614ee,
same as Git base. Dev1 tracked/index clean, two historical asset directories kept.
No product commit/merge/install. termination-before/after.json and38 recorded
evidence hashes retained along with all experimental targets/logs/scripts.
Postrollback B-current-dirty guard no longer applies; not claimed PASS.
Future reopening needs a new measurement-method brief, not an assumed speedup.
