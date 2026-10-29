const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

const {
  MAX_COMPLETED_SUMMARIES,
  MAX_PAYLOAD_BYTES,
  MAX_PENDING_DELIVERIES,
  createAppAnnotationDeliveryStore,
} = require("./appAnnotationDeliveryStore.cjs");

function delivery(requestId, comment = "Review this") {
  return {
    requestId,
    destinationPath: "/self",
    selfThreadId: "self-thread",
    payload: {
      prompt: `Morpheus App annotation ${requestId}`,
      selections: [
        {
          id: "selection-1",
          comment,
          rect: { x: 0.1, y: 0.1, width: 0.2, height: 0.2 },
        },
      ],
    },
  };
}

async function withStore(run, options = {}) {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), "annotation-delivery-"));
  const store = createAppAnnotationDeliveryStore(root, {
    fs: options.fs ?? fs,
    now: options.now ?? (() => new Date("2026-10-29T08:00:00.000Z")),
    createId: (() => {
      let id = 0;
      return () => `test-${++id}`;
    })(),
    ...(options.limits ?? {}),
  });
  try {
    await run({ root, store });
  } finally {
    await fs.rm(root, { recursive: true, force: true });
  }
}

test("prepare durably writes a private record and content-addressed screenshot", async () => {
  await withStore(async ({ root, store }) => {
    const prepared = await store.prepare(delivery("request-1"), Buffer.from("png"));
    assert.equal(prepared.record.state, "prepared");
    assert.equal(prepared.cleanupErrors.length, 0);
    const snapshot = await store.snapshot();
    assert.equal(snapshot.deliveries.length, 1);
    const hash = snapshot.deliveries[0].screenshot.sha256;
    assert.equal(
      (await fs.stat(path.join(root, "deliveries.json"))).mode & 0o777,
      0o600,
    );
    assert.equal((await fs.stat(root)).mode & 0o777, 0o700);
    assert.equal(
      (await fs.stat(path.join(root, "blobs", `${hash}.png`))).mode & 0o777,
      0o600,
    );
  });
});

test("same screenshot hash is shared until the final delivery releases it", async () => {
  await withStore(async ({ root, store }) => {
    const bytes = Buffer.from("shared-png");
    await store.prepare(delivery("request-1"), bytes);
    await store.prepare(delivery("request-2"), bytes);
    const [first] = (await store.snapshot()).deliveries;
    const blob = path.join(root, "blobs", `${first.screenshot.sha256}.png`);
    assert.equal((await fs.readdir(path.dirname(blob))).length, 1);
    await store.destroy("request-1");
    await fs.access(blob);
    await store.destroy("request-2");
    await assert.rejects(fs.access(blob), { code: "ENOENT" });
  });
});

test("prepare and cleanup transactions cannot publish a missing blob reference", async () => {
  await withStore(async ({ root, store }) => {
    await store.prepare(delivery("request-a"), Buffer.from("png-a"));
    const preparing = store.prepare(delivery("request-b"), Buffer.from("png-b"));
    const cleanup = store.destroy("request-a");
    await Promise.all([preparing, cleanup]);
    const [record] = (await store.snapshot()).deliveries;
    assert.equal(record.requestId, "request-b");
    await fs.access(
      path.join(root, "blobs", `${record.screenshot.sha256}.png`),
    );
  });
});

test("snapshot cleanup and a concurrent prepare share one queue boundary", async () => {
  let releaseReadDirectory;
  let cleanupReached;
  const cleanupGate = new Promise((resolve) => {
    cleanupReached = resolve;
  });
  const blockedCleanup = new Promise((resolve) => {
    releaseReadDirectory = resolve;
  });
  let blockNextBlobRead = false;
  const gatedFs = {
    ...fs,
    async readdir(directory, options) {
      if (blockNextBlobRead && String(directory).endsWith("/blobs")) {
        blockNextBlobRead = false;
        cleanupReached();
        await blockedCleanup;
      }
      return fs.readdir(directory, options);
    },
  };
  await withStore(
    async ({ root, store }) => {
      await store.prepare(delivery("request-a"), Buffer.from("png-a"));
      blockNextBlobRead = true;
      const snapshot = store.snapshot();
      await cleanupGate;
      const preparing = store.prepare(
        delivery("request-b"),
        Buffer.from("png-b"),
      );
      releaseReadDirectory();
      await snapshot;
      const prepared = await preparing;
      await fs.access(
        path.join(
          root,
          "blobs",
          `${prepared.record.screenshot.sha256}.png`,
        ),
      );
    },
    { fs: gatedFs },
  );
});

test("dispatching can only become uncertain and never confirmed unsubmitted", async () => {
  await withStore(async ({ store }) => {
    await store.prepare(delivery("request-1"), Buffer.from("png"));
    await store.update("request-1", "dispatching");
    await assert.rejects(
      store.update("request-1", "confirmed_unsubmitted"),
      (error) => error.code === "INVALID_DELIVERY_TRANSITION",
    );
    const uncertain = await store.update("request-1", "delivery_uncertain", {
      lastError: "transport disconnected",
    });
    assert.equal(uncertain.record.state, "delivery_uncertain");
  });
});

test("pre-dispatch delivery can be confirmed unsubmitted and destroyed", async () => {
  await withStore(async ({ store }) => {
    await store.prepare(delivery("request-1"), Buffer.from("png"));
    const failed = await store.update("request-1", "confirmed_unsubmitted");
    assert.equal(failed.record.state, "confirmed_unsubmitted");
    assert.equal((await store.destroy("request-1")).destroyed, true);
    assert.equal((await store.snapshot()).deliveries.length, 0);
  });
});

test("acknowledgement removes payload and retains only a bounded summary", async () => {
  await withStore(async ({ root, store }) => {
    await store.prepare(delivery("request-1"), Buffer.from("png"));
    const hash = (await store.snapshot()).deliveries[0].screenshot.sha256;
    await store.acknowledge("request-1", {
      type: "SEND_ACKNOWLEDGED",
      requestId: "request-1",
      destinationPath: "/self",
      threadId: "self-thread",
      ackId: "turn-1",
      selectionCount: 1,
      acknowledgedAt: "2026-10-29T08:00:00.000Z",
    });
    const snapshot = await store.snapshot();
    assert.equal(snapshot.deliveries.length, 0);
    assert.equal(snapshot.completed.length, 1);
    assert.equal(snapshot.completed[0].payload, undefined);
    await assert.rejects(
      fs.access(path.join(root, "blobs", `${hash}.png`)),
      { code: "ENOENT" },
    );
  });
});

test("completed acknowledgement summaries are bounded independently", async () => {
  await withStore(async ({ store }) => {
    for (let index = 0; index <= MAX_COMPLETED_SUMMARIES; index += 1) {
      const requestId = `request-${index}`;
      await store.prepare(delivery(requestId), Buffer.from(`png-${index}`));
      await store.acknowledge(requestId, {
        type: "SEND_ACKNOWLEDGED",
        requestId,
        destinationPath: "/self",
        threadId: "self-thread",
        ackId: `turn-${index}`,
        selectionCount: 1,
        acknowledgedAt: "2026-10-29T08:00:00.000Z",
      });
    }
    const snapshot = await store.snapshot();
    assert.equal(snapshot.completed.length, MAX_COMPLETED_SUMMARIES);
    assert.equal(snapshot.completed[0].requestId, "request-1");
  });
});

test("capacity rejects a new unresolved delivery before dispatch", async () => {
  await withStore(async ({ store }) => {
    for (let index = 0; index < MAX_PENDING_DELIVERIES; index += 1) {
      await store.prepare(
        delivery(`request-${index}`),
        Buffer.from(`png-${index}`),
      );
    }
    await assert.rejects(
      store.prepare(delivery("request-overflow"), Buffer.from("overflow")),
      (error) => error.code === "PENDING_CAPACITY_REACHED",
    );
    assert.equal((await store.snapshot()).deliveries.length, MAX_PENDING_DELIVERIES);
  });
});

test("payload limit rejects before a durable record is created", async () => {
  await withStore(async ({ store }) => {
    const oversized = delivery("request-1");
    oversized.payload.prompt = "x".repeat(MAX_PAYLOAD_BYTES);
    await assert.rejects(
      store.prepare(oversized, Buffer.from("png")),
      (error) => error.code === "PAYLOAD_TOO_LARGE",
    );
    assert.equal((await store.snapshot()).deliveries.length, 0);
  });
});

test("screenshot admission enforces single and deduplicated total byte limits", async () => {
  await withStore(
    async ({ store }) => {
      await assert.rejects(
        store.prepare(delivery("too-large"), Buffer.alloc(9)),
        (error) => error.code === "SCREENSHOT_TOO_LARGE",
      );
      const shared = Buffer.from("12345678");
      await store.prepare(delivery("shared-a"), shared);
      await store.prepare(delivery("shared-b"), shared);
      await store.prepare(delivery("unique"), Buffer.from("1234"));
      await assert.rejects(
        store.prepare(delivery("over-total"), Buffer.from("x")),
        (error) => error.code === "SCREENSHOT_CAPACITY_REACHED",
      );
    },
    {
      limits: {
        maxScreenshotBytes: 8,
        maxReferencedScreenshotBytes: 12,
      },
    },
  );
});

test("same request id with different payload is a typed conflict", async () => {
  await withStore(async ({ store }) => {
    await store.prepare(delivery("request-1", "first"), Buffer.from("png"));
    await assert.rejects(
      store.prepare(delivery("request-1", "different"), Buffer.from("png")),
      (error) => error.code === "REQUEST_CONFLICT",
    );
  });
});

test("rename failure rejects the barrier and leaves no visible record", async () => {
  let failed = false;
  const failingFs = {
    ...fs,
    async rename(source, destination) {
      if (!failed && destination.endsWith("deliveries.json")) {
        failed = true;
        const error = new Error("injected rename failure");
        error.code = "EIO";
        throw error;
      }
      return fs.rename(source, destination);
    },
  };
  await withStore(
    async ({ store }) => {
      await assert.rejects(
        store.prepare(delivery("request-1"), Buffer.from("png")),
        /injected rename failure/,
      );
      assert.equal((await store.snapshot()).deliveries.length, 0);
    },
    { fs: failingFs },
  );
});

test("a failed prepare cannot clean a following successful prepare blob", async () => {
  let failed = false;
  const failingFs = {
    ...fs,
    async rename(source, destination) {
      if (!failed && destination.endsWith("deliveries.json")) {
        failed = true;
        const error = new Error("injected first state failure");
        error.code = "EIO";
        throw error;
      }
      return fs.rename(source, destination);
    },
  };
  await withStore(
    async ({ root, store }) => {
      const first = store.prepare(delivery("request-a"), Buffer.from("png-a"));
      const second = store.prepare(delivery("request-b"), Buffer.from("png-b"));
      await assert.rejects(first, /injected first state failure/);
      const prepared = await second;
      await fs.access(
        path.join(
          root,
          "blobs",
          `${prepared.record.screenshot.sha256}.png`,
        ),
      );
      assert.equal((await store.snapshot()).deliveries[0].requestId, "request-b");
    },
    { fs: failingFs },
  );
});

test("state fsync failure rejects the barrier before dispatch", async () => {
  let injected = false;
  const failingFs = {
    ...fs,
    async open(filePath, ...args) {
      const handle = await fs.open(filePath, ...args);
      if (
        !injected &&
        String(filePath).includes(".deliveries.json.") &&
        String(filePath).endsWith(".tmp")
      ) {
        injected = true;
        handle.sync = async () => {
          throw new Error("injected fsync failure");
        };
      }
      return handle;
    },
  };
  await withStore(
    async ({ store }) => {
      await assert.rejects(
        store.prepare(delivery("request-1"), Buffer.from("png")),
        /injected fsync failure/,
      );
      assert.equal((await store.snapshot()).deliveries.length, 0);
    },
    { fs: failingFs },
  );
});

test("blob cleanup failure is returned as visible typed evidence", async () => {
  let failCleanup = false;
  const failingFs = {
    ...fs,
    async unlink(filePath) {
      if (failCleanup && String(filePath).endsWith(".png")) {
        throw new Error("injected blob cleanup failure");
      }
      return fs.unlink(filePath);
    },
  };
  await withStore(
    async ({ store }) => {
      await store.prepare(delivery("request-1"), Buffer.from("png"));
      failCleanup = true;
      const destroyed = await store.destroy("request-1");
      assert.equal(destroyed.destroyed, true);
      assert.equal(destroyed.cleanupErrors.length, 1);
      assert.match(
        destroyed.cleanupErrors[0].message,
        /injected blob cleanup failure/,
      );
    },
    { fs: failingFs },
  );
});

test("orphan blobs and temporary files are collected on snapshot", async () => {
  await withStore(async ({ root, store }) => {
    const blobs = path.join(root, "blobs");
    await fs.mkdir(blobs, { recursive: true });
    await fs.writeFile(path.join(blobs, "orphan.png"), "orphan");
    await fs.writeFile(path.join(blobs, ".partial.tmp"), "partial");
    const snapshot = await store.snapshot();
    assert.equal(snapshot.cleanupErrors.length, 0);
    assert.deepEqual(await fs.readdir(blobs), []);
  });
});

test("corrupt records fail closed without deleting recovery blobs", async () => {
  await withStore(async ({ root, store }) => {
    const blobs = path.join(root, "blobs");
    await fs.mkdir(blobs, { recursive: true });
    const evidence = path.join(blobs, "evidence.png");
    await fs.writeFile(evidence, "keep");
    await fs.writeFile(
      path.join(root, "deliveries.json"),
      JSON.stringify({
        version: 999,
        deliveries: [{ requestId: "unknown-future-record" }],
        completed: [],
      }),
    );
    await assert.rejects(
      store.snapshot(),
      (error) => error.code === "DELIVERY_STORE_CORRUPT",
    );
    assert.equal(await fs.readFile(evidence, "utf8"), "keep");
  });
});

test("malformed v1 records fail closed before renderer-visible recovery", async () => {
  await withStore(async ({ root, store }) => {
    await fs.writeFile(
      path.join(root, "deliveries.json"),
      JSON.stringify({
        version: 1,
        deliveries: [
          {
            version: 1,
            requestId: "request-1",
            destinationPath: "/self",
            selfThreadId: "self-thread",
            payload: { prompt: "prompt", selections: [] },
            screenshot: {
              sha256: "not-a-content-hash",
              mimeType: "image/jpeg",
              size: "large",
            },
            state: "delivery_uncertain",
            createdAt: "not-a-date",
            updatedAt: "not-a-date",
            lastError: null,
          },
        ],
        completed: [],
      }),
    );
    await assert.rejects(
      store.snapshot(),
      (error) => error.code === "DELIVERY_STORE_CORRUPT",
    );
  });
});

test("a request id cannot exist in deliveries and completed summaries", async () => {
  await withStore(async ({ root, store }) => {
    const prepared = await store.prepare(
      delivery("request-duplicate"),
      Buffer.from("png"),
    );
    const statePath = path.join(root, "deliveries.json");
    const state = JSON.parse(await fs.readFile(statePath, "utf8"));
    state.completed.push({
      type: "SEND_ACKNOWLEDGED",
      requestId: prepared.record.requestId,
      destinationPath: "/self",
      threadId: "self-thread",
      ackId: "turn-1",
      selectionCount: 1,
      acknowledgedAt: "2026-10-29T08:00:00.000Z",
    });
    await fs.writeFile(statePath, JSON.stringify(state));
    await assert.rejects(
      store.snapshot(),
      (error) => error.code === "DELIVERY_STORE_CORRUPT",
    );
  });
});
