# Round72 bounded consumer inventory

Base981550278d4633ddb8c67ba02739e33e37cf0fee. Three fixed owners, matching
HEAD and tracked clean; historical assets retained. Skill/exclusions read.
Inventory only: no edits, formatting, Cargo/cache or reviewer wake.

## Dev1 files API — historical exclusion stop, zero new candidates

Exclusions184–197 already cover this complete API/HTTP boundary (round8).
Do not count this as a new complete upload-lifecycle audit. Current API has
only lib.rs: UploadedOpenAiFile13–21, result/future23–26, header-only auth33–35,
object-safe uploader41–47, shared alias50, disabled54–64. Direct consumers
include concrete openai-files uploader/result, MCP parameter rewriting,
thread default Disabled and real app-server/mcp-server uploader injection.
No extra convenience methods/parser appeared.

Concrete and MCP inline tests are wired, but were only statically located,
not executed. Header-only auth isolates broad transport dependencies;
create/finalize HTTP phases and diagnostics remain independent per prior
decision. PM acknowledges this was an already-excluded selection, not fresh
evidence justifying a new scan. Owner idle.

## Dev3 frontend — limited NO-GO, zero candidates

Selected exactly six source files: chatCompat, shared, images,
threadSelectionPolicy, terminalDisplayPreferences, composerDraft.
Not six caller-complete audits. chatCompat owns the cwd trim/backslash/trailing
slash/exact final segment predicate; real RightPanel/git hooks/thread consumers
remain. No complete duplicate algorithm or unused export demonstrated.

shared error display/classification and images hit exclusion609; terminal
preferences hit caller-complete exclusion279. No reopening without new facts.
Images Blob/URL resource effects, selection generation/epoch/retry gates and
draft consume/annotation/goal intent exceeded pure projection scope: initial
reading stopped. Static test imports are wiring evidence only, not UI E2E.
Keep all authorities, no new public helper or low-reference deletion. Owner idle.

## Dev2 telemetry — GO authorized, implementation pending

session-telemetry concrete directory does not exist; not a deletion candidate.
Followed actual session-telemetry-api direct symbols into otel only.
tool_decision is present solely as trait272–278, disabled440–447,
otel/lib adapter297–305 and concrete events/session_telemetry782–797.
Exact Rust symbol/call and event literal inventory found no product or test
consumer beyond the adapter. Complete removal retires the unused event
capability, not just a forwarding line. Adjacent tool_result_with_tags has
real runtime_summary/export-routing test consumers and must remain.

API has no test module; otel tests/tests.rs→suite is real wiring.
Exclusion197 concerned two closure wrappers and retained tool_result;
round17 shared SSE/WS types, not this closure. No prior tool_decision exclusion.
PM accepts actual public trait/concrete source-breaking removal under internal
retirement policy; unknown external consumers cannot be ruled out by search.
Keep ToolDecisionSource public root reexport and metrics type. No helper,
compatibility wrapper, new dependency, performance claim or event migration.

Only three files authorized, including exclusive ReviewDecision/
ToolDecisionSource imports. Fixed review must precede Rust; then smallest
telemetry compile/tests and app-server debug, CARGO_INCREMENTAL=0, dev2 exclusive
Cargo window with10GiB low-water stop. No schema/CLI/cache/release. No new
mirror tests for a nonexistent implementation.

## Implementation and validation closeout

Dev2 commit162c9243062541d2ce7185ae79e85521718c731a, Git merged to main.
Strictly three files,48 deletions/0 additions. PM read complete diff and
post-merge exact Rust symbol/event search has zero hits (rg exit1 expected).
Fixed reviewer Final PASS preceded all Rust/Cargo. No source changes after
review; pure deletion, no fmt run to avoid baseline churn. Diff check passed.

CARGO_INCREMENTAL=0 serial checks: session-telemetry-api/codex-otel two-lib
check PASS; codex-otel --test tests suite::runtime_summary::1PASS/28filtered;
suite::otel_export_routing_policy::6PASS/23filtered; app-server debug PASS.
Seven existing tests prove summary and routing incl real tool-result log/trace,
not removed event execution, external API compatibility or full OTEL coverage.
Logs `/tmp/round72-dev2-{check,runtime-summary,export-routing,app-server}.log`.
Only existing linker unwind/proc-macro future-compat warnings. Final disk29.7GiB,
no10GiB low-water stop, no cache work/release/CLI/schema or full OTEL suite.
Owner clean/idle and Cargo window released.

Low-risk source change pending next complete Capsule. Installed runtime still
release4c72a606/source9cb7c65c7; source merge is not installed-effective.
No new user preference; stable fact recorded, agent rules sufficient.

Subsequent round73 complete producer/restart made this retirement
installed-effective: releasec55b2bae/source5def8498f, manifest/signature/hash/
process chain PASS and six full Done snapshots unchanged. See round73 archive
for complete evidence. Above pending statement is historical and now closed.
