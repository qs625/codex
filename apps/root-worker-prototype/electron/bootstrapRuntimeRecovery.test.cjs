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

test("bootstrap returns the first metadata list without awaiting recovery", async () => {
  const pending = deferred();
  const calls = [];
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => {
      calls.push("list");
      return { threads: [{ id: "thread-a" }] };
    },
    recoverPending: async () => {
      calls.push("recover");
      return pending.promise;
    },
    runRecoveryFanout: async () => {
      calls.push("fanout");
      return {};
    },
  });

  assert.deepEqual(await bootstrap.loadMetadata(), {
    threads: [{ id: "thread-a" }],
  });
  assert.deepEqual(calls, ["list", "recover"]);
  pending.resolve({ expectedThreadIds: [] });
  await bootstrap.recoveryTask();
  assert.deepEqual(calls, ["list", "recover", "fanout"]);
});

test("bootstrap uses one startup snapshot and never retries or relists", async () => {
  let listCalls = 0;
  let fanoutCalls = 0;
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => ({
      threads: [
        { id: "requester" },
        { id: `thread-${++listCalls}` },
      ],
    }),
    recoverPending: async () => ({ expectedThreadIds: ["requester"] }),
    runRecoveryFanout: async ({ expectedRestart, listedThreads }) => {
      fanoutCalls += 1;
      assert.deepEqual(expectedRestart.expectedThreadIds, ["requester"]);
      assert.deepEqual(listedThreads, [{ id: "thread-1" }]);
      return { failedThreadIds: ["thread-1"] };
    },
    logger: { warn() {} },
  });

  await bootstrap.loadMetadata();
  await bootstrap.recoveryTask();
  await bootstrap.loadMetadata();
  assert.equal(listCalls, 2);
  assert.equal(fanoutCalls, 1);
});

test("requester recovery rejection does not cancel nonrequester fanout", async () => {
  const calls = [];
  const requesterError = new Error("requester delivery failed");
  requesterError.expectedThreadIds = ["requester"];
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => ({
      threads: [{ id: "requester" }, { id: "participant" }],
    }),
    recoverPending: async () => {
      throw requesterError;
    },
    runRecoveryFanout: async ({ listedThreads }) => {
      calls.push(listedThreads.map((thread) => thread.id));
      return {};
    },
    logger: { warn() {} },
  });

  await bootstrap.loadMetadata();
  await bootstrap.recoveryTask();
  assert.deepEqual(calls, [["participant"]]);
});

test("unknown requester targets fail closed without fanout", async () => {
  let fanoutCalls = 0;
  const targetError = new Error("intent store unreadable");
  targetError.requesterTargetsUnknown = true;
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => ({ threads: [{ id: "requester" }] }),
    recoverPending: async () => {
      throw targetError;
    },
    runRecoveryFanout: async () => {
      fanoutCalls += 1;
    },
    logger: { warn() {} },
  });

  await bootstrap.loadMetadata();
  assert.equal(await bootstrap.recoveryTask(), null);
  assert.equal(fanoutCalls, 0);
});
