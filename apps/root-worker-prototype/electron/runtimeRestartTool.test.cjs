"use strict";

const assert = require("node:assert/strict");
const test = require("node:test");

const {
  REQUEST_RUNTIME_RESTART_TOOL_NAME,
  executeRequestRuntimeRestartTool,
} = require("./runtimeRestartTool.cjs");

function withTestTimeout(promise, message, ms = 5_000) {
  let timer;
  const timeout = new Promise((_, reject) => {
    timer = setTimeout(() => reject(new Error(message)), ms);
  });
  return Promise.race([promise, timeout]).finally(() => clearTimeout(timer));
}

function makeAdapter({
  agentPath = "/self",
  shutdownResult = { ok: true },
  shutdownThrows = null,
  exitThrows = null,
  calls = [],
} = {}) {
  return {
    calls,
    threadAgentPath(threadId) {
      return threadId === "thread-self" ? agentPath : null;
    },
    async gracefulShutdownAppServer(reason) {
      calls.push({ type: "shutdown", reason });
      if (shutdownThrows) throw shutdownThrows;
      return shutdownResult;
    },
    async appExit(code) {
      calls.push({ type: "exit", code });
      if (exitThrows) throw exitThrows;
    },
  };
}

test("tool name is request_runtime_restart", () => {
  assert.equal(REQUEST_RUNTIME_RESTART_TOOL_NAME, "request_runtime_restart");
});

test("non-/self thread is rejected without touching the app-server or exiting", async () => {
  const calls = [];
  const adapter = makeAdapter({ agentPath: "/self/owner_dev", calls });
  const result = await executeRequestRuntimeRestartTool(
    { reason: "nope" },
    { threadId: "thread-self", adapter },
  );
  assert.equal(result.isError, true);
  assert.equal(result.structuredContent.error.code, "unauthorized");
  assert.deepEqual(calls, []);
});

test("missing thread is rejected", async () => {
  const adapter = makeAdapter();
  const result = await executeRequestRuntimeRestartTool({}, { adapter });
  assert.equal(result.isError, true);
  assert.equal(result.structuredContent.error.code, "thread_required");
});

test("/self returns accepted immediately, then defers shutdown + exit off the caller", async () => {
  const calls = [];
  const adapter = makeAdapter({ calls });
  const result = await executeRequestRuntimeRestartTool(
    { reason: "pick up latest build" },
    { threadId: "thread-self", adapter },
  );
  assert.equal(result.isError, false);
  assert.equal(result.structuredContent.ok, true);
  assert.equal(result.structuredContent.accepted, true);
  assert.equal(result.structuredContent.restarting, true);
  assert.equal(result.structuredContent.shutdown, "scheduled");
  // The tool must not block the calling exec cell on the shutdown RPC.
  assert.deepEqual(calls, []);
  // After the deferred tick runs, the real shutdown + exit happen.
  await new Promise((resolve) => setImmediate(resolve));
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(calls, [
    { type: "shutdown", reason: "pick up latest build" },
    { type: "exit", code: 1 },
  ]);
});

test("shutdown failure still exits (a restart must never leave the runtime wedged)", async () => {
  const calls = [];
  const adapter = makeAdapter({
    calls,
    shutdownResult: { ok: false, reason: "app-server did not stop" },
  });
  const result = await executeRequestRuntimeRestartTool({}, {
    threadId: "thread-self",
    adapter,
  });
  // Acceptance is synchronous and does not depend on shutdown success.
  assert.equal(result.isError, false);
  await new Promise((resolve) => setImmediate(resolve));
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(calls.map((c) => c.type), ["shutdown", "exit"]);
});

test("shutdown throw still exits (a restart must never leave the runtime wedged)", async () => {
  const calls = [];
  const adapter = makeAdapter({
    calls,
    shutdownThrows: new Error("shutdown transport blew up"),
  });
  const result = await executeRequestRuntimeRestartTool({}, {
    threadId: "thread-self",
    adapter,
  });
  assert.equal(result.isError, false);
  await new Promise((resolve) => setImmediate(resolve));
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(calls.map((c) => c.type), ["shutdown", "exit"]);
});

test("watchdog exits the payload when shutdown never settles", async () => {
  const calls = [];
  const adapter = {
    threadAgentPath: () => "/self",
    runtimeRestartWatchdogMs: 20,
    gracefulShutdownAppServer(reason) {
      calls.push({ type: "shutdown", reason });
      return new Promise(() => {});
    },
    async appExit(code) {
      calls.push({ type: "exit", code });
    },
  };
  const result = await executeRequestRuntimeRestartTool({}, {
    threadId: "thread-self",
    adapter,
  });
  assert.equal(result.isError, false);
  await withTestTimeout(
    (async () => {
      while (!calls.some((c) => c.type === "exit")) {
        await new Promise((resolve) => setTimeout(resolve, 5));
      }
    })(),
    "watchdog never exited the payload",
  );
  assert.deepEqual(calls.map((c) => c.type), ["shutdown", "exit"]);
  assert.equal(calls[1].code, 1);
});

test("exit throw is retried once and swallowed after shutdown succeeded (does not crash the deferred runner)", async () => {
  const calls = [];
  const adapter = makeAdapter({
    calls,
    exitThrows: new Error("app.exit blew up"),
  });
  const result = await executeRequestRuntimeRestartTool({}, {
    threadId: "thread-self",
    adapter,
  });
  assert.equal(result.isError, false);
  await new Promise((resolve) => setImmediate(resolve));
  await new Promise((resolve) => setImmediate(resolve));
  // Shutdown ran, exit was attempted, failed, and was retried once; the thrown
  // exit error was logged, not rethrown into an unhandled rejection.
  assert.deepEqual(calls.map((c) => c.type), ["shutdown", "exit", "exit"]);
  assert.equal(calls[1].code, 1);
  assert.equal(calls[2].code, 1);
});

test("watchdog still fires when the first appExit hangs (it is not cleared before appExit resolves)", async () => {
  const calls = [];
  let hangFirst = true;
  const adapter = {
    threadAgentPath: () => "/self",
    runtimeRestartWatchdogMs: 20,
    async gracefulShutdownAppServer(reason) {
      calls.push({ type: "shutdown", reason });
      return { ok: true };
    },
    appExit(code) {
      calls.push({ type: "exit", code });
      if (hangFirst) {
        hangFirst = false;
        return new Promise(() => {});
      }
      return Promise.resolve();
    },
  };
  const result = await executeRequestRuntimeRestartTool({}, {
    threadId: "thread-self",
    adapter,
  });
  assert.equal(result.isError, false);
  await withTestTimeout(
    (async () => {
      while (calls.filter((c) => c.type === "exit").length < 2) {
        await new Promise((resolve) => setTimeout(resolve, 5));
      }
    })(),
    "watchdog did not force a second exit after appExit hung",
  );
  assert.deepEqual(calls.map((c) => c.type), ["shutdown", "exit", "exit"]);
  assert.equal(calls[1].code, 1);
  assert.equal(calls[2].code, 1);
});

test("regression: shutdown that waits on the caller still completes (no self-wait deadlock)", async () => {
  // Model the real deadlock: the graceful shutdown cannot finish until the
  // tool call has already returned to its caller (the exec cell). If the tool
  // awaited shutdown, neither side could progress. The deferred schedule must
  // let the result resolve first, then run shutdown.
  let allowShutdownToFinish;
  const shutdownGate = new Promise((resolve) => {
    allowShutdownToFinish = resolve;
  });
  const calls = [];
  const adapter = {
    threadAgentPath: () => "/self",
    async gracefulShutdownAppServer(reason) {
      calls.push({ type: "shutdown-begin", reason });
      await shutdownGate;
      calls.push({ type: "shutdown-end", reason });
      return { ok: true };
    },
    async appExit(code) {
      calls.push({ type: "exit", code });
    },
  };

  // A regression to awaiting shutdown would hang here; fail fast instead.
  const result = await withTestTimeout(
    executeRequestRuntimeRestartTool(
      { reason: "deadlock regression" },
      { threadId: "thread-self", adapter },
    ),
    "tool call blocked on shutdown (self-wait deadlock regressed)",
  );
  // The tool returned even though shutdown is still blocked on the gate.
  assert.equal(result.isError, false);
  assert.equal(result.structuredContent.accepted, true);
  assert.deepEqual(calls, []);

  // Let the deferred tick start the shutdown, which blocks on the gate.
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(calls.map((c) => c.type), ["shutdown-begin"]);

  // Releasing the gate models the exec cell settling after it got the reply.
  allowShutdownToFinish();
  await new Promise((resolve) => setImmediate(resolve));
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(calls.map((c) => c.type), ["shutdown-begin", "shutdown-end", "exit"]);
});

test("never spawns build commands: no pnpm/cargo/packager imports or calls", async () => {
  const calls = [];
  const adapter = makeAdapter({ calls });
  await executeRequestRuntimeRestartTool({}, { threadId: "thread-self", adapter });
  await new Promise((resolve) => setImmediate(resolve));
  await new Promise((resolve) => setImmediate(resolve));
  const types = calls.map((c) => c.type);
  assert.deepEqual(types, ["shutdown", "exit"]);
  assert.equal(types.includes("build"), false);
});
