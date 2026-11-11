# Connector rule authority and unused analysis output

2026-11-07 bounded cleanup; owners based on c76dd793d.

- dev `54e6d0b3400aa6a7f572beef5b83ba8d384d18a8`: two files, eight lines
  removed. Delete unconsumed ThreadAnalysis.runtime.lifetimeSeconds and independent
  duplicate calculation, three obsolete output assertions. UI consumes only label;
  formatter/time guards/RightPanel production unchanged.
- dev2 `340229183b114e2be64f0805a608eaca328f4483`: seven files,
  51 insertions/60 deletions including two small behavioral regressions. Delete
  plugin-service-api mcp_connector duplicate module48 lines/export/private
  dependency; minimal Cargo.lock removes one dependency entry. MCP host directly
  uses canonical connectors-api policy and existing metadata sanitizer.
  Explicit originator predicate also serves existing Vec filter. Same lists,
  case-sensitive first-party rules, None-id allow, naming bytes and per-Some-id
  host originator read location retained. No compatibility facade or new dependency.

Fixed reviewers complete PASS before validation. PM inspected complete diffs and
Git merged. Workspace old public module retirement accepted, unknown external
consumer compatibility not claimed. Apps request/cache/auth/network/availability,
MCP gate timing/order and collision handling unchanged.

Validation:

- Analysis/RightPanel168 tests PASS; tsc zero diagnostics, Vite1.77s and diff/
  old-field inventory PASS. Logs /tmp/owner-dev-lifetime-output-{tests,tsc,vite}.log.
  No live model or new UI behavior/browser steps.
- connectors-api filter7/metadata1 tests PASS; MCP normalize7/cache1 PASS,
  total16 actual tests. Logs /tmp/dev2-connector-policy-{filter,slug,normalize,cache}.log.
  Covers seven restricted IDs/unknown, ordinary/two first-party/uppercase
  originators and callable name empty/punctuation/nonASCII/separator/case boundaries.
- Debug app-server first failed ENOSPC,241MiB free; failure preserved at
  /tmp/dev2-connector-policy-build-enospc.log. Only dev2
  /Users/bytedance/.morpheus/source_workspace-dev-2/codex-rs/target/debug/incremental
  regenerated cache removed (24G apparent). No deps/build/release/other checkout/
  source/user asset deletion or whole cargo clean. Free18GiB after cleanup,
  same-command retry PASS48.73s; tests not rerun. Retry log
  /tmp/dev2-connector-policy-build-retry.log, df records
  /tmp/dev2-connector-policy-disk-{before,after-cleanup,after}.txt.
- Exact old module/constant/slug inventory and lock/diff PASS. Existing BUILD
  uses codex_rust_crate/all_crate_deps from manifests/lock; static audit found no
  further config required. Bazel not run. No online OAuth/availability claim.

Feedback audit NO-GO and preserved diagnostic boundaries are in exclusions round12.

Installed-effective: complete canonical frontend/release producer and deep/strict
signature PASS. Capsule
`sha256:51db663c1814c5d00db04495624ca86429a157c7ac3de4fbf6575e03feb772ff`,
manifest source `e5ad7ecce6b442e05b8d06b656aec0fe893eef77`.
Full restart resumed /self; control548525 current/selected/directChild agree,
diagnostic absent. Launcher22263 -> payload11985 -> app-server11998.
Installed signature and app-server manifest hash PASS:
`a61262d98180afd82620564a0173192713d416b5c910b79df9a8c2c47f2b813d`.
All six developer/reviewer full statuses and task/input/abort counts exactly
match baseline captured after final closing followups.
Evidence /tmp/morpheus-connector-analysis-{capsule,before,after,control}.json.
