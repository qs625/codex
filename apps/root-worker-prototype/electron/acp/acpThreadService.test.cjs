const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

const {
  choosePermissionOption,
  createAcpThreadService,
  extractPromptInputs,
} = require("./acpThreadService.cjs");
const { createAcpClient } = require("./acpClient.cjs");

const FAKE_ADAPTER = path.join(__dirname, "fakeAcpAdapter.cjs");

function tempDir() {
  return fs.mkdtempSync(path.join(os.tmpdir(), "acp-service-test-"));
}

function fakeMcpServer() {
  const calls = { issued: [], revoked: [], forgotten: [] };
  return {
    calls,
    issueThreadToken(threadId, options) {
      calls.issued.push({ threadId, options });
      return { token: `token-${threadId}`, threadId, kind: options?.kind ?? "native" };
    },
    revokeThreadToken(threadId) {
      calls.revoked.push(threadId);
    },
    forgetThreadKind(threadId) {
      calls.forgotten.push(threadId);
      return true;
    },
    getEndpoint() {
      return "http://127.0.0.1:4321/mcp";
    },
    getAdminEnvironment() {
      return { MORPHEUS_BROWSER_MCP_ADMIN_TOKEN: "admin-secret" };
    },
  };
}

function makeService(overrides = {}) {
  const dir = overrides.dir ?? tempDir();
  const cachePath = overrides.cachePath ?? path.join(dir, "acp-threads.json");
  const mcp = overrides.browserMcpServer ?? fakeMcpServer();
  const notifications = [];
  const requests = [];
  const service = createAcpThreadService({
    cachePath,
    browserMcpServer: mcp,
    emitNotification: (threadId, notification) =>
      notifications.push({ threadId, ...notification }),
    emitRequest: (threadId, request) => requests.push({ threadId, request }),
    clientFactory: (options) =>
      createAcpClient({
        ...options,
        command: process.execPath,
        args: [FAKE_ADAPTER, "--mode", "default"],
      }),
    ...overrides,
  });
  return { service, cachePath, dir, mcp, notifications, requests };
}

function waitFor(predicate, { timeoutMs = 3_000 } = {}) {
  const started = Date.now();
  return new Promise((resolve, reject) => {
    const check = () => {
      if (predicate()) {
        resolve();
        return;
      }
      if (Date.now() - started > timeoutMs) {
        reject(new Error("timed out waiting for condition"));
        return;
      }
      setTimeout(check, 10);
    };
    check();
  });
}

test("extractPromptInputs handles text, images, skills and annotations", () => {
  const prompt = extractPromptInputs({
    input: [
      { type: "text", text: "hello" },
      { type: "image", url: "data:image/png;base64,AAAA" },
      { type: "image", image_url: "data:image/jpeg;base64,BBBB" },
      { type: "skill", name: "browser", path: "/skills/browser" },
      { type: "conversationAnnotation", comment: "  fix this button  " },
    ],
  });
  assert.deepEqual(prompt, [
    { type: "text", text: "hello" },
    { type: "image", mimeType: "image/png", data: "AAAA" },
    { type: "image", mimeType: "image/jpeg", data: "BBBB" },
    { type: "text", text: "Use the browser skill at /skills/browser." },
    { type: "text", text: "fix this button" },
  ]);
});

test("choosePermissionOption maps decisions onto ACP option kinds", () => {
  const options = [
    { optionId: "allow-once", kind: "allow_once" },
    { optionId: "allow-always", kind: "allow_always" },
    { optionId: "reject-once", kind: "reject_once" },
  ];
  assert.equal(choosePermissionOption(options, "accept").optionId, "allow-once");
  assert.equal(
    choosePermissionOption(options, "acceptForSession").optionId,
    "allow-always",
  );
  assert.equal(choosePermissionOption(options, "decline").optionId, "reject-once");
  assert.equal(choosePermissionOption(options, "cancel"), null);
});

test("createThread injects a per-thread MCP token and persists the cache", async () => {
  const { service, mcp, cachePath, dir } = makeService();
  const created = await service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
    name: "My ACP thread",
  });
  assert.match(created.thread.id, /^acp-/);
  assert.equal(created.thread.threadProviderId, "codex-acp");
  assert.equal(created.thread.threadProviderKind, "acp");
  assert.equal(created.thread.name, "My ACP thread");
  assert.equal(created.thread.createdAt < 10_000_000_000, true);
  assert.deepEqual(mcp.calls.issued, [
    { threadId: created.thread.id, options: { kind: "acp" } },
  ]);
  const persisted = JSON.parse(fs.readFileSync(cachePath, "utf8"));
  assert.equal(persisted.threads.length, 1);
  assert.equal(persisted.threads[0].threadId, created.thread.id);
  assert.equal(persisted.threads[0].providerId, "codex-acp");
  assert.equal(JSON.stringify(persisted).includes("admin-secret"), false);
  await service.closeAll();
});

test("Claude createThread resolves auto to default and records session/set_mode", async () => {
  const dir = tempDir();
  const stateFile = path.join(dir, "adapter-state.json");
  const providers = {
    get(id) {
      if (id !== "claude-acp") return null;
      return {
        id: "claude-acp",
        displayName: "Claude",
        kind: "acp",
        available: true,
        unavailableReason: null,
        capabilities: {},
        adapter: {
          command: "npx",
          args: [],
          env: { NO_BROWSER: "1" },
          defaultMode: "default",
        },
      };
    },
    has: (id) => id === "claude-acp",
    list: () => [],
  };
  const { service } = makeService({
    dir,
    providers,
    clientFactory: (options) =>
      createAcpClient({
        ...options,
        command: process.execPath,
        args: [FAKE_ADAPTER, "--mode", "auto"],
        env: { ...options.env, FAKE_ACP_STATE_FILE: stateFile },
      }),
  });
  const created = await service.createThread({
    threadProvider: "claude-acp",
    cwd: dir,
  });
  const state = service.stateFor(created.thread.id);
  assert.equal(state.projector.modeId, "default");
  const facts = JSON.parse(fs.readFileSync(stateFile, "utf8"));
  assert.equal(facts.setMode, "default");
  await service.closeAll();
});

test("top-level auth status notifications update the thread lifecycle", async () => {
  const dir = tempDir();
  const providers = {
    get(id) {
      if (id !== "claude-acp") return null;
      return {
        id: "claude-acp",
        displayName: "Claude",
        kind: "acp",
        available: true,
        unavailableReason: null,
        capabilities: {},
        adapter: {
          command: "npx",
          args: [],
          env: { NO_BROWSER: "1" },
          defaultMode: "default",
        },
      };
    },
    has: (id) => id === "claude-acp",
    list: () => [],
  };
  const { service, notifications } = makeService({
    dir,
    providers,
    clientFactory: (options) =>
      createAcpClient({
        ...options,
        command: process.execPath,
        args: [FAKE_ADAPTER],
        env: { ...options.env, FAKE_ACP_AUTH_STATUS: "unauthenticated" },
      }),
  });
  const created = await service.createThread({
    threadProvider: "claude-acp",
    cwd: dir,
  });
  const read = await service.readThread(created.thread.id);
  assert.deepEqual(read.thread.lifecycleStatus, {
    type: "final",
    result: { type: "completed" },
  });
  assert.ok(
    notifications.some(
      (notification) =>
        notification.method === "thread/status/changed" &&
        notification.params.lifecycleStatus.type === "systemError",
    ),
  );
  await service.closeAll();
});

test("session/new receives the bearer MCP server and env secrets never leak", async () => {
  const dir = tempDir();
  const stateFile = path.join(dir, "adapter-state.json");
  const { service } = makeService({
    dir,
    env: { ...process.env, FAKE_ACP_STATE_FILE: stateFile },
    clientFactory: (options) =>
      createAcpClient({
        ...options,
        command: process.execPath,
        args: [FAKE_ADAPTER],
        env: { ...options.env, FAKE_ACP_STATE_FILE: stateFile },
      }),
  });
  const created = await service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
  });
  const facts = JSON.parse(fs.readFileSync(stateFile, "utf8"));
  assert.equal(facts.sessionNew.cwd, dir);
  assert.equal(facts.sessionNew.mcpServers.length, 1);
  assert.equal(facts.sessionNew.mcpServers[0].name, "morpheus_browser");
  assert.equal(
    facts.sessionNew.mcpServers[0].headers[0].value,
    `Bearer token-${created.thread.id}`,
  );
  await service.closeAll();
});

test("sendInput returns the running turn immediately and completes asynchronously", async () => {
  const { service, notifications, dir } = makeService();
  const created = await service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
  });
  const threadId = created.thread.id;
  const sent = await service.sendInput({
    threadId,
    input: [{ type: "text", text: "hello" }],
  });
  assert.equal(sent.turn.status, "running");
  assert.equal(sent.turn.items[0].type, "userMessage");

  await waitFor(() =>
    notifications.some(
      (notification) =>
        notification.method === "turn/completed" &&
        notification.threadId === threadId,
    ),
  );
  const read = await service.readThread(threadId);
  assert.equal(read.thread.turns.length, 1);
  assert.equal(read.thread.turns[0].status, "completed");
  const agentMessage = read.thread.turns[0].items.find(
    (item) => item.type === "agentMessage",
  );
  assert.equal(agentMessage.text, "echo:hello");
  await service.closeAll();
});

test("sendInput while a turn is active queues the input and starts the next prompt when it settles", async () => {
  const { service, notifications, dir } = makeService();
  const created = await service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
  });
  const threadId = created.thread.id;
  await service.sendInput({
    threadId,
    input: [{ type: "text", text: "slow work" }],
  });
  const queued = await service.sendInput({
    threadId,
    input: [{ type: "text", text: "again" }],
  });
  assert.deepEqual(queued, { queued: true });

  await service.interruptTurn(threadId);
  await waitFor(() =>
    notifications.some(
      (notification) =>
        notification.method === "turn/completed" &&
        notification.threadId === threadId &&
        notification.params.turn.status === "interrupted",
    ),
  );
  // The queued prompt starts a fresh turn after the interrupted one settles.
  await waitFor(() =>
    notifications.some(
      (notification) =>
        notification.method === "turn/completed" &&
        notification.threadId === threadId &&
        notification.params.turn.status === "completed",
    ),
  );
  const read = await service.readThread(threadId);
  assert.equal(read.thread.turns.length, 2);
  assert.equal(read.thread.turns[0].status, "interrupted");
  assert.equal(read.thread.turns[1].status, "completed");
  const agentMessage = read.thread.turns[1].items.find(
    (item) => item.type === "agentMessage",
  );
  assert.equal(agentMessage.text, "echo:again");
  await service.closeAll();
});

test("permission requests bridge to renderer requests and resolve options", async () => {
  const { service, requests, notifications, dir } = makeService();
  const created = await service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
  });
  const threadId = created.thread.id;
  await service.sendInput({
    threadId,
    input: [{ type: "text", text: "needs permission" }],
  });
  await waitFor(() => requests.length === 1);
  const request = requests[0].request;
  assert.equal(request.method, "item/commandExecution/requestApproval");
  assert.equal(request.params.threadId, threadId);
  assert.equal(request.params.command, "echo hi");
  assert.equal(request.id.startsWith(`acp:${threadId}:`), true);

  await service.respondServerRequest(request.id, { decision: "accept" });
  await waitFor(() =>
    notifications.some(
      (notification) =>
        notification.method === "serverRequest/resolved" &&
        notification.params.requestId === request.id,
    ),
  );
  await waitFor(() =>
    notifications.some(
      (notification) => notification.method === "turn/completed",
    ),
  );
  const read = await service.readThread(threadId);
  const agent = read.thread.turns[0].items.find(
    (item) => item.type === "agentMessage",
  );
  assert.equal(agent.text, "permission:allow-once");
  await service.closeAll();
});

test("permission rejection resolves as cancelled", async () => {
  const { service, requests, notifications, dir } = makeService();
  const created = await service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
  });
  const threadId = created.thread.id;
  await service.sendInput({
    threadId,
    input: [{ type: "text", text: "permission please" }],
  });
  await waitFor(() => requests.length === 1);
  await service.rejectServerRequest(requests[0].request.id, "denied by user");
  await waitFor(() =>
    notifications.some(
      (notification) => notification.method === "turn/completed",
    ),
  );
  const read = await service.readThread(threadId);
  const agent = read.thread.turns[0].items.find(
    (item) => item.type === "agentMessage",
  );
  assert.equal(agent.text, "permission:cancelled");
  await service.closeAll();
});

test("permission request without title/rawInput reuses the announced tool call title", async () => {
  const { service, requests, dir } = makeService();
  const created = await service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
  });
  const threadId = created.thread.id;
  await service.sendInput({
    threadId,
    input: [{ type: "text", text: "permission-mcp" }],
  });
  await waitFor(() => requests.length === 1);
  const request = requests[0].request;
  assert.equal(request.method, "item/commandExecution/requestApproval");
  assert.equal(request.params.itemId, "exec-perm-mcp");
  assert.equal(request.params.command, "morpheus_browser: manage_project_tasks");
  assert.equal(request.params.reason, "morpheus_browser: manage_project_tasks");
  await service.respondServerRequest(request.id, { decision: "accept" });
  await waitFor(() =>
    requests.length === 1 &&
    service.pendingPermissions.size === 0,
  );
  await service.closeAll();
});

test("adapter exit mid-prompt fails the turn and keeps the cached history", async () => {
  const { service, notifications, dir } = makeService();
  const created = await service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
  });
  const threadId = created.thread.id;
  await service.sendInput({
    threadId,
    input: [{ type: "text", text: "please crash" }],
  });
  await waitFor(() =>
    notifications.some(
      (notification) =>
        notification.method === "turn/completed" &&
        notification.params.turn.status === "failed",
    ),
  );
  const read = await service.readThread(threadId);
  assert.equal(read.thread.turns[0].status, "failed");
  assert.match(read.thread.turns[0].error.message, /fake adapter crashing/);

  // The crashed adapter is dropped from the live map, so the next sendInput
  // resumes the cached session instead of failing forever with
  // acp_not_connected.
  const resumed = await service.sendInput({
    threadId,
    input: [{ type: "text", text: "next" }],
  });
  assert.equal(resumed.turn.status, "running");
  await waitFor(() =>
    notifications.some(
      (notification) =>
        notification.method === "turn/completed" &&
        notification.threadId === threadId &&
        notification.params.turn.status === "completed",
    ),
  );
  const afterResume = await service.readThread(threadId);
  assert.equal(afterResume.thread.turns.length, 2);
  const lastMessage = afterResume.thread.turns[1].items.find(
    (item) => item.type === "agentMessage",
  );
  assert.equal(lastMessage.text, "echo:next");
  await service.closeAll();
});

test("resume falls back to session/load when session/resume is unsupported", async () => {
  const dir = tempDir();
  const stateFile = path.join(dir, "adapter-state.json");
  const first = makeService({
    dir,
    clientFactory: (options) =>
      createAcpClient({
        ...options,
        command: process.execPath,
        args: [FAKE_ADAPTER],
      }),
  });
  const created = await first.service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
  });
  await first.service.sendInput({
    threadId: created.thread.id,
    input: [{ type: "text", text: "first" }],
  });
  await waitFor(() =>
    first.notifications.some(
      (notification) => notification.method === "turn/completed",
    ),
  );
  await first.service.closeAll();

  const second = makeService({
    dir,
    clientFactory: (options) =>
      createAcpClient({
        ...options,
        command: process.execPath,
        args: [FAKE_ADAPTER],
        env: {
          ...options.env,
          FAKE_ACP_STATE_FILE: stateFile,
          FAKE_ACP_RESUME_FAIL: "1",
        },
      }),
  });
  const read = await second.service.readThread(created.thread.id);
  assert.equal(read.thread.turns.length, 1);
  const sent = await second.service.sendInput({
    threadId: created.thread.id,
    input: [{ type: "text", text: "second" }],
  });
  assert.equal(sent.turn.status, "running");
  await waitFor(() =>
    second.notifications.some(
      (notification) => notification.method === "turn/completed",
    ),
  );
  const facts = JSON.parse(fs.readFileSync(stateFile, "utf8"));
  assert.equal(facts.resumeParams.sessionId, created.thread.sessionId);
  assert.equal(facts.loadParams.sessionId, created.thread.sessionId);
  await second.service.closeAll();
});

test("readThread supports cached threads and includeTurns=false", async () => {
  const { service, dir } = makeService();
  const created = await service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
  });
  await service.closeAll();

  const restarted = makeService({ dir });
  const full = await restarted.service.readThread(created.thread.id);
  assert.equal(full.thread.id, created.thread.id);
  assert.equal(full.thread.threadProviderKind, "acp");
  const metadataOnly = await restarted.service.readThread(created.thread.id, {
    includeTurns: false,
  });
  assert.deepEqual(metadataOnly.thread.turns, []);
  await restarted.service.closeAll();
});

test("usage updates keep the live and cached ACP thread usage shapes consistent", async () => {
  const { service, cachePath, dir } = makeService();
  const created = await service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
  });
  const threadId = created.thread.id;
  await service.sendInput({
    threadId,
    input: [{ type: "text", text: "usage please" }],
  });
  await waitFor(() =>
    service.stateFor(threadId)?.projector?.usage != null &&
    service.stateFor(threadId)?.activeTurnId == null,
  );

  const live = await service.readThread(threadId);
  assert.equal(live.thread.contextUsage.budgetUsedPercent, 5);
  assert.deepEqual(live.thread.contextUsage.categories, {
    compact: 0,
    skillsMetadata: 0,
    concreteSkills: 0,
    toolsMetadata: 0,
    toolCalls: 0,
    userMessages: 0,
    llmMessages: 0,
    reasoning: 0,
  });
  assert.deepEqual(live.thread.contextUsage.loadedSkills, {
    loadedCount: 0,
    totalCount: null,
    skills: [],
  });
  assert.deepEqual(live.thread.threadUsage, {
    tokenUsage: live.thread.tokenUsage,
    contextUsage: live.thread.contextUsage,
  });

  await service.closeAll();
  const persisted = JSON.parse(fs.readFileSync(cachePath, "utf8"));
  assert.deepEqual(
    persisted.threads[0].contextUsage,
    live.thread.contextUsage,
  );
  assert.deepEqual(persisted.threads[0].tokenUsage, live.thread.tokenUsage);

  const restarted = makeService({ dir });
  const cached = await restarted.service.readThread(threadId);
  assert.deepEqual(cached.thread.contextUsage, live.thread.contextUsage);
  assert.deepEqual(cached.thread.tokenUsage, live.thread.tokenUsage);
  assert.deepEqual(cached.thread.threadUsage, {
    tokenUsage: live.thread.tokenUsage,
    contextUsage: live.thread.contextUsage,
  });
  await restarted.service.closeAll();
});

test("thread/list, model/list, goal and unsupported methods answer on the ACP router", async () => {
  const { service, dir } = makeService();
  const created = await service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
  });
  const list = await service.request("thread/list", {});
  assert.equal(list.data.length, 1);
  assert.equal(list.data[0].id, created.thread.id);
  const models = await service.request("model/list", {
    threadId: created.thread.id,
  });
  assert.deepEqual(
    models.data.map((model) => model.model),
    ["fake-model-a", "fake-model-b"],
  );
  assert.equal(models.data[0].modelProvider, "codex-acp");
  assert.deepEqual(
    models.data[0].supportedReasoningEfforts.map((effort) => effort.reasoningEffort),
    ["low", "high"],
  );
  // `get` runs on every thread selection: a rejection would paint an error
  // strip on every ACP thread, so it reports "no goal" and `clear` is a no-op.
  assert.deepEqual(
    await service.request("thread/goal/get", { threadId: created.thread.id }),
    { goal: null },
  );
  assert.deepEqual(
    await service.request("thread/goal/clear", { threadId: created.thread.id }),
    { cleared: false },
  );
  // `set` is the only goal RPC a user can trigger and is explicitly unsupported.
  await assert.rejects(
    service.request("thread/goal/set", {
      threadId: created.thread.id,
      objective: "do the thing",
      status: "active",
    }),
    (error) => {
      assert.equal(error.code, "acp_unsupported");
      return true;
    },
  );
  assert.deepEqual(
    await service.request("thread/compact/start", { threadId: created.thread.id }),
    { ok: true, skipped: true },
  );
  await assert.rejects(
    service.request("thread/rollback", { threadId: created.thread.id }),
    (error) => {
      assert.equal(error.code, "acp_unsupported");
      return true;
    },
  );
  await service.closeAll();
});

test("createThread records the adapter model and effort; setRunConfig switches via session/set_config_option", async () => {
  const dir = tempDir();
  const stateFile = path.join(dir, "adapter-state.json");
  const { service, notifications } = makeService({
    dir,
    clientFactory: (options) =>
      createAcpClient({
        ...options,
        command: process.execPath,
        args: [FAKE_ADAPTER],
        env: { ...options.env, FAKE_ACP_STATE_FILE: stateFile },
      }),
  });
  const created = await service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
  });
  const threadId = created.thread.id;
  assert.equal(created.thread.model, "fake-model-a");
  assert.equal(created.thread.reasoningEffort, "low");

  const models = await service.request("model/list", { threadId });
  assert.deepEqual(
    models.data.map((model) => model.model),
    ["fake-model-a", "fake-model-b"],
  );
  assert.deepEqual(
    models.data.map((model) => model.displayName),
    ["Fake Model A", "Fake Model B"],
  );
  assert.deepEqual(
    models.data[0].supportedReasoningEfforts.map((entry) => entry.reasoningEffort),
    ["low", "high"],
  );
  assert.equal(models.data[0].defaultReasoningEffort, "low");

  const result = await service.request("thread/runConfig/set", {
    threadId,
    runConfig: {
      model: "fake-model-b",
      modelProvider: "codex-acp",
      reasoningEffort: "high",
      serviceTier: null,
    },
  });
  assert.equal(result.runConfig.model, "fake-model-b");
  assert.equal(result.runConfig.reasoningEffort, "high");
  const facts = JSON.parse(fs.readFileSync(stateFile, "utf8"));
  assert.deepEqual(facts.setConfigOptions, [
    {
      sessionId: created.thread.sessionId,
      configId: "model",
      value: "fake-model-b",
    },
    {
      sessionId: created.thread.sessionId,
      configId: "reasoning_effort",
      value: "high",
    },
  ]);
  const read = await service.readThread(threadId);
  assert.equal(read.thread.model, "fake-model-b");
  assert.equal(read.thread.reasoningEffort, "high");
  assert.ok(
    notifications.some(
      (notification) =>
        notification.method === "thread/runConfig/updated" &&
        notification.params.runConfig.model === "fake-model-b",
    ),
  );
  const cached = JSON.parse(fs.readFileSync(path.join(dir, "acp-threads.json"), "utf8"));
  assert.equal(cached.threads[0].model, "fake-model-b");
  assert.equal(cached.threads[0].reasoningEffort, "high");
  await service.closeAll();
});

test("claude-style adapter without config_option_update still updates model via set_config_option response", async () => {
  const dir = tempDir();
  const stateFile = path.join(dir, "adapter-state.json");
  const { service } = makeService({
    dir,
    clientFactory: (options) =>
      createAcpClient({
        ...options,
        command: process.execPath,
        args: [FAKE_ADAPTER, "--claude-config", "--no-config-update"],
        env: { ...options.env, FAKE_ACP_STATE_FILE: stateFile },
      }),
  });
  const created = await service.createThread({
    threadProvider: "claude-acp",
    cwd: dir,
  });
  const threadId = created.thread.id;
  assert.equal(created.thread.model, "fake-model-a");
  assert.equal(created.thread.reasoningEffort, "low");

  const result = await service.request("thread/runConfig/set", {
    threadId,
    runConfig: {
      model: "fake-model-b",
      modelProvider: "claude-acp",
      reasoningEffort: "high",
      serviceTier: null,
    },
  });
  assert.equal(result.runConfig.model, "fake-model-b");
  assert.equal(result.runConfig.reasoningEffort, "high");
  const facts = JSON.parse(fs.readFileSync(stateFile, "utf8"));
  // The effort option id is `effort` for claude-agent-acp: matched by
  // category, not by a hardcoded config id.
  assert.deepEqual(
    facts.setConfigOptions.map((entry) => entry.configId),
    ["model", "effort"],
  );
  const read = await service.readThread(threadId);
  assert.equal(read.thread.model, "fake-model-b");
  assert.equal(read.thread.reasoningEffort, "high");
  await service.closeAll();
});

test("cached thread model/list reads the saved configOptions and setRunConfig resumes the session", async () => {
  const dir = tempDir();
  const stateFile = path.join(dir, "adapter-state.json");
  const first = makeService({
    dir,
    clientFactory: (options) =>
      createAcpClient({
        ...options,
        command: process.execPath,
        args: [FAKE_ADAPTER],
        env: { ...options.env, FAKE_ACP_STATE_FILE: stateFile },
      }),
  });
  const created = await first.service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
  });
  await first.service.closeAll();

  const second = makeService({
    dir,
    clientFactory: (options) =>
      createAcpClient({
        ...options,
        command: process.execPath,
        args: [FAKE_ADAPTER],
        env: { ...options.env, FAKE_ACP_STATE_FILE: stateFile },
      }),
  });
  const models = await second.service.request("model/list", {
    threadId: created.thread.id,
  });
  assert.deepEqual(
    models.data.map((model) => model.model),
    ["fake-model-a", "fake-model-b"],
  );
  const cached = await second.service.readThread(created.thread.id);
  assert.equal(cached.thread.model, "fake-model-a");
  assert.equal(cached.thread.reasoningEffort, "low");

  const result = await second.service.request("thread/runConfig/set", {
    threadId: created.thread.id,
    runConfig: {
      model: "fake-model-b",
      modelProvider: "codex-acp",
      reasoningEffort: "high",
      serviceTier: null,
    },
  });
  assert.equal(result.runConfig.model, "fake-model-b");
  const facts = JSON.parse(fs.readFileSync(stateFile, "utf8"));
  assert.equal(facts.resumeParams.sessionId, created.thread.sessionId);
  assert.equal(facts.setConfigOptions[0].value, "fake-model-b");
  await second.service.closeAll();
});

test("legacy cache entry without configOptions resumes once so model/list is not empty", async () => {
  const dir = tempDir();
  const stateFile = path.join(dir, "adapter-state.json");
  const first = makeService({
    dir,
    clientFactory: (options) =>
      createAcpClient({
        ...options,
        command: process.execPath,
        args: [FAKE_ADAPTER],
        env: { ...options.env, FAKE_ACP_STATE_FILE: stateFile },
      }),
  });
  const created = await first.service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
  });
  await first.service.closeAll();
  // Simulate a cache entry written before configOptions were persisted.
  const cachePath = path.join(dir, "acp-threads.json");
  const cache = JSON.parse(fs.readFileSync(cachePath, "utf8"));
  delete cache.threads[0].configOptions;
  delete cache.threads[0].model;
  fs.writeFileSync(cachePath, JSON.stringify(cache, null, 2));

  const second = makeService({
    dir,
    clientFactory: (options) =>
      createAcpClient({
        ...options,
        command: process.execPath,
        args: [FAKE_ADAPTER],
        env: { ...options.env, FAKE_ACP_STATE_FILE: stateFile },
      }),
  });
  const models = await second.service.request("model/list", {
    threadId: created.thread.id,
  });
  assert.deepEqual(
    models.data.map((model) => model.model),
    ["fake-model-a", "fake-model-b"],
  );
  const facts = JSON.parse(fs.readFileSync(stateFile, "utf8"));
  assert.equal(facts.resumeParams.sessionId, created.thread.sessionId);
  // The resumed catalog is persisted, so the next read does not resume again.
  const saved = JSON.parse(fs.readFileSync(cachePath, "utf8"));
  assert.equal(saved.threads[0].model, "fake-model-a");
  assert.ok(Array.isArray(saved.threads[0].configOptions));
  await second.service.closeAll();
});

test("archive and delete revoke the MCP token and remove the cached thread", async () => {
  const { service, mcp, dir } = makeService();
  const archived = await service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
  });
  await service.archiveThread(archived.thread.id);
  assert.equal(mcp.calls.revoked.includes(archived.thread.id), true);
  assert.equal(service.isAcpThread(archived.thread.id), false);

  const deleted = await service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
  });
  const response = await service.deleteThread(deleted.thread.id);
  assert.deepEqual(response, { deletedThreadIds: [deleted.thread.id] });
  assert.equal(mcp.calls.revoked.includes(deleted.thread.id), true);
  await service.closeAll();
});

test("unknown providers and unavailable providers are rejected", async () => {
  const { service, dir } = makeService();
  await assert.rejects(
    service.createThread({ threadProvider: "nope", cwd: "/tmp" }),
    (error) => {
      assert.equal(error.code, "acp_unknown_provider");
      return true;
    },
  );
  await assert.rejects(
    service.createThread({ threadProvider: "traex-acp", cwd: "/tmp" }),
    (error) => {
      assert.equal(error.code, "acp_provider_unavailable");
      return true;
    },
  );
  await service.closeAll();
});

test("missing adapter binaries fail createThread with acp_adapter_not_found", async () => {
  const providers = {
    get(id) {
      if (id !== "codex-acp") return null;
      return {
        id: "codex-acp",
        displayName: "Codex",
        kind: "acp",
        available: false,
        unavailableCode: "acp_adapter_not_found",
        unavailableReason: "未找到 npx/Node，请安装 Node.js 或设置 MORPHEUS_ACP_CODEX_COMMAND",
        capabilities: {},
        adapter: { command: "npx", args: [], env: {} },
      };
    },
    has: (id) => id === "codex-acp",
    list: () => [],
  };
  const { service, dir } = makeService({ providers });
  await assert.rejects(
    service.createThread({ threadProvider: "codex-acp", cwd: dir }),
    (error) => {
      assert.equal(error.code, "acp_adapter_not_found");
      assert.match(error.message, /MORPHEUS_ACP_CODEX_COMMAND/);
      return true;
    },
  );
  await service.closeAll();
});

test("resolved adapter dirs are prepended to the child PATH", async () => {
  const dir = tempDir();
  const calls = [];
  const providers = {
    get(id) {
      if (id !== "codex-acp") return null;
      return {
        id: "codex-acp",
        displayName: "Codex",
        kind: "acp",
        available: true,
        unavailableReason: null,
        capabilities: {},
        adapter: {
          command: "npx",
          args: [],
          env: { NO_BROWSER: "1" },
          resolvedDirs: ["/opt/resolved-node/bin"],
        },
      };
    },
    has: (id) => id === "codex-acp",
    list: () => [],
  };
  const { service } = makeService({
    dir,
    providers,
    clientFactory: (options) => {
      calls.push(options);
      return createAcpClient({
        ...options,
        command: process.execPath,
        args: [FAKE_ADAPTER],
      });
    },
  });
  const created = await service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
  });
  assert.equal(calls.length, 1);
  assert.equal(
    calls[0].env.PATH.split(path.delimiter)[0],
    "/opt/resolved-node/bin",
  );
  assert.equal(calls[0].env.NO_BROWSER, "1");
  assert.ok(created.thread.id.startsWith("acp-"));
  await service.closeAll();
});

test("createThread tolerates a non-string name without throwing", async () => {
  const { service, dir } = makeService();
  const created = await service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
    name: 123,
  });
  assert.equal(created.thread.id.startsWith("acp-"), true);
  assert.equal(created.thread.name, null);
  await service.closeAll();
});

test("concurrent closeThread calls run one session/close and one cache write", async () => {
  const { service, dir, cachePath } = makeService();
  const created = await service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
  });
  const state = service.stateFor(created.thread.id);
  const requests = [];
  const originalRequest = state.client.request;
  state.client.request = async (...args) => {
    requests.push(args[0]);
    return originalRequest(...args);
  };
  const [first, second] = await Promise.all([
    service.closeThread(created.thread.id, { reason: "close" }),
    service.closeThread(created.thread.id, { reason: "close" }),
  ]);
  assert.deepEqual(first, { ok: true });
  assert.deepEqual(second, { ok: true });
  assert.equal(
    requests.filter((method) => method === "session/close").length,
    1,
    "a concurrent close must not send session/close twice",
  );
  assert.equal(fs.existsSync(cachePath), true);
});

test("idle timer does not re-arm while the thread is closing", async () => {
  const { service, dir } = makeService({ idleMs: 20 });
  const created = await service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
  });
  const threadId = created.thread.id;
  const state = service.stateFor(threadId);
  state.closing = true;
  // A read while closing must not arm a fresh idle timer.
  await service.readThread(threadId);
  await new Promise((resolve) => setTimeout(resolve, 60));
  // The state is still present (closing was set directly, not via closeThread)
  // but the timer must not have fired closeThread on it.
  assert.equal(service.stateFor(threadId), state);
  state.closing = false;
  await service.closeAll();
});

test("archive and delete forget the thread kind so the id can be reused as native", async () => {
  const { service, mcp, dir } = makeService();
  const archived = await service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
  });
  await service.archiveThread(archived.thread.id);
  assert.equal(mcp.calls.forgotten.includes(archived.thread.id), true);

  const deleted = await service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
  });
  await service.deleteThread(deleted.thread.id);
  assert.equal(mcp.calls.forgotten.includes(deleted.thread.id), true);
  await service.closeAll();
});

test("sendInput folds an inter_agent envelope into the model-visible prompt", async () => {
  const { service, notifications, dir } = makeService();
  const created = await service.createThread({ threadProvider: "codex-acp", cwd: dir });
  const threadId = created.thread.id;
  await service.sendInput({
    threadId,
    input: [
      {
        type: "inter_agent",
        author: "/self",
        recipient: "/self/worker",
        operation: "spawn_agent",
        content: "do the work",
      },
    ],
  });
  await waitFor(() =>
    notifications.some(
      (notification) =>
        notification.method === "turn/completed" && notification.threadId === threadId,
    ),
  );
  const read = await service.readThread(threadId);
  const agentMessage = read.thread.turns[0].items.find((item) => item.type === "agentMessage");
  assert.equal(
    agentMessage.text,
    "echo:Inter-agent communication received.\nAuthor: /self\nRecipient: /self/worker\nOperation: spawn_agent\nContent:\ndo the work",
  );
  await service.closeAll();
});

test("archive of a cached-only thread removes it from the cache so it cannot come back", async () => {
  const { service, dir, cachePath } = makeService();
  const created = await service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
  });
  await service.closeAll();

  const restarted = makeService({ dir });
  assert.equal(restarted.service.isAcpThread(created.thread.id), true);
  await restarted.service.archiveThread(created.thread.id);
  assert.equal(restarted.service.isAcpThread(created.thread.id), false);
  assert.deepEqual(
    restarted.service.listCachedThreads().map((thread) => thread.id),
    [],
  );
  await new Promise((resolve) => setTimeout(resolve, 20));
  const persisted = JSON.parse(fs.readFileSync(cachePath, "utf8"));
  assert.equal(persisted.threads.length, 0);
  await restarted.service.closeAll();
});

test("serviceTier survives a cache round trip", async () => {
  const dir = tempDir();
  const stateFile = path.join(dir, "adapter-state.json");
  const first = makeService({
    dir,
    clientFactory: (options) =>
      createAcpClient({
        ...options,
        command: process.execPath,
        args: [FAKE_ADAPTER],
        env: { ...options.env, FAKE_ACP_STATE_FILE: stateFile },
      }),
  });
  const created = await first.service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
  });
  const result = await first.service.request("thread/runConfig/set", {
    threadId: created.thread.id,
    runConfig: {
      model: "fake-model-b",
      modelProvider: "codex-acp",
      reasoningEffort: "high",
      serviceTier: "priority",
    },
  });
  assert.equal(result.runConfig.serviceTier, "priority");
  const live = await first.service.readThread(created.thread.id);
  assert.equal(live.thread.serviceTier, "priority");
  await first.service.closeAll();

  const cache = JSON.parse(fs.readFileSync(path.join(dir, "acp-threads.json"), "utf8"));
  assert.equal(cache.threads[0].serviceTier, "priority");

  const second = makeService({
    dir,
    clientFactory: (options) =>
      createAcpClient({
        ...options,
        command: process.execPath,
        args: [FAKE_ADAPTER],
        env: { ...options.env, FAKE_ACP_STATE_FILE: stateFile },
      }),
  });
  const cached = await second.service.readThread(created.thread.id);
  assert.equal(cached.thread.serviceTier, "priority");
  await second.service.sendInput({
    threadId: created.thread.id,
    input: [{ type: "text", text: "hello" }],
  });
  await waitFor(() =>
    second.notifications.some(
      (notification) =>
        notification.method === "turn/completed" &&
        notification.threadId === created.thread.id,
    ),
  );
  const resumed = await second.service.readThread(created.thread.id);
  assert.equal(resumed.thread.serviceTier, "priority");
  await second.service.closeAll();
});

test("a failed session/new closes the spawned adapter and revokes the issued MCP token", async () => {
  const dir = tempDir();
  const clients = [];
  const { service, mcp } = makeService({
    dir,
    clientFactory: (options) => {
      const client = createAcpClient({
        ...options,
        command: process.execPath,
        args: [FAKE_ADAPTER],
        env: { ...options.env, FAKE_ACP_NEW_SESSION_FAIL: "1" },
      });
      clients.push(client);
      return client;
    },
  });
  await assert.rejects(
    service.createThread({ threadProvider: "codex-acp", cwd: dir }),
    (error) => {
      assert.equal(error.code, "acp_rpc_error");
      return true;
    },
  );
  assert.equal(clients.length, 1);
  assert.equal(clients[0].exited, true);
  assert.equal(mcp.calls.issued.length, 1);
  assert.deepEqual(mcp.calls.revoked, [mcp.calls.issued[0].threadId]);
  assert.equal(service.listCachedThreads().length, 0);
  await service.closeAll();
});

test("a failed resume closes the spawned adapter, revokes the token and keeps the cached thread", async () => {
  const dir = tempDir();
  const first = makeService({ dir });
  const created = await first.service.createThread({
    threadProvider: "codex-acp",
    cwd: dir,
  });
  await first.service.closeAll();

  const clients = [];
  const second = makeService({
    dir,
    clientFactory: (options) => {
      const client = createAcpClient({
        ...options,
        command: process.execPath,
        args: [FAKE_ADAPTER],
        env: {
          ...options.env,
          FAKE_ACP_RESUME_FAIL: "1",
          FAKE_ACP_LOAD_FAIL: "1",
        },
      });
      clients.push(client);
      return client;
    },
  });

  const send = () =>
    second.service.sendInput({
      threadId: created.thread.id,
      input: [{ type: "text", text: "hello" }],
    });
  await assert.rejects(send(), (error) => {
    assert.equal(error.code, "acp_rpc_error");
    assert.equal(error.phase, "session/load");
    return true;
  });
  assert.equal(clients.length, 1);
  assert.equal(clients[0].exited, true);
  // session/resume and the session/load fallback each issue a token; the
  // failed state revokes it once on teardown.
  assert.equal(second.mcp.calls.issued.length, 2);
  assert.deepEqual(
    second.mcp.calls.issued.map((call) => call.threadId),
    [created.thread.id, created.thread.id],
  );
  assert.deepEqual(second.mcp.calls.revoked, [created.thread.id]);
  // The failed resume must not drop the cached session: a later attempt can
  // still retry the resume instead of losing the thread.
  assert.equal(second.service.stateFor(created.thread.id), null);
  assert.deepEqual(
    second.service.listCachedThreads().map((thread) => thread.id),
    [created.thread.id],
  );

  // A retry spawns a fresh adapter rather than failing with a dead state.
  await assert.rejects(send(), (error) => {
    assert.equal(error.code, "acp_rpc_error");
    return true;
  });
  assert.equal(clients.length, 2);
  assert.equal(clients[1].exited, true);
  assert.deepEqual(second.mcp.calls.revoked, [created.thread.id, created.thread.id]);
  await second.service.closeAll();
});
