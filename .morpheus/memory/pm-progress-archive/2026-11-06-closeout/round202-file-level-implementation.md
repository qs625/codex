# Round202 file-level context updates

Product commit `d7d2c2bae107aaaaee45c34a844cacaca6db7453`, merged through
Git into canonical main. Owner dev2, exact base `32a9d9434`, 11 files +654/-74.
Fixed candidate/actual/final reviewer PASS; app-server debug build exit0.
Canonical complete Capsule installed and verified; see round202-installed-delivery.md.

One private assembly replaces SessionConfiguration's combined String value,
retaining its compatible combined projection and ordered budget-visible file
texts from the original single read loop. Existing snapshot vectors hold the
next delta baseline. Ordinary updates compare adjacent text occurrences and
append changed files independently of unchanged role, skill catalog and other
instruction files. Initial/compact model input and display remain combined.
Resume preserves opaque sections without parsing historical wrappers. Read
failure pairs reference combined text with the corresponding opaque baseline.
No protocol/schema, ledger, hash authority or historical rewrite was introduced.

Text identity is not path identity. Repeated equal bodies preserve multiplicity;
retained-body reordering restates only that group. Deletions advance baseline
without revoking historical instructions; re-additions are sent. Budget changes
can alter another file's visible fragment. Appending changes does not reconstruct
whole-history instruction priority. Legacy combined baseline can migrate once;
old repeated history remains until normal compact.

Validation ran serially with jobs2, incremental0, dev/test debug0 and --locked:

- context-manager updates tests: 2 PASS.
- agents_md tests: 32 PASS; `/tmp/round202-agents-md-attempt3.log`.
- ordinary filter: six tests PASS, four compact tests fail; command is not PASS.
  `/tmp/round202-ordinary-attempt1.log`.
- reference persistence filter: 5 PASS;
  `/tmp/round202-baseline-persistence-tests.log`.
- fresh compact filter: 5 PASS; `/tmp/round202-fresh-compact-tests.log`.
- compact checkpoint filter: 4 PASS, including append/flush failure barriers;
  `/tmp/round202-compact-checkpoint-tests.log`.
- initial-context/reference-baseline test fails;
  `/tmp/round202-initial-baseline-tests.log`.
- app-server debug build exit0; `/tmp/round202-app-server-debug.log`.

Passing filters overlap; counts must not be added as distinct test coverage.
All five failures reproduced individually with --exact on tracked-clean exact
base32a9d9434 in the same checkout/environment. Four compact failures are three
result.is_ok assertions and one Elapsed timeout. Initial baseline fails with
reference None versus Some("fresh compact instruction"), while its full initial
text assertion passes. Underlying typed causes were not emitted. This proves
these failures pre-existed; it does not establish a permit cause or a fully green
compact suite/provider recovery E2E.

Exact-base evidence: `/tmp/round202-exactbase-results.json`, corresponding four
logs, and `/tmp/round202-exactbase-initial-baseline.log`. Authorized stashes
4f1f0fc2a2830168df40a8cb8c27f82151d392f4 and
eda4a3c8a7f01a3caf289bd8b7dc221fd183d0ba retained; both restores matched binary
patch and status, SHA256
edd8e506c7ac7f5ced72cb5fc237c5eb6e6edea4f55b276864fac61d034f3dca.
No untracked cleanup/reset or production workaround occurred.

Two earlier compile errors were minimally repaired and re-reviewed: accidental
TurnContext type change was reverted entirely from review.rs, and one missing
PathBufExt test import was added. First rolling log was overwritten; only
`/tmp/round202-first-thread-compile-failure.txt` is a diagnostic excerpt. Second
full log is `/tmp/round202-second-thread-compile-failure.log`.
