const test = require("node:test");
const assert = require("node:assert/strict");

const {
  createBootstrapRuntimeRecovery,
  createBootstrapRecoveryLogger,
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
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

test("startup receipt distinguishes an eligible root row from a picker veto", async () => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "bootstrap-root-"));
  const logger = createBootstrapRecoveryLogger(home);
  try {
    const id = "PRIVATE-ROOT-ID";
    const bootstrap = createBootstrapRuntimeRecovery({
      diagnosticLogger: logger,
      listThreads: async () => ({
        selfProjectThreadId: id,
        threads: [
          { id, updatedAt: 1, lifecycleStatus: { type: "waiting" }, restartRecoveryEligible: true },
          { id, updatedAt: 1, lifecycleStatus: { type: "PRIVATE-STATE" }, restartRecoveryEligible: false },
        ],
      }),
    });
    await bootstrap.loadMetadata();
    const receipt = fs.readFileSync(path.join(home, "diagnostics", "bootstrap-recovery.jsonl"), "utf8");
    const entries = receipt.trim().split("\n").map(JSON.parse);
    const { timestamp, ...decision } = entries.find((entry) => entry.stage === "rootDecision");
    assert.equal(typeof timestamp, "string");
    assert.deepEqual(decision, {
      stage: "rootDecision", outcome: "end", root_duplicate_count: 1,
      root_explicit_available: true, root_backend_eligible: true, root_state: "mixed",
    });
    assert.equal(entries.find((entry) => entry.stage === "selection").root_candidate, false);
    assert.ok(!receipt.includes("PRIVATE"));
  } finally {
    logger.close();
    fs.rmSync(home, { recursive: true, force: true });
  }
});

test("receipt is overwritten, private, bounded, and excludes untrusted fields", () => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "bootstrap-receipt-"));
  try {
    const file = path.join(home, "diagnostics", "bootstrap-recovery.jsonl");
    const logger = createBootstrapRecoveryLogger(home);
    for (let i = 0; i < 2000; i++) {
      logger.record("attempt", "error", { attempt_index: i, id: "SECRET", body: "SECRET" },
        { rpcCode: -32600, message: "SECRET", stack: "SECRET" });
    }
    const content = fs.readFileSync(file, "utf8");
    assert.ok(Buffer.byteLength(content) <= 64 * 1024);
    assert.ok(content.includes('"rpcCode":-32600'));
    assert.ok(!content.includes("SECRET"));
    assert.equal(fs.statSync(file).mode & 0o777, 0o600);
    logger.close();
    const fresh = createBootstrapRecoveryLogger(home);
    assert.equal(fs.readFileSync(file, "utf8").trim().split("\n").length, 1);
    fresh.close();
  } finally {
    fs.rmSync(home, { recursive: true, force: true });
  }
});

test("receipt IO failures and throwing diagnostic loggers never escape", async () => {
  const fail = () => { throw new Error("SECRET"); };
  assert.doesNotThrow(() => createBootstrapRecoveryLogger("/unused", { mkdirSync: fail }).record("startup", "begin"));
  const logger = createBootstrapRecoveryLogger("/unused", {
    mkdirSync() {}, openSync() { return 1; }, fchmodSync() {}, writeSync: fail, closeSync() {},
  });
  assert.doesNotThrow(() => logger.record("bootstrap", "begin"));
  const bootstrap = createBootstrapRuntimeRecovery({
    diagnosticLogger: { record: fail },
    listThreads: async () => ({ threads: [] }),
  });
  assert.deepEqual(await bootstrap.loadMetadata(), { threads: [] });
});

test("two startup writers cannot grow the shared file beyond the fixed extent", () => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "bootstrap-writers-"));
  const first = createBootstrapRecoveryLogger(home);
  const second = createBootstrapRecoveryLogger(home);
  try {
    for (let i = 0; i < 2000; i++) {
      first.record("attempt", "begin", { attempt_index: i });
      second.record("attempt", "end", { attempt_index: i });
    }
    assert.ok(fs.statSync(path.join(home, "diagnostics", "bootstrap-recovery.jsonl")).size <= 64 * 1024);
  } finally {
    first.close();
    second.close();
    fs.rmSync(home, { recursive: true, force: true });
  }
});

test("throwing console and diagnostic loggers preserve failed fanout semantics", async () => {
  const fail = () => { throw new Error("logger failed"); };
  const threads = ["a", "b"].map((id) => ({
    id, lifecycleStatus: { type: "final", result: { type: "runtimeRestartInterrupted" } },
  }));
  let attempts = 0;
  const coordinator = createThreadAutoResumeCoordinator({
    logger: { warn: fail }, diagnosticLogger: { record: fail },
    sendResumeInput: async () => { attempts++; throw new Error("send failed"); },
  });
  const result = await coordinator.resumeRestartInterruptedThreads(threads);
  assert.equal(attempts, 2);
  assert.deepEqual(result.failedThreadIds, ["a", "b"]);
  const bootstrap = createBootstrapRuntimeRecovery({
    logger: { warn: fail }, diagnosticLogger: { record: fail },
    listThreads: async () => ({ threads }),
    runRecoveryFanout: async () => { throw new Error("fanout failed"); },
  });
  await bootstrap.loadMetadata();
  assert.equal(await bootstrap.recoveryTask(), null);
  for (const stage of ["workspace", "list"]) {
    const original = new Error(stage);
    const early = createBootstrapRuntimeRecovery({
      diagnosticLogger: { record: fail },
      ensureWorkspace: async () => { if (stage === "workspace") throw original; },
      listThreads: async () => { throw original; },
    });
    await assert.rejects(early.loadMetadata(), (error) => error === original);
  }
});

test("workspace, list and synchronous selection failures retain original errors", async () => {
  for (const stage of ["workspace", "list", "selection"]) {
    const original = new Error("SECRET");
    const events = [];
    const bootstrap = createBootstrapRuntimeRecovery({
      diagnosticLogger: { record: (...args) => events.push(args) },
      ensureWorkspace: async () => { if (stage === "workspace") throw original; },
      listThreads: async () => {
        if (stage === "list") throw original;
        return { threads: { [Symbol.iterator]() { throw original; } } };
      },
    });
    await assert.rejects(bootstrap.loadMetadata(), (error) => error === original);
    assert.ok(events.some(([name, outcome]) => name === stage && outcome === "error"));
  }
});

test("zero candidates and root fanout rejection are distinguishable", async () => {
  const events = [];
  const diagnosticLogger = { record: (...args) => events.push(args) };
  const empty = createBootstrapRuntimeRecovery({
    diagnosticLogger, listThreads: async () => ({ threads: [] }),
  });
  await empty.loadMetadata();
  assert.ok(events.some(([stage, outcome]) => stage === "selection" && outcome === "zeroCandidates"));
  const coordinator = createThreadAutoResumeCoordinator({
    diagnosticLogger, logger: { warn() {} },
    sendResumeInput: async () => { throw Object.assign(new Error("SECRET"), { rpcCode: -32600 }); },
  });
  const bootstrap = createBootstrapRuntimeRecovery({
    diagnosticLogger,
    listThreads: async () => ({
      selfProjectThreadId: "root",
      threads: [{ id: "root", agentPath: "/self", lifecycleStatus: { type: "final", result: { type: "runtimeRestartInterrupted" } } }],
    }),
    runRecoveryFanout: ({ listedThreads }) => coordinator.resumeRestartInterruptedThreads(listedThreads),
  });
  await bootstrap.loadMetadata();
  await bootstrap.recoveryTask();
  assert.ok(events.some(([stage, , facts]) => stage === "selection" && facts.root_candidate === true));
  assert.ok(events.some(([stage, outcome]) => stage === "attempt" && outcome === "error"));
  assert.ok(events.some(([stage, outcome, facts]) => stage === "fanout" && outcome === "end" && facts.failed === 1));
});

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
      return {
        threads: [
          {
            id: "thread-a",
            lifecycleStatus: {
              type: "final",
              result: { type: "runtimeRestartInterrupted" },
            },
          },
        ],
      };
    },
    runRecoveryFanout: async ({ listedThreads }) => {
      calls.push(["fanout", listedThreads]);
      return pending.promise;
    },
  });

  assert.deepEqual(await bootstrap.loadMetadata(), {
    threads: [
      {
        id: "thread-a",
        lifecycleStatus: {
          type: "final",
          result: { type: "runtimeRestartInterrupted" },
        },
      },
    ],
  });
  assert.deepEqual(calls, [
    "list",
    [
      "fanout",
      [
        {
          id: "thread-a",
          lifecycleStatus: {
            type: "final",
            result: { type: "runtimeRestartInterrupted" },
          },
        },
      ],
    ],
  ]);
  pending.resolve({ resumedThreadIds: ["thread-a"] });
  assert.deepEqual(await bootstrap.recoveryTask(), {
    resumedThreadIds: ["thread-a"],
  });
});

test("bootstrap fans out one startup snapshot only once", async () => {
  let listCalls = 0;
  const snapshots = [];
  const restartInterrupted = {
    type: "final",
    result: { type: "runtimeRestartInterrupted" },
  };
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => ({
      threads: [
        {
          id: `thread-${++listCalls}`,
          lifecycleStatus: restartInterrupted,
        },
      ],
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
  assert.deepEqual(snapshots, [
    [{ id: "thread-1", lifecycleStatus: restartInterrupted }],
  ]);
});

test("empty or stale metadata does not consume the startup recovery snapshot", async () => {
  const snapshots = [
    { threads: [] },
    {
      threads: [
        {
          id: "completed",
          lifecycleStatus: {
            type: "final",
            result: { type: "completed" },
          },
        },
      ],
    },
    {
      threads: [
        {
          id: "restart-interrupted",
          lifecycleStatus: {
            type: "final",
            result: { type: "runtimeRestartInterrupted" },
          },
        },
      ],
    },
  ];
  const fanouts = [];
  const bootstrap = createBootstrapRuntimeRecovery({
    listThreads: async () => snapshots.shift(),
    runRecoveryFanout: async ({ listedThreads }) => {
      fanouts.push(listedThreads);
      return { resumedThreadIds: listedThreads.map((thread) => thread.id) };
    },
  });

  await bootstrap.loadMetadata();
  assert.equal(bootstrap.recoveryTask(), null);
  await bootstrap.loadMetadata();
  assert.equal(bootstrap.recoveryTask(), null);
  await bootstrap.loadMetadata();
  assert.deepEqual(await bootstrap.recoveryTask(), {
    resumedThreadIds: ["restart-interrupted"],
  });
  assert.deepEqual(fanouts, [
    [
      {
        id: "restart-interrupted",
        lifecycleStatus: {
          type: "final",
          result: { type: "runtimeRestartInterrupted" },
        },
      },
    ],
  ]);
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
  pending.resolve({
    threads: [
      {
        id: "thread-a",
        lifecycleStatus: {
          type: "final",
          result: { type: "runtimeRestartInterrupted" },
        },
      },
    ],
  });
  await metadata;
  assert.equal(await bootstrap.recoveryTask(), null);
  assert.equal(fanoutCalls, 0);
});
