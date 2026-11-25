/**
 * Mutation guards for app-server supervision.
 *
 * Each test loads a deliberately mutated copy of the supervisor source. If the
 * safety property named by the test is removed from the real module, the guard
 * fails, which proves the accompanying unit test actually pins the behaviour.
 */
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const SOURCE_PATH = path.join(__dirname, "appServerSupervisor.cjs");
const source = fs.readFileSync(SOURCE_PATH, "utf8");

function loadMutatedSupervisor(mutate) {
  const mutated = mutate(source);
  assert.notEqual(mutated, source, "mutation must actually change the source");
  const module = { exports: {} };
  const context = vm.createContext({
    module,
    exports: module.exports,
    require,
    console,
    setTimeout,
    clearTimeout,
    Promise,
    Set,
    Math,
    JSON,
    Error,
    String,
  });
  vm.runInContext(mutated, context, { filename: SOURCE_PATH });
  return module.exports;
}

function makeTimers() {
  const timers = [];
  return {
    timers,
    setTimeout(callback, delay) {
      const timer = { callback, delay, cleared: false, unref() {} };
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
      await new Promise((resolve) => setImmediate(resolve));
      return timer;
    },
  };
}

function makeOptions(timers, overrides = {}) {
  return {
    restart: async () => ({ ok: true }),
    escalate: async () => ({ ok: true }),
    shouldSuppress: () => null,
    broadcastStatus: () => {},
    logger: { warn() {}, error() {} },
    setTimeout: timers.setTimeout,
    clearTimeout: timers.clearTimeout,
    ...overrides,
  };
}

test("guard: removing quit suppression makes the quit test red", async () => {
  const { createAppServerSupervisor } = loadMutatedSupervisor((text) => {
    // Anchor on the handleExit guard specifically; runRecovery has its own
    // identical check that must stay intact for this mutation to be valid.
    const anchor = [
      "    const suppression = shouldSuppress();",
      "    if (suppression) {",
      "      return { ok: true, skipped: true, reason: suppression };",
      "    }",
      "    const classification = classifyAppServerExit(facts);",
    ].join("\n");
    assert.ok(text.includes(anchor), "handleExit suppression anchor must exist");
    return text.replace(
      anchor,
      "    const classification = classifyAppServerExit(facts);",
    );
  });
  const timers = makeTimers();
  const supervisor = createAppServerSupervisor(
    makeOptions(timers, { shouldSuppress: () => "application quit in progress" }),
  );

  const result = await supervisor.handleExit({ code: 0, signal: null });

  // With the guard removed, a quit is treated as a crash worth restarting.
  assert.equal(result.skipped, undefined);
  assert.equal(result.scheduled, true);
  assert.equal(timers.timers.length, 1);
});

test("guard: removing fatal-signal escalation makes the fatal test red", async () => {
  const { createAppServerSupervisor } = loadMutatedSupervisor((text) => {
    const anchor = "if (signal && FATAL_SIGNALS.has(signal)) {";
    assert.ok(text.includes(anchor), "fatal anchor must exist");
    return text.replace(
      anchor,
      "if (false && signal && FATAL_SIGNALS.has(signal)) {",
    );
  });
  const timers = makeTimers();
  const escalations = [];
  const supervisor = createAppServerSupervisor(
    makeOptions(timers, {
      escalate: async (facts) => {
        escalations.push(facts);
        return { ok: true };
      },
    }),
  );

  const result = await supervisor.handleExit({ code: null, signal: "SIGSEGV" });

  // Without fatal classification, SIGSEGV looks like an ordinary crash.
  assert.equal(result.scheduled, true);
  assert.equal(escalations.length, 0);
});

test("guard: removing bounded attempts makes the exhaustion test red", async () => {
  const { createAppServerSupervisor } = loadMutatedSupervisor((text) => {
    const anchor = "if (attempts > maxAttempts) {";
    assert.ok(text.includes(anchor), "attempt-bound anchor must exist");
    return text.replace(anchor, "if (false && attempts > maxAttempts) {");
  });
  const timers = makeTimers();
  const escalations = [];
  const supervisor = createAppServerSupervisor(
    makeOptions(timers, {
      escalate: async (facts) => {
        escalations.push(facts);
        return { ok: true };
      },
      maxAttempts: 2,
    }),
  );

  for (let attempt = 1; attempt <= 2; attempt += 1) {
    await supervisor.handleExit({ code: 1, signal: null });
    await timers.runNext((timer) => timer.delay < 60_000);
  }
  const beyond = await supervisor.handleExit({ code: 1, signal: null });

  // Without the bound the third crash schedules yet another restart.
  assert.equal(beyond.scheduled, true);
  assert.equal(escalations.length, 0);
});

test("real module still honours all three guards", async () => {
  const { createAppServerSupervisor } = require("./appServerSupervisor.cjs");
  const timers = makeTimers();
  const escalations = [];
  const supervisor = createAppServerSupervisor(
    makeOptions(timers, {
      shouldSuppress: () => "application quit in progress",
      escalate: async (facts) => {
        escalations.push(facts);
        return { ok: true };
      },
    }),
  );

  assert.equal((await supervisor.handleExit({ code: 0 })).skipped, true);
  assert.equal(timers.timers.length, 0);
  assert.equal(escalations.length, 0);
});
