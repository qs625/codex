# R245 validated hook output field moves

Owner dev2 36b8572365d6ff880ad5717277ace9b09788be43, Git merge2672a6d37.
Only hooks/src/engine/output_parser.rs. Preserve owned hook-specific Option,
borrow through original selection/validation/block calculation, then consume
context unconditionally and input only for valid Allow. Retire String and
serde_json Value copies without changing validators, trim, public API or caller.
Invalid parsed output still retains context. Actual JSON updatedInput:null
deserializes to None; nested null remains. No synthetic Some(Null) coverage claim.

Full archive/exclusions screening and fixed discovery GO preceded implementation.
Fixed actual source/tests/script review PASS; initial fmt1 stopped tests/build.
Seventeen new-code format hunks fixed and independently reviewed; attempt1 kept.
Final fmt0, actual parser31 literal full-eight-field table exact1 PASS/110filtered,
existing PreToolUse events15 PASS/96filtered, both count gates0, debug0/script0.
Elapsed seconds0/47/2/37; Cargo debug Finished36.41s. No broader suite/A-B.
Final source SHA82586d5e5ce8a91253ac37eb7fd2c7354657c6c3a9e5a5f593488083ba06b8c9.
Committed same bytes; diff differences only Git index abbreviation, no metadata
re-review. PM independently checked committed source SHA and all27 evidence files.

Evidence: /Users/bytedance/.morpheus/analysis-artifacts/round245-hook-output-move,
native-list manifest SHAa29e808731802de34784b9d16fc3a5f18a59f07439db279936b74b8b69f6d708.
Raw nested toolchain/config/env, argv, exits, counts, time, disk, attempt1 and
review/commit proof retained. Command-boundary disk snapshots minimum19457324KiB;
not live minimum/PGID/resource guard. No clean/hydrate or release build.

Accept concrete std temporary-copy Drop/OOM retirement and capacity transfer,
not arbitrary observer equivalence, quantified performance, whole-hooks safety
or recovery E2E. Low-risk pending_capsule_delivery; installed remains R241
d612ca26/source3ba232c4f. No restart in this tranche.

R247 delivery closes that gap: complete Capsule44fe1dad/sourceaeb4bbf9a is
installed-effective; see round247-installed-delivery.md.
