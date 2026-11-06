const test = require("node:test");
const assert = require("node:assert/strict");

const {
  createBootstrapRuntimeRecovery,
} = require("./bootstrapRuntimeRecovery.cjs");
const {
  normalizeThreadLifecycleStatus,
} = require("./threadLifecycleStatus.cjs");
const { listThreads } = require("./threadList.cjs");
const {
  createThreadAutoResumeCoordinator,
} = require("./threadAutoResume.cjs");
const {
  RESTART_RECOVERY_PROMPTS,
} = require("./restartRecoveryPrompts.cjs");

function deferred() {
  let resolve;
  const promise = new Promise((next) => {
    resolve = next;
  });
  return { promise, resolve };
}

test("bootstrap returns the first metadata list without awaiting fanout", async () => {
  const pending = deferred();
  const calls = [];
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => {
      calls.push("list");
      return { threads: [{ id: "thread-a" }] };
    },
    runRecoveryFanout: async ({ listedThreads }) => {
      calls.push(["fanout", listedThreads]);
      return pending.promise;
    },
  });

  assert.deepEqual(await bootstrap.loadMetadata(), {
    threads: [{ id: "thread-a" }],
  });
  assert.deepEqual(calls, [
    "list",
    ["fanout", [{ id: "thread-a" }]],
  ]);
  pending.resolve({ resumedThreadIds: ["thread-a"] });
  assert.deepEqual(await bootstrap.recoveryTask(), {
    resumedThreadIds: ["thread-a"],
  });
});

test("bootstrap fans out one startup snapshot only once", async () => {
  let listCalls = 0;
  const snapshots = [];
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => ({
      threads: [{ id: `thread-${++listCalls}` }],
    }),
    runRecoveryFanout: async ({ listedThreads }) => {
      snapshots.push(listedThreads);
      return {};
    },
  });

  await bootstrap.loadMetadata();
  await bootstrap.recoveryTask();
  await bootstrap.loadMetadata();
  assert.equal(listCalls, 2);
  assert.deepEqual(snapshots, [[{ id: "thread-1" }]]);
});

test("wire thread/list preserves an interrupted parent and restores typed threads once", async () => {
  let listCalls = 0;
  const submitted = [];
  const wireThreads = [
    {
      id: "restart-requester",
      agentPath: "/self",
      lifecycleStatus: {
        type: "final",
        result: { type: "runtimeRestartInterrupted" },
      },
      updatedAt: 5,
    },
    {
      id: "active-child",
      agentPath: "/self/child",
      parentThreadId: "restart-requester",
      lifecycleStatus: {
        type: "active",
        activeFlags: ["running"],
      },
      updatedAt: 4,
    },
    {
      id: "restart-nonrequester",
      lifecycleStatus: {
        type: "final",
        result: { type: "runtimeRestartInterrupted" },
      },
      updatedAt: 3,
    },
    {
      id: "ordinary-aborted",
      lifecycleStatus: {
        type: "final",
        result: { type: "interrupted" },
      },
      updatedAt: 2,
    },
    {
      id: "completed",
      lifecycleStatus: {
        type: "final",
        result: { type: "completed" },
      },
      updatedAt: 1,
    },
  ];
  const appServerClient = {
    async request(method) {
      assert.equal(method, "thread/list");
      listCalls += 1;
      return { data: wireThreads, nextCursor: null };
    },
  };
  const coordinator = createThreadAutoResumeCoordinator({
    sendResumeInput: async (thread, text) => {
      submitted.push([thread.id, text]);
    },
  });
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => ({
      threads: await listThreads(appServerClient, (thread) => ({
        ...thread,
        lifecycleStatus: normalizeThreadLifecycleStatus(
          thread.lifecycleStatus,
        ),
      })),
    }),
    runRecoveryFanout: ({ listedThreads }) =>
      coordinator.resumeRestartInterruptedThreads(listedThreads),
  });

  const metadata = await bootstrap.loadMetadata();
  await bootstrap.recoveryTask();
  await bootstrap.loadMetadata();

  assert.equal(listCalls, 2);
  assert.deepEqual(
    metadata.threads.find((thread) => thread.id === "restart-requester")
      ?.lifecycleStatus,
    {
      type: "final",
      result: { type: "runtimeRestartInterrupted" },
    },
  );
  assert.deepEqual(
    metadata.threads.find((thread) => thread.id === "active-child")
      ?.lifecycleStatus,
    {
      type: "active",
      activeFlags: ["running"],
    },
  );
  assert.deepEqual(submitted, [
    ["restart-requester", RESTART_RECOVERY_PROMPTS.projectRootFanout],
    ["restart-nonrequester", RESTART_RECOVERY_PROMPTS.projectRootFanout],
  ]);
});

test("disposed bootstrap skips startup fanout", async () => {
  const pending = deferred();
  let fanoutCalls = 0;
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => pending.promise,
    runRecoveryFanout: async () => {
      fanoutCalls += 1;
    },
  });

  const metadata = bootstrap.loadMetadata();
  bootstrap.dispose();
  pending.resolve({ threads: [{ id: "thread-a" }] });
  await metadata;
  assert.equal(await bootstrap.recoveryTask(), null);
  assert.equal(fanoutCalls, 0);
});
