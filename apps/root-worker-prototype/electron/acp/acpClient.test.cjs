const assert = require("node:assert/strict");
const path = require("node:path");
const test = require("node:test");

const {
  createAcpClient,
  redactSecrets,
} = require("./acpClient.cjs");
const { EventEmitter } = require("node:events");
const { PassThrough } = require("node:stream");

const FAKE_ADAPTER = path.join(__dirname, "fakeAcpAdapter.cjs");

function makeClient(options = {}) {
  const notifications = [];
  const permissionRequests = [];
  const client = createAcpClient({
    command: process.execPath,
    args: [FAKE_ADAPTER],
    cwd: __dirname,
    env: { ...process.env, ...(options.env ?? {}) },
    timeouts: { initializeMs: 5_000, newSessionMs: 5_000, promptIdleMs: 5_000, closeMs: 1_000 },
    onNotification: (params) => notifications.push(params),
    onPermissionRequest: (request) =>
      options.onPermissionRequest?.(request) ?? { outcome: { outcome: "cancelled" } },
    ...options,
  });
  return { client, notifications, permissionRequests };
}

test("redactSecrets removes bearer tokens and named secret fields", () => {
  const redacted = redactSecrets(
    'Authorization: Bearer abc123 token="secret-value" adminToken=xyz',
    ["abc123"],
  );
  assert.equal(redacted.includes("abc123"), false);
  assert.equal(redacted.includes("secret-value"), false);
  assert.equal(redacted.includes("xyz"), false);
  assert.match(redacted, /\[redacted\]/);
});

test("redactSecrets removes x-api-key headers and prefixed *_TOKEN / *_API_KEY assignments", () => {
  const redacted = redactSecrets(
    [
      "x-api-key: sk-live-123",
      '{"x-api-key":"sk-live-456"}',
      "MORPHEUS_BROWSER_MCP_ADMIN_TOKEN=admin-secret",
      "ANTHROPIC_API_KEY=sk-ant-secret",
      "ordinary line stays",
    ].join("\n"),
    [],
  );
  assert.equal(redacted.includes("sk-live-123"), false);
  assert.equal(redacted.includes("sk-live-456"), false);
  assert.equal(redacted.includes("admin-secret"), false);
  assert.equal(redacted.includes("sk-ant-secret"), false);
  assert.match(redacted, /ordinary line stays/);
  assert.match(redacted, /x-api-key/);
});

test("createAcpClient requires a command and cwd", () => {
  assert.throws(() => createAcpClient({ cwd: __dirname }), /requires a command/);
  assert.throws(
    () => createAcpClient({ command: "node" }),
    /requires a cwd/,
  );
});

test("initialize + session/new + prompt + notification flow over stdio", async () => {
  const { client, notifications } = makeClient();
  try {
    const initialized = await client.initialize();
    assert.equal(initialized.protocolVersion, 1);
    const session = await client.request("session/new", {
      cwd: __dirname,
      mcpServers: [],
    });
    assert.match(session.sessionId, /^fake-session-/);
    const result = await client.request("session/prompt", {
      sessionId: session.sessionId,
      prompt: [{ type: "text", text: "hello" }],
    });
    assert.equal(result.stopReason, "end_turn");
    const updates = notifications
      .filter((params) => params?.update?.sessionUpdate)
      .map((params) => params.update.sessionUpdate);
    assert.deepEqual(updates, ["agent_message_chunk", "session_info_update"]);
  } finally {
    await client.close();
  }
  assert.equal(client.exited, true);
});

test("permission requests round-trip through onPermissionRequest", async () => {
  const seen = [];
  const { client } = makeClient({
    onPermissionRequest: async (request) => {
      seen.push(request);
      return { outcome: { outcome: "selected", optionId: "allow-once" } };
    },
  });
  try {
    await client.initialize();
    const session = await client.request("session/new", {
      cwd: __dirname,
      mcpServers: [],
    });
    const result = await client.request("session/prompt", {
      sessionId: session.sessionId,
      prompt: [{ type: "text", text: "needs permission" }],
    });
    assert.equal(result.stopReason, "end_turn");
    assert.equal(seen.length, 1);
    assert.equal(seen[0].method, undefined);
    assert.equal(seen[0].params.toolCall.toolCallId, "tool-perm-1");
  } finally {
    await client.close();
  }
});

test("permission rejection settles with cancelled", async () => {
  const { client, notifications } = makeClient({
    onPermissionRequest: async () => {
      throw new Error("renderer declined");
    },
  });
  try {
    await client.initialize();
    const session = await client.request("session/new", {
      cwd: __dirname,
      mcpServers: [],
    });
    const result = await client.request("session/prompt", {
      sessionId: session.sessionId,
      prompt: [{ type: "text", text: "permission" }],
    });
    assert.equal(result.stopReason, "end_turn");
    const text = notifications
      .filter((params) => params?.update?.sessionUpdate === "agent_message_chunk")
      .map((params) => params.update.content.text)
      .join("");
    assert.equal(text, "permission:cancelled");
  } finally {
    await client.close();
  }
});

test("unexpected server requests are rejected with method not found", async () => {
  const unexpected = [];
  const { client } = makeClient({
    onUnexpectedRequest: (request) => unexpected.push(request),
  });
  try {
    await client.initialize();
    await new Promise((resolve) => {
      client.child.stdout.once("data", () => resolve());
      // Send a fake inbound request directly into the handler via stdout.
      client.child.stdout.emit(
        "data",
        `${JSON.stringify({ jsonrpc: "2.0", id: 99, method: "fs/read_text_file", params: {} })}\n`,
      );
    });
    assert.equal(unexpected.length, 1);
    assert.equal(unexpected[0].method, "fs/read_text_file");
  } finally {
    await client.close();
  }
});

test("request errors surface as acp_rpc_error with the RPC code", async () => {
  const { client } = makeClient({ env: { FAKE_ACP_NEW_SESSION_FAIL: "1" } });
  try {
    await client.initialize();
    await assert.rejects(
      client.request("session/new", { cwd: __dirname, mcpServers: [] }, {
        timeoutMs: 2_000,
        phase: "session/new",
      }),
      (error) => {
        assert.equal(error.code, "acp_rpc_error");
        assert.equal(error.rpcCode, -32603);
        assert.equal(error.phase, "session/new");
        return true;
      },
    );
  } finally {
    await client.close();
  }
});

test("requests reject with acp_process_exited when the adapter exits", async () => {
  const { client } = makeClient({
    env: { FAKE_ACP_EXIT_ON_START: "1" },
    timeouts: { initializeMs: 5_000 },
  });
  await assert.rejects(
    client.initialize(),
    (error) => {
      assert.equal(error.code, "acp_process_exited");
      return true;
    },
  );
  assert.equal(client.exited, true);
  assert.match(client.stderrTail, /fake adapter exiting on start/);
});

test("slow prompts can be cancelled via session/cancel", async () => {
  const { client } = makeClient();
  try {
    await client.initialize();
    const session = await client.request("session/new", {
      cwd: __dirname,
      mcpServers: [],
    });
    const pending = client.request("session/prompt", {
      sessionId: session.sessionId,
      prompt: [{ type: "text", text: "slow work" }],
    });
    await new Promise((resolve) => setTimeout(resolve, 50));
    client.notify("session/cancel", { sessionId: session.sessionId });
    const result = await pending;
    assert.equal(result.stopReason, "cancelled");
  } finally {
    await client.close();
  }
});

test("close terminates the adapter process and is idempotent", async () => {
  const { client } = makeClient();
  await client.initialize();
  await client.close();
  await client.close();
  assert.equal(client.exited, true);
});

function fakeChildProcess() {
  const child = new EventEmitter();
  child.stdin = new PassThrough();
  child.stdout = new PassThrough();
  child.stderr = new PassThrough();
  child.kill = () => {
    child.emit("exit", null, "SIGTERM");
  };
  return child;
}

test("an oversized stdout line is dropped without echoing it and later lines still parse", async () => {
  const child = fakeChildProcess();
  const warnings = [];
  const notifications = [];
  const client = createAcpClient({
    command: "fake-adapter",
    cwd: __dirname,
    spawnImpl: () => child,
    maxStdoutLineChars: 200,
    warn: (...args) => warnings.push(args.join(" ")),
    onNotification: (params) => notifications.push(params),
  });
  const secret = "x".repeat(500);
  child.stdout.write(`${secret}\n`);
  child.stdout.write(
    `${JSON.stringify({ jsonrpc: "2.0", method: "session/update", params: { update: { sessionUpdate: "agent_message_chunk" } } })}\n`,
  );
  await new Promise((resolve) => setTimeout(resolve, 10));
  assert.equal(
    warnings.some((line) => line.includes("dropped oversized stdout line")),
    true,
    "the oversized line must be reported",
  );
  assert.equal(
    warnings.some((line) => line.includes(secret)),
    false,
    "the dropped line's contents must not be echoed",
  );
  assert.equal(notifications.length, 1, "a normal line after the drop must still parse");
  await client.close({ sendSessionClose: false });
});

test("a never-terminated oversized stdout chunk is dropped at the buffer cap and parsing resumes", async () => {
  const child = fakeChildProcess();
  const warnings = [];
  const notifications = [];
  const client = createAcpClient({
    command: "fake-adapter",
    cwd: __dirname,
    spawnImpl: () => child,
    maxStdoutLineChars: 200,
    warn: (...args) => warnings.push(args.join(" ")),
    onNotification: (params) => notifications.push(params),
  });
  // No newline: the partial line grows past the cap and is dropped.
  // More than maxStdoutLineChars + the 64KB buffer slack, with no newline.
  child.stdout.write("y".repeat(70 * 1024));
  assert.equal(warnings.length, 1);
  // Finish the dropped line, then send a valid notification.
  child.stdout.write("z\n");
  child.stdout.write(
    `${JSON.stringify({ jsonrpc: "2.0", method: "session/update", params: { update: { sessionUpdate: "agent_message_chunk" } } })}\n`,
  );
  await new Promise((resolve) => setTimeout(resolve, 10));
  assert.equal(notifications.length, 1, "parsing must resume after the oversized line ends");
  await client.close({ sendSessionClose: false });
});

test("timed-out requests set timedOut=true so callers can classify them as timeouts", async () => {
  const child = fakeChildProcess();
  const client = createAcpClient({
    command: "fake-adapter",
    cwd: __dirname,
    spawnImpl: () => child,
    timeouts: { initializeMs: 10, newSessionMs: 10, resumeMs: 10, closeMs: 10 },
  });
  await assert.rejects(
    client.request("initialize", {}, { timeoutMs: 10, phase: "initialize" }),
    (error) => {
      assert.equal(error.code, "acp_timeout");
      assert.equal(error.timedOut, true);
      assert.equal(error.phase, "initialize");
      return true;
    },
  );
  await client.close({ sendSessionClose: false });
});
