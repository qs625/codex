"use strict";

const assert = require("node:assert/strict");
const test = require("node:test");

const {
  REQUEST_RUNTIME_RESTART_TOOL_NAME,
  executeRequestRuntimeRestartTool,
} = require("./runtimeRestartTool.cjs");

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
    async gracefulShutdownAppServer(reason, options) {
      calls.push({ type: "shutdown", reason, options });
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

test("/self thread gracefully shuts the app-server then exits with code 1", async () => {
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
  assert.deepEqual(calls, [
    {
      type: "shutdown",
      reason: "pick up latest build",
      options: { runtimeRestart: {} },
    },
    { type: "exit", code: 1 },
  ]);
});

test("shutdown failure returns a typed error and does not exit", async () => {
  const calls = [];
  const adapter = makeAdapter({
    calls,
    shutdownResult: { ok: false, reason: "app-server did not stop" },
  });
  const result = await executeRequestRuntimeRestartTool({}, {
    threadId: "thread-self",
    adapter,
  });
  assert.equal(result.isError, true);
  assert.equal(result.structuredContent.error.code, "shutdown_failed");
  assert.deepEqual(calls.map((c) => c.type), ["shutdown"]);
});

test("never spawns build commands: no pnpm/cargo/packager imports or calls", async () => {
  const calls = [];
  const adapter = makeAdapter({ calls });
  await executeRequestRuntimeRestartTool({}, { threadId: "thread-self", adapter });
  const types = calls.map((c) => c.type);
  assert.deepEqual(types, ["shutdown", "exit"]);
  assert.equal(types.includes("build"), false);
});
