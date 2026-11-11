# Plugin projections and memory startup cleanup — 2026-11-07

dev2 `dc7804e2cca2fc6336ed2897cc657cbc67216fa4`: delete plugin-service
projections.rs (60 lines), its mod and five exports (6 lines). Complete workspace
inventory found no consumer; actual PluginRuntime methods and display callers
remain. Manifest/MCP parsing, reads, warnings, trust and dependencies unchanged.

dev3 `77b9e99057f43ea88e335dba78d0d4a4e62e996f`: three files, 29 deletions.
Remove run_stdio_server → run_server unused transport conveniences, exports and
exclusive imports. Retain MemoriesMcpServer handler/backend/schema/tests and real
memory extension tools. No parse/empty input/best-effort/consolidation changes.

Both fixed reviewers PASS. Actual plugin mentions::tests 9/9 and memory mcp::
backend/schema tests 38/38 pass; both debug app-server builds, residual symbol
searches and diff checks pass. Initial plugin mentions_tests filter matched zero
tests and was corrected, not counted. Memory tests are not stdio end-to-end.
Bazel not run. Local public Rust API narrowing intentional; no claim that
unknown repository-external consumers cannot exist.
Logs `/tmp/dev2-plugin-mentions-tests.log`, `/tmp/memory-transports-validation/`.

Combined canonical source `3fd0022900dee7db8afa50982fcb674efc20bd2d`.
Complete producer and deep/strict signature pass. Installed release
`sha256:a743b8e242713c810b9260f9b985c6f3de74fcdf332bb6144f67409923a42024`,
control548507, current/selected/directChild agree, no diagnostic.
Launcher22263 → payload80448 → app-server80461, exact artifact paths.
Installed signature/hash pass:
`c0acd7cd9cb4c44148ecf4ec29bbe4e5c9f1e69a516958d830bca35119ce36c5`.
Six Done full statuses and task_started/user_message/turn_aborted counts unchanged.
Evidence `/tmp/morpheus-plugin-memory-{capsule,before,after}.json`.

Build disk headroom dropped to 3.3GiB. Removed only four own completed, unreferenced
incoming staging roots: shutdown-pending-work-1793992187282,
remove-log-preview-1793993154270, tool-terminal-cleanup-1793993856490 and
orphan-extension-cleanup-1793994761833. Checked control paths and no symlinks;
current/previous/Seed and source assets untouched. Free space recovered to5.1GiB.
No preventative cache deletion or profile changes.
