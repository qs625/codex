import test from "node:test";
import assert from "node:assert/strict";

import type { CloudAgentInstance, CloudAgentRow } from "./cloudAgent";
import { resumeCloudThreadFlow } from "./cloudAgentResume";

function instance(patch: Partial<CloudAgentInstance> = {}): CloudAgentInstance {
  return {
    threadId: "thread-1",
    status: "pending",
    errorMessage: "",
    ...patch,
  };
}

function row(patch: Partial<CloudAgentRow> = {}): CloudAgentRow {
  return {
    threadId: "thread-1",
    name: "客服助手",
    status: "running",
    statusLabel: "running",
    errorMessage: "",
    ...patch,
  };
}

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

test("pending resume polls until running, reloads, then connects", async () => {
  const clock = fakeClock();
  const calls: string[] = [];
  let polls = 0;
  const result = await resumeCloudThreadFlow({
    api: {
      resumeInstance: async (id) => {
        calls.push(`resume:${id}`);
        return {
          ok: true,
          data: { threadId: id, status: "pending" },
        };
      },
      getInstance: async (id) => {
        calls.push(`get:${id}`);
        polls += 1;
        return {
          ok: true,
          data: instance({ status: polls < 2 ? "pending" : "running" }),
        };
      },
    },
    threadId: "thread-1",
    reloadRows: async () => {
      calls.push("reload");
      return [row()];
    },
    beforeConnect: (id) => calls.push(`before:${id}`),
    connect: async (id) => {
      calls.push(`connect:${id}`);
      return { ok: true };
    },
    pollOptions: { now: clock.now, sleep: clock.sleep },
  });

  assert.equal(result.kind, "connected");
  assert.deepEqual(calls, [
    "resume:thread-1",
    "get:thread-1",
    "get:thread-1",
    "reload",
    "before:thread-1",
    "connect:thread-1",
  ]);
  assert.deepEqual(clock.delays, [2_000, 2_000]);
});

test("pending resume that settles failed returns the row error without connecting", async () => {
  const clock = fakeClock();
  let connected = 0;
  const result = await resumeCloudThreadFlow({
    api: {
      resumeInstance: async (id) => ({
        ok: true,
        data: { threadId: id, status: "pending" },
      }),
      getInstance: async () => ({
        ok: true,
        data: instance({ status: "failed", errorMessage: "sandbox quota exceeded" }),
      }),
    },
    threadId: "thread-1",
    reloadRows: async () => [row({ status: "failed", errorMessage: "sandbox quota exceeded" })],
    connect: async () => {
      connected += 1;
      return { ok: true };
    },
    pollOptions: { now: clock.now, sleep: clock.sleep },
  });

  assert.deepEqual(result, {
    kind: "resume_failed",
    threadId: "thread-1",
    errorMessage: "sandbox quota exceeded",
  });
  assert.equal(connected, 0);
});

test("pending resume times out after the five-minute budget without connecting", async () => {
  const clock = fakeClock();
  let connected = 0;
  const result = await resumeCloudThreadFlow({
    api: {
      resumeInstance: async (id) => ({
        ok: true,
        data: { threadId: id, status: "pending" },
      }),
      getInstance: async () => ({ ok: true, data: instance() }),
    },
    threadId: "thread-1",
    reloadRows: async () => [row({ status: "pending" })],
    connect: async () => {
      connected += 1;
      return { ok: true };
    },
    pollOptions: { now: clock.now, sleep: clock.sleep, intervalMs: 2_000, maxMs: 5_000 },
  });

  assert.deepEqual(result, { kind: "timeout", threadId: "thread-1" });
  assert.equal(connected, 0);
  assert.deepEqual(clock.delays, [2_000, 2_000, 1_000]);
});

test("a poll error is reported without connecting", async () => {
  const clock = fakeClock();
  let connected = 0;
  const result = await resumeCloudThreadFlow({
    api: {
      resumeInstance: async (id) => ({
        ok: true,
        data: { threadId: id, status: "pending" },
      }),
      getInstance: async () => ({
        ok: false,
        code: "not_found",
        message: "Unknown instance",
      }),
    },
    threadId: "thread-1",
    reloadRows: async () => [row({ status: "pending" })],
    connect: async () => {
      connected += 1;
      return { ok: true };
    },
    pollOptions: { now: clock.now, sleep: clock.sleep },
  });

  assert.equal(result.kind, "poll_failed");
  if (result.kind === "poll_failed") {
    assert.equal(result.failure.code, "not_found");
  }
  assert.equal(connected, 0);
});

test("legacy synchronous running resume skips polling and connects", async () => {
  const calls: string[] = [];
  const result = await resumeCloudThreadFlow({
    api: {
      resumeInstance: async (id) => {
        calls.push(`resume:${id}`);
        return { ok: true, data: { threadId: id, status: "running" } };
      },
      getInstance: async () => {
        calls.push("get");
        return { ok: true, data: instance({ status: "running" }) };
      },
    },
    threadId: "thread-1",
    reloadRows: async () => {
      calls.push("reload");
      return [row()];
    },
    connect: async (id) => {
      calls.push(`connect:${id}`);
      return { ok: true };
    },
  });

  assert.equal(result.kind, "connected");
  assert.deepEqual(calls, ["resume:thread-1", "reload", "connect:thread-1"]);
});

test("a resume request failure is returned as a typed request failure", async () => {
  let reloaded = 0;
  const result = await resumeCloudThreadFlow({
    api: {
      resumeInstance: async () => ({
        ok: false,
        code: "resume_busy",
        message: "already rebuilding",
      }),
      getInstance: async () => ({ ok: true, data: instance() }),
    },
    threadId: "thread-1",
    reloadRows: async () => {
      reloaded += 1;
      return [];
    },
    connect: async () => ({ ok: true }),
  });

  assert.equal(result.kind, "request_failed");
  if (result.kind === "request_failed") {
    assert.equal(result.failure.code, "resume_busy");
  }
  assert.equal(reloaded, 0);
});
