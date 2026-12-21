import test from "node:test";
import assert from "node:assert/strict";

import type { CloudAgentInstance } from "./cloudAgent";
import {
  pollPendingSpawnInstance,
  type PendingSpawnPollOptions,
} from "./cloudAgentSpawnPoll";

function instance(patch: Partial<CloudAgentInstance> = {}): CloudAgentInstance {
  return {
    threadId: "spawn-1",
    spawnId: "spawn-1",
    status: "pending",
    statusLabel: "pending",
    error: "",
    name: "客服助手",
    description: "",
    sandboxSessionId: "",
    endpointUrl: "",
    createdAt: "1796889065Z",
    ...patch,
  };
}

/// Deterministic clock: every sleep advances time and records the delay.
function fakeClock() {
  let time = 0;
  const delays: number[] = [];
  return {
    delays,
    now: () => time,
    sleep: async (ms: number) => {
      delays.push(ms);
      time += ms;
    },
  };
}

test("polls until the row leaves pending and returns the settled instance", async () => {
  const clock = fakeClock();
  const seen: string[] = [];
  let calls = 0;
  const result = await pollPendingSpawnInstance(
    {
      getInstance: async (id) => {
        calls += 1;
        seen.push(id);
        if (calls < 3) {
          return { ok: true, data: instance() };
        }
        return {
          ok: true,
          data: instance({ threadId: "thread-real", status: "running" }),
        };
      },
    },
    "spawn-1",
    { now: clock.now, sleep: clock.sleep } satisfies PendingSpawnPollOptions,
  );
  assert.equal(result.kind, "settled");
  if (result.kind === "settled") {
    assert.equal(result.instance.threadId, "thread-real");
    assert.equal(result.instance.status, "running");
  }
  assert.equal(calls, 3);
  assert.deepEqual(seen, ["spawn-1", "spawn-1", "spawn-1"]);
  assert.deepEqual(clock.delays, [2_000, 2_000, 2_000]);
});

test("returns the failed row so the caller can show the error", async () => {
  const clock = fakeClock();
  const result = await pollPendingSpawnInstance(
    {
      getInstance: async () => ({
        ok: true,
        data: instance({
          status: "failed",
          error: "spawn interrupted by control-plane restart",
        }),
      }),
    },
    "spawn-1",
    { now: clock.now, sleep: clock.sleep },
  );
  assert.equal(result.kind, "settled");
  if (result.kind === "settled") {
    assert.equal(result.instance.status, "failed");
    assert.equal(result.instance.error, "spawn interrupted by control-plane restart");
  }
  assert.equal(clock.delays.length, 1);
});

test("a poll failure is returned as a typed error instead of looping forever", async () => {
  const clock = fakeClock();
  const result = await pollPendingSpawnInstance(
    {
      getInstance: async () => ({
        ok: false,
        code: "not_found",
        message: "Unknown instance",
      }),
    },
    "spawn-1",
    { now: clock.now, sleep: clock.sleep },
  );
  assert.equal(result.kind, "error");
  if (result.kind === "error") {
    assert.equal(result.failure.code, "not_found");
  }
  assert.equal(clock.delays.length, 1);
});

test("stops with timeout once the polling budget is spent", async () => {
  const clock = fakeClock();
  let calls = 0;
  const result = await pollPendingSpawnInstance(
    {
      getInstance: async () => {
        calls += 1;
        return { ok: true, data: instance() };
      },
    },
    "spawn-1",
    { now: clock.now, sleep: clock.sleep, intervalMs: 2_000, maxMs: 5_000 },
  );
  assert.equal(result.kind, "timeout");
  // 2s, 4s and a final poll right at the 5s deadline before giving up.
  assert.equal(calls, 3);
  // The last sleep is clipped to the remaining budget.
  assert.deepEqual(clock.delays, [2_000, 2_000, 1_000]);
});

test("an aborted poll exits as cancelled without another request", async () => {
  const clock = fakeClock();
  const controller = new AbortController();
  let calls = 0;
  const result = await pollPendingSpawnInstance(
    {
      getInstance: async () => {
        calls += 1;
        controller.abort();
        return { ok: true, data: instance() };
      },
    },
    "spawn-1",
    {
      now: clock.now,
      sleep: clock.sleep,
      signal: controller.signal,
    },
  );
  assert.equal(result.kind, "cancelled");
  assert.equal(calls, 1);
});

test("an empty thread id is cancelled without polling", async () => {
  const clock = fakeClock();
  let calls = 0;
  const result = await pollPendingSpawnInstance(
    {
      getInstance: async () => {
        calls += 1;
        return { ok: true, data: instance() };
      },
    },
    "  ",
    { now: clock.now, sleep: clock.sleep },
  );
  assert.equal(result.kind, "cancelled");
  assert.equal(calls, 0);
});
