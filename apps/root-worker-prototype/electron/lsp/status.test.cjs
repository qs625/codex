const test = require("node:test");
const assert = require("node:assert/strict");

const {
  applyProgressNotification,
  createClientStatus,
  markClientError,
  markClientReady,
  snapshotClientStatus,
} = require("./status.cjs");

test("lsp status reports indexing until active progress completes", () => {
  const status = createClientStatus();

  applyProgressNotification(status, {
    method: "$/progress",
    params: {
      token: "index-1",
      value: {
        kind: "begin",
        title: "Indexing",
      },
    },
  });
  markClientReady(status);
  assert.deepEqual(snapshotClientStatus(status), {
    phase: "indexing",
    detail: "Indexing",
  });

  applyProgressNotification(status, {
    method: "$/progress",
    params: {
      token: "index-1",
      value: {
        kind: "end",
      },
    },
  });
  assert.deepEqual(snapshotClientStatus(status), {
    phase: "ready",
    detail: null,
  });
});

test("local progress defaults are absent while raw server titles stay exact", () => {
  const status = createClientStatus();
  assert.deepEqual(snapshotClientStatus(status), { phase: "starting", detail: null });
  applyProgressNotification(status, { method: "$/progress", params: {
    token: "raw", value: { kind: "begin", title: "Ready" },
  } });
  markClientReady(status);
  assert.deepEqual(snapshotClientStatus(status), { phase: "indexing", detail: "Ready" });
  applyProgressNotification(status, { method: "$/progress", params: {
    token: "raw", value: { kind: "report", message: "RAW_SERVER_MESSAGE" },
  } });
  assert.equal(snapshotClientStatus(status).detail, "RAW_SERVER_MESSAGE");
});

test("lsp status captures terminal errors", () => {
  const status = createClientStatus();
  markClientError(status, "rust-analyzer exited");

  assert.deepEqual(snapshotClientStatus(status), {
    phase: "error",
    detail: "rust-analyzer exited",
  });
});
