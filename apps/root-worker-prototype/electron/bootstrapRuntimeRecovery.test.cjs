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
