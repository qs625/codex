# R213 marketplace name move

Superseding delivery: installed-effective in R214, releaseb343f112/source d328ce56d.

Dev2 commit `834cddd871d6e4543379f9b50b485bce7ee1322f` Git merged.
Fixed discovery/harness/runner/product/cleanup review PASS. PM checked complete
+1/-2 diff and committed SHA256
`907841903b686f01427071158eb8c58072ab53c1db9855d471ace0e8faff1159`.
Only eager name clone retired; missing error moves original parser-owned name.
Load/version, resolver, manifest reads/freshness, first-match/skip/early errors,
raw error fields/Display/source and WARN authority remain unchanged.
R99/performance183/R207 historical gates cover distinct scopes.

Actual whole-find A/B each33×32=1056 samples; complete typed Ok/Err fields,
Display/source checked per sample. Actual outcome and full WARN strings match
per key; WARN collected in separate non-counted correctness calls, measurement
uses NoSubscriber. PM independently checked all33 groups stable,18nonempty
postparse groups save1allocation/1windowfree,6short or2048long requested bytes.
Eleven empty and four nonempty preparse-error controls zero. No samples filtered.
Effective compiler/env/cwd/argv and nonproduct hashes match.

Baseline attempt1 temporary harness E0659 failed compilation before tests;
archived separately, not an effective baseline. Three explicit std assertions
fixed it with incremental review; successful attempt2 used identical harness
and runner as after. Cleanup review preceded27PASS/191filtered marketplace tests
and appdebug exit0/runner0 guard/errornull. PM checked formal sidecars/stdout.
Stable rustfmt check and diff check passed. No permanent allocator test remains.

Requested allocation savings are synthetic, not IO/RSS/CPU/online latency or
permissions/recovery E2E. Original parser capacity/address transferred into
missing Err is accepted, not same-capacity/custom-Drop equivalence. Temporary
Drop/OOM cost retirement accepted. No schema migration.

Persistent evidence:
`/Users/bytedance/.morpheus/analysis-artifacts/round213-marketplace-name-move`.
PM verified37 recursive file size/SHA entries and matching originals in
`/tmp/round213-dev2-evidence`; includes failed attempt bytes and all phase logs.
Merged pending full Capsule with R211/R212.
