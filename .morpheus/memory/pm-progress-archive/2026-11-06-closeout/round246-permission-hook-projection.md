# R246 PermissionRequest message projection limited NO-GO

Dev2 basecb34a7629, fixed reviewer independently agreed; no open issue.
Only parse_permission_request → permission_request_decision in output_parser.rs.
Full exclusions/archive path, symbol and broad permission-hook-output screening;
R245/R65 and prior hook authority records read. No exact previous complete NO-GO.
This conclusion uses current closure evidence, not a whole-hooks caller audit.

Deny borrows message then trimmed_reason/to_string creates final owned normalized
output. Missing/null/empty/Unicode whitespace generates default literal owned
message. No independent temporary String copy. Allow ignores message entirely.
Changing helper to consume owned input still needs final to_string; retaining
buffer requires extra trim branches/in-place mutation or boundary work, no net
simplification in this brief. Before=after; deletion set empty. This does not
claim every future trim optimization impossible.

Preserve universal continue:false → stopReason Some (including empty) → suppress
priority, then updatedInput Some → updatedPermissions Some → interrupt:true.
Invalid means no decision. Top-level null deserializes to None; {} and [] Some.
Actual events consumer warns before invalid/valid output; run any-deny priority
and runtime started/run-await/completed/decision remain. parse_json/R245/schema/
public API/trait/approval/execution/recovery untouched.

Zero owner edits, Rust/Cargo/fmt/build/test/probe/A-B/cache/new-checkout actions.
Read existing reserved-field3 and event resolver3 test wiring, did not execute;
no dynamic full trim-boundary or safety/recovery E2E claim. No second candidate.
R245 remains separately pending_capsule_delivery.
