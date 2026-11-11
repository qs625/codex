# Orphan extension source removal — 2026-11-07

dev2 commit `a9467788c55f1342f31879a860f65edb4ed9c6e6`, canonical merge
`2fa5e752fbcd1020904630e2717a5cf324993965`. Delete only uncompiled
ext/extension-api/src/state.rs (86 lines) and contributors/tools.rs (15 lines).
Neither is in a mod/include/path tree. State is byte-identical to the actual
tool-service-api extension_data implementation; tools differs only in imports.
Real authority and all extension-api reexports are unchanged.

Fixed reviewer PASS. Examples cargo check and debug app-server build pass;
module/path/unique-authority inventory and diff check pass. No runtime tests
claimed; Bazel source glob checked but Bazel not run. No behavior, API, type
identity, registry order, hook or lock changes; no runtime performance claim.

Full canonical producer at merge above and deep/strict codesign pass. Candidate
manifest entries exactly equal the prior tool-terminal Capsule, giving the same
release `sha256:d1ad5c10660806d01476277f2814f1a4fcf11cee5f3b15c805977f190be279c7`.
Candidate sourceCommit is 2fa5e752f; installed content-addressed artifact retains
its existing source metadata ad18d4aa1. Do not describe unchanged payload as a new
runtime behavior deployment or new installed source metadata.

Workspace-requested restart completed. Control revision 548501,
current/selected/directChild agree. Launcher 22263 → payload 76284 → app-server
76292 at exact artifact paths. Signature/hash pass. Six Done full statuses and
task_started/user_message/turn_aborted counts unchanged. Current /self resumes.
Known stable Launcher same-release issue reproduces at 2026-11-06T19:54:22.690Z:
supervisor_retry, payload exit status0 incorrectly classified unexpected; runtime
automatically recovers. This remains blocked_stable_shell_delivery, not fixed.
Evidence `/tmp/morpheus-orphan-extension-{capsule,before,after}.json`.

Desktop IPC followup inventory was NO-GO; evidence in code-health-audit-exclusions.
