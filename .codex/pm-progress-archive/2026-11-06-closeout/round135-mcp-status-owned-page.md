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
