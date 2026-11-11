# Round172: goal future forwarding

Limited new nine-forwarder NO-GO, independently confirmed by fixed reviewer.
Full archive/exclusions screening found only adjacent old goal test-harness
drift, not an earlier complete decision for this closure.

GoalService methods: begin_turn_goal_accounting, account_goal_mutation_completed,
finish_turn_goal_accounting, handle_goal_turn_abort, maybe_continue_active_goal,
prepare_external_goal_mutation, apply_external_goal_set, apply_external_goal_clear,
restore_goal_runtime_after_resume. Exclude get/create/complete/tool-name branch.
SessionCapabilityFuture is Pin<Box<dyn Future<Output=T>+Send+'a>>; signatures,
lifetime and object safety permit direct forwarding. Type compatibility alone
does not prove behavioral compatibility.

Existing outer async defers dyn session method invocation/inner future creation
until first poll; dropping unpolled outer never invokes target method.
Direct forwarding invokes target immediately. ThreadContextCapability is public,
unsealed, ordinary fn with no pure/lazy constructor requirement. Legal impls can
count, lock, register resources or construct Drop guards synchronously.
Owned TokenUsage/ExternalGoalSet transfer and guard drops may move earlier too.
Current sole production Session impl only constructs boxed async bodies; typed
turn/session checks and mutations remain inside poll. That local fact cannot
prove the open dyn contract or inner allocation timing unchanged.

Real consumers include tasks begin/abort/finish/continue, thread restore and
external mutation paths, services Arc delegation and tool goal accounting.
No owner relocation or business lifecycle change is proposed.
Before/after authority unchanged; deletion set empty. No implementation,
public API/dependency edits, validation or performance measurement executed.
Do not add a lazy wrapper that recreates the original layer or narrow the trait.

goal-service has no local test module. Thread session context/history tests are
rooted, tool-service goal tests use a mock; neither proves constructor/drop
semantics. Any future explicitly relaxed contract needs actual GoalService/
Session A/B traces for construction, first poll, ready/pending, unpolled and
polled drop with owned guards before allocator measurements. Pure fake or
production-only measurements cannot erase public dyn caveat. No claimed gain,
provider/recovery E2E coverage or temporary measurement crate.
Dev1 clean at fc269e752; historical materials preserved. Refactor and performance
skills read; no Cargo/edit/cache/worktree/build/test/commit.
