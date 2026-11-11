# Round117 policy parser error history gate

Dev3 clean base794423c8d, branch audit/round117-policy-errors, clean at end.
Full archive/exclusions symbol/path/responsibility search found round23
(06fc5a876) and round85's explicit stop for the same candidate.
Fixed reviewer independently confirmed gate applicability; no new audit or
implementation PASS is claimed.

Limited corresponding source check: API Error→parser Error adds location and
Starlark source, with_location fills only absent positions; location projects
Starlark filename and one-based line/column. These are the existing excluded
responsibilities. No new responsibility/consumer evidence justifies reopening.
Original API rule error vs parser location/source authority remains.

No new complete producer/consumer/test inventory; no assertion that all
consumers remained unchanged since the historical audit. No source/test edits,
Rust/Cargo/metadata/fmt/build/test/cache/hydrate, commit or Capsule requirement.
No removable closure or accepted API cost. Owner idle.
