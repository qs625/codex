import test from "node:test";
import assert from "node:assert/strict";

import {
  getCloudProjectTaskClient,
  resolveProjectTaskClient,
} from "./useProjectTaskSnapshot";

const wireTask = {
  id: "t1",
  title: "Ship it",
  description: "",
  status: "todo",
  needsDecision: false,
  decisionPrompt: null,
  creatorThreadId: "thread-1",
  creatorAgentPath: "/qs_bot",
  createdAt: 1,
  updatedAt: 2,
  progress: [],
};

function withCodexDesktop<T>(api: unknown, run: () => T): T {
  const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: { codexDesktop: api },
  });
  try {
    return run();
  } finally {
    if (previous) Object.defineProperty(globalThis, "window", previous);
    else Reflect.deleteProperty(globalThis, "window");
  }
}

test("cloud project task client routes snapshot/create to the cloud IPC methods", async () => {
  const calls: unknown[] = [];
  const api = {
    snapshot: async () => ({ ok: true, version: 0, projectPath: "/local", tasks: [] }),
    create: async () => ({ ok: true, version: 0, task: wireTask }),
    projectTasksSnapshot: async (threadId: string) => {
      calls.push(["snapshot", threadId]);
      return {
        ok: true,
        structured: { ok: true, version: 3, projectPath: "/qs_bot", tasks: [wireTask] },
      };
    },
    projectTasksCreate: async (threadId: string, payload: unknown) => {
      calls.push(["create", threadId, payload]);
      return { ok: true, structured: { ok: true, version: 4, task: wireTask } };
    },
  };
  const client = withCodexDesktop(api, () => getCloudProjectTaskClient());
  assert.ok(client, "cloud client is available when the bridge exposes the methods");
  const snapshot = (await client!.snapshot({
    cwd: "/qs_bot",
    threadId: "thread-1",
  })) as {
    ok: boolean;
    version: number;
    projectPath: string;
    tasks: unknown[];
  };
  assert.deepEqual(snapshot, {
    ok: true,
    version: 3,
    projectPath: "/qs_bot",
    tasks: [wireTask],
  });
  const created = (await client!.create({
    cwd: "/qs_bot",
    threadId: "thread-1",
    title: "Ship it",
    description: "",
    idempotencyKey: "k1",
  })) as { ok: boolean; version: number; task: unknown };
  assert.equal(created.ok, true);
  assert.deepEqual(calls, [
    ["snapshot", "thread-1"],
    ["create", "thread-1", {
      cwd: "/qs_bot",
      threadId: "thread-1",
      title: "Ship it",
      description: "",
      idempotencyKey: "k1",
    }],
  ]);
});

test("resolveProjectTaskClient keeps local threads on the local IPC client", () => {
  const api = {
    snapshot: async () => ({ ok: true, version: 0, projectPath: "/local", tasks: [] }),
    create: async () => ({ ok: true, version: 0, task: wireTask }),
  };
  withCodexDesktop(api, () => {
    assert.equal(resolveProjectTaskClient(false), api);
    assert.equal(resolveProjectTaskClient(true), null);
  });
});
