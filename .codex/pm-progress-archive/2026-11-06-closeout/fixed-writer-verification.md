# Fixed-writer installed verification

2026-11-07 Asia/Shanghai. Full signed Capsule c422957fe5c60738507f8e12e701e4a1f1551272e7ae15e593336f6e764534d7,
manifest source c999b2ace13a905118573ab2cfd435e5ef4b2288.

Includes e1ffd33d3 idle shutdown/goal scheduling repair and ebee7b81e cold
turn/start idempotent listener attachment. Both fixed reviewers PASS.
Runtime 11, goal 6, normal goal shutdown 1, shutdown/guardian 4, native
completion 3, status 28 and mixed real process regression passed. Cold listener
process 1, listener 7, lazy role 1, invalid input 1, idle unsubscribe 1 and
debug build passed. Full producer and deep/strict signature verification passed.

First legacy→fixed handoff exposed the independent cold listener gap; normal
recovery under the final Capsule subsequently made all four threads Completed.
No database edits or client clearing/readback workaround were used.

Controlled fixed→fixed restart: revision 548468→548473, payload PID
36946→37600, app-server PID 37608 parent 37600, Launcher 22263.
Current/selected/directChild remain the same release; external previous remains
6fbb1e6e. Exact Electron renderer attached via CDP9222 loads c422957f, console
errors/warnings zero. Active /self recovered and continued this verification.

Before/after full durable status equality and event count equality:

| Thread | task_started | user_message | turn_aborted |
| --- | ---: | ---: | ---: |
| /self/owner_dev | 4 | 1 | 0 |
| /self/owner_dev/reviewer | 4 | 1 | 0 |
| /self/owner_dev_3 | 7 | 3 | 0 |
| /self/owner_dev_3/reviewer | 9 | 1 | 0 |

Raw local captures: /tmp/morpheus-fixed-writer-before.json and
/tmp/morpheus-fixed-writer-after.json. No followups were sent to these threads.

Limitations: old cancellation fixture independently fails on baseline 5cbfba303
before reaching pending input/abort. Extra cached-SystemError unsubscribe
fixture times out in its exhausted one-shot retryable-error mock before
unsubscribe; unchanged baseline source reviewed, not independently baseline-run.
Neither is counted as passing.

Separate observed Launcher diagnostic at 2026-11-06T16:35:41.681Z:
supervisor_retry, same-release payload exited with status 0. Supervisor
automatically relaunched; PID 37600 remained stable through subsequent checks.
This does not invalidate the four-thread lifecycle comparison, but clean
restart diagnostics are NOT claimed. Keep a bounded followup to classify the
same-release exit path; no further restart or implementation was attempted.

User-requested repeat at 2026-11-06T17:48Z: payload 37600→47838,
app-server 47846 parent 47838, control 548473→548478. Current/selected/directChild
agree on c422957f. All four full durable statuses and the three event counts
above again remain exactly unchanged. Active /self resumed normally.
Captures: /tmp/morpheus-repeat-restart-before.json and
/tmp/morpheus-repeat-restart-after.json.
The same supervisor_retry/exit-status-0 diagnostic recurred at
17:48:58.706Z, so it is reproducible on same-release restart, not a one-off.
No additional build/test suite reruns or product changes were necessary.
