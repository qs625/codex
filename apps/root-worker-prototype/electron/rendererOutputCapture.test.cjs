const assert = require("node:assert/strict");
const { EventEmitter } = require("node:events");
const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");
const { createRendererOutputCapture } = require("./rendererOutputCapture.cjs");

const entry = "file:///app/dist/index.html";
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
  for (let i = 0; i < 300; i++) log(contents, { textLength: i });
  await drain();
  const name = (await fs.readdir(directory)).find((name) => name.endsWith(".jsonl"));
  const file = path.join(directory, name);
  assert.equal((await fs.stat(file)).mode & 0o777, 0o600);
  const body = await fs.readFile(file, "utf8");
  assert.ok(Buffer.byteLength(body) <= 40 * 1024);
  const lines = body.trimEnd().split("\n").map(JSON.parse);
  assert.equal(lines.length, 256);
  assert.deepEqual(lines.map((record) => record.textLength), Array.from({ length: 256 }, (_, i) => i));
  assert.equal(lines[0].webContentsId, 42);

  const byteCapture = await createRendererOutputCapture(home);
  const byteRoot = root();
  const byteDrain = byteCapture(byteRoot, entry);
  for (let i = 0; i < 300; i++) log(byteRoot, { itemId: "x".repeat(128) });
  await byteDrain();
  const byteName = (await fs.readdir(directory)).find((candidate) => candidate.endsWith(".jsonl") && candidate !== name);
  const byteBody = await fs.readFile(path.join(directory, byteName), "utf8");
  const byteLines = byteBody.trimEnd().split("\n");
  assert.ok(byteLines.length > 0 && byteLines.length < 256);
  assert.ok(Buffer.byteLength(byteBody) <= 40 * 1024);
  assert.ok(Buffer.byteLength(byteBody) + Buffer.byteLength(byteLines[0] + "\n") > 40 * 1024);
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
  log(contents);
  await drain();
  log(contents);
  await drain();
  assert.equal(attempts, 1);
});
