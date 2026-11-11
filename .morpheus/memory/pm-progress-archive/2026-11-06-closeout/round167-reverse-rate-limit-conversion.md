# Round167: retire unused reverse rate-limit conversion

Fixed dev3 owner/reviewer candidate GO followed by actual-diff PASS before Cargo.
Nineteen-file symbol inventory plus aliases/reexports, From/Into/TryFrom/TryInto,
function items and field conversions found no wire-to-core consumer. Full
archive/exclusions responsibility search found no prior complete NO-GO for this
edge; adjacent parser/account/auth/backend/429 decisions remain intact.

Commit `4e48bb4ab471d13313dc9c9fcc01bead1b8a1344`, fast-forward merged.
Only account.rs: delete reverse RateLimitReachedType From impl, -20/+0.
PM explicitly accepts public Rust From and blanket Into/TryFrom/TryInto source
narrowing; no external compatibility or performance claim.

Preserve Core alias and real core-to-wire snapshot Option map, both enums and
all variants/serde/schema, backend producers, memory consumer and TUI display.
No wrapper, second candidate or new mirror test.

Validation, serial CARGO_BUILD_JOBS=2, all exit0:

- protocol locked all-target check: 34.33s.
- app-server exact suite::rate_limits::get_account_rate_limits_returns_snapshot:
  actual 1 passed, 629 filtered; compile 5m49s, execution 9.98s.
- app-server locked debug build: 1m38s.

Logs `/tmp/round167-dev3-{protocol-check,rate-limit-test,app-server-build}.log`.
Existing linker compact-unwind and proc-macro-error2 future warning only.
Debug target reused, no hydration or owner release build. Disk about95→81GiB.
Single snapshot case is not five-variant, HTTP/auth or recovery E2E coverage.

Canonical full frontend/release app-server Capsule build exit0, then one restart.
Installed-effective release
`sha256:bff784ef4c0a816a335a3024bae5da4b076e540aee1726ef14a4d40b204a3d40`.
Candidate and actual source `a9bf47920402e8c8bd69b550049078b44af35cfb`;
manifest equal including metadata. Signature, entrypoint and app-server hash
`3e92b9d3c07cb73716591491f5abe676b3938b05c4aa2c1782b5a5bf2a756f25` PASS.
Control548703; Launcher22263 → payload6353 → app-server6361, unique direct chain.
lastDiagnostic null. Six Done persisted status/model/path records, full rollout
hashes/bytes and typed event counts exactly equal to post-closeout baseline.
Active /self resumes; no necessary test rerun after restart.

Evidence `/tmp/morpheus-round167-{build.cjs,build.log,capsule.json,snapshot.py,
before.json,after.json,verify.py,verification.json,control.json}`.
Three dev checkouts ff after merge; dev1 historical untracked materials preserved.
No pending product delivery. Old same-release supervisor_retry remains separately
blocked; this new-release activation does not establish its repair.
