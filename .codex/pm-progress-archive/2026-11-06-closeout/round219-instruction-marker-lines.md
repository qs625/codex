# R219 instruction marker Lines ownership

Superseding delivery: installed-effective R222, d38abed9/source11b215bc9.

Dev1 commit `489985ae8d12e6b47a70c8829d50aa74bda0e5b6`, Git merged.
Fixed discovery/actual runner-harness/product/cleanup review PASS.
PM checked final source SHA256
`08010763dc929a2d0f4cf647882740a4b1841fd031769c7cc738a5beacd43ba7`
and one-file +12/-9 committed diff. No formatting or post-review product change.

Private matches_instruction_context_marker consumes first3 lines and requires
Some remaining last, preserving>=4 including legal no-body4line. Same trim/Lines,
second exact-empty, third/last ASCII-case matching, first UTF8-safe prefix get
and path trim retained. Public generic||legacy order/call count unchanged.
No new helper/cache/authority/schema. Lines.last uses next_back; no claim to
retain full forward body scan. Temporary Vec allocation/Drop/OOM retirement
accepted, not arbitrary observation equivalence.

History gate preserved R151 dead-source/test graph NO-GO (not a performance
proposal), R217 caller-only optimization and generic/legacy compatibility.
Actual public predicate A/B each44×32=1408 samples; independent literal bool
oracle plus input contents/len/cap retained. Reports contain expected contracts,
not actual dumps; per-sample assertions prove outcomes. PM independently checked
all paired contracts, stable groups and effective toolchain/env/cwd/argv/source
gates. Only approved contextual_user_message.rs hash changed.

After all44 groups requests/frees zero. Baseline delta(calls,requested,frees):
24groups(2,128,2),7(2,192,1),6(1,64,1),3(4,384,2),
long generic(9,32704,1),long legacy(18,65408,2),2empty controls zero.
Calls include realloc; not universally one allocation per invocation or same
number of frees. Synthetic request allocation savings, not CPU/RSS/online
frequency/latency or complete recovery/permissions E2E.

Existing module12 tests, producer1 and label4 exact tests passed; appdebug
passed. All formal child/runner0 guard/errornull independently checked by PM.
Validation ran before temporary harness cleanup; no cleaned-HEAD rerun claimed.
Temporary matrix includes malformed/CRLF/bareCR/Unicode/prefix/no-body/body
boundaries but is not permanent regression coverage.

PM verified49 files plus SHA256SUMS.json and byte-identical persistent copies:
`/Users/bytedance/.morpheus/analysis-artifacts/round219-instruction-marker-lines`.
Includes9phase pre/meta/logs, both counts, comparison/static proof, original
harness/runner/instrumented sources, final diff and DELIVERY.
All9formal phases passed, no failed/filtered-away measurement samples.
Status merged_pending_capsule_delivery; installed remains c29238f7/source1833fc821.
