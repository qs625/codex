# Unused ToolOutput preview removal — 2026-11-07

Owner dev3 `0f66afbe74bfd3feb7c01321904f95fb37e755ed`, merge
`65ebc622b8731223962e4b9da494ce366f5a8878`. Four files, 150 deletions,
zero additions. Workspace-wide inventory found only trait declaration, eleven
implementations and Box self-forwarding, with no log_preview consumer.
Removed that method, two exclusive telemetry_preview helpers, six constants and
two imports. All other model/code-mode/hook output paths remain unchanged.
Local path-dependent Rust crates have no identified published semver promise;
unknown repository-external Rust consumers are not proven absent.

Fixed reviewer PASS before Rust validation. tool-types lib 20/20, generated image
output 1/1 and debug app-server build pass. Direct/code-mode trace fails at
DisabledToolServiceForTests get_goal dispatch before output assertions: not green,
not baseline-attributed, not expanded into a fixture repair. Final residual
production symbol search and diff check pass. Raw logs:
`/tmp/log-preview-removal-validation/`.

Full canonical producer and deep/strict codesign pass. Installed release
`sha256:c16b3c10a801881d1fe59c2745591fb612df862196bc94e5018931d41593976c`,
manifest source `0b58fe3e3e4c3a41de886219e4a4ba031a32973c` (merge plus documentation).
Control revision 548493, current/selected/directChild agree, lastDiagnostic absent.
Launcher 22263 → payload 70024 → app-server 70038 at exact artifact paths.
Installed signature and app-server manifest hash pass:
`d55901ce6fb7011a3a1337859002537bfe2e3d81380ddf79f039732b75cbc23a`.
Six Done full statuses and task_started/user_message/turn_aborted counts unchanged.
Evidence: `/tmp/morpheus-log-preview-{capsule,before,after}.json`.
Restart tool handoff returned aborted; successful activation verified afterward.

Earlier workspace/live-runtime/command audit NO-GO findings are in
`code-health-audit-exclusions.md`; they do not justify deleting real validation,
identity fences, UTF8 streaming or provider-specific ownership boundaries.
