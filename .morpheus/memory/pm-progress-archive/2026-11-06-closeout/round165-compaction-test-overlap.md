# Round165 protocol compaction regression overlap

Owner dev1/fixed reviewer conclude new local NO-GO, no open issue.
Base7496cfefcd4e7926c0f94ee2d8e3af059cdc5a03, tracked/index clean,
historical assets retained. No edits/Cargo/metadata/fmt/tests/build/cache.

Candidate orphan persisted_completed_compaction_rebinds_generated_marker_to_live_identity:
Compacted summary→typed completed compaction live ID→TurnComplete→build,
asserting complete marker/summary items vector.
Connected protocol thread_and_turn authority/prefix three cases already exercise
same placeholder rebind branch and assert all marker/agent fields.
Comparison is within protocol nominal, not another crate's same test.

Real remaining matrix differences: candidate equal summary follows equal branch,
live non-prefix unequal case reaches incoming fallback; candidate explicitly
completes turn but does not assert status/time. Completion updates lifecycle
metadata then finishes; item vector is moved unchanged. Not strict event/branch
equivalence and no claim equal-summary/completion combination covered.
No distinct output/authority rule benefit sufficient to restore this candidate.
Keep orphan test: overlap is not permission to delete it.

Actual protocol root wiring, handlers and build/finish path inspected. Full
archive/exclusions checked, R159 correction/R160/R162 restorations respected.
No old complete NO-GO found; this is new bounded semantic comparison.
No production/fixture/API/diagnostic/order/summary/rollback change, validation or
delivery required. Not complete compaction/recovery E2E proof.
