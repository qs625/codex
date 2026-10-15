const test = require("node:test");
const assert = require("node:assert/strict");

const {
  createBootstrapRuntimeRecovery,
} = require("./bootstrapRuntimeRecovery.cjs");

function deferred() {
  let resolve;
  const promise = new Promise((next) => {
    resolve = next;
  });
  return { promise, resolve };
}

test("bootstrap returns the first metadata list without awaiting restart recovery", async () => {
  const pendingRecovery = deferred();
  const calls = [];
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => {
      calls.push("list");
      return { threads: [{ id: "thread-a" }] };
    },
    recoverPending: async () => {
      calls.push("recover");
      return pendingRecovery.promise;
    },
    runRecoveryFanout: async () => {
      calls.push("fanout");
      return {};
    },
    scheduleRecoveryRetries: () => calls.push("schedule"),
    mergeRecoveryResults: (...results) => results,
  });

  const listResult = await bootstrap.loadMetadata();

  assert.deepEqual(listResult.threads, [{ id: "thread-a" }]);
  assert.deepEqual(calls, ["list", "recover"]);

  pendingRecovery.resolve({ recoveryOccurrenceId: "restart-1" });
  await bootstrap.recoveryTask();
  assert.deepEqual(calls, [
    "list",
    "recover",
    "schedule",
    "fanout",
    "list",
    "fanout",
  ]);
});

test("multiple bootstrap loads share one background recovery task", async () => {
  const calls = [];
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => {
      calls.push("list");
      return { threads: [] };
    },
    recoverPending: async () => {
      calls.push("recover");
      return {};
    },
    runRecoveryFanout: async () => {
      calls.push("fanout");
      return {};
    },
    scheduleRecoveryRetries: () => calls.push("schedule"),
    mergeRecoveryResults: (...results) => results,
  });

  await bootstrap.loadMetadata();
  await bootstrap.loadMetadata();
  await bootstrap.recoveryTask();

  assert.equal(calls.filter((call) => call === "recover").length, 1);
  assert.equal(calls.filter((call) => call === "fanout").length, 2);
});

test("bootstrap preserves metadata list errors and does not start recovery", async () => {
  let recoveryCalls = 0;
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => {
      throw new Error("typed list failure");
    },
    recoverPending: async () => {
      recoveryCalls += 1;
      return {};
    },
    runRecoveryFanout: async () => ({}),
    scheduleRecoveryRetries: () => {},
    mergeRecoveryResults: (...results) => results,
  });

  await assert.rejects(bootstrap.loadMetadata(), /typed list failure/);
  assert.equal(recoveryCalls, 0);
  assert.equal(bootstrap.recoveryTask(), null);
});

test("initial fanout failure keeps delayed retries and permits bootstrap reentry", async () => {
  const calls = [];
  let fanoutAttempts = 0;
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => {
      calls.push("list");
      return { threads: [{ id: "thread-a" }] };
    },
    recoverPending: async () => {
      calls.push("recover");
      return { recoveryOccurrenceId: "restart-1" };
    },
    runRecoveryFanout: async () => {
      calls.push("fanout");
      fanoutAttempts += 1;
      if (fanoutAttempts === 1) {
        throw new Error("transient loaded-list failure");
      }
      return {};
    },
    scheduleRecoveryRetries: () => calls.push("schedule"),
    mergeRecoveryResults: (...results) => results,
    logger: { warn: () => {} },
  });

  await bootstrap.loadMetadata();
  assert.equal(await bootstrap.recoveryTask(), null);
  assert.deepEqual(calls, ["list", "recover", "schedule", "fanout"]);

  await bootstrap.loadMetadata();
  await bootstrap.recoveryTask();
  assert.equal(calls.filter((call) => call === "recover").length, 2);
  assert.equal(calls.filter((call) => call === "schedule").length, 2);
  assert.equal(calls.filter((call) => call === "fanout").length, 3);
});

test("recoverPending failure permits a later bootstrap retry", async () => {
  let recoverAttempts = 0;
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => ({ threads: [] }),
    recoverPending: async () => {
      recoverAttempts += 1;
      if (recoverAttempts === 1) {
        throw new Error("transient intent-store failure");
      }
      return {};
    },
    runRecoveryFanout: async () => ({}),
    scheduleRecoveryRetries: () => {},
    mergeRecoveryResults: (...results) => results,
    logger: { warn: () => {} },
  });

  await bootstrap.loadMetadata();
  assert.equal(await bootstrap.recoveryTask(), null);
  await bootstrap.loadMetadata();
  await bootstrap.recoveryTask();

  assert.equal(recoverAttempts, 2);
});

test("background metadata refresh failure permits a later bootstrap retry", async () => {
  let listCalls = 0;
  let recoverCalls = 0;
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => {
      listCalls += 1;
      if (listCalls === 2) {
        throw new Error("transient metadata refresh failure");
      }
      return { threads: [] };
    },
    recoverPending: async () => {
      recoverCalls += 1;
      return {};
    },
    runRecoveryFanout: async () => ({}),
    scheduleRecoveryRetries: () => {},
    mergeRecoveryResults: (...results) => results,
    logger: { warn: () => {} },
  });

  await bootstrap.loadMetadata();
  assert.equal(await bootstrap.recoveryTask(), null);
  await bootstrap.loadMetadata();
  await bootstrap.recoveryTask();

  assert.equal(recoverCalls, 2);
  assert.equal(listCalls, 4);
});

test("typed fanout failures keep the occurrence re-enterable", async () => {
  let recoveryRuns = 0;
  const successfulThreadIds = new Set();
  const deliveredThreadIds = [];
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => ({
      threads: [{ id: "thread-a" }, { id: "thread-b" }],
    }),
    recoverPending: async () => ({}),
    runRecoveryFanout: async () => {
      recoveryRuns += 1;
      if (recoveryRuns <= 2) {
        if (!successfulThreadIds.has("thread-b")) {
          deliveredThreadIds.push("thread-b");
        }
        successfulThreadIds.add("thread-b");
        return {
          resumedThreadIds: recoveryRuns === 1 ? ["thread-b"] : [],
          failedThreadIds: ["thread-a"],
        };
      }
      if (!successfulThreadIds.has("thread-a")) {
        deliveredThreadIds.push("thread-a");
      }
      successfulThreadIds.add("thread-a");
      return {
        resumedThreadIds: ["thread-a"],
        failedThreadIds: [],
      };
    },
    scheduleRecoveryRetries: () => {},
    mergeRecoveryResults: (...results) => ({
      resumedThreadIds: [
        ...new Set(results.flatMap((result) => result.resumedThreadIds ?? [])),
      ],
      failedThreadIds: [
        ...new Set(results.flatMap((result) => result.failedThreadIds ?? [])),
      ].filter((threadId) => !successfulThreadIds.has(threadId)),
    }),
  });

  await bootstrap.loadMetadata();
  const firstTask = bootstrap.recoveryTask();
  const first = await firstTask;
  assert.deepEqual(first.autoResume.failedThreadIds, ["thread-a"]);
  assert.equal(bootstrap.recoveryTask(), null);

  await bootstrap.loadMetadata();
  await bootstrap.recoveryTask();
  assert.equal(recoveryRuns, 4);
  assert.deepEqual([...successfulThreadIds].sort(), ["thread-a", "thread-b"]);
  assert.deepEqual(deliveredThreadIds, ["thread-b", "thread-a"]);
});

test("delayed retry refreshes semantic metadata for cold candidates", async () => {
  let retryFanout = null;
  const fanoutCandidates = [];
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => ({
      threads: [{ id: "cold-active", lifecycleStatus: { type: "active" } }],
    }),
    recoverPending: async () => ({}),
    runRecoveryFanout: async ({ listedThreads }) => {
      fanoutCandidates.push(listedThreads.map((thread) => thread.id));
      return { resumedThreadIds: [], failedThreadIds: [] };
    },
    scheduleRecoveryRetries: ({ runFanout }) => {
      retryFanout = runFanout;
    },
    mergeRecoveryResults: () => ({
      resumedThreadIds: [],
      failedThreadIds: [],
    }),
  });

  await bootstrap.loadMetadata();
  await bootstrap.recoveryTask();
  await retryFanout();

  assert.deepEqual(fanoutCandidates, [
    ["cold-active"],
    ["cold-active"],
    ["cold-active"],
  ]);
});
