const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

const { createAppAnnotationStore } = require("./appAnnotationStore.cjs");

test("store durably retains only structured annotation payloads", async (t) => {
  const directory = await fs.mkdtemp(
    path.join(os.tmpdir(), "app-annotation-store-"),
  );
  t.after(() => fs.rm(directory, { recursive: true, force: true }));
  const store = createAppAnnotationStore(directory);
  await store.prepare({
    requestId: "request-1",
    destinationPath: "/self",
    selfThreadId: "self-thread",
    payload: {
      prompt: "Morpheus App DOM annotations",
      annotations: [
        {
          id: "annotation-1",
          surface: "morpheus_app",
          region: "conversation",
          tag: "article",
          role: "article",
          label: "Assistant response",
          textExcerpt: null,
          ancestryHints: [],
          comment: "Increase spacing.",
        },
      ],
    },
  });

  const snapshot = await store.snapshot();
  assert.equal(snapshot.deliveries.length, 1);
  const serialized = JSON.stringify(snapshot);
  assert.doesNotMatch(serialized, /png|blob|screenshot|sha256|rect/i);
});

test("store rejects an incompatible legacy screenshot record", async (t) => {
  const directory = await fs.mkdtemp(
    path.join(os.tmpdir(), "app-annotation-store-legacy-"),
  );
  t.after(() => fs.rm(directory, { recursive: true, force: true }));
  await fs.writeFile(
    path.join(directory, "deliveries.json"),
    JSON.stringify({
      version: 1,
      deliveries: [
        {
          version: 1,
          requestId: "legacy",
          destinationPath: "/self",
          selfThreadId: "self-thread",
          payload: { selections: [] },
          screenshot: { sha256: "a".repeat(64) },
          state: "delivery_uncertain",
        },
      ],
      completed: [],
    }),
  );

  const store = createAppAnnotationStore(directory);
  await assert.rejects(
    store.snapshot(),
    (error) => error?.code === "DELIVERY_STORE_INCOMPATIBLE",
  );
});

test("store does not report a durable prepare when directory sync fails", async (t) => {
  const directory = await fs.mkdtemp(
    path.join(os.tmpdir(), "app-annotation-store-sync-"),
  );
  t.after(() => fs.rm(directory, { recursive: true, force: true }));
  const fileSystem = {
    ...fs,
    open: async (target, flags, mode) => {
      const handle = await fs.open(target, flags, mode);
      if (target !== directory) {
        return handle;
      }
      return {
        close: () => handle.close(),
        sync: async () => {
          throw new Error("directory sync failed");
        },
      };
    },
  };
  const store = createAppAnnotationStore(directory, { fileSystem });
  await assert.rejects(
    store.prepare({
      requestId: "request-1",
      destinationPath: "/self",
      selfThreadId: "self-thread",
      payload: {
        prompt: "Morpheus App DOM annotations",
        annotations: [
          {
            id: "annotation-1",
            surface: "morpheus_app",
            region: "conversation",
            tag: "article",
            role: null,
            label: null,
            textExcerpt: null,
            ancestryHints: [],
            comment: "Increase spacing.",
          },
        ],
      },
    }),
    /directory sync failed/,
  );
});

test("Windows skips unsupported directory open after syncing the file", async (t) => {
  const directory = await fs.mkdtemp(
    path.join(os.tmpdir(), "app-annotation-store-windows-"),
  );
  t.after(() => fs.rm(directory, { recursive: true, force: true }));
  const fileSystem = {
    ...fs,
    open: async (target, flags, mode) => {
      if (target === directory) {
        const error = new Error("directory open unsupported");
        error.code = "EPERM";
        throw error;
      }
      return fs.open(target, flags, mode);
    },
  };
  const store = createAppAnnotationStore(directory, {
    fileSystem,
    platform: "win32",
  });
  const prepared = await store.prepare({
    requestId: "request-1",
    destinationPath: "/self",
    selfThreadId: "self-thread",
    payload: {
      prompt: "Morpheus App DOM annotations",
      annotations: [
        {
          id: "annotation-1",
          surface: "morpheus_app",
          region: "conversation",
          tag: "article",
          role: null,
          label: null,
          textExcerpt: null,
          ancestryHints: [],
          comment: "Increase spacing.",
        },
      ],
    },
  });
  assert.equal(prepared.existing, false);
});

test("request ids are immutable across retained and completed records", async (t) => {
  const directory = await fs.mkdtemp(
    path.join(os.tmpdir(), "app-annotation-store-identity-"),
  );
  t.after(() => fs.rm(directory, { recursive: true, force: true }));
  const store = createAppAnnotationStore(directory);
  const base = {
    requestId: "request-1",
    destinationPath: "/self",
    selfThreadId: "self-thread",
    payload: {
      prompt: "Morpheus App DOM annotations",
      annotations: [
        {
          id: "annotation-1",
          surface: "morpheus_app",
          region: "conversation",
          tag: "article",
          role: null,
          label: null,
          textExcerpt: null,
          ancestryHints: [],
          comment: "Increase spacing.",
        },
      ],
    },
  };
  assert.equal((await store.prepare(base)).existing, false);
  assert.equal((await store.prepare(base)).existing, true);
  await assert.rejects(
    store.prepare({
      ...base,
      payload: {
        ...base.payload,
        annotations: [
          { ...base.payload.annotations[0], comment: "Different comment." },
        ],
      },
    }),
    (error) => error?.code === "REQUEST_CONFLICT",
  );
  await store.acknowledge("request-1", {
    type: "SEND_ACKNOWLEDGED",
    requestId: "request-1",
    destinationPath: "/self",
    threadId: "self-thread",
    ackId: "turn-1",
    annotationCount: 1,
    acknowledgedAt: "2026-10-29T00:00:00.000Z",
  });
  await assert.rejects(
    store.prepare(base),
    (error) => error?.code === "REQUEST_ALREADY_COMPLETED",
  );
});

test("store rejects invalid records before writing", async (t) => {
  const directory = await fs.mkdtemp(
    path.join(os.tmpdir(), "app-annotation-store-invalid-"),
  );
  t.after(() => fs.rm(directory, { recursive: true, force: true }));
  const store = createAppAnnotationStore(directory);
  await assert.rejects(
    store.prepare({
      requestId: "request-1",
      destinationPath: "/self",
      selfThreadId: "self-thread",
      payload: { prompt: "invalid", annotations: [] },
    }),
    (error) => error?.code === "INVALID_DELIVERY_RECORD",
  );
  await assert.rejects(
    fs.access(path.join(directory, "deliveries.json")),
    (error) => error?.code === "ENOENT",
  );
});

test("store rejects a 65th pending delivery without poisoning the snapshot", async (t) => {
  const directory = await fs.mkdtemp(
    path.join(os.tmpdir(), "app-annotation-store-capacity-"),
  );
  t.after(() => fs.rm(directory, { recursive: true, force: true }));
  const timestamp = "2026-10-29T00:00:00.000Z";
  const deliveries = Array.from({ length: 64 }, (_, index) => ({
    version: 1,
    requestId: `request-${index}`,
    destinationPath: "/self",
    selfThreadId: "self-thread",
    payload: {
      prompt: "Morpheus App DOM annotations",
      annotations: [
        {
          id: `annotation-${index}`,
          surface: "morpheus_app",
          region: "conversation",
          tag: "article",
          role: null,
          label: null,
          textExcerpt: null,
          ancestryHints: [],
          comment: "Increase spacing.",
        },
      ],
    },
    state: "delivery_uncertain",
    createdAt: timestamp,
    updatedAt: timestamp,
    lastError: null,
  }));
  await fs.mkdir(directory, { recursive: true });
  await fs.writeFile(
    path.join(directory, "deliveries.json"),
    JSON.stringify({ version: 1, deliveries, completed: [] }),
  );
  const store = createAppAnnotationStore(directory);
  await assert.rejects(
    store.prepare({
      requestId: "request-65",
      destinationPath: "/self",
      selfThreadId: "self-thread",
      payload: deliveries[0].payload,
    }),
    (error) => error?.code === "DELIVERY_CAPACITY_REACHED",
  );
  assert.equal((await store.snapshot()).deliveries.length, 64);
});

test("ack identity must match its pending request", async (t) => {
  const directory = await fs.mkdtemp(
    path.join(os.tmpdir(), "app-annotation-store-ack-"),
  );
  t.after(() => fs.rm(directory, { recursive: true, force: true }));
  const store = createAppAnnotationStore(directory);
  await store.prepare({
    requestId: "request-1",
    destinationPath: "/self",
    selfThreadId: "self-thread",
    payload: {
      prompt: "Morpheus App DOM annotations",
      annotations: [
        {
          id: "annotation-1",
          surface: "morpheus_app",
          region: "conversation",
          tag: "article",
          role: null,
          label: null,
          textExcerpt: null,
          ancestryHints: [],
          comment: "Increase spacing.",
        },
      ],
    },
  });
  await assert.rejects(
    store.acknowledge("request-1", {
      type: "SEND_ACKNOWLEDGED",
      requestId: "request-2",
      destinationPath: "/self",
      threadId: "self-thread",
      ackId: "turn-1",
      annotationCount: 1,
      acknowledgedAt: "2026-10-29T00:00:00.000Z",
    }),
    (error) => error?.code === "INVALID_ACKNOWLEDGEMENT",
  );
  assert.equal((await store.snapshot()).deliveries.length, 1);
});

test("POSIX EPERM during directory sync fails the durability barrier", async (t) => {
  const directory = await fs.mkdtemp(
    path.join(os.tmpdir(), "app-annotation-store-eperm-"),
  );
  t.after(() => fs.rm(directory, { recursive: true, force: true }));
  const fileSystem = {
    ...fs,
    open: async (target, flags, mode) => {
      const handle = await fs.open(target, flags, mode);
      if (target !== directory) {
        return handle;
      }
      return {
        close: () => handle.close(),
        sync: async () => {
          const error = new Error("permission denied");
          error.code = "EPERM";
          throw error;
        },
      };
    },
  };
  const store = createAppAnnotationStore(directory, {
    fileSystem,
    platform: "darwin",
  });
  await assert.rejects(
    store.prepare({
      requestId: "request-1",
      destinationPath: "/self",
      selfThreadId: "self-thread",
      payload: {
        prompt: "Morpheus App DOM annotations",
        annotations: [
          {
            id: "annotation-1",
            surface: "morpheus_app",
            region: "conversation",
            tag: "article",
            role: null,
            label: null,
            textExcerpt: null,
            ancestryHints: [],
            comment: "Increase spacing.",
          },
        ],
      },
    }),
    (error) => error?.code === "EPERM",
  );
});

test("store rejects non-ISO timestamps and UTF-8 byte overflow", async (t) => {
  const directory = await fs.mkdtemp(
    path.join(os.tmpdir(), "app-annotation-store-bounds-"),
  );
  t.after(() => fs.rm(directory, { recursive: true, force: true }));
  const store = createAppAnnotationStore(directory, {
    now: () => ({ toISOString: () => "not-a-timestamp" }),
  });
  await assert.rejects(
    store.prepare({
      requestId: "request-1",
      destinationPath: "/self",
      selfThreadId: "self-thread",
      payload: {
        prompt: "Morpheus App DOM annotations",
        annotations: [
          {
            id: "annotation-1",
            surface: "morpheus_app",
            region: "conversation",
            tag: "article",
            role: null,
            label: null,
            textExcerpt: null,
            ancestryHints: [],
            comment: "Increase spacing.",
          },
        ],
      },
    }),
    (error) => error?.code === "INVALID_DELIVERY_RECORD",
  );
  const boundedStore = createAppAnnotationStore(directory);
  await assert.rejects(
    boundedStore.prepare({
      requestId: "request-2",
      destinationPath: "/self",
      selfThreadId: "self-thread",
      payload: {
        prompt: "Morpheus App DOM annotations",
        annotations: [
          {
            id: "annotation-2",
            surface: "morpheus_app",
            region: "conversation",
            tag: "article",
            role: null,
            label: null,
            textExcerpt: null,
            ancestryHints: [],
            comment: "😀".repeat(600),
          },
        ],
      },
    }),
    (error) => error?.code === "INVALID_DELIVERY_RECORD",
  );
});

test("read rejects incompatible versions and non-array durable collections", async (t) => {
  for (const [name, value] of [
    ["version", { version: 2, deliveries: [], completed: [] }],
    ["deliveries", { version: 1, deliveries: {}, completed: [] }],
    ["completed", { version: 1, deliveries: [], completed: null }],
  ]) {
    const directory = await fs.mkdtemp(
      path.join(os.tmpdir(), `app-annotation-store-${name}-`),
    );
    t.after(() => fs.rm(directory, { recursive: true, force: true }));
    await fs.writeFile(
      path.join(directory, "deliveries.json"),
      JSON.stringify(value),
    );
    const store = createAppAnnotationStore(directory);
    await assert.rejects(
      store.snapshot(),
      (error) => error?.code === "DELIVERY_STORE_INCOMPATIBLE",
    );
  }
});

test("strict schema rejects legacy extra fields and whitespace text", async (t) => {
  const directory = await fs.mkdtemp(
    path.join(os.tmpdir(), "app-annotation-store-strict-"),
  );
  t.after(() => fs.rm(directory, { recursive: true, force: true }));
  const store = createAppAnnotationStore(directory);
  const baseAnnotation = {
    id: "annotation-1",
    surface: "morpheus_app",
    region: "conversation",
    tag: "article",
    role: null,
    label: null,
    textExcerpt: null,
    ancestryHints: [],
    comment: "Increase spacing.",
  };
  await assert.rejects(
    store.prepare({
      requestId: "request-1",
      destinationPath: "/self",
      selfThreadId: "self-thread",
      payload: {
        prompt: "Morpheus App DOM annotations",
        annotations: [{ ...baseAnnotation, screenshot: "legacy" }],
      },
    }),
    (error) => error?.code === "INVALID_DELIVERY_RECORD",
  );
  await assert.rejects(
    store.prepare({
      requestId: "request-2",
      destinationPath: "/self",
      selfThreadId: "self-thread",
      payload: {
        prompt: "Morpheus App DOM annotations",
        annotations: [{ ...baseAnnotation, comment: "   " }],
      },
    }),
    (error) => error?.code === "INVALID_DELIVERY_RECORD",
  );
});
