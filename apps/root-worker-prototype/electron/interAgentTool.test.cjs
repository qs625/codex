const { test } = require("node:test");
const assert = require("node:assert/strict");

const { InterAgentStore } = require("./interAgentStore.cjs");
const {
  INTER_AGENT_TOOL_NAMES,
  INTER_AGENT_TOOL_SPECS,
  executeInterAgentTool,
  toolLifecycleStatus,
} = require("./interAgentTool.cjs");

function makeStore() {
  return new InterAgentStore({ filePath: ":memory:", now: () => 1_000 });
}

function makeDeps(overrides = {}) {
  const store = overrides.store ?? makeStore();
  const started = [];
  const sent = [];
  const archived = [];
  let nextThread = 1;
  const threads = [];
  const deps = {
    store,
    callerThreadId: "caller-1",
    callerAgentPath: "/self",
    callerCwd: "/repo/main",
    callerRuntime: null,
    resolveProvider: async (providerId) =>
      providerId === "codex-acp"
        ? { id: "codex-acp", kind: "acp", available: true }
        : providerId === "claude-acp"
          ? {
              id: "claude-acp",
              kind: "acp",
              available: false,
              unavailableReason: "Claude adapter not installed",
            }
          : null,
    startThread: async (payload) => {
      started.push(payload);
      const thread = { id: `thread-${nextThread++}`, lifecycleStatus: { type: "active", activeFlags: [] } };
      threads.push(thread);
      return { thread };
    },
    sendInput: async (threadId, input) => {
      sent.push({ threadId, input });
    },
    archiveThread: async (threadId) => {
      archived.push(threadId);
    },
    threads: async () => threads,
    ...overrides.deps,
  };
  return { deps, started, sent, archived, threads, store };
}

test("spawn_agent schema no longer offers agent_type", () => {
  const spec = INTER_AGENT_TOOL_SPECS.find((tool) => tool.name === "spawn_agent");
  assert.ok(spec, "spawn_agent spec must exist");
  const properties = spec.inputSchema.properties;
  assert.equal(properties.agent_type, undefined);
  assert.equal(properties.agentType, undefined);
  assert.deepEqual(Object.keys(properties).sort(), [
    "cwd",
    "message",
    "model",
    "provider",
    "reasoning_effort",
    "service_tier",
    "task_name",
  ]);
  assert.doesNotMatch(spec.description, /agent_type|agent type/i);
});

test("spawn_agent never forwards a legacy agent_type to thread/start or the store", async () => {
  const { deps, started, store } = makeDeps();
  const result = await executeInterAgentTool(
    "spawn_agent",
    { task_name: "worker", message: "do it", agent_type: "feature-owner" },
    deps,
  );
  assert.equal(result.isError, false);
  assert.equal(started[0].agentType, undefined);
  assert.equal(store.getByPath("/self/worker").agentRole, null);
});

test("spawn_agent assigns a child path, parent link and nickname", async () => {
  const { deps, started, sent, store } = makeDeps();
  const result = await executeInterAgentTool(
    "spawn_agent",
    { task_name: "owner_dev", message: "do the work" },
    deps,
  );
  assert.equal(result.isError, false);
  const payload = result.structuredContent;
  assert.equal(payload.agentPath, "/self/owner_dev");
  assert.equal(payload.taskName, "owner_dev");
  assert.equal(payload.threadId, "thread-1");
  assert.ok(payload.nickname);
  // Agent identity is client-owned: thread/start no longer carries it.
  assert.equal(started[0].agentPath, undefined);
  assert.equal(started[0].cwd, "/repo/main");
  assert.deepEqual(sent, [{
    threadId: "thread-1",
    input: {
      type: "inter_agent",
      author: "/self",
      recipient: "/self/owner_dev",
      operation: "spawn_agent",
      content: "do the work",
    },
  }]);
  const record = store.getByPath("/self/owner_dev");
  assert.equal(record.threadId, "thread-1");
  assert.equal(record.parentThreadId, "caller-1");
});

test("a live duplicate task name is rejected instead of silently renamed", async () => {
  const { deps, store } = makeDeps();
  const first = await executeInterAgentTool("spawn_agent", { task_name: "worker", message: "a" }, deps);
  assert.equal(first.structuredContent.agentPath, "/self/worker");
  const second = await executeInterAgentTool("spawn_agent", { task_name: "worker", message: "b" }, deps);
  assert.equal(second.isError, true);
  assert.equal(second.structuredContent.error.code, "name_taken");
  // The caller-supplied name is authoritative: no `_2` path is created.
  assert.equal(store.getByPath("/self/worker_2"), null);
  assert.equal(store.list().length, 1);
});

test("a closed agent's path is reclaimed instead of forcing a numeric suffix", async () => {
  const { deps, store } = makeDeps();
  const first = await executeInterAgentTool("spawn_agent", { task_name: "worker", message: "a" }, deps);
  assert.equal(first.structuredContent.agentPath, "/self/worker");
  const closed = await executeInterAgentTool("close_agent", { target: "/self/worker" }, deps);
  assert.equal(closed.isError, false);
  assert.notEqual(store.getByPath("/self/worker").closedAt, null);

  const respawned = await executeInterAgentTool("spawn_agent", { task_name: "worker", message: "b" }, deps);
  assert.equal(respawned.isError, false);
  assert.equal(respawned.structuredContent.agentPath, "/self/worker");
  assert.equal(respawned.structuredContent.taskName, "worker");
  const record = store.getByPath("/self/worker");
  assert.equal(record.closedAt, null);
  assert.equal(record.threadId, respawned.structuredContent.threadId);
  // The reclaimed path is the only record for this name; no `_2` residue.
  assert.equal(store.getByPath("/self/worker_2"), null);
});

test("nicknames stay unique with the protocol ordinal suffix", async () => {
  const { deps, store } = makeDeps();
  const nicknames = new Set();
  for (let index = 0; index < 120; index += 1) {
    const spawned = await executeInterAgentTool(
      "spawn_agent",
      { task_name: `worker_${index}`, message: "a" },
      deps,
    );
    assert.equal(spawned.isError, false);
    nicknames.add(spawned.structuredContent.nickname);
  }
  assert.equal(nicknames.size, 120);
  assert.equal(store.list().length, 120);
});

test("a failed thread/start releases the reserved name", async () => {
  const { deps, store } = makeDeps({
    deps: {
      startThread: async () => {
        throw new Error("boom");
      },
    },
  });
  const result = await executeInterAgentTool("spawn_agent", { task_name: "worker", message: "a" }, deps);
  assert.equal(result.isError, true);
  assert.equal(store.getByPath("/self/worker"), null);
});

test("spawn_agent refuses to guess a parent when the caller path is unknown", async () => {
  const { deps, started, store } = makeDeps({ deps: { callerAgentPath: null } });
  const result = await executeInterAgentTool(
    "spawn_agent",
    { task_name: "worker", message: "a" },
    deps,
  );
  assert.equal(result.isError, true);
  assert.equal(result.structuredContent.error.code, "unknown_caller");
  assert.deepEqual(started, []);
  assert.deepEqual(store.list(), []);
});

test("spawn_agent enforces the client-owned nesting depth limit", async () => {
  const store = makeStore();
  // Build a chain at the depth cap: root(0) -> n1(1) -> ... -> n8(8).
  store.registerIdentity({ agentPath: "/self", threadId: "t0", parentThreadId: null });
  let parentThreadId = "t0";
  let parentPath = "/self";
  for (let depth = 1; depth <= 8; depth += 1) {
    const path = `${parentPath}/n${depth}`;
    store.registerIdentity({ agentPath: path, threadId: `t${depth}`, parentThreadId });
    parentThreadId = `t${depth}`;
    parentPath = path;
  }
  const { deps, started } = makeDeps({
    store,
    deps: { callerThreadId: parentThreadId, callerAgentPath: parentPath },
  });
  const result = await executeInterAgentTool(
    "spawn_agent",
    { task_name: "too_deep", message: "x" },
    deps,
  );
  assert.equal(result.isError, true);
  assert.equal(result.structuredContent.error.code, "max_depth_exceeded");
  assert.deepEqual(started, []);
});

test("list_agents refuses to enumerate the global store without a caller path", async () => {
  const { deps, store } = makeDeps({ deps: { callerAgentPath: null } });
  const other = store.allocatePath({ parentPath: "/other", taskName: "worker" });
  store.attachThread({ agentPath: other.agentPath, threadId: "thread-x", parentThreadId: "p" });
  const result = await executeInterAgentTool("list_agents", {}, deps);
  assert.equal(result.isError, true);
  assert.equal(result.structuredContent.error.code, "unknown_caller");
  // An absolute prefix is still an explicit global lookup.
  const global = await executeInterAgentTool("list_agents", { path_prefix: "/other" }, deps);
  assert.deepEqual(global.structuredContent.agents.map((agent) => agent.agentName), [
    "/other/worker",
  ]);
});

test("spawn_agent keeps the name reserved when the thread cannot be attached", async () => {
  const { deps, store } = makeDeps();
  // Force attachThread to miss: reserve, then bind the row out from under it.
  const realAllocate = store.allocatePath.bind(store);
  store.allocatePath = (options) => {
    const allocated = realAllocate(options);
    store.attachThread({
      agentPath: allocated.agentPath,
      threadId: "already-bound",
      parentThreadId: null,
    });
    return allocated;
  };
  const result = await executeInterAgentTool(
    "spawn_agent",
    { task_name: "worker", message: "a" },
    deps,
  );
  assert.equal(result.isError, true);
  assert.equal(result.structuredContent.error.code, "not_reserved");
  assert.match(result.structuredContent.error.message, /thread-1 exists/);
  // The path stays bound rather than being freed for a duplicate thread.
  assert.equal(store.getByPath("/self/worker").threadId, "already-bound");
});

test("spawn_agent settles the in-flight flag when attach fails", async () => {
  const settled = [];
  const { deps, store } = makeDeps({ deps: { onThreadSettled: (id) => settled.push(id) } });
  const realAllocate = store.allocatePath.bind(store);
  store.allocatePath = (options) => {
    const allocated = realAllocate(options);
    store.attachThread({ agentPath: allocated.agentPath, threadId: "already-bound", parentThreadId: null });
    return allocated;
  };
  const result = await executeInterAgentTool(
    "spawn_agent",
    { task_name: "worker", message: "a" },
    deps,
  );
  assert.equal(result.isError, true);
  // The just-started thread must be settled so list backfill stops skipping it.
  assert.deepEqual(settled, ["thread-1"]);
});

test("followup_task resolves an agent path and rejects unknown targets", async () => {
  const { deps, sent } = makeDeps();
  await executeInterAgentTool("spawn_agent", { task_name: "worker", message: "a" }, deps);
  const ok = await executeInterAgentTool(
    "followup_task",
    { target: "/self/worker", content: [{ type: "text", text: "status?" }] },
    deps,
  );
  assert.equal(ok.isError, false);
  assert.deepEqual(sent.at(-1), {
    threadId: "thread-1",
    input: {
      type: "inter_agent",
      author: "/self",
      recipient: "/self/worker",
      operation: "followup_task",
      content: "status?",
    },
  });

  const byThread = await executeInterAgentTool(
    "followup_task",
    { target: "thread-1", content: [{ type: "text", text: "again" }] },
    deps,
  );
  assert.equal(byThread.isError, false);

  const missing = await executeInterAgentTool(
    "followup_task",
    { target: "/self/nobody", content: [{ type: "text", text: "x" }] },
    deps,
  );
  assert.equal(missing.isError, true);
  assert.equal(missing.structuredContent.error.code, "target_not_found");
});

test("list_agents and read_agent report stored identity plus live status", async () => {
  const { deps } = makeDeps();
  await executeInterAgentTool("spawn_agent", { task_name: "worker", message: "a" }, deps);
  const listed = await executeInterAgentTool("list_agents", {}, deps);
  assert.equal(listed.isError, false);
  assert.deepEqual(listed.structuredContent.agents, [
    {
      agentName: "/self",
      agentNickname: null,
      agentRole: null,
      description: null,
      // No live thread backs the caller's root in this fake, and a missing
      // thread is reported as shutdown rather than running.
      lifecycleStatus: "shutdown",
      provider: null,
      model: null,
    },
    {
      agentName: "/self/worker",
      agentNickname: listed.structuredContent.agents[1].agentNickname,
      agentRole: null,
      description: null,
      lifecycleStatus: "running",
      provider: "native",
      model: null,
    },
  ]);

  const filteredOut = await executeInterAgentTool("list_agents", { path_prefix: "/other" }, deps);
  assert.deepEqual(filteredOut.structuredContent.agents, []);

  // Relative prefixes resolve against the caller's path and stay segment-aware.
  const relative = await executeInterAgentTool("list_agents", { path_prefix: "worker" }, deps);
  assert.deepEqual(relative.structuredContent.agents.map((agent) => agent.agentName), [
    "/self/worker",
  ]);
  const segmentMiss = await executeInterAgentTool("list_agents", { path_prefix: "work" }, deps);
  assert.deepEqual(segmentMiss.structuredContent.agents, []);

  const read = await executeInterAgentTool("read_agent", { target: "/self/worker" }, deps);
  assert.equal(read.isError, false);
  assert.equal(read.structuredContent.agent.agentName, "/self/worker");
  assert.equal(read.structuredContent.agent.description, null);
  assert.equal(read.structuredContent.agent.lifecycleStatus, "running");

  const missing = await executeInterAgentTool("read_agent", { target: "/self/nobody" }, deps);
  assert.equal(missing.structuredContent.error.code, "target_not_found");
});

test("list_agents and read_agent surface the thread's durable role description", async () => {
  const { deps, threads } = makeDeps();
  await executeInterAgentTool("spawn_agent", { task_name: "worker", message: "a" }, deps);
  const worker = deps.store.getByPath("/self/worker");
  const workerThread = threads.find((thread) => thread.id === worker.threadId);
  assert.ok(workerThread, "spawned worker thread should be listed");
  workerThread.roleDescription = "Owns feature delivery end to end.";
  const listed = await executeInterAgentTool("list_agents", {}, deps);
  const entry = listed.structuredContent.agents.find((agent) => agent.agentName === "/self/worker");
  assert.equal(entry.description, "Owns feature delivery end to end.");

  const read = await executeInterAgentTool("read_agent", { target: "/self/worker" }, deps);
  assert.equal(read.structuredContent.agent.description, "Owns feature delivery end to end.");
});

test("list_agents never leaks agents from another root tree", async () => {
  const { deps, store } = makeDeps();
  await executeInterAgentTool("spawn_agent", { task_name: "worker", message: "a" }, deps);
  // A different root tree lives in the same client store.
  const other = store.allocatePath({ parentPath: "/other_project", taskName: "worker" });
  store.attachThread({ agentPath: other.agentPath, threadId: "thread-other", parentThreadId: "x" });
  const listed = await executeInterAgentTool("list_agents", {}, deps);
  assert.deepEqual(listed.structuredContent.agents.map((agent) => agent.agentName), [
    "/self",
    "/self/worker",
  ]);
  // An absolute prefix is global, exactly like the protocol.
  const global = await executeInterAgentTool(
    "list_agents",
    { path_prefix: "/other_project" },
    deps,
  );
  assert.deepEqual(global.structuredContent.agents.map((agent) => agent.agentName), [
    "/other_project/worker",
  ]);

  // Cross-tree addressing is rejected even when the full path is known.
  for (const tool of ["followup_task", "read_agent", "close_agent"]) {
    const args =
      tool === "followup_task"
        ? { target: "/other_project/worker", content: [{ type: "text", text: "x" }] }
        : { target: "/other_project/worker" };
    const result = await executeInterAgentTool(tool, args, deps);
    assert.equal(result.isError, true);
    assert.equal(result.structuredContent.error.code, "target_not_found");
  }
});

test("list_agents never lists the same agent twice when a prefix names a tree root", async () => {
  const { deps, store } = makeDeps();
  // A root row (the shape a later change could add) must not duplicate.
  const root = store.allocatePath({ parentPath: null, taskName: "self" });
  store.attachThread({ agentPath: root.agentPath, threadId: "root-thread", parentThreadId: null });
  await executeInterAgentTool("spawn_agent", { task_name: "worker", message: "a" }, deps);
  for (const pathPrefix of [null, "/self"]) {
    const listed = await executeInterAgentTool(
      "list_agents",
      pathPrefix ? { path_prefix: pathPrefix } : {},
      deps,
    );
    const names = listed.structuredContent.agents.map((agent) => agent.agentName);
    assert.equal(new Set(names).size, names.length, `duplicate in ${pathPrefix ?? "no prefix"}`);
  }
});

test("close_agent never closes a cross-tree child reached through a stray parent link", async () => {
  const { deps, archived, store } = makeDeps();
  await executeInterAgentTool("spawn_agent", { task_name: "worker", message: "a" }, deps);
  // A record in another tree whose parent_thread_id happens to point at the
  // worker thread. It must not be archived by closing the worker.
  const stray = store.allocatePath({ parentPath: "/other_project", taskName: "stray" });
  store.attachThread({ agentPath: stray.agentPath, threadId: "thread-stray", parentThreadId: "thread-1" });
  const closed = await executeInterAgentTool("close_agent", { target: "/self/worker" }, deps);
  assert.equal(closed.isError, false);
  assert.deepEqual(archived, ["thread-1"]);
  assert.equal(store.getByPath(stray.agentPath).closedAt, null);
});

test("close_agent reports shutdown when the thread no longer exists", async () => {
  const { deps, store, archived } = makeDeps();
  const spawned = await executeInterAgentTool(
    "spawn_agent",
    { task_name: "worker", message: "a" },
    deps,
  );
  // The live list no longer knows the thread (e.g. it was already unloaded).
  deps.threads = async () => [];
  const closed = await executeInterAgentTool(
    "close_agent",
    { target: spawned.structuredContent.agentPath },
    deps,
  );
  assert.equal(closed.isError, false);
  assert.equal(closed.structuredContent.previous_status, "shutdown");
  assert.deepEqual(archived, ["thread-1"]);
  assert.notEqual(store.getByPath("/self/worker").closedAt, null);
});

test("close_agent names the already-closed children when archiving fails midway", async () => {
  const { deps } = makeDeps();
  await executeInterAgentTool("spawn_agent", { task_name: "worker", message: "a" }, deps);
  const workerDeps = { ...deps, callerAgentPath: "/self/worker", callerThreadId: "thread-1" };
  await executeInterAgentTool("spawn_agent", { task_name: "helper", message: "b" }, workerDeps);
  const failingDeps = {
    ...deps,
    archiveThread: async (threadId) => {
      if (threadId === "thread-1") throw new Error("archive refused");
    },
  };
  const closed = await executeInterAgentTool(
    "close_agent",
    { target: "/self/worker" },
    failingDeps,
  );
  assert.equal(closed.isError, true);
  assert.equal(closed.structuredContent.error.code, "close_failed");
  assert.match(
    closed.structuredContent.error.message,
    /already closed before the failure: \/self\/worker\/helper/,
  );
});

test("close_agent fails when the archive succeeds but the closed state cannot be recorded", async () => {
  const { deps, store, archived } = makeDeps();
  await executeInterAgentTool("spawn_agent", { task_name: "worker", message: "a" }, deps);
  const realClose = store.close.bind(store);
  store.close = (target) =>
    target === "/self/worker"
      ? { ok: false, error: { code: "store_error", message: "disk full" } }
      : realClose(target);
  const closed = await executeInterAgentTool("close_agent", { target: "/self/worker" }, deps);
  assert.equal(closed.isError, true);
  assert.equal(closed.structuredContent.error.code, "close_failed");
  // The thread was archived before the store write failed.
  assert.deepEqual(archived, ["thread-1"]);
  assert.match(closed.structuredContent.error.message, /Archived \/self\/worker/);
  assert.match(closed.structuredContent.error.message, /disk full/);
});

test("close_agent degrades to a typed error when store.close returns nothing", async () => {
  const { deps, store } = makeDeps();
  await executeInterAgentTool("spawn_agent", { task_name: "worker", message: "a" }, deps);
  store.close = () => undefined;
  const closed = await executeInterAgentTool("close_agent", { target: "/self/worker" }, deps);
  assert.equal(closed.isError, true);
  assert.equal(closed.structuredContent.error.code, "close_failed");
  assert.match(closed.structuredContent.error.message, /unknown store error/);
});

test("close_agent archives descendants children-first and makes them unaddressable", async () => {
  const { deps, archived, store } = makeDeps();
  await executeInterAgentTool("spawn_agent", { task_name: "worker", message: "a" }, deps);
  // Spawn a grandchild whose caller path is the worker.
  const workerDeps = { ...deps, callerAgentPath: "/self/worker", callerThreadId: "thread-1" };
  await executeInterAgentTool("spawn_agent", { task_name: "helper", message: "b" }, workerDeps);
  const closed = await executeInterAgentTool("close_agent", { target: "/self/worker" }, deps);
  assert.equal(closed.isError, false);
  assert.equal(closed.structuredContent.previous_status, "running");
  // The client owns the tree, so it archives each thread itself.
  assert.deepEqual(archived, ["thread-2", "thread-1"]);
  assert.notEqual(store.getByPath("/self/worker").closedAt, null);
  assert.notEqual(store.getByPath("/self/worker/helper").closedAt, null);
  assert.equal(store.resolveTarget("/self/worker"), null);

  const followup = await executeInterAgentTool(
    "followup_task",
    { target: "/self/worker", content: [{ type: "text", text: "x" }] },
    deps,
  );
  assert.equal(followup.structuredContent.error.code, "target_not_found");

  const missing = await executeInterAgentTool("close_agent", { target: "/self/nobody" }, deps);
  assert.equal(missing.structuredContent.error.code, "target_not_found");
});

test("tool specs publish all five inter-agent tools with strict schemas", () => {
  assert.deepEqual(
    INTER_AGENT_TOOL_SPECS.map((spec) => spec.name),
    INTER_AGENT_TOOL_NAMES,
  );
  for (const spec of INTER_AGENT_TOOL_SPECS) {
    assert.equal(spec.inputSchema.type, "object");
    assert.equal(spec.inputSchema.additionalProperties, false);
  }
  const spawn = INTER_AGENT_TOOL_SPECS.find((spec) => spec.name === "spawn_agent");
  assert.deepEqual(spawn.inputSchema.required, ["task_name", "message"]);
  const followup = INTER_AGENT_TOOL_SPECS.find((spec) => spec.name === "followup_task");
  assert.deepEqual(followup.inputSchema.required, ["target", "content"]);
});

test("lifecycle status maps app-server states into agent statuses", () => {
  assert.equal(toolLifecycleStatus({ lifecycleStatus: { type: "active", activeFlags: [] } }), "running");
  assert.deepEqual(
    toolLifecycleStatus({ lifecycleStatus: { type: "final", result: { type: "completed", lastAgentMessage: "done" } } }),
    { completed: "done" },
  );
  assert.deepEqual(
    toolLifecycleStatus({ lifecycleStatus: { type: "systemError", message: "bad" } }),
    { errored: "bad" },
  );
  assert.equal(toolLifecycleStatus({ lifecycleStatus: { type: "notLoaded" } }), "shutdown");
});

test("lifecycle status reports shutdown for a missing thread", () => {
  assert.equal(toolLifecycleStatus(null), "shutdown");
  assert.equal(toolLifecycleStatus(undefined), "shutdown");
});

test("a reserved agent (no thread yet) is not addressable by followup_task or close_agent", async () => {
  const { deps, store } = makeDeps();
  const allocation = store.allocatePath({ parentPath: "/self", taskName: "pending" });
  assert.equal(allocation.ok, true);

  const followup = await executeInterAgentTool(
    "followup_task",
    { target: "/self/pending", content: [{ type: "text", text: "x" }] },
    deps,
  );
  assert.equal(followup.isError, true);
  assert.equal(followup.structuredContent.error.code, "target_not_found");

  const closed = await executeInterAgentTool("close_agent", { target: "/self/pending" }, deps);
  assert.equal(closed.isError, true);
  assert.equal(closed.structuredContent.error.code, "target_not_found");
});

test("relative task names resolve against the caller's path for target tools", async () => {
  const { deps, sent, store } = makeDeps();
  await executeInterAgentTool("spawn_agent", { task_name: "task_3", message: "a" }, deps);
  const record = store.getByPath("/self/task_3");
  assert.ok(record, "spawned agent should be stored");

  // A relative task name resolves to the caller's child path.
  const read = await executeInterAgentTool("read_agent", { target: "task_3" }, deps);
  assert.equal(read.isError, false);
  assert.equal(read.structuredContent.agent.agentName, "/self/task_3");

  const followup = await executeInterAgentTool(
    "followup_task",
    { target: "task_3", content: [{ type: "text", text: "again" }] },
    deps,
  );
  assert.equal(followup.isError, false);
  assert.equal(followup.structuredContent.target, "/self/task_3");
  assert.equal(sent.at(-1).threadId, record.threadId);

  // The absolute path and the thread id keep working and win over relative resolution.
  const byPath = await executeInterAgentTool("read_agent", { target: "/self/task_3" }, deps);
  assert.equal(byPath.isError, false);
  const byThread = await executeInterAgentTool("read_agent", { target: record.threadId }, deps);
  assert.equal(byThread.isError, false);
  assert.equal(byThread.structuredContent.agent.agentName, "/self/task_3");
});

test("a relative target from another tree is rejected", async () => {
  const { deps, store } = makeDeps();
  const other = store.allocatePath({ parentPath: "/other_project", taskName: "worker" });
  store.attachThread({ agentPath: other.agentPath, threadId: "thread-other", parentThreadId: "x" });

  const result = await executeInterAgentTool("read_agent", { target: "worker" }, deps);
  assert.equal(result.isError, true);
  assert.equal(result.structuredContent.error.code, "target_not_found");
});

test("followup_task reports a typed timeout and never retries the input", async () => {
  const { deps, store, sent } = makeDeps();
  await executeInterAgentTool("spawn_agent", { task_name: "worker", message: "a" }, deps);
  let calls = 0;
  const timedOutDeps = {
    ...deps,
    sendInput: async () => {
      calls += 1;
      const error = new Error("thread/input timed out after 45s; the request may still be processed. Check the result before retrying.");
      error.code = "timeout";
      error.timedOut = true;
      throw error;
    },
  };
  const result = await executeInterAgentTool(
    "followup_task",
    { target: "/self/worker", content: [{ type: "text", text: "again" }] },
    timedOutDeps,
  );
  assert.equal(result.isError, true);
  assert.equal(result.structuredContent.error.code, "timeout");
  assert.match(result.structuredContent.error.message, /Check the result before retrying/);
  // Exactly one attempt: a timeout must never duplicate the delivery.
  assert.equal(calls, 1);
  assert.ok(store.getByPath("/self/worker"));
});

test("spawn_agent reports a typed timeout when thread/start times out and releases the name", async () => {
  const { deps, store } = makeDeps({
    deps: {
      startThread: async () => {
        const error = new Error("thread/start timed out after 45s; the request may still be processed.");
        error.code = "timeout";
        throw error;
      },
    },
  });
  const result = await executeInterAgentTool("spawn_agent", { task_name: "worker", message: "a" }, deps);
  assert.equal(result.isError, true);
  assert.equal(result.structuredContent.error.code, "timeout");
  assert.equal(store.getByPath("/self/worker"), null);
});

test("list_agents and read_agent report a typed timeout when thread/list times out", async () => {
  const timeout = () => {
    const error = new Error("thread/list timed out after 45s; the request may still be processed.");
    error.code = "timeout";
    throw error;
  };
  const { deps } = makeDeps({ deps: { threads: async () => timeout() } });
  const listed = await executeInterAgentTool("list_agents", {}, deps);
  assert.equal(listed.isError, true);
  assert.equal(listed.structuredContent.error.code, "timeout");
  const { deps: deps2, store } = makeDeps();
  await executeInterAgentTool("spawn_agent", { task_name: "worker", message: "a" }, deps2);
  const read = await executeInterAgentTool(
    "read_agent",
    { target: "/self/worker" },
    { ...deps2, threads: async () => timeout() },
  );
  assert.equal(read.isError, true);
  assert.equal(read.structuredContent.error.code, "timeout");
  assert.ok(store.getByPath("/self/worker"));
});

test("close_agent reports a typed timeout when thread/archive times out and keeps the agent open", async () => {
  const { deps, store } = makeDeps();
  await executeInterAgentTool("spawn_agent", { task_name: "worker", message: "a" }, deps);
  const timedOutDeps = {
    ...deps,
    archiveThread: async () => {
      const error = new Error("thread/archive timed out after 45s; the request may still be processed.");
      error.code = "timeout";
      throw error;
    },
  };
  const closed = await executeInterAgentTool("close_agent", { target: "/self/worker" }, timedOutDeps);
  assert.equal(closed.isError, true);
  assert.equal(closed.structuredContent.error.code, "timeout");
  assert.equal(store.getByPath("/self/worker").closedAt, null);
});

test("spawn_agent inherits the caller's provider/model/effort/tier when unspecified", async () => {
  const { deps, started } = makeDeps({
    deps: {
      callerRuntime: {
        providerId: "native",
        model: "gpt-5",
        modelProvider: "openai",
        reasoningEffort: "high",
        serviceTier: "priority",
      },
    },
  });
  const result = await executeInterAgentTool(
    "spawn_agent",
    { task_name: "worker", message: "do it" },
    deps,
  );
  assert.equal(result.isError, false);
  assert.equal(started[0].model, "gpt-5");
  assert.equal(started[0].modelProvider, "openai");
  assert.equal(started[0].reasoningEffort, "high");
  assert.equal(started[0].serviceTier, "priority");
  assert.equal(started[0].threadProvider, undefined, "native stays on the native thread/start path");
  assert.equal(result.structuredContent.provider, "native");
  assert.equal(result.structuredContent.model, "gpt-5");
});

test("spawn_agent explicit model/effort/tier overrides the inherited runtime", async () => {
  const { deps, started } = makeDeps({
    deps: {
      callerRuntime: {
        providerId: "native",
        model: "gpt-5",
        modelProvider: "openai",
        reasoningEffort: "high",
        serviceTier: "priority",
      },
    },
  });
  const result = await executeInterAgentTool(
    "spawn_agent",
    { task_name: "worker", message: "do it", model: "gpt-6", reasoning_effort: "low" },
    deps,
  );
  assert.equal(result.isError, false);
  assert.equal(started[0].model, "gpt-6");
  assert.equal(started[0].reasoningEffort, "low");
  assert.equal(started[0].serviceTier, "priority", "unspecified fields still inherit");
});

test("spawn_agent provider picks an ACP provider and drops native-only model inheritance", async () => {
  const { deps, started } = makeDeps({
    deps: {
      callerRuntime: {
        providerId: "native",
        model: "gpt-5",
        modelProvider: "openai",
        reasoningEffort: "high",
        serviceTier: "priority",
      },
    },
  });
  const result = await executeInterAgentTool(
    "spawn_agent",
    { task_name: "worker", message: "do it", provider: "codex-acp" },
    deps,
  );
  assert.equal(result.isError, false);
  assert.equal(started[0].threadProvider, "codex-acp");
  assert.equal(started[0].model, undefined);
  assert.equal(started[0].modelProvider, "codex-acp");
  assert.equal(started[0].reasoningEffort, undefined);
  assert.equal(started[0].serviceTier, undefined);
  assert.equal(result.structuredContent.provider, "codex-acp");
});

test("spawn_agent inherits an ACP caller's provider and model", async () => {
  const { deps, started } = makeDeps({
    deps: {
      callerRuntime: {
        providerId: "codex-acp",
        model: "o3",
        modelProvider: "codex-acp",
        reasoningEffort: "medium",
        serviceTier: null,
      },
    },
  });
  const result = await executeInterAgentTool(
    "spawn_agent",
    { task_name: "worker", message: "do it" },
    deps,
  );
  assert.equal(result.isError, false);
  assert.equal(started[0].threadProvider, "codex-acp");
  assert.equal(started[0].model, "o3");
  assert.equal(started[0].modelProvider, "codex-acp");
  assert.equal(started[0].reasoningEffort, "medium");
  assert.equal(started[0].serviceTier, undefined);
});

test("spawn_agent rejects unknown or unavailable providers without reserving a path", async () => {
  const { deps, started, store } = makeDeps();
  const unknown = await executeInterAgentTool(
    "spawn_agent",
    { task_name: "worker", message: "do it", provider: "nope-acp" },
    deps,
  );
  assert.equal(unknown.isError, true);
  assert.equal(unknown.structuredContent.error.code, "unknown_provider");
  const unavailable = await executeInterAgentTool(
    "spawn_agent",
    { task_name: "worker", message: "do it", provider: "claude-acp" },
    deps,
  );
  assert.equal(unavailable.isError, true);
  assert.equal(unavailable.structuredContent.error.code, "provider_unavailable");
  assert.match(unavailable.structuredContent.error.message, /Claude adapter not installed/);
  assert.deepEqual(started, []);
  assert.equal(store.getByPath("/self/worker"), null);
});

test("list_agents and read_agent expose the thread's provider and model", async () => {
  const { deps, threads } = makeDeps();
  await executeInterAgentTool("spawn_agent", { task_name: "worker", message: "a" }, deps);
  const record = deps.store.getByPath("/self/worker");
  const thread = threads.find((item) => item.id === record.threadId);
  thread.threadProviderId = "codex-acp";
  thread.model = "o3";
  const listed = await executeInterAgentTool("list_agents", {}, deps);
  const entry = listed.structuredContent.agents.find((agent) => agent.agentName === "/self/worker");
  assert.equal(entry.provider, "codex-acp");
  assert.equal(entry.model, "o3");
  const read = await executeInterAgentTool("read_agent", { target: "/self/worker" }, deps);
  assert.equal(read.structuredContent.agent.provider, "codex-acp");
  assert.equal(read.structuredContent.agent.model, "o3");
});

test("followup_task maps an ACP timeout (acp_timeout) to the typed timeout code", async () => {
  const { deps, store } = makeDeps();
  await executeInterAgentTool("spawn_agent", { task_name: "worker", message: "a" }, deps);
  let calls = 0;
  const timedOutDeps = {
    ...deps,
    sendInput: async () => {
      calls += 1;
      const error = new Error("session/prompt timed out after 600s");
      error.code = "acp_timeout";
      error.timedOut = true;
      throw error;
    },
  };
  const result = await executeInterAgentTool(
    "followup_task",
    { target: "/self/worker", content: [{ type: "text", text: "again" }] },
    timedOutDeps,
  );
  assert.equal(result.isError, true);
  assert.equal(result.structuredContent.error.code, "timeout");
  assert.equal(calls, 1);
  assert.ok(store.getByPath("/self/worker"));
});
