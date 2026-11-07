# Round163 model input convenience projection

Owner dev2/fixed reviewer conclude local NO-GO at
a15c1d39822a1d7bb1f2f643e7de7e982249b165. Checkout clean; no edits/Cargo/
metadata/fmt/tests/build/cache/new worktree. Actual crate is codex-model-input
under model-input, not a separate model-input-api path.

response_input_item_from_user_input has three real production consumers:
turn token estimate, prompt debug input record and compact tool input.
Expanding project_user_input(...).response_input_item only spreads a thin
projection while removing public Rust API, with no authority retirement benefit.
project_user_input remains unique content/provenance producer, both results
consumed by normal/pending input. Preserve LocalImage read timing, IDs/tags,
resize/detail and read/invalid/unsupported placeholders.

Complete archive/exclusions checked by exact/current/old paths and projection/
image responsibility. Round85 image contract, old156 phased reads and157 reuse
decisions are not this wrapper's retirement gate and not reopened.
New local consumer evidence supports this NO-GO, not whole-module exclusion.

Real model-input root tests contain seven wrapper calls; thread turn_flow has
two calls in helper/legacy comparison, not two independent tests. All static,
no executed-test or recovery E2E claim. Zero modification/public cost/validation/
migration/delivery required.
