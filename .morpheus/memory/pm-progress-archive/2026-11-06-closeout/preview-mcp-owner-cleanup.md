# Preview save owner and MCP API cleanup — 2026-11-07

dev `edda298d4d4078415046732e7031d712801f929b`: two production/two existing
test files, 4 additions/56 deletions. Remove rememberSavedProjectFilePreview and
call rememberProjectFilePreview directly after the unchanged controller root/path
gate. Same captured values, setPreview timing and null-root memory identity.
No new refs/state/framework/source-test or IO/edit/watch/LSP change.
Fixed reviewer PASS; four focused files 149/149, tsc0, Vite and diff check PASS.
Logs `/tmp/owner-dev-save-memory-{tests,tsc,vite}.log`.

dev3 `2119f0cae660ba2d0a8977fc1fc466fdae051fda`: two files/22 pure deletions.
Remove McpServiceApi::refresh_servers_now declaration and unused forwarding impl.
Real dependency/Session refresh_mcp_servers_now and queue/deferred/start/cancel/
cache remain. Fixed reviewer PASS; queued/deferred test1, debug app-server build,
exact symbol residual search and diff check PASS. Not remote-refresh E2E.
Logs `/tmp/mcp-refresh-forwarder-validation/`.

Canonical combined source `8811fbe8c41fb1aa189cf331f9fa80a79e1a0ecc`.
Full producer and deep/strict signature pass. Installed release
`sha256:3f8f8349b47412b36863d742597306141495547df5d9e5baa7c9f223a1b46388`.
Control548510, current/selected/directChild agree, diagnostic absent.
Launcher22263 → payload84273 → app-server84284; exact artifact paths.
Installed signature/hash PASS:
`199b502dffbdd9709604f39121638617f05d18a00442fd66574ea009394eeef8`.
Six Done full statuses and task_started/user_message/turn_aborted counts unchanged.
Evidence `/tmp/morpheus-preview-mcp-{capsule,before,after}.json`.

Actual Electron CDP3f8f8349: own root scratch text file opened through file tree,
edited, Save clicked, disk bytes verified exactly `preview cleanup saved`.
Ordinary fill failed because Monaco uses native EditContext; clicking its hidden
input also timed out and Save stayed disabled. Correct locator.focus + keyboard
input enabled Save and the real write passed. These automation errors are not
counted as product failures or successful save attempts.
Sequential switch to /mem showed no scratch content there; returning to /self
and its explicit file tab showed saved content. This is UI/save/root navigation
evidence, not an installed concurrent-save race proof or direct introspection of
root-memory internals. Relevant source/reviewer invariants and focused tests
remain the evidence for unchanged captured gate behavior.
Own scratch deleted after verifying expected bytes; scratch and temporary /mem
workspace tabs closed, original /self/Thread Analysis restored, reload console0.
No user file edited or model input sent.

Before audits dev3 idle debug/incremental alone was deleted after no Cargo/rustc
process check: du23.46GiB, actual system free4.64→22.84GiB (+18.20GiB APFS).
No deps/source/artifact deletion, no hydrate/profile changes.
