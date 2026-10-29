const assert = require("node:assert/strict");
const test = require("node:test");

const {
  createAppAnnotationController,
  normalizeSubmission,
} = require("./appAnnotation.cjs");

function annotation(overrides = {}) {
  return {
    id: "annotation-1",
    surface: "morpheus_app",
    region: "conversation",
    tag: "article",
    role: "article",
    label: "Assistant response",
    textExcerpt: "A response",
    ancestryHints: ["main[role=main"],
    comment: "Increase the spacing.",
    ...overrides,
  };
}

test("submission accepts bounded DOM descriptors and excludes media geometry", () => {
  const normalized = normalizeSubmission({
    requestId: "request-1",
    generation: 1,
    annotations: [annotation()],
  });
  assert.equal(normalized.ok, true);
  assert.deepEqual(normalized.annotations[0], annotation());
  assert.equal("rect" in normalized.annotations[0], false);
  assert.equal("screenshot" in normalized.annotations[0], false);
});

test("submission rejects duplicate annotation ids", () => {
  const normalized = normalizeSubmission({
    requestId: "request-1",
    generation: 1,
    annotations: [annotation(), annotation({ comment: "Second comment." })],
  });
  assert.equal(normalized.ok, false);
  assert.equal(normalized.error.code, "DUPLICATE_ANNOTATION_ID");
});

test("controller routes only through exact self and acknowledges completed turn", async () => {
  const prepared = [];
  const sent = [];
  const controller = createAppAnnotationController({
    store: {
      prepare: async (record) => {
        prepared.push(record);
        return record;
      },
      update: async () => {},
      acknowledge: async () => {},
      snapshot: async () => ({ deliveries: [], completed: [] }),
      destroy: async () => ({ destroyed: false }),
    },
    findAcknowledgement: async () => null,
    resolveSelfProject: async () => ({
      id: "/self",
      path: "/self",
      workspace: "/workspace",
    }),
    resolveSelfThread: async () => ({ id: "self-thread" }),
    sendToSelf: async (payload) => {
      sent.push(payload);
      return {
        thread: { id: "self-thread" },
        turn: { id: "turn-1", status: "completed" },
      };
    },
  });

  const result = await controller.submit({}, {
    requestId: "request-1",
    generation: 1,
    annotations: [annotation()],
  });

  assert.equal(result.ok, true);
  assert.equal(result.acknowledgement.destinationPath, "/self");
  assert.equal(result.acknowledgement.annotationCount, 1);
  assert.equal(prepared[0].destinationPath, "/self");
  assert.equal(sent[0].annotations[0].id, "annotation-1");
});

test("accepted without completion remains uncertain and is never resent", async () => {
  let sendCount = 0;
  const records = [];
  const controller = createAppAnnotationController({
    store: {
      prepare: async (record) => {
        records.push({ ...record, state: "prepared" });
        return record;
      },
      update: async (_id, state) => {
        records[0].state = state;
        return records[0];
      },
      acknowledge: async () => {},
      snapshot: async () => ({ deliveries: records, completed: [] }),
      destroy: async () => ({ destroyed: false }),
    },
    findAcknowledgement: async () => null,
    resolveSelfProject: async () => ({
      id: "/self",
      path: "/self",
      workspace: "/workspace",
    }),
    resolveSelfThread: async () => ({ id: "self-thread" }),
    sendToSelf: async () => {
      sendCount += 1;
      return {
        thread: { id: "self-thread" },
        turn: { id: "turn-1", status: "inProgress" },
      };
    },
  });

  const result = await controller.submit({}, {
    requestId: "request-1",
    generation: 1,
    annotations: [annotation()],
  });
  assert.equal(result.error.code, "DELIVERY_UNCERTAIN");
  await controller.reconcile();
  assert.equal(sendCount, 1);
});

test("an existing durable request is reconciled and never dispatched again", async () => {
  let sendCount = 0;
  const controller = createAppAnnotationController({
    store: {
      prepare: async (record) => ({
        existing: true,
        record: { ...record, state: "delivery_uncertain" },
      }),
      update: async () => {
        throw new Error("existing request must not be updated for dispatch");
      },
      acknowledge: async () => {},
      snapshot: async () => ({ deliveries: [], completed: [] }),
      destroy: async () => ({ destroyed: false }),
    },
    findAcknowledgement: async () => null,
    resolveSelfProject: async () => ({
      id: "/self",
      path: "/self",
      workspace: "/workspace",
    }),
    resolveSelfThread: async () => ({ id: "self-thread" }),
    sendToSelf: async () => {
      sendCount += 1;
    },
  });
  const result = await controller.submit({}, {
    requestId: "request-1",
    generation: 1,
    annotations: [annotation()],
  });
  assert.equal(result.error.code, "DELIVERY_UNCERTAIN");
  assert.equal(sendCount, 0);
});

test("a request id conflict is typed and never dispatched", async () => {
  let sendCount = 0;
  const conflict = new Error("different payload");
  conflict.code = "REQUEST_CONFLICT";
  const controller = createAppAnnotationController({
    store: {
      prepare: async () => {
        throw conflict;
      },
      update: async () => {},
      acknowledge: async () => {},
      snapshot: async () => ({ deliveries: [], completed: [] }),
      destroy: async () => ({ destroyed: false }),
    },
    findAcknowledgement: async () => null,
    resolveSelfProject: async () => ({
      id: "/self",
      path: "/self",
      workspace: "/workspace",
    }),
    resolveSelfThread: async () => ({ id: "self-thread" }),
    sendToSelf: async () => {
      sendCount += 1;
    },
  });
  const result = await controller.submit({}, {
    requestId: "request-1",
    generation: 1,
    annotations: [annotation()],
  });
  assert.equal(result.error.code, "REQUEST_CONFLICT");
  assert.equal(result.error.retryable, false);
  assert.equal(sendCount, 0);
});
