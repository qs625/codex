# Round132 complete Capsule delivery

Round131 private workspace metadata consolidation is desktop installed-effective.
Canonical installedArtifactUpdate.cjs built frontend and release app-server from
8e5d2ceaef4308e1f60601a77a887084a3776be0. Candidate manifest/source, entry hashes,
entrypoint and deep strict signature passed before one complete restart request.
Tool returned aborted across replacement; resumed /self completed verification.
No code changes or tests needed rerunning after restart.

- Release sha256:75725b08bb8811c2b639f90a5d0bac4daba4d0efbc7efc9603688e812480b4f6
- Candidate/actual source 8e5d2ceaef4308e1f60601a77a887084a3776be0
- Full manifest equal including metadata.
- Control548682; selected == externalCurrent == directChild release.
- Launcher22263 → payload28078 → unique app-server28094.
- Entrypoint/deep strict signature/hash PASS.
- app-server SHA256 74bdfa5f5e88326b21e8d22cdc4922999c116cb7a8ba68e24be89e86e10028e3
- lastDiagnostic null.
- Fresh six Done full persisted statuses and task/input/abort counts exactly equal.
  Baseline collected after owner/reviewer closeout; active /self resumed.

Evidence /tmp/morpheus-round132-{build.cjs,build.log,capsule.json,before.json,
after.json,verify.py,verification.json,control.json}.
All three idle dev checkouts fast-forwarded to8e5d2ceae before build; historical
untracked assets preserved. No cache hydration or destructive reset.
This proves installed identity and bounded persisted-state preservation, not
Git timeout/concurrent cancellation/provider/recovery E2E. Existing same-release
supervisor_retry remains independently blocked on stable-shell delivery; new
release activation without diagnostic does not prove that issue repaired.
