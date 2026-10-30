import test from "node:test";
import assert from "node:assert/strict";

import { maybeNotifyProjectThreadCompleted } from "./systemNotification";
import type { Thread } from "../types";

const originalWindowDescriptor = Object.getOwnPropertyDescriptor(
  globalThis,
  "window",
);

function makeThread(overrides: Partial<Thread> = {}): Thread {
  return {
    id: "thread-1",
    sessionId: "session-1",
    forkedFromId: null,
    preview: "",
    ephemeral: false,
    modelProvider: "openai",
    model: "gpt-5",
    reasoningEffort: null,
    createdAt: 1,
    updatedAt: 1,
    lifecycleStatus: { type: "active", activeFlags: [] },
    path: null,
    cwd: "/work/project",
    cliVersion: "test",
    source: "cli",
    threadSource: null,
    agentNickname: null,
    agentRole: null,
    gitInfo: null,
    name: null,
    skills: [],
    turns: [],
    ...overrides,
  };
}

function notifyCompletedProjectThread(thread: Thread) {
  return maybeNotifyProjectThreadCompleted(thread, {
    type: "final",
    result: { type: "completed" },
  });
}

function captureNotificationPayloads() {
  const payloads: unknown[] = [];
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: {
      codexDesktop: {
        showSystemNotification: (payload: unknown) => {
          payloads.push(payload);
          return Promise.resolve({ ok: true });
        },
      },
    },
  });
  return payloads;
}

test.afterEach(() => {
  if (originalWindowDescriptor) {
    Object.defineProperty(globalThis, "window", originalWindowDescriptor);
  } else {
    Reflect.deleteProperty(globalThis, "window");
  }
});

test("project completion notifications use concise thread labels", () => {
  const payloads = captureNotificationPayloads();

  assert.equal(
    notifyCompletedProjectThread(
      makeThread({ name: " Build backend ", agentPath: "/project/backend" }),
    ),
    true,
  );
  assert.equal(notifyCompletedProjectThread(makeThread()), true);
  assert.equal(
    notifyCompletedProjectThread(
      makeThread({ name: "stale self prompt", path: "/self" }),
    ),
    true,
  );
  assert.deepEqual(payloads, [
    { title: "Project thread completed", body: "/project/backend" },
    { title: "Project thread completed", body: "project" },
    { title: "Project thread completed", body: "/self" },
  ]);
});

test("project completion notifications preserve long canonical paths", () => {
  const payloads = captureNotificationPayloads();
  const agentPath = `/project/${"nested-segment/".repeat(8)}worker`;

  assert.ok(agentPath.length > 96);
  assert.equal(
    notifyCompletedProjectThread(
      makeThread({
        name: "stale persisted title",
        agentPath,
      }),
    ),
    true,
  );
  assert.deepEqual(payloads, [
    { title: "Project thread completed", body: agentPath },
  ]);
});

test("maybeNotifyProjectThreadCompleted sends project completion through desktop IPC", () => {
  const payloads = captureNotificationPayloads();

  assert.equal(
    notifyCompletedProjectThread(
      makeThread({
        name: "Build backend",
        agentPath: "/project/backend",
      }),
    ),
    true,
  );
  assert.deepEqual(payloads, [
    { title: "Project thread completed", body: "/project/backend" },
  ]);
});

test("maybeNotifyProjectThreadCompleted returns false without sending for non-completed edges", () => {
  const payloads = captureNotificationPayloads();

  assert.equal(
    maybeNotifyProjectThreadCompleted(makeThread(), {
      type: "active",
      activeFlags: [],
    }),
    false,
  );
  assert.deepEqual(payloads, []);
});

test("maybeNotifyProjectThreadCompleted tolerates missing or failing desktop IPC", () => {
  Reflect.deleteProperty(globalThis, "window");
  assert.doesNotThrow(() => {
    assert.equal(notifyCompletedProjectThread(makeThread()), true);
  });

  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: {
      codexDesktop: {
        showSystemNotification: () => {
          throw new Error("blocked");
        },
      },
    },
  });
  assert.doesNotThrow(() => {
    assert.equal(notifyCompletedProjectThread(makeThread()), true);
  });

  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: {
      codexDesktop: {
        showSystemNotification: () => Promise.reject(new Error("blocked")),
      },
    },
  });
  assert.doesNotThrow(() => {
    assert.equal(notifyCompletedProjectThread(makeThread()), true);
  });
});
