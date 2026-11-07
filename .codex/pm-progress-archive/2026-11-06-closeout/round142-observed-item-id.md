# Round142 observed response item ID ownership

Owner dev3 commit 983ea5e94137bd06bd5c191a406af05a97d29f80 accepted and
Git merged after fixed reviewer final PASS and PM full actual-diff inspection.
Base 182d59bea16e41b3ba0a868dea7f095093616ef2.
Four files +137/-15, production net -12, direct test +134.

events_history now uniquely owns original eight-variant response_item_id
borrowed projection, crate-visible through session reexport. Capability imports
it and deletes complete duplicate. Both registration and consumption use same
selection table. No dependencies, lock, public protocol/API/schema changes.
No locks, await, warning/append order, ID generation, classifiers, filtering or
recovery changes. Historical consumed-time and frontend defer gates preserved.

Direct test covers eight variants × nonempty/empty/None plus Unknown operation
three states, borrowed pointer equality and Message three-state exclusion.
Fixed reviewer candidate/actual/incremental/restore/closeout PASS.

Actual tests, each exact full session::tests path, locked thread-service lib:

| Test | Base | Changed |
| --- | --- | --- |
| observed_response_item_id_preserves_variant_and_borrowed_id_semantics | absent | 1 PASS |
| deferred_command_exit_display_waits_for_request_construction_consumption | 1 FAIL | 1 FAIL |
| leftover_command_exit_display_does_not_enter_provider_request_history | 1 FAIL | 1 FAIL |
| pending_event_driven_tool_display_waits_for_request_construction_consumption | 1 PASS | 1 PASS |
| explicit_record_conversation_items_ignores_unknown_collab_message | 1 PASS | 1 PASS |

Deferred fails before consumption assertion: append unsupported operation,
thread manager dropped. Leftover times out before follow-up provider-history
assertion. Same respective symptoms on exact base; not counted PASS or assumed
same root cause. Independent Round144 diagnosis owns these remaining failures.
PM-authorized baseline runs temporarily restored only four exact files, then
restored original bytes/full binary diff; reviewer verified both restore closures.

Initial direct test compile E0599 String::as_ptr: exit101, zero executed,
89.11s. Test-only as_deref().map(str::as_ptr) correction reviewed before retry.
Changed direct 38.44s, pending47.77s, Unknown4.44s; app-server locked debug
build exit0/30.50s. No fixture weakening, expected changes or hidden failures.
Existing test unused Result code_mode_turn_bridge300/302, linker __eh_frame
and proc-macro-error2 future-incompat warnings retained.

Evidence /tmp/round142-dev3-{report,retry1-report,remaining-report,final-report}.json,
independent per-command stdout/stderr/guard logs, baseline/ and baseline2/
with original files, patch, hashes, actual exits and restored reports.
Native dev3 target, incremental0/devdebug0/testdebug0/j4, no hydrate/fmt.
Target 4879828→7513908KiB (~4.65→7.17GiB), free
118548250624→110372048896 bytes. Disk/identity guards passed.

Source refactor is desktop installed-effective through Round145 complete Capsule.
See round145-capsule-delivery.md for actual installation identities.
Three changed test passes and debug build do not establish all eight asynchronous
lifecycles, network/provider or recovery E2E coverage.
