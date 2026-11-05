const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");

const {
  createRuntimeRestartController,
  createRuntimeRestartIntentStore,
  evaluateRuntimeRestartProof,
  MAX_REQUEST_ID_BYTES,
} = require("./runtimeRestartIntent.cjs");
const {
  participantsFromSealedPrepareReport,
} = require("./threadAutoResume.cjs");

async function withStore(run, initialState = null) {
  const directory = await fs.mkdtemp(
    path.join(os.tmpdir(), "runtime-restart-intent-test-"),
  );
  try {
    const filePath = path.join(directory, "intents.json");
    if (initialState) {
      await fs.writeFile(filePath, JSON.stringify(initialState), "utf8");
    }
    const store = createRuntimeRestartIntentStore(filePath, { fs });
    await run(store, filePath);
  } finally {
    await fs.rm(directory, { recursive: true, force: true });
  }
}

function notification(requestId, threadId = "thread-1") {
  return {
    method: "client/relaunch/requested",
    params: {
      requestId,
      requestedByThreadId: threadId,
      reason: "runtime update",
    },
  };
}

function currentStatus(releaseId = "release-new") {
  return {
    current: {
      selected: { kind: "external", releaseId },
      currentReleaseId: releaseId,
      directChild: {
        releaseId,
        pid: 5100,
      },
    },
    lastDiagnostic: null,
  };
}

const expected = {
  activationId: "activation-1",
  releaseId: "release-new",
};

const expectedRecord = {
  expectedActivationId: expected.activationId,
  expectedReleaseId: expected.releaseId,
};

function deferred() {
  let resolve;
  const promise = new Promise((resolvePromise) => {
    resolve = resolvePromise;
  });
  return { promise, resolve };
}

test("store persists only the selected activation and release expectation", async () => {
  await withStore(async (store, filePath) => {
    const accepted = await store.accept(notification("restart-1"));
    assert.equal(accepted.kind, "execute");

    const [record] = await store.recordExpectedCandidate(
      "restart-1",
      expected,
      "host-old",
    );
    assert.equal(record.phase, "awaiting_candidate");
    assert.equal(record.expectedActivationId, expected.activationId);
    assert.equal(record.expectedReleaseId, expected.releaseId);

    const persisted = JSON.parse(await fs.readFile(filePath, "utf8"));
    assert.deepEqual(
      {
        activationId: persisted.records[0].expectedActivationId,
        releaseId: persisted.records[0].expectedReleaseId,
      },
      expected,
    );
  });
});

test("controller settles durable handoff after selection expectation is recorded", async () => {
  await withStore(async (store) => {
    const controller = createRuntimeRestartController({
      store,
      hostInstanceId: "host-old",
      execute: async (_request, handoff) => {
        await handoff.markExpectedRestartHandoffReady(expected);
        return { ok: true, ...expected };
      },
      recover: async () => {},
      logger: { error() {}, warn() {} },
    });

    const admission = await controller.handle(notification("restart-1"));
    const handoff = await admission.handoff;
    assert.equal(handoff.ok, true);
    assert.equal(handoff.restarting, true);
    assert.equal(handoff.record.phase, "awaiting_candidate");
    await controller.waitForIdle();
  });
});

test("duplicate request ids coalesce onto the durable handoff", async () => {
  await withStore(async (store) => {
    let executions = 0;
    const controller = createRuntimeRestartController({
      store,
      execute: async (_request, handoff) => {
        executions += 1;
        await handoff.markExpectedRestartHandoffReady(expected);
        return { ok: true, ...expected };
      },
      recover: async () => {},
      logger: { error() {}, warn() {} },
    });

    const first = await controller.handle(notification("restart-1"));
    await first.handoff;
    await controller.waitForIdle();
    const duplicate = await controller.handle(notification("restart-1"));
    const duplicateHandoff = await duplicate.handoff;

    assert.equal(executions, 1);
    assert.equal(duplicateHandoff.duplicate, true);
    assert.equal(duplicateHandoff.ok, true);
  });
});

test("current selected external release proves restart completion", () => {
  assert.deepEqual(
    evaluateRuntimeRestartProof(expectedRecord, currentStatus()),
    {
      kind: "selected_current",
      expectedActivationId: "activation-1",
      expectedReleaseId: "release-new",
      selectedKind: "external",
      currentReleaseId: "release-new",
    },
  );
});

test("control-shaped current facts remain accepted during status migration", () => {
  const proof = evaluateRuntimeRestartProof(expectedRecord, {
    control: {
      selected: {
        kind: "external",
        capsule: { releaseId: "release-new" },
      },
      externalCurrent: { releaseId: "release-new" },
      directChild: { releaseId: "release-new", pid: 5100 },
    },
    lastDiagnostic: null,
  });
  assert.equal(proof.kind, "selected_current");
});

test("selected expected release without a running direct child remains retryable", () => {
  const status = currentStatus();
  status.current.directChild = null;
  const proof = evaluateRuntimeRestartProof(expectedRecord, status);
  assert.equal(proof.kind, "mismatch");
  assert.equal(proof.retryable, true);
});

test("selected expected release with another direct child remains retryable", () => {
  const status = currentStatus();
  status.current.directChild.releaseId = "release-old";
  const proof = evaluateRuntimeRestartProof(expectedRecord, status);
  assert.equal(proof.kind, "mismatch");
  assert.equal(proof.retryable, true);
});

test("matching last diagnostic proves fallback to the current selection", () => {
  const proof = evaluateRuntimeRestartProof(expectedRecord, {
    current: {
      selected: { kind: "seed", releaseId: "release-seed" },
      currentReleaseId: "release-seed",
      directChild: { releaseId: "release-seed", pid: 5200 },
    },
    lastDiagnostic: {
      releaseId: "release-new",
      code: "payload_exited",
      message: "candidate failed",
    },
  });

  assert.deepEqual(proof, {
    kind: "fallback",
    expectedActivationId: "activation-1",
    expectedReleaseId: "release-new",
    fallbackKind: "seed",
    fallbackReleaseId: "release-seed",
    failureCode: "payload_exited",
    reason: "candidate failed",
  });
});

test("running fallback facts remain authoritative after later diagnostics", () => {
  const proof = evaluateRuntimeRestartProof(expectedRecord, {
    current: {
      selected: { kind: "external", releaseId: "release-old" },
      currentReleaseId: "release-old",
      directChild: { releaseId: "release-old", pid: 5200 },
    },
    lastDiagnostic: {
      releaseId: "release-other",
      code: "payload_exited",
    },
  });

  assert.equal(proof.kind, "fallback");
  assert.equal(proof.fallbackReleaseId, "release-old");
  assert.equal(
    proof.reason,
    "The expected Runtime Capsule failed and Launcher selected a fallback",
  );
});

test("selection without a matching running direct child remains retryable", () => {
  const proof = evaluateRuntimeRestartProof(expectedRecord, {
    current: {
      selected: { kind: "seed", releaseId: "release-seed" },
      currentReleaseId: "release-seed",
      directChild: { releaseId: "different", pid: 5200 },
    },
  });
  assert.equal(proof.kind, "mismatch");
  assert.equal(proof.retryable, true);
});

test("pending recovery consumes selected/current proof and recovers requester", async () => {
  await withStore(async (store) => {
    await store.accept(notification("restart-1"));
    await store.recordExpectedCandidate("restart-1", expected, "host-old");
    let recovered = 0;
    const controller = createRuntimeRestartController({
      store,
      hostInstanceId: "host-new",
      inspectLauncherStatus: async () => currentStatus(),
      execute: async () => {
        throw new Error("recovery must not execute another restart");
      },
      recover: async () => {
        recovered += 1;
      },
      logger: { error() {}, warn() {} },
    });

    const result = await controller.recoverPending();
    assert.deepEqual(result.recoveredThreadIds, ["thread-1"]);
    assert.equal(result.recoveryOutcomes[0].kind, "selected_current");
    assert.equal(recovered, 1);
    assert.deepEqual(await store.recoverable(), []);
  });
});

test("new prepare reports reject malformed interrupted participant shapes", async () => {
  await withStore(async (store) => {
    await store.accept(notification("restart-1"));
    assert.throws(
      () => store.recordPrepareReport("restart-1", {
        status: "prepared",
        sealed: true,
        threads: null,
      }),
      /threads must be an array/,
    );
    assert.throws(
      () => store.recordPrepareReport("restart-1", {
        status: "prepared",
        sealed: true,
        threads: [
          {
            status: "interrupted",
            threadId: "participant-1",
            provider: "native",
          },
        ],
      }),
      /requires native provider and turn id/,
    );
    assert.throws(
      () => store.recordPrepareReport("restart-1", {
        status: "prepared",
        sealed: true,
        threads: [
          {
            status: "interrupted",
            threadId: "participant-1",
            provider: "codex_cli",
            turnId: "turn-1",
          },
        ],
      }),
      /requires native provider and turn id/,
    );
    assert.throws(
      () => store.recordPrepareReport("restart-1", {
        status: "prepared",
        sealed: true,
        threads: [
          {
            status: "unknown",
            threadId: "participant-1",
            provider: "native",
          },
        ],
      }),
      /invalid outcome status/,
    );
    assert.throws(
      () => store.recordPrepareReport("restart-1", {
        status: "prepared",
        sealed: true,
        threads: [
          {
            status: "interrupted",
            threadId: "participant-1",
            provider: "native",
            turnId: "turn-1",
          },
          {
            status: "interrupted",
            threadId: "participant-1",
            provider: "native",
            turnId: "turn-2",
          },
        ],
      }),
      /duplicate thread outcomes/,
    );
  });
});

test("malformed historical participant report stays typed and retryable", async () => {
  await withStore(
    async (store) => {
      const controller = createRuntimeRestartController({
        store,
        hostInstanceId: "host-new",
        inspectLauncherStatus: async () => currentStatus(),
        execute: async () => {
          throw new Error("recovery must not execute another restart");
        },
        recoverParticipants: async (record) => {
          participantsFromSealedPrepareReport(
            record.prepareReport,
            [record.requestedByThreadId],
          );
        },
        recover: async () => {},
        logger: { error() {}, warn() {} },
      });

      const result = await controller.recoverPending();
      assert.deepEqual(result.recoveredThreadIds, []);
      assert.deepEqual(result.failedThreadIds, ["thread-1"]);
      assert.equal(
        result.recoveryOutcomes[0].kind,
        "participant_recovery_failed",
      );
      assert.equal(result.recoveryOutcomes[0].retryable, true);
      assert.deepEqual(result.recoveryOutcomes[0].failedThreadIds, []);
      assert.equal(
        result.recoveryOutcomes[0].reason,
        "runtime_restart_participant_recovery_failed",
      );
      assert.equal((await store.recoverable()).length, 1);
    },
    {
      version: 3,
      records: [
        {
          requestId: "restart-1",
          requestedByThreadId: "thread-1",
          reason: "runtime update",
          phase: "awaiting_candidate",
          createdAtMs: 1,
          updatedAtMs: 2,
          expectedActivationId: "activation-1",
          expectedReleaseId: "release-new",
          prepareReport: {
            status: "prepared",
            sealed: true,
            threads: [
              {
                status: "interrupted",
                provider: "native",
                turnId: "turn-without-thread",
              },
            ],
          },
        },
      ],
    },
  );
});

test("legacy incomplete recovery stays pending until durable expectation is recorded", async () => {
  await withStore(async (store, filePath) => {
    await store.accept(notification("restart-1"));
    let recovered = 0;
    const pendingController = createRuntimeRestartController({
      store,
      hostInstanceId: "host-new",
      inspectLauncherStatus: async () => {
        throw new Error("missing expectation must not inspect Launcher");
      },
      execute: async () => {
        throw new Error("recovery must not execute another restart");
      },
      recover: async () => {
        recovered += 1;
      },
      logger: { error() {}, warn() {} },
    });

    const pending = await pendingController.recoverPending();
    assert.deepEqual(pending.recoveredThreadIds, []);
    assert.deepEqual(pending.failedThreadIds, []);
    assert.deepEqual(pending.expectedRequestIds, ["restart-1"]);
    assert.equal(pending.recoveryOutcomes[0].kind, "proof_unavailable");
    assert.equal(pending.recoveryOutcomes[0].retryable, true);
    assert.equal(recovered, 0);
    assert.equal((await store.recoverable())[0].phase, "received");

    await store.recordExpectedCandidate("restart-1", expected, "host-old");
    const completedController = createRuntimeRestartController({
      store,
      hostInstanceId: "host-newer",
      inspectLauncherStatus: async () => currentStatus(),
      execute: async () => {
        throw new Error("recovery must not execute another restart");
      },
      recover: async () => {
        recovered += 1;
      },
      logger: { error() {}, warn() {} },
    });
    const completed = await completedController.recoverPending();
    assert.deepEqual(completed.recoveredThreadIds, ["thread-1"]);
    assert.equal(completed.recoveryOutcomes[0].kind, "selected_current");
    assert.equal(recovered, 1);

    const reloadedStore = createRuntimeRestartIntentStore(filePath, { fs });
    const afterReload = createRuntimeRestartController({
      store: reloadedStore,
      hostInstanceId: "host-reloaded",
      inspectLauncherStatus: async () => currentStatus(),
      recover: async () => {
        recovered += 1;
      },
      logger: { error() {}, warn() {} },
    });
    assert.deepEqual(
      (await afterReload.recoverPending()).recoveryOutcomes,
      [],
    );
    assert.equal(recovered, 1);
  });
});

test("late coalesced record inherits the durable terminal group outcome without redelivery", async () => {
  await withStore(async (store, filePath) => {
    const inspection = deferred();
    const inspectionStarted = deferred();
    let recoveries = 0;
    const firstController = createRuntimeRestartController({
      store,
      hostInstanceId: "host-new",
      inspectLauncherStatus: async () => {
        inspectionStarted.resolve();
        await inspection.promise;
        return currentStatus();
      },
      recover: async () => {
        recoveries += 1;
      },
      logger: { error() {}, warn() {} },
    });

    const firstRecovery = firstController.recoverPending();
    await inspectionStarted.promise;
    const coalesced = await store.accept(
      notification("restart-coalesced", "thread-coalesced"),
    );
    assert.equal(coalesced.kind, "coalesced");
    inspection.resolve();
    const first = await firstRecovery;
    assert.deepEqual(first.recoveredThreadIds, ["thread-primary"]);
    assert.equal(recoveries, 1);

    const reloadedStore = createRuntimeRestartIntentStore(filePath, { fs });
    const secondController = createRuntimeRestartController({
      store: reloadedStore,
      hostInstanceId: "host-newer",
      inspectLauncherStatus: async () => currentStatus(),
      recover: async () => {
        recoveries += 1;
      },
      logger: { error() {}, warn() {} },
    });
    const second = await secondController.recoverPending();
    assert.deepEqual(second.recoveryOutcomes, []);
    assert.equal(recoveries, 1);
    assert.deepEqual(await reloadedStore.recoverable(), []);
  }, {
    version: 3,
    records: [
      {
        requestId: "restart-primary",
        requestedByThreadId: "thread-primary",
        reason: "runtime update",
        phase: "executing",
        createdAtMs: 1,
        updatedAtMs: 2,
        expectedActivationId: expected.activationId,
        expectedReleaseId: expected.releaseId,
      },
    ],
  });
});

test("explicit failure and authoritative fallback each recover once across controllers", async () => {
  await withStore(async (store) => {
    await store.accept(notification("restart-failed", "thread-failed"));
    await store.updateGroup(
      "restart-failed",
      "failed",
      "explicit execute failure",
    );
    let failedRecoveries = 0;
    const failedControllers = ["host-a", "host-b"].map((hostInstanceId) =>
      createRuntimeRestartController({
        store,
        hostInstanceId,
        recover: async () => {
          failedRecoveries += 1;
        },
        logger: { error() {}, warn() {} },
      }),
    );
    const failedResults = await Promise.all(
      failedControllers.map((controller) => controller.recoverPending()),
    );
    assert.equal(
      failedResults.flatMap((result) => result.recoveryOutcomes).length,
      1,
    );
    assert.equal(
      failedResults.flatMap((result) => result.recoveryOutcomes)[0].kind,
      "failed",
    );
    assert.equal(failedRecoveries, 1);
  });

  await withStore(async (store) => {
    await store.accept(notification("restart-fallback", "thread-fallback"));
    await store.recordExpectedCandidate(
      "restart-fallback",
      expected,
      "host-old",
    );
    let fallbackRecoveries = 0;
    const fallbackStatus = currentStatus("release-old");
    fallbackStatus.current.selected = {
      kind: "seed",
      releaseId: "release-old",
    };
    const controllers = ["host-a", "host-b"].map((hostInstanceId) =>
      createRuntimeRestartController({
        store,
        hostInstanceId,
        inspectLauncherStatus: async () => fallbackStatus,
        recover: async () => {
          fallbackRecoveries += 1;
        },
        logger: { error() {}, warn() {} },
      }),
    );
    const results = await Promise.all(
      controllers.map((controller) => controller.recoverPending()),
    );
    assert.equal(
      results.flatMap((result) => result.recoveryOutcomes).length,
      1,
    );
    assert.equal(
      results.flatMap((result) => result.recoveryOutcomes)[0].kind,
      "fallback",
    );
    assert.equal(fallbackRecoveries, 1);
  });
});

test("requestId enforces its UTF-8 byte bound", async () => {
  await withStore(async (store) => {
    const accepted = await store.accept(
      notification("a".repeat(MAX_REQUEST_ID_BYTES)),
    );
    const rejected = await store.accept(
      notification("a".repeat(MAX_REQUEST_ID_BYTES + 1)),
    );
    assert.equal(accepted.kind, "execute");
    assert.equal(rejected.kind, "invalid");
  });
});
