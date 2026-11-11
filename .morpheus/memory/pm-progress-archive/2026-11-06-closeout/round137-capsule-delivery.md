# Round137 complete Capsule delivery

Round136 rollout-trace dependency cleanup is desktop installed-effective.
Canonical installedArtifactUpdate.cjs built frontend and release app-server from
b73bad476df36b439c94e6a577bde105d53501f7. Candidate source/full manifest,
entry hashes, entrypoint and deep strict signature passed before one restart.
Tool returned aborted across replacement; resumed /self completed verification.
No product changes or tests required rerunning after restart.

- Release sha256:3f434901d42a6f15a0de22a39659af493c32c44a2add172847a68f4ce65485f6
- Candidate/actual source b73bad476df36b439c94e6a577bde105d53501f7
- Full manifest equal, including metadata.
- Control548685; selected == externalCurrent == directChild release.
- Launcher22263 → payload42180 → unique app-server42200.
- Entrypoint/deep strict signature/hash PASS.
- app-server SHA256 cebd6eb333aec94c74aa6f7af459c604469fc62b9349f59af6612b5bcbfdd82f
- lastDiagnostic null.
- Fresh six Done full persisted statuses and task/input/abort counts exactly equal.
  Baseline collected after all owner/reviewer closeout; active /self resumed.

Evidence /tmp/morpheus-round137-{build.cjs,build.log,capsule.json,before.json,
after.json,verify.py,verification.json,control.json}.
All three idle dev checkouts fast-forwarded to b73bad476 before build; historical
assets retained, no cache hydration/destructive reset.
Installation identity and bounded persisted-state preservation are verified;
not trace/provider/recovery E2E. The independent same-release supervisor_retry
remains blocked on stable-shell delivery; new-release activation without
diagnostics does not prove its repair.
