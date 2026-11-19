const assert = require("node:assert/strict");
const { EventEmitter } = require("node:events");
const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");
const { createRendererOutputCapture } = require("./rendererOutputCapture.cjs");

const entry = "file:///app/dist/index.html";
test("mode 2 reserves one summary after ordinary exhaustion", async () => {
  const lines = [];
  const capture = await createRendererOutputCapture("/fixture", {
    async open(_file, flags) {
      if (flags === "ax") return { async writeFile(line) { lines.push(line); }, async close() {} };
      return { async stat() { return { isFile: () => true, size: 1 }; },
        async read(buf) { buf[0] = 50; return { bytesRead: 1 }; }, async close() {} };
    },
  });
  const primary = root(), other = root();
  const drain = capture(primary, entry);
  capture(other, entry);
  assert.equal(capture.entryMode(primary, true), "2");
  assert.equal(capture.entryMode(other, true), undefined);
  for (const contents of [primary, other]) {
    contents.mainFrame.url = `${entry}?rendererOutputTrace=2`;
    contents.emit("did-frame-navigate", {}, "", 0, "", true);
  }
  for (let i = 0; i < 300; i++) capture.recordThreadRead();
  const checkpoints = Array.from({ length: 8 }, () => [[32768, 1], [32768, 2]]);
  const summary = { reason: "complete", sourceComplete: true, finalCommitObserved: true,
    ingressCount: 1, ingressLength: 32768, appliedCount: 1, appliedLength: 32768,
    firstIngress: 1, lastIngress: 1, completion: [32768, 3],
    firstLayout: [32768, 2], lastLayout: [32768, 2], finalLayout: [32768, 2], checkpoints };
  function send(contents, value, frame = contents.mainFrame) {
    contents.emit("console-message", { frame, message: "[morpheus] stream-summary " + JSON.stringify(value) });
  }
  send(other, summary);
  send(primary, summary, { ...primary.mainFrame });
  send(primary, { ...summary, text: "x".repeat(3000) });
  send(primary, { ...summary, extra: true });
  await drain();
  assert.equal(lines.length, 255);
  send(primary, summary);
  send(primary, summary);
  await drain();
  assert.equal(lines.length, 256);
  assert.equal(JSON.parse(lines.at(-1)).boundary, "item_summary");
  assert.ok(Buffer.byteLength(lines.join("")) <= 40 * 1024);
});
const root = () => Object.assign(new EventEmitter(), {
  id: 42, mainFrame: { url: `${entry}?rendererOutputTrace=1` },
});
function log(contents, changes = {}, frame = contents.mainFrame) {
  contents.emit("console-message", {
    frame,
    message: "[morpheus] stream-output " + JSON.stringify({
      operation: "stream_output", boundary: "delta_ingress", itemId: "msg_test",
      textLength: 12, monotonicMs: 19.5, ...changes,
    }),
  });
}

test("capture accepts only opted-in root frame records and caps private output", async (t) => {
  const home = await fs.mkdtemp(path.join(os.tmpdir(), "renderer-output-"));
  t.after(() => fs.rm(home, { recursive: true, force: true }));
  const directory = path.join(home, "diagnostics");
  await fs.mkdir(directory);
  const flag = path.join(directory, "renderer-output-trace.flag");
  assert.equal(await createRendererOutputCapture(home), null);
  await fs.writeFile(flag, "1\n");
  assert.equal(await createRendererOutputCapture(home), null);
  await fs.writeFile(flag, "1");
  const attach = await createRendererOutputCapture(home);
  const contents = root();
  const drain = attach(contents, entry);
  log(root());
  log(contents, {}, { url: contents.mainFrame.url });
  log(contents, {}, null);
  contents.mainFrame.url = "file:///wrong.html?rendererOutputTrace=1";
  log(contents);
  contents.mainFrame.url = entry;
  log(contents);
  contents.mainFrame.url = `${entry}?rendererOutputTrace=1`;
  for (const changes of [{ text: "private" }, { boundary: "paint" },
    { itemId: "private text" }, { textLength: -1 }, { monotonicMs: "0" }]) {
    log(contents, changes);
  }
  await drain();
  assert.deepEqual(await fs.readdir(directory), ["renderer-output-trace.flag"]);
  for (let i = 0; i < 300; i++) log(contents, { boundary: "visible_layout_commit", textLength: i });
  await drain();
  const name = (await fs.readdir(directory)).find((name) => name.endsWith(".jsonl"));
  const file = path.join(directory, name);
  assert.equal((await fs.stat(file)).mode & 0o777, 0o600);
  const body = await fs.readFile(file, "utf8");
  assert.ok(Buffer.byteLength(body) <= 40 * 1024);
  const lines = body.trimEnd().split("\n").map(JSON.parse);
  assert.equal(lines.length, 256);
  assert.deepEqual(lines.slice(0, -1).map((record) => record.textLength), Array.from({ length: 255 }, (_, i) => i));
  assert.equal(lines.at(-1).boundary, "capture_truncated");
  assert.equal(lines[0].webContentsId, 42);

  const byteCapture = await createRendererOutputCapture(home);
  const byteRoot = root();
  const byteDrain = byteCapture(byteRoot, entry);
  for (let i = 0; i < 300; i++) log(byteRoot, { itemId: "x".repeat(128), boundary: "completion_ingress" });
  await byteDrain();
  const byteName = (await fs.readdir(directory)).find((candidate) => candidate.endsWith(".jsonl") && candidate !== name);
  const byteBody = await fs.readFile(path.join(directory, byteName), "utf8");
  const byteLines = byteBody.trimEnd().split("\n");
  assert.ok(byteLines.length > 0 && byteLines.length < 256);
  assert.ok(Buffer.byteLength(byteBody) <= 40 * 1024);
  assert.equal(JSON.parse(byteLines.at(-1)).boundary, "capture_truncated");
});

test("batches retain burst and slow arrival timing across interleaved items", async (t) => {
  const home = await fs.mkdtemp(path.join(os.tmpdir(), "renderer-batches-"));
  t.after(() => fs.rm(home, { recursive: true, force: true }));
  const directory = path.join(home, "diagnostics");
  await fs.mkdir(directory);
  await fs.writeFile(path.join(directory, "renderer-output-trace.flag"), "1");
  const contents = root();
  const drain = (await createRendererOutputCapture(home))(contents, entry);
  log(contents, { monotonicMs: 1 });
  log(contents, { itemId: "incomplete", monotonicMs: 2 });
  log(contents, { monotonicMs: 1.5 });
  log(contents, { monotonicMs: 200 });
  log(contents, { boundary: "visible_layout_commit", textLength: 36, monotonicMs: 213 });
  log(contents, { boundary: "completion_ingress", textLength: 36, monotonicMs: 230 });
  contents.emit("destroyed");
  await drain();
  const name = (await fs.readdir(directory)).find((name) => name.endsWith(".jsonl"));
  const rows = (await fs.readFile(path.join(directory, name), "utf8")).trim().split("\n").map(JSON.parse);
  assert.deepEqual(rows.map((x) => x.boundary), ["delta_batch", "visible_layout_commit", "completion_ingress", "delta_batch"]);
  assert.deepEqual(rows[0], {
    webContentsId: 42, documentOrdinal: 0, operation: "stream_output", boundary: "delta_batch",
    itemId: "msg_test", textLength: 36, deltaCount: 3,
    firstMonotonicMs: 1, lastMonotonicMs: 200, maxInterDeltaMs: 198.5,
  });
  assert.equal(rows[3].itemId, "incomplete");
  assert.equal(rows[3].deltaCount, 1);
});

test("document navigation separates reused item IDs while same-document navigation does not", async (t) => {
  const home = await fs.mkdtemp(path.join(os.tmpdir(), "renderer-navigation-"));
  t.after(() => fs.rm(home, { recursive: true, force: true }));
  const directory = path.join(home, "diagnostics");
  await fs.mkdir(directory);
  await fs.writeFile(path.join(directory, "renderer-output-trace.flag"), "1");
  const contents = root();
  const drain = (await createRendererOutputCapture(home))(contents, entry);
  log(contents, { monotonicMs: 10 });
  contents.emit("did-navigate-in-page", {}, entry, true);
  log(contents, { monotonicMs: 11 });
  contents.emit("did-start-navigation", { isMainFrame: true, isSameDocument: false });
  log(contents, { monotonicMs: 11.5 });
  contents.emit("did-frame-navigate", {}, entry, 200, "OK", true);
  log(contents, { monotonicMs: 12 });
  log(contents, { boundary: "visible_layout_commit", monotonicMs: 15 });
  log(contents, { monotonicMs: 16 });
  Object.defineProperty(contents, "id", { get() { throw new Error("destroyed"); } });
  contents.emit("destroyed");
  await drain();
  const name = (await fs.readdir(directory)).find((name) => name.endsWith(".jsonl"));
  const rows = (await fs.readFile(path.join(directory, name), "utf8")).trim().split("\n").map(JSON.parse);
  assert.deepEqual(rows.map((r) => [r.documentOrdinal, r.boundary, r.deltaCount]), [
    [0, "delta_batch", 3], [1, "delta_batch", 1],
    [1, "visible_layout_commit", undefined], [1, "delta_batch", 1],
  ]);
});

test("capture records outbound fast reads and allowlisted layout metrics only", async (t) => {
  const { AppServerClient } = require("./appServerClient.cjs");
  const home = await fs.mkdtemp(path.join(os.tmpdir(), "renderer-layout-"));
  t.after(() => fs.rm(home, { recursive: true, force: true }));
  const directory = path.join(home, "diagnostics");
  await fs.mkdir(directory);
  const client = new AppServerClient({ autoStart: false });
  client.write = ({ id }) => client.handleMessage({ id, result: {} });
  assert.equal(await createRendererOutputCapture(home), null);
  await client.sendRequest("thread/read", { threadId: "private" });
  assert.deepEqual(await fs.readdir(directory), []);
  await fs.writeFile(path.join(directory, "renderer-output-trace.flag"), "1");
  const capture = await createRendererOutputCapture(home);
  client.onThreadReadSent = capture.recordThreadRead;
  const contents = root();
  const drain = capture(contents, entry);
  await client.sendRequest("thread/read", { threadId: "private" });
  await client.sendRequest("thread/list", {});
  const layout = {
    operation: "switch", elapsedMs: 8, mergeNormalizeMs: null,
    projectionMs: 2, turnCount: 4, turnItemCount: 8, cellCount: 8,
  };
  for (const value of [{ ...layout, threadId: "private" }, { ...layout, elapsedMs: "8" }, layout]) {
    contents.emit("console-message", {
      frame: contents.mainFrame, message: "[morpheus] client-layout " + JSON.stringify(value),
    });
  }
  await drain();
  const name = (await fs.readdir(directory)).find((name) => name.endsWith(".jsonl"));
  const rows = (await fs.readFile(path.join(directory, name), "utf8")).trim().split("\n").map(JSON.parse);
  assert.deepEqual(rows, [
    { operation: "thread_read_count", threadReads: 1 },
    { ...layout, boundary: "react_layout_commit", threadReads: 1 },
  ]);
});

test("a writer failure stops capture without escaping the console listener", async () => {
  let attempts = 0;
  const attach = await createRendererOutputCapture("/fixture", {
    open: async (_file, flags) => flags === "ax" ? {
      writeFile: async () => { attempts++; throw new Error("disk unavailable"); },
      close: async () => {},
    } : {
      stat: async () => ({ isFile: () => true, size: 1 }),
      read: async (buffer) => { buffer[0] = 49; return { bytesRead: 1 }; },
      close: async () => {},
    },
  });
  const contents = root();
  const drain = attach(contents, entry);
  log(contents);
  log(contents, { boundary: "visible_layout_commit" });
  await drain();
  log(contents);
  await drain();
  assert.equal(attempts, 1);
});
