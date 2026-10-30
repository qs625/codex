const assert = require("node:assert/strict");
const test = require("node:test");

const {
  normalizeThreadReadResponse,
} = require("./threadReadResponse.cjs");

test("normalizes only thread and preserves every top-level thread/read field", () => {
  const response = {
    thread: { id: "thread-1", turns: [{ id: "turn-1" }] },
    effectiveInitContext: {
      id: "context-1",
      effectiveFromTurnId: "turn-1",
    },
    runtimeRestartHistory: [{ eventType: "runtimeRestarted" }],
    runConfig: { model: "gpt-test" },
    futureProtocolField: { preserved: true },
  };
  const runtime = { provider: "native" };
  const normalizeCalls = [];
  const runConfigCalls = [];

  const result = normalizeThreadReadResponse(
    response,
    (thread, receivedRuntime) => {
      normalizeCalls.push([thread, receivedRuntime]);
      return { ...thread, normalized: true };
    },
    (thread, runConfig) => {
      runConfigCalls.push([thread, runConfig]);
      return { ...thread, persistedRunConfigApplied: true };
    },
    runtime,
  );

  assert.deepEqual(normalizeCalls, [[response.thread, runtime]]);
  assert.deepEqual(runConfigCalls, [
    [{ ...response.thread, normalized: true }, response.runConfig],
  ]);
  assert.deepEqual(result, {
    ...response,
    thread: {
      ...response.thread,
      normalized: true,
      persistedRunConfigApplied: true,
    },
  });
  assert.strictEqual(result.effectiveInitContext, response.effectiveInitContext);
  assert.strictEqual(result.runtimeRestartHistory, response.runtimeRestartHistory);
  assert.strictEqual(result.runConfig, response.runConfig);
  assert.strictEqual(result.futureProtocolField, response.futureProtocolField);
});
