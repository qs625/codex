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
