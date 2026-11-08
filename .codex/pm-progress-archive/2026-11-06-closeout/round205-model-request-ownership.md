# Round205 model request ownership

Dev2 commit ab62d772ca82683f6f9c34c0fa2376fda4e4448b merged via Git.
Only adapters.rs three blocks +9/-9: responses/compact/memory choose borrowed
model at the original async position through owned ModelInfo lookup. Original
request.model/descriptor_model captures remain; Realtime requires owned model
and remains unchanged. No helper/DTO/schema/API/dependency or permanent fixture.
Fixed candidate/harness/guard/actual-product/cleanup/final review PASS.

Some("") still overrides descriptor. Missing typed errors and lookup/new-session/
telemetry/provider/await positions preserved. Unpolled future does not invoke
lookup; source Strings remain held during pending metadata/cancellation.
Removed selected temporary clone allocation/drop/address identity is explicitly
not equivalent for arbitrary observational dyn-manager behavior. Direct move
was rejected because unused closure capture changes release timing.
Round172 Goal delayed-call and Round137 prompt handoff boundaries remain.

Actual product baseline and actual product after each2 tests PASS,
3methods×4cases×32=384 poll/cancel rows, plus3 ready rows. Generated borrowed
source was static review material only, not executed. PM independently parsed
all384 keys/errors and count deltas: nonempty override/fallback each method
first-poll attempts decrease1, requested bytes decrease1408 for this fixture,
pending cancel dealloc decreases1; Some-empty/missing unchanged.
Gate and Box costs shared, fixture/future construction/outer descriptor snapshot
outside measurement. Calls=alloc/zero/realloc attempted requests, bytes cumulative
requested; not live memory/RSS/latency/production frequency.

Ready Responses returns same disabled-runtime error; compact/memory empty input
same Ok, not live provider success. Only stage-one responses real caller proven;
ordinary turns use another adapter, other public request constructors not found.
No broad hotpath/per-provider/recovery E2E claim.

After test-only wiring removal: live get_model_info filter6 PASS/212 filtered,
rustfmt check PASS, app-server debug exit0/42.24s, diff check PASS.
All serial locked jobs2/incremental0/dev+testdebug0; guardnull.
Group peak RSS baseline1,631,984KiB/after1,367,392KiB/manager1,306,800KiB/
build3,136,416KiB is operation monitoring, not measured RSS benefit.
No clean/hydrate/release or new checkout. Temporary oracle was intentionally
removed instead of retaining200-line fixture for three clones.

Full evidence:
/Users/bytedance/.morpheus/analysis-artifacts/round205-model-request-ownership
contains4 complete logs/meta,comparison,original harness/runner,base/after
production source/patch,archive-sha256.json and time-boundary notes.
Baseline pre-recorded product/harness/runner hashes,compiler/profile/cmd/HEAD.
Additional177 tracked lock/manifests/config hashes were checked against HEAD
after baseline and before after, not falsely labeled baseline preflight.

Installed with R201/R204 in complete batch a0927f46/source09d122c84;
see round205-batch-delivery.md for strict installed verification.
