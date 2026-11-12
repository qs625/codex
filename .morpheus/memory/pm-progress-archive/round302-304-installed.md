# R302 runtime fixes / R303 research / R304 Browser — 2026-11-12

Complete Capsule `6b138394a00838d724f0912ec029f13796912715c37b8abdf5705c73066cdb04`,
source `55687a92bd167ac0681585adc0ff7d798317658a`, built canonical with pinned fork.
Restart and exact288entry manifest/hash/symlink/signature/control PASS.
Actual payload52151/app-server52163 belong to selected release.
Evidence: `~/.morpheus/analysis-artifacts/round302-304-delivery/`.

## R302 confirmed defects

- A `ecfab37098fe2d9f694bcb03eedbff4e803e2eb3`: stale rollout metadata could overwrite
  canonical lifecycle after the true owner wrote final, leaving legacyfinal/canonicalactive.
  Exact old SQL interleaving reproduced it. Remove status write from upsert conflict;
  retain insert initialization and authoritative set_thread_status. State48/debug53.59s PASS.
- B `9e98037681126d68a67660641875eb09ea986c18`: transport stream opening had no idle
  bound before headers. Reuse provider stream_idle_timeout per opening attempt, emit
  existing typedTimeout/retry, do not limit successful body or total normal generation.
  Opening3/SSE6/debug19.25s PASS; owner old/new loopback comparisons preserved.
- PM verified both committed paths and exact reviewed hashes before Git merges.
- PM independently ran installed release binary in isolated HOME/MORPHEUS_HOME,
  private stdio and loopback fake provider.250ms fixture: preheaders1.3s3requests,
  cancel44ms interrupted; SSEidle3requests/cancel73ms; slow0.959s>250ms completed.
  All3DB canonical/legacy statuses equal. No real provider credentials/history touched.
- Actual reviewer cancellation before install returned livefinal/interrupted while
  DBcanonicalactive persisted; current restart starts a new real active turn and both
  DB columns agree. This does not prove review progress or that every stall is fixed.
- Historical5h exact phase remains unknown; auth/queue/pre-opening phases are outside
  this bounded opening. Reviewer new turn12:13:49 initially had no ACK/output; separate
  read-only phase investigation continues, no repeated briefs or frontend idle timers.

## R304 Browser toolbar

`c31623c5e2461b269e30fe9775c9cd92a2354854`,4reviewed committed hashes matched.
Manager/workspace form URL centered, Go then Annotate far right; <=480px actual
panel container places navigation on first row and URL/Go/Annotate second row.
Focused18/tsc/Vite and fixed review PASS. State/bridge/native lifecycle unchanged.
Installed425px panel: toolbar78px, URL293px, Go then Annotate on second row.
Native viewport begins209px below toolbar bottom159px, no overlap. Created only
temporary default newtab for measurement; closed and fresh count0 verified.
Console0errors. Broader900/410/320 variants/keyboard/gates remain isolated tests.
31history snapshots compared; dev2 and designer changed by real delivery/recovery
turns,29others equal including already absent records. No claim all31unchanged.

## R303 Codex MCP research

Read-only report `~/.morpheus/round303-evidence/brief.md`, full REA evidence retained.
Actual `/Applications/ChatGPT.app` metadata/signature identifies Codex26.1103.41825.
Bundled helper speaks MCPstdio to agent and framedJSON-RPC over0600Unixsocket to
desktop dynamic tools. Desktop creates/listens/disposes socket; helper stdin/signal
cleanup. Default plugin disabled; exact runtime spawning parent not observed.
No HTTP MCP port in this helper chain. Partial graph/native integrity mismatch and
static-only limitations explicit. No execution/config modification/credentials.

Provider/language/account/nav R295 remains revised design only, awaiting actual
fixed review output; not included as product implementation in this capsule.
