const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

const {
  MAX_LOG_BYTES,
  MAX_LIFECYCLE_BYTES,
  MAX_CHUNK_CHARS,
  MAX_QUEUE_ENTRIES,
  redactSecrets,
  createBoundedLogWriter,
  createPayloadStderrCapture,
  createPayloadLifecycleLog,
  createPayloadDiagnostics,
} = require("./payloadStderrCapture.cjs");

function tempHome(t) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "payload-diag-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  return dir;
}

test("redactSecrets masks bearer tokens, named secret fields and prefixed env assignments", () => {
  const redacted = redactSecrets(
    [
      "Authorization: Bearer abc.def-123",
      'token="secret-value" adminToken=xyz',
      "x-api-key: sk-live-123",
      "MORPHEUS_BROWSER_MCP_ADMIN_TOKEN=admin-secret",
      "ANTHROPIC_API_KEY=sk-ant-secret",
      "ordinary panic line stays",
    ].join("\n"),
  );
  for (const secret of [
    "abc.def-123",
    "secret-value",
    "xyz",
    "sk-live-123",
    "admin-secret",
    "sk-ant-secret",
  ]) {
    assert.equal(redacted.includes(secret), false, secret);
  }
  assert.match(redacted, /\[REDACTED\]/);
  assert.match(redacted, /ordinary panic line stays/);
});

test("redactSecrets also masks explicitly supplied secrets", () => {
  const redacted = redactSecrets("acp-token 9f8e7d6c5b4a", ["9f8e7d6c5b4a"]);
  assert.equal(redacted.includes("9f8e7d6c5b4a"), false);
  assert.match(redacted, /\[REDACTED\]/);
});

test("stderr capture writes timestamped, redacted lines under logs/payload-stderr.log", async (t) => {
  const home = tempHome(t);
  const capture = createPayloadStderrCapture({
    morpheusHome: home,
    now: () => Date.parse("2026-12-27T00:00:00.000Z"),
  });
  capture.stderr("thread 'main' panicked at src/foo.rs:1:2\n", {
    label: "app-server",
    pid: 4321,
  });
  capture.stderr(Buffer.from("Authorization: Bearer super-secret\n"), {
    label: "app-server",
    pid: 4321,
  });
  capture.main("[prototype] fatal Electron Main error boom");
  await capture.flush();

  assert.equal(
    capture.file,
    path.join(home, "logs", "payload-stderr.log"),
  );
  const text = fs.readFileSync(capture.file, "utf8");
  assert.match(text, /^\[2026-12-27T00:00:00\.000Z\] \[app-server pid=4321\] thread 'main' panicked/);
  assert.match(text, /\[electron-main pid=\d+\] \[prototype\] fatal Electron Main error boom/);
  assert.equal(text.includes("super-secret"), false);
  assert.match(text, /Authorization: \[REDACTED\]/);
});

test("stderr chunks are capped so one huge chunk cannot blow the file budget", async (t) => {
  const home = tempHome(t);
  const capture = createPayloadStderrCapture({ morpheusHome: home });
  capture.stderr("x".repeat(MAX_CHUNK_CHARS * 3));
  await capture.flush();
  const size = fs.statSync(capture.file).size;
  assert.ok(size < MAX_CHUNK_CHARS * 2 + 1024, `size=${size}`);
});

test("writer rotates to .1 once the file cap is reached and keeps at most two files", async (t) => {
  const home = tempHome(t);
  const file = path.join(home, "logs", "payload-stderr.log");
  const writer = createBoundedLogWriter({ file, maxBytes: 64 });
  for (let i = 0; i < 10; i += 1) {
    writer.write(`line-${i}-${"x".repeat(20)}\n`);
  }
  await writer.flush();

  const files = fs.readdirSync(path.dirname(file)).sort();
  assert.deepEqual(files, ["payload-stderr.log", "payload-stderr.log.1"]);
  const current = fs.readFileSync(file, "utf8");
  assert.ok(fs.statSync(file).size <= 64);
  assert.match(current, /line-9/);
  // The rotated file holds older entries and is bounded too.
  const rotated = fs.readFileSync(`${file}.1`, "utf8");
  assert.ok(rotated.length > 0);
  assert.ok(!rotated.includes("line-9"));
});

test("writer drops entries when its queue is full instead of growing without bound", async (t) => {
  const home = tempHome(t);
  const file = path.join(home, "logs", "payload-stderr.log");
  const writer = createBoundedLogWriter({ file, maxBytes: 1024 * 1024, maxQueue: 3 });
  const results = [];
  for (let i = 0; i < 10; i += 1) {
    results.push(writer.write(`entry-${i}\n`));
  }
  assert.ok(results.includes(false), "queue overflow must be reported");
  await writer.flush();
  const text = fs.readFileSync(file, "utf8");
  const lines = text.trim().split("\n");
  assert.ok(lines.length <= 10);
  assert.ok(lines.length >= 1);
});

test("write failures disable the writer silently and never throw", async (t) => {
  const home = tempHome(t);
  const file = path.join(home, "logs", "payload-stderr.log");
  // A file where the logs directory should be makes mkdir fail.
  fs.writeFileSync(path.join(home, "logs"), "not a directory");
  const capture = createPayloadStderrCapture({ morpheusHome: home });
  assert.doesNotThrow(() => capture.stderr("boom\n"));
  assert.doesNotThrow(() => capture.main("main boom"));
  await capture.flush();
  assert.equal(capture.writer.disabled, true);
  assert.equal(fs.existsSync(file), false);
});

test("lifecycle log appends jsonl records and rotates at its own cap", async (t) => {
  const home = tempHome(t);
  const lifecycle = createPayloadLifecycleLog({
    morpheusHome: home,
    maxBytes: 300,
    now: () => Date.parse("2026-12-27T01:02:03.000Z"),
  });
  for (let i = 0; i < 12; i += 1) {
    assert.equal(
      lifecycle.record("supervisor_escalate", {
        reason: "app-server exited unexpectedly",
        attempts: i,
        lastExit: { code: 1, signal: null },
      }),
      true,
    );
  }
  await lifecycle.flush();

  assert.equal(
    lifecycle.file,
    path.join(home, "diagnostics", "payload-lifecycle.jsonl"),
  );
  const files = fs.readdirSync(path.dirname(lifecycle.file)).sort();
  assert.deepEqual(files, ["payload-lifecycle.jsonl", "payload-lifecycle.jsonl.1"]);
  const line = fs
    .readFileSync(lifecycle.file, "utf8")
    .trim()
    .split("\n")
    .at(-1);
  const parsed = JSON.parse(line);
  assert.equal(parsed.timestamp, "2026-12-27T01:02:03.000Z");
  assert.equal(parsed.event, "supervisor_escalate");
  assert.equal(parsed.reason, "app-server exited unexpectedly");
  assert.deepEqual(parsed.lastExit, { code: 1, signal: null });
});

test("lifecycle log ignores records that cannot be serialized and keeps writing", async (t) => {
  const home = tempHome(t);
  const lifecycle = createPayloadLifecycleLog({ morpheusHome: home });
  const circular = {};
  circular.self = circular;
  assert.equal(lifecycle.record("broken", { circular }), false);
  assert.equal(lifecycle.record("ok", { value: 1 }), true);
  await lifecycle.flush();
  const text = fs.readFileSync(lifecycle.file, "utf8");
  assert.equal(text.includes("broken"), false);
  assert.match(text, /"event":"ok"/);
});

test("payload diagnostics composes stderr and lifecycle logs under one home", async (t) => {
  const home = tempHome(t);
  const diagnostics = createPayloadDiagnostics({ morpheusHome: home });
  diagnostics.stderr("panic on stderr\n", { label: "app-server", pid: 7 });
  diagnostics.main("electron main note");
  diagnostics.lifecycle("payload_exit", { code: 1, reason: "app-server supervision failed" });
  await diagnostics.flush();

  assert.equal(
    diagnostics.stderrFile,
    path.join(home, "logs", "payload-stderr.log"),
  );
  assert.equal(
    diagnostics.lifecycleFile,
    path.join(home, "diagnostics", "payload-lifecycle.jsonl"),
  );
  assert.match(fs.readFileSync(diagnostics.stderrFile, "utf8"), /panic on stderr/);
  const lifecycle = JSON.parse(
    fs.readFileSync(diagnostics.lifecycleFile, "utf8").trim(),
  );
  assert.equal(lifecycle.event, "payload_exit");
  assert.equal(lifecycle.code, 1);
});

test("default caps stay at the documented values", () => {
  assert.equal(MAX_LOG_BYTES, 8 * 1024 * 1024);
  assert.equal(MAX_LIFECYCLE_BYTES, 1024 * 1024);
  assert.equal(MAX_QUEUE_ENTRIES, 256);
});

test("main initializes diagnostics before recording payload_main_loaded", () => {
  const main = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const loaded = main.indexOf('writePayloadLifecycle("payload_main_loaded"');
  assert.ok(loaded >= 0);
  const startup = main.slice(0, main.indexOf("});", loaded) + 3);
  const events = [];
  require("node:vm").runInNewContext(startup, {
    process,
    require(id) {
      if (id === "./morpheusHome.cjs") return { resolveMorpheusHome: () => "test-home" };
      if (id === "./payloadStderrCapture.cjs") return {
        configurePayloadDiagnostics: (home) => events.push(home),
        writePayloadLifecycle: (event) => events.push(event),
      };
      return {};
    },
  });
  assert.deepEqual(events, ["test-home", "payload_main_loaded"]);
});
