# Round110: constant JSON output state removed

Owner dev2, branch refactor/round110-remove-constant-json-output-success.
Base4e8cb3696968cd992ded6010c3c9251e9c2cac6d.
Commitf25ee8474c2be8eddb4dedfe3f72c57b0bfbebdf, PM Git merged.

Independent history/constructor/mutation/child/alias/trait inventory proved all
legitimate JsonToolOutput values had success Some(true). Earlier with_success
retirement did not substitute for this proof. No Default/Deserialize/other
literal/mutation/unsafe/generated constructor; Clone copied the constant.
Real memory and schedule tools use new. Unwired event-command source was
distinguished from actual module reachability.

Single file tool_output.rs +52/-8: remove field, new stores value only, logging
returns true, response payload success metadata remains Some(true). Hook and
code-mode still return original JSON values; Function/Custom, IDs and body
preserved. Other ToolOutput/MCP implementations untouched.
PM accepted derived Debug losing success text and unpromised layout changes.
Legitimate PartialEq remains equivalent, Clone continues cloning value; no ABI,
measured size or performance claim. Public new/trait/alias signatures unchanged.

Fixed reviewer first blocked fixture insertion-order mismatch under
serde_json/preserve_order feature unification. Owner reordered fixture count then
items, preserving product behavior. Final complete diff re-review PASS preceded
Cargo at2026-11-08 00:28:47+08; no later code edits or fmt.

Serial CARGO_INCREMENTAL=0, manifest codex-rs/Cargo.toml, --locked:

- test -p tool-types --lib
  tool_output::tests::json_tool_output_preserves_response_and_hook_contracts:
  exit0,1 passed/25 filtered; /tmp/round110-dev2-contract.log.
- check -p codex-tool-service-api --lib: exit0,4.16s;
  /tmp/round110-dev2-tool-service-api.log.
- build -p app-server --bin app-server: debug exit0,35.85s;
  /tmp/round110-dev2-app-server.log.

Test uses public new/dyn trait, nested JSON/null/false, logging, complete
Function/Custom ResponseInputItem including JSON text/call_id/name/payload
metadata Some(true), hook/code-mode and repeated reads. Does not assert private
layout or Debug text. Payload metadata is not claimed necessarily serialized
onto provider wire. Local test is not product hook/dispatch/provider/persistence
or recovery E2E.

diff check passed, committed checkout clean. Existing linker/future compatibility
warnings only. Two-second disk/lock/diff guards passed,minimum133.607GiB.
No hydrate/copy/clean/release/metadata/all-target/fmt.
Low-risk pending_capsule_delivery; installedbba8ab97/source59a29da5b does not yet
include this change.

Delivery closeout: round111 complete Capsulec0f028ad/source5867ba2fb installed;
actual manifest/signature/hash/process/control and six Done snapshots PASS.
Installed-effective,pending cleared; see round111-capsule-delivery.md.
