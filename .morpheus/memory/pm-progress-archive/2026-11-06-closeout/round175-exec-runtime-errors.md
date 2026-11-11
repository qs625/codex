# Round175: exec runtime errors

New limited NO-GO, fixed reviewer independently agrees, no open issue.
Full archive/exclusions screening found no earlier complete decision for this
six-variant closure. Environment/sample-manager and std/Tokio FS historical
NO-GOs are different responsibilities and remain closed.

ExecRuntimeResult and ExecRuntimeError belong to provider-neutral API traits;
concrete exec-server retains connection/process/HTTP state and diagnostics.
All six variants have producers: client From maps Closed/Disconnected/
HttpRequest/Protocol/Server code+message; concrete Json/RPC/connect paths supply
Other via Display. local handler code/message maps to Server, remote process
init/read/write/terminate use From; reqwest and streamed-body adapters directly
produce HTTP/Protocol errors. No complete removable capability.

Result alias is used by public BoxFuture HttpClient/HttpResponseBody/ExecProcess/
ExecBackend contracts. Concrete reexport is same type, not another wrapper.
RMCP holds typed API error through transparent From adapter; command-service
Display feeds process_failed/state.failed and read-error close/cancel paths.
Absence of direct variant matches does not erase these consumers or public
implementor/source contracts.

Source precision: API has no source/from fields, all variants source() None.
Concrete Spawn/Json/reqwest source chains are not preserved by Other(to_string).
RMCP transparent delegates inner.source(), also None; typed containment is not
a source-chain element. Preserve current classification/Display/code/message
without inventing a preserved source chain or adding one in a cleanup.

Disconnect preflight/race rejection and concrete close classification precede
API mapping; API is not retry authority. HTTP recv cleanup, unfinished remote
stream Drop and pre-header registration cancellation retain their owners.
FS ExecutorFileSystem remains a separate capability and error/cancel boundary.

Actual static roots: exec-server client cfgtest transport_disconnect_fails_sessions_
and_rejects_new_sessions; Cargo HTTP integration disconnect/Protocol and
pre-header/body-drop cancellation; exec_process dyn-backend disconnect.
API event-log tests do not cover error conversion. No tests executed this round.
Future separately authorized boundary change would need API/concrete locked
all-target checks, exact disconnect/cancellation regressions and app-server
locked debug build, plus explicit six-variant code/message/Display/source
assertions; local tests are not network recovery E2E. RMCP changes need its check.

Dev3 clean at371f992fc. Zero edits, Cargo/metadata/fmt/build/cache/worktree mutation,
commit or runtime restart. Keep enum/alias/From and nominal API boundary.
