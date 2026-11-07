# Round121 configuration error projection limited NO-GO

Dev3 clean basefc263fcc6, audit/round121-config-errors, clean at end.
Owner and fixed reviewer agree exact removable closure0; no deletion PASS.
Full owner archive/exclusion path/symbol/cloud-responsibility gate found no
previous complete closure NO-GO. Historical tranche26–44 defer for size/semantics
is not a complete audit. Reviewer independently checked gate classification.

config_errors helper starts at io.get_ref, walks source order and selects first
typed CloudRequirementsLoadError. config_load_error alone owns JSONRPC data:
reason cloudRequirements, errorCode Debug, typed Display detail, optional
statusCode, Auth-only action relogin. Ordinary io has data None; outer
invalid_request configuration message remains.
Typed code/message/status originates config/cloud_requirements, wrapped by
local_loader io::Error::other; cloud-requirements produces Timeout/Auth/Parse/
RequestFailed/Internal. Six real callers in thread_processor, ops, start and
turn_processor preserve their config failure timing.
Parent module/import/glob and child super wiring verified; no parallel owner.
Source traversal and wire projection are distinct duties, not generic duplicates
of session initialization mappers.

Real tests: connected thread_processor tests directly assert Auth401/relogin,
ordinary io, RequestFailed without status/action; tests/all→suite wires start/
fork/resume integration data assertions. No tests run; no demonstrated dedicated
nested-source/first-match coverage.
Desktop appServerClient creates Error with rpcCode/rpcMessage but discards data.
No desktop cloudRequirements/relogin-specific consumer found, so these fields
are not claimed to drive desktop relogin. Other clients unknown; this does not
justify deleting actual tested RPC contract.

No edits, Rust/Cargo/metadata/fmt/build/tests/cache/hydrate, commit or Capsule.
No new schema/state/durability/model-history authority. Only live config/RPC
diagnostics audited, not recovery E2E. Future justified changes need review,
typed projection/first-match regressions and relevant real request tests/build.
