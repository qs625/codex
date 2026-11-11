# Round70 bounded projection audit

Base `39acb5da427a8332014816252e970be4ff114cf8`. Four heuristic
clone groups only; no old history subtree, raw TOML merge or assembler rescan.
Read-only audits use fixed dev owners. No implementation, formatting, Cargo,
tests, cache work or reviewer wake for the NO-GO closures below.

## Assistant message constructor — limited NO-GO

Protocol `protocol/item/thread_item.rs:738` and history `basic_events.rs:21`
share the same String id/text, core MessagePhase and app MemoryCitation
Options, returning the same ThreadItem::AgentMessage through four moves.
Protocol event_item_projection callers at 93/378 retain legacy filtering,
ID sampling, text merging and citation conversion. History caller at 181
retains duplicate/checkpoint/next_item_id/ensure_turn responsibilities.

Sharing requires changing the protocol crate-private function to a public
root API through existing glob reexports. Approximate net reduction is only
13 lines, with no duplicate policy authority retired. MessagePhase and
MemoryCitation imports remain used elsewhere. Preserve the current private
constructors; no public constructor contract is justified by this closure.
Existing projection/history tests are wired but were not run and do not
by themselves prove every caller lifecycle invariant.

## File-change approval constructor — limited NO-GO

Protocol `protocol/item_builders.rs:38` and history `compat_items.rs:16`
take the same ApplyPatchApprovalRequestEvent and return the same ThreadItem.
The nine-line wrapper uses effective_display_item_id, convert_patch_changes
and fixed InProgress. Identity policy already belongs to the payload method;
sorting/kind/diff already belongs to the shared protocol converter.

History tool_events caller at 129 retains turn/upsert timing. Adding public
function/root export merely saves about eight lines. Only the approval event
import can also disappear; status/item/converter imports serve begin/end.
Do not include adjacent builders in this conclusion. Wired history
`tests::turn_state::apply_patch_approval_request_updates_active_turn_snapshot_with_file_change`
and protocol patch converter tests were read, not run; neither is approval
execution E2E evidence.

Dev3 start/end HEAD matches base, status empty, no untracked changes.
PM accepted both limited NO-GO conclusions.

## Remote-control conversions — limited NO-GO

`protocol/remote_control.rs:52/67` consumes the same notification nominal
but returns distinct public RemoteControlEnableResponse and
RemoteControlDisableResponse nominals. Both move status, installation_id
and environment_id; neither validates, clones nor performs an identity-type
bridge. Real request_processors/remote_control_processor callers at 21–31
use both traits; message_processor dispatch at 1236–1243 reaches distinct
response envelope registrations.

Envelope registrations at 785–795 retain experimental remoteControl/enable
and /disable requests and their own response types. The notification is
separately registered in support_types at 285. All three wire types own
Serialize/Deserialize/camelCase and feature-gated schema/TS export identity.
Root glob exports make aliasing a public nominal contract change.

A helper/macro/intermediate type cannot retire either real target trait or
wire boundary. Removing From moves fields back into real callers; aliasing
expands scope. Preserve both conversions. Wired app-server remote_control
suite checks enable Connecting and disable Disabled with None environment
and nonempty installation ID; static reading is not a test PASS.

Dev2 final HEAD matches base and status is empty. No source commit or
dependency change. PM accepted limited NO-GO; future contract work would
need Some/None field preservation, both real request paths and separate
serde/schema/TS/experimental gate coverage.

## Envelope method projections

PM accepts bounded GO from dev1: ClientRequest/ClientResponse/ServerResponse
methods at envelopes 159/207/1157 repeat the complete serde_json::to_value,
method tag lookup, string ownership and unknown fallback algorithm.
Macros remain separate and public signatures remain unchanged. A same-file
private Serialize helper retains serde as sole tag authority, including
complete payload serialization and errors; no variant match, static string
API, wire rule duplication or performance claim is authorized.

Real product caller is app_server_tracing::typed_request_span for
ClientRequest. Three wired support_types tests exercise the method API.
Response methods have no production consumer found but remain public APIs;
their retirement is outside scope. Dev1 starts clean at base with the two
historical untracked assets preserved.

Implemented in `311dc5079d43a60d527be12c23eba78d7c43b964`, Git merged to main.
Production +15/-27 (net -12), tests +23 (total net +11). Fixed reviewer
Final PASS preceded all Rust operations. Target rustfmt check made no changes;
diff check passed. CARGO_INCREMENTAL=0 sequential focused protocol filters:
serialize_server_response, serialize_get_account_rate_limits and
serialize_client_response each 1 PASS/258 filtered; fallback filter 2 PASS/257.
App-server debug build passed. No full-lib execution, CLI/schema/release/cache.
Existing linker compact-unwind and proc-macro future-compat warnings remain.
Logs `/tmp/round70-dev1-{fmt,server-response,rate-limits,client-response,fallback,app-server-build}.log`.
Tracked clean, historical untracked retained; final disk about30.8GiB.
## Complete Capsule installed delivery — round69/70

Canonical full producer source `9cb7c65c7a1ae521aaad8385f5e033e6dcc47e4f`
built frontend and release app-server. Release
`sha256:4c72a606b8370080334b4b16c35bfafb4eb4a0a865f09ac1c5a01b24e1cffbd3`.
Candidate signature/entrypoint/manifest/hash passed before one restart request.
The call was interrupted by the actual restart; persisted state proves completion.

Actual installed manifest equals the complete candidate, including source.
Control revision548614, selected==externalCurrent==directChild release.
MorpheusLauncher22263 → payload8289 → app-server8297; paths match selected
artifact and manifest. Deep strict signature passed; app-server SHA256
`a775d1b0f8baa59810818ccc1d795f2277243140e173fbd3a06d93160cae0254`.
No lastDiagnostic key after this new-release switch; this does not fix the
separately blocked same-release stable-Launcher classification issue.

All six full Done snapshots strictly equal before/after. Fresh baseline was
captured after all owner sync followups; task_started counts149/42/172/69/158/62,
user counts1/1/1/1/3/1, all abort0. Current /self resumed. No test rerun needed.
Initial verification harness asserted the wrong Launcher name substring
`runtime-launcher`; it failed despite correct installed identity. Corrected
assertion uses actual signed-shell MorpheusLauncher path and passes all checks;
no second restart or product patch.

Evidence `/tmp/morpheus-round70-{build.log,capsule.json,before.json,after.json,control.json,processes.txt,verification.json}`.
Three dev checkouts ff to source commit before baseline, tracked clean, historical
untracked preserved; no cache hydration. Progress completed entries compacted.
