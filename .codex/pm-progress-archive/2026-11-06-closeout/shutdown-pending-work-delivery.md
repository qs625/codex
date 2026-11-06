# Shutdown pending work — installed 2026-11-07

Owner dev3 commit `6a159da1a4ab8476c3f08dc76e3d81f626c4d34e`, canonical merge
`617bac47d86c5f4c94c2c4327d4d4b68f2401538`.

On unchanged production at a69836581, a real ThreadService-owned fixture reproduced
both Op::Shutdown and native receiver close starting a second real task:
`[start,abort,start,stop]`. An earlier default-control fixture could not spawn its
initial task; that failure was not accepted as baseline evidence.

Three-file change adds a narrow shutdown abort entry sharing the original body.
Only the final pending-work continuation is disabled during teardown. Ordinary
interrupt remains live; reason, typed abort, goal pause and restart gate/barrier
are retained. No global closing state or concurrent-start exclusion is claimed.
The old active-close test receives a local real owner fixture repair.

Fixed reviewer design/final/incremental PASS. Eight distinct focused tests pass:
shutdown and actual channel close (2), ordinary interrupt (1), old channel close
(2), restart idle (1), drain timeout/reopen gate (1), snapshotted active interruption
(1). Debug app-server build and diff check pass. A broader pending_work filter
also matched an old context_and_history.rs:3152 input-injection fixture failure;
that command exited 101 and is not counted as green. Summary:
`/tmp/shutdown-pending-work-validation.txt`.

Complete canonical producer and deep/strict codesign pass. Installed release:
`sha256:2853d18a617665057170c23532d704c98e135b9ddca4c34615b1cc51d7d06693`.
Source is canonical merge above. Control revision 548490, current/selected/direct
child agree, no diagnostic. Launcher 22263 → payload 65661 → app-server 65674,
all expected paths. Installed signature and app-server manifest hash pass:
`f3ee5fd3586b39dc8d65048f563320568bc30e72f260921c3bd590fe8cd874ee`.

Six Done owner/reviewer complete status values and task_started/user_message/
turn_aborted counts unchanged across restart. Evidence files:
`/tmp/morpheus-shutdown-pending-{capsule,before,after}.json`.
The restart tool call was interrupted by the successful process transition;
post-restart inspection establishes delivery without a duplicate restart.
