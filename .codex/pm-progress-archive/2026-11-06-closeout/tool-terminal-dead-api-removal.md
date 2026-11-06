# Tool adapter and Terminal IPC cleanup — installed 2026-11-07

Independent owner commits:

- dev3 `a65706a2ee0cebd1a23defb8674ad06a37b45e2d`: two files, 42 pure
  deletions. Remove uninstantiated ToolArgumentDiffConsumer/TypedDiffConsumer
  generic/downcast branch and unused JsonToolOutput::with_success constructor.
  Workspace inventory finds no consumers. Actual erased apply_patch consumer,
  turn consume/finish and success tracing remain unchanged.
- dev `eac505f2d57878c74124317f3f49e551e356f9b9`: four production files and two
  tests, 4 additions/51 deletions. Remove manual terminal reattach bridge, type,
  main handler and bulk tombstone-clear helper. Unique product button was removed
  in d72e10190; renderer has no caller. Keep normal create/get/focus/merge/refresh,
  close tombstones and detachedCount. Delete only obsolete helper self-tests;
  retain close-not-revive/focus/fallback tests.

Both fixed reviewers PASS. Tool-types20 and debug app-server build PASS.
No existing precise streaming diff consumer test was found; no streaming behavior
test is claimed and no unrelated fixture was modified. Terminal node syntax checks,
Electron62, TerminalPanel21, tsc before/after zero diagnostics and Vite PASS.
Logs: `/tmp/unused-typed-tool-apis-validation/` and
`/tmp/owner-dev-reattach-{electron-tests,renderer-tests,vite}.log`.

Canonical combined merge source `ad18d4aa1af4fb9e7aff505200e277d6c3ff6bde`.
Complete producer, deep/strict signature, installed app-server manifest hash PASS.
Release `sha256:d1ad5c10660806d01476277f2814f1a4fcf11cee5f3b15c805977f190be279c7`.
Control 548496, current/selected/directChild agree, no diagnostic.
Launcher 22263 → payload 72015 → app-server 72026, exact artifact paths.
App-server hash `d55901ce6fb7011a3a1337859002537bfe2e3d81380ddf79f039732b75cbc23a`
matches manifest (same optimized binary hash as prior dead API cleanup).
Six Done full statuses and task_started/user_message/turn_aborted counts unchanged.
Evidence: `/tmp/morpheus-tool-terminal-{capsule,before,after}.json`.

Actual Electron CDP renderer loads exact d1ad5c10. Removed bridge is undefined.
Baseline terminal tabs0/detached0. UI created two temporary empty fish shells,
selected the first and verified exact active ID, terminated both via confirmed
normal UI, then detached their tabs. No terminal command input was sent.
Tabs0/active null after cleanup and renderer reload; detachedCount2 is the
intentional normal close tombstone state, not reset through a test-only path.
Closed tabs do not revive. Thread Analysis restored, console0 after reload.
Specific command focus remains covered by focused tests; no user command was
created just to manufacture an installed focus scenario.

No migration, new schema/state, dependency or recovery changes. Internal desktop
contextBridge and local path-dependent Rust surface narrowing are intentional;
unrecorded DevTools callers of the removed manual API are not supported.
