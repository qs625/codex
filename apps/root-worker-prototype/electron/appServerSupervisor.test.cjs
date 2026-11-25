const assert = require("node:assert/strict");
const test = require("node:test");

const {
  FATAL_SIGNALS,
  backoffDelay,
  classifyAppServerExit,
  createAppServerSupervisor,
  DEFAULT_INITIAL_BACKOFF_MS,
  DEFAULT_MAX_ATTEMPTS,
  DEFAULT_MAX_BACKOFF_MS,
} = require("./appServerSupervisor.cjs");

function makeTimers() {
  const timers = [];
  return {
    timers,
    setTimeout(callback, delay) {
      const timer = {
        callback,
        delay,
        cleared: false,
        unref() {},
      };
      timers.push(timer);
      return timer;
    },
    clearTimeout(timer) {
      timer.cleared = true;
    },
    async runNext(predicate = () => true) {
      const timer = timers.find(
        (candidate) => !candidate.cleared && predicate(candidate),
      );
      assert.ok(timer, "expected a pending timer");
      timer.cleared = true;
      await timer.callback();
      // Allow the async recovery chain to settle before asserting.
      await new Promise((resolve) => setImmediate(resolve));
      return timer;
    },
  };
}

// Recovery retries are scheduled with a backoff delay; the healthy-uptime
// reset uses a much longer one, so tests can target retries explicitly.
const isRetryTimer = (timer) => timer.delay < 60_000;

function makeSupervisor(overrides = {}) {
  const { restartResult = { ok: true, restarted: true }, ...rest } = overrides;
  const calls = { restarts: [], escalations: [], statuses: [] };
  const timers = makeTimers();
  const supervisor = createAppServerSupervisor({
    restart: async (context) => {
      calls.restarts.push(context);
      return restartResult;
    },
    escalate: async (facts) => {
      calls.escalations.push(facts);
      return { ok: true, relaunching: true };
    },
    shouldSuppress: () => null,
    broadcastStatus: (status) => calls.statuses.push(status),
    logger: { warn() {}, error() {} },
    setTimeout: timers.setTimeout,
    clearTimeout: timers.clearTimeout,
    ...rest,
  });
  return { supervisor, calls, timers };
}

test("unexpected exit schedules a restart with exponential backoff", async () => {
  const { supervisor, calls, timers } = makeSupervisor();

  const result = await supervisor.handleExit({ code: 1, signal: null, expected: false });

  assert.equal(result.scheduled, true);
  assert.equal(result.attempt, 1);
  assert.equal(calls.restarts.length, 0, "restart must wait for the backoff");
  assert.equal(calls.statuses[0].restarting, true);
  assert.equal(calls.statuses[0].connected, false);

  await timers.runNext();

  assert.equal(calls.restarts.length, 1);
  assert.equal(calls.restarts[0].attempt, 1);
  assert.equal(calls.statuses.at(-1).recovered, true);
  assert.equal(calls.statuses.at(-1).connected, true);
});

test("application quit suppresses supervision entirely", async () => {
  const { supervisor, calls, timers } = makeSupervisor({
    shouldSuppress: () => "application quit in progress",
  });

  const result = await supervisor.handleExit({ code: 0, signal: null });

  assert.equal(result.skipped, true);
  assert.equal(result.reason, "application quit in progress");
  assert.equal(timers.timers.length, 0);
  assert.equal(calls.restarts.length, 0);
  assert.equal(calls.escalations.length, 0);
});

test("host-initiated exits are never restarted", async () => {
  const { supervisor, calls } = makeSupervisor();

  const result = await supervisor.handleExit({ code: 0, signal: null, expected: true });

  assert.equal(result.skipped, true);
  assert.equal(calls.restarts.length, 0);
});

test("fatal native signals escalate immediately without a restart", async () => {
  const { supervisor, calls } = makeSupervisor();

  const result = await supervisor.handleExit({ code: null, signal: "SIGSEGV" });

  assert.equal(result.escalated, true);
  assert.equal(calls.restarts.length, 0);
  assert.equal(calls.escalations.length, 1);
  assert.match(calls.escalations[0].reason, /fatal signal \(SIGSEGV\)/);
});

test("failed restarts exhaust the bounded budget and escalate", async () => {
  let restartAttempts = 0;
  const { supervisor, calls, timers } = makeSupervisor({
    restart: async () => {
      restartAttempts += 1;
      return { ok: false, reason: "launch failed" };
    },
  });

  await supervisor.handleExit({ code: 1, signal: null });
  // Attempt 1 fails, which schedules attempt 2.
  await timers.runNext(isRetryTimer);
  assert.equal(restartAttempts, 1);
  // Attempt 2 fails, which schedules attempt 3.
  await timers.runNext(isRetryTimer);
  assert.equal(restartAttempts, 2);
  // Attempt 3 fails; the budget is exhausted and the supervisor escalates.
  await timers.runNext(isRetryTimer);
  assert.equal(restartAttempts, DEFAULT_MAX_ATTEMPTS);
  assert.equal(calls.escalations.length, 1);
  assert.match(calls.escalations[0].reason, /could not be restarted after 3 attempt/);
});

test("repeated unexpected exits beyond the budget escalate instead of looping", async () => {
  const { supervisor, calls, timers } = makeSupervisor();

  // Each crash recovers (so the retry chain drains), but the healthy-uptime
  // timer never fires, so the budget is never replenished.
  for (let attempt = 1; attempt <= DEFAULT_MAX_ATTEMPTS; attempt += 1) {
    const result = await supervisor.handleExit({ code: 1, signal: null });
    assert.equal(result.scheduled, true);
    await timers.runNext(isRetryTimer);
    assert.equal(supervisor.state().attempts, attempt);
  }
  const exhausted = await supervisor.handleExit({ code: 1, signal: null });

  assert.equal(exhausted.escalated, true);
  assert.equal(calls.escalations.length, 1);
  assert.match(exhausted.reason, /restart budget exhausted/);
});

test("a restart in progress rejects duplicate exit handling", async () => {
  let release;
  const restartGate = new Promise((resolve) => {
    release = resolve;
  });
  const { supervisor, calls } = makeSupervisor({
    restart: async () => {
      await restartGate;
      return { ok: true, restarted: true };
    },
  });

  await supervisor.handleExit({ code: 1, signal: null });
  // Drive the scheduled restart into its in-flight state.
  const pending = supervisor.state();
  assert.equal(pending.restarting, true);
  const duplicate = await supervisor.handleExit({ code: 1, signal: null });

  assert.equal(duplicate.skipped, true);
  assert.match(duplicate.reason, /recovery already in progress/);
  release();
});

test("a healthy child replenishes the restart budget after the uptime window", async () => {
  const { supervisor, timers } = makeSupervisor();

  await supervisor.handleExit({ code: 1, signal: null });
  await timers.runNext(isRetryTimer);
  assert.equal(supervisor.state().attempts, 1);

  // The uptime timer only fires after the child stays healthy long enough.
  await timers.runNext((timer) => timer.delay >= 60_000);
  assert.equal(supervisor.state().attempts, 0);
});

test("backoff grows exponentially and is capped", () => {
  assert.equal(backoffDelay(1), DEFAULT_INITIAL_BACKOFF_MS);
  assert.equal(backoffDelay(2), DEFAULT_INITIAL_BACKOFF_MS * 2);
  assert.equal(backoffDelay(3), DEFAULT_INITIAL_BACKOFF_MS * 4);
  assert.equal(backoffDelay(10), DEFAULT_MAX_BACKOFF_MS);
});

test("exit classification distinguishes expected, fatal, and unexpected", () => {
  assert.equal(classifyAppServerExit({ expected: true }).kind, "expected");
  assert.equal(classifyAppServerExit({ signal: "SIGSEGV" }).kind, "fatal");
  assert.equal(classifyAppServerExit({ code: 1 }).kind, "unexpected");
  assert.equal(classifyAppServerExit({ code: 1 }).recoverable, true);
  assert.equal(classifyAppServerExit({ signal: "SIGTERM" }).kind, "unexpected");
  for (const signal of FATAL_SIGNALS) {
    assert.equal(classifyAppServerExit({ signal }).recoverable, false);
  }
});

test("dispose cancels a pending retry and blocks further recovery", async () => {
  const { supervisor, calls, timers } = makeSupervisor();

  await supervisor.handleExit({ code: 1, signal: null });
  supervisor.dispose();

  assert.equal(timers.timers[0].cleared, true);
  const result = await supervisor.handleExit({ code: 1, signal: null });
  assert.equal(result.skipped, true);
  assert.equal(calls.restarts.length, 0);
});

test("escalation fires once and permanently short-circuits further exits", async () => {
  const { supervisor, calls, timers } = makeSupervisor({
    maxAttempts: 1,
    restartResult: { ok: false, reason: "launch failed" },
  });

  // First crash schedules the single allowed attempt.
  await supervisor.handleExit({ code: 1, signal: null });
  assert.equal(supervisor.state().escalated, false);

  // The attempt fails at the bound, so supervision escalates exactly once.
  await timers.runNext(isRetryTimer);
  assert.equal(calls.restarts.length, 1);
  assert.equal(calls.escalations.length, 1);
  assert.equal(supervisor.state().escalated, true);
  // No further retry may be pending after escalation.
  assert.equal(
    timers.timers.some((timer) => !timer.cleared && isRetryTimer(timer)),
    false,
  );

  // Any later exit is short-circuited: no restart, no second escalation.
  const afterEscalation = await supervisor.handleExit({ code: 1, signal: null });
  assert.equal(afterEscalation.skipped, true);
  assert.equal(afterEscalation.reason, "supervision is not active");
  assert.equal(calls.restarts.length, 1);
  assert.equal(calls.escalations.length, 1);
  assert.equal(
    timers.timers.some((timer) => !timer.cleared && isRetryTimer(timer)),
    false,
  );
});
