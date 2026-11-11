# Round208 turn-context policy ownership

Dev2 base95653dc39, branch perf/round208-turn-context-policy-ownership.
Owner commit bf4dc52ace56594864e80cfa4caf0fd050019a17 fixed final
content review PASS, no product edits after commit. PM Git merged in
a8014385924c73496617c15dd13143d17316d66b; installed in3ceb9a49/source180ad2886,
see round208-installed-delivery.md.

Private non_legacy_file_system_sandbox_policy receives the already-owned policy
and moves it into the existing then_some. Four product line replacements;
no new predicate/helper/schema/API. Legacy construction, cwd normalization,
structural comparison, field order and retained caller snapshot are unchanged.
No custom Drop/guard/await/callback in this projection. Legacy-equivalent None
now releases source std containers in helper rather than builder tail; accepted
cost, not arbitrary Drop/OOM/address/capacity observational equivalence.

History screening: exact functions/path/builder no previous full audit;
Round162 protocol test wiring and nearby permission/approval boundaries remain
separate, no old NO-GO reopened.

Preserved failures:

- attempt1: Python3.9 lacks tomllib; import failure before phase/Cargo.
- attempt2: Python3.11 starts Cargo, harness E0599 NetworkAccess::Disabled;
  no oracle executed. Original harness/log/meta retained.
- Correct Restricted variant reviewed; attempt3 is effective baseline.
  Same existing absolute Python3.11 interpreter used for both successful phases.

Actual builder each side12×32=384 unique case/repeat rows. Full explicit
serialized field oracle and same-method outputs PASS; PM independently parsed
all384 paired outputs/identity/retain/counts from raw logs (first row has
libtest prefix, so split marker rather than startswith).

Fewer requested allocation calls/bytes: ReadOnly equivalent1/56, Workspace
equivalent7/627, default non-equivalent1/56, Path2/427, Glob2/408,
mixed6/1136, duplicate ordered paths4/326, None-fields1/56.
Four empty-entry controls0/0. Actual legacy normalization remains in window;
input construction/oracle/output serialization and output destruction outside.
These are synthetic allocation requests, not RSS/production frequency/latency.
Group RSS guard differs from R207 process-tree RSS; no comparative RSS claim.

Temporary harness/wiring removed before final validation:
two existing projection tests PASS; exact split-policy rollout persistence
test PASS; app-server debug Cargo37.02s completed (final sidecar in delivery).
No full permission security or recovery E2E claim.

Raw evidence under `/tmp/round208-*`: launcher failures/probes, harness versions,
runner, baseline-attempt3/after-attempt1 logs and phase metadata,
comparison.json, projection-tests/split-policy-rollout/app-server-debug logs.

Final appdebug exit0/guardnull; stable rustfmt check/diff check PASS.
Owner finished all commands and released Cargo slot. Durable evidence:
`/Users/bytedance/.morpheus/analysis-artifacts/round208-turn-context-policy-ownership`.
PM independently verified all27 archive SHA entries and final product file
exactly equals merged source. Original attempts remain distinct.
