# Round134 MCP status boundary — limited NO-GO

Dev1 base562b8daa2; tracked clean, historical assets retained.
Owner and fixed reviewer audited one concrete Snapshot/Inventory/response chain,
not all request processors. No product/test edits, Cargo, formatting, tests,
build, cache action or commit.

mcp-service McpServerStatusSnapshot has four maps from the real collector.
app-server mcp_processor Inventory moves these maps and adds sorted/deduplicated
server names from configured/effective/auth/resources/templates (not tools keys).
into_response owns pagination, empty collection/Unsupported defaults, core→wire
auth conversion and next_cursor. No duplicate authority can be completely
retired; nesting the four maps in a snapshot field only changes representation.
Do not move wire responsibility to mcp-service.

History search covered concrete paths, symbols and MCP status duties; batch-one
loaded-preflight/wide-inspection cleanup and old gate/fixtures do not supply a
new retirement fact. Existing inline sorting/pagination/auth/cursor tests were
read, not run; they directly construct inventory and do not establish collector
or auth/lifecycle/recovery E2E coverage.

PM read actual535–634 and accepted limited NO-GO. Separately observed owned
into_response cloning page map payloads then dropping the originals. This is a
distinct potential allocation closure for Round135, not permission to merge
Snapshot/Inventory responsibilities.
