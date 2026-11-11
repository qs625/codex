# Round80 default HTTP client — limited NO-GO

Base9ac04ade26c3442b2506e0e403ba4486114cb610. Dev1 matching HEAD, tracked
clean before/after, historical two assets retained. Skill/full archive exact
public names/path preflight no prior closure. No edit/fmt/Cargo/cache/reviewer.
Prior transport dispatch/SSE/retry/body work not reopened.

## Actual direct consumers

default_client client21/new26 is used internally/create150, transport40 and
login revoke test200. get30 serves TUI updates/chatgpt/test; post37 analytics/
login refresh/revoke; request44 serves get/post and transport62. No Deref/
DerefMut: references resolve to wrapper, not reqwest methods via dereference.

Builder55/new62 constructed by client.request49; map70 serves setters.
headers78 analytics/chatgpt/transport; header82 analytics/chatgpt/refresh/revoke;
timeout99 same and transport; json103 analytics/login; body110 transport73;
send117 all real callers, with send-time trace headers and result diagnostics.
Only bearer_auth92–97 has no caller found: thin map to reqwest setter.
Display import is exclusively its generic bound (corrected owner followup);
trace % formatting does not need this import. Removing setter+import still
retires no independent strategy/algorithm, so no sufficient GO.

create148→build153→try168 are live construction/fallback boundaries.
try owns default headers, sandbox no_proxy, cookie installation and custom CA;
build preserves two WARN/cookie fallback stages then reqwest fallback.
Build callers include files/model factory/cloud tasks/backend/login;
create callers analytics/chatgpt/login/TUI. Removing Result API would move
actual diagnostics/fallback, not delete redundant authority.

Root aliases20–29 are same definitions, not duplicate body algorithms.
Neutral names have no consumers beyond README118–122 migration guidance;
README124 explicitly preserves old compatibility names and prefers neutral
exports for new code. Login glob propagates aliases. No responsibility benefit
from deleting documented public source contract.

## Wiring/limits and closeout

Inline default-client tests206 cover current trace context225 and actual
default-header request263. Login revoke injects wrapper in existing tests.
Static wiring/call reading only, no PASS; not full HTTP/auth/CA/cookie/transport/
network/log safety/external API audit. No behavior bug claim.

PM accepts limited NO-GO,0 sufficient candidates. Keep client construction/
fallback, private builder map and send diagnostics with original owners.
No implementation or Capsule work; audit queue compacted. Existing stable
architecture/agent rules sufficient, no new user preference.
