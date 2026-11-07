# Round147 non-run task previous-settings regression

Owner dev2 commit080525500d64d83ef10b94c76c0ee04914bff65e accepted and Git
merged after PM full commit/log inspection. Base1b10ec9630bace2e469024e257933244ff56f696.
Only permissions_and_tools.rs target test, +22/-1.
Fixed reviewer candidate, actual and post-validation closeout PASS.

Old test used Default AgentControl empty Weak. spawn_task restart permit
failed before registration; previous settings remained initial None, so the
original end assertion could pass without exercising the intended contract.
Static discovery followed Round144 evidence, not a claim of an observed old
test failure. Full archive/exclusions checked for exact test, previous settings,
non-run tasks, helpers and fixture responsibility; no old complete NO-GO reopened.

Test now holds real ThreadService/home and existing optional control injection.
Manager remains alive through abort and original None assertion.
active_turn_id==tc.sub_id proves permit/task registration. Original nonempty
hello input, Regular NeverEndingTask, cancellation setting, Interrupted abort
and expected None unchanged. No helper/production/API/dependency/lock changes,
no Notify, sleeps or relaxed expectations. Registration does not claim future
run was polled; this contract does not require that scheduling point.

CARGO_INCREMENTAL=0, locked:
- Exact session::tests::spawn_task_does_not_update_previous_turn_settings_for_non_run_turn_tasks:
  1 passed, 0 failed, 923 filtered, 0.46s; compile27.27s.
- app-server debug build exit0, 3.63s.
- diff check and source/lock/branch/index guards PASS.

Evidence /tmp/round147-dev2-{test,build}.{stdout,stderr}.log and disk.log.
Single-file SHA381b21c1fc650d6c5890ada3a2347d4e0181fbf88f277fe1e8753214c89ee2bd.
2s disk samples minimum107829608448 bytes (~100.42 GiB).
Existing two unused Result, linker __eh_frame and proc-macro-error2 future
warnings retained. No fmt/hydrate/cache operations; checkout fully clean.

Test-only validity restoration requires no Capsule restart or migration.
Not normal run_turn/model/profile/provider/recovery E2E coverage.
