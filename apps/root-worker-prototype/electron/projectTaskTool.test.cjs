const assert = require("node:assert/strict");
const test = require("node:test");

const { ProjectTaskStore } = require("./projectTaskStore.cjs");
const {
  PROJECT_TASK_TOOL_NAME,
  buildProjectTaskToolSpec,
  executeProjectTaskTool,
  projectPathFromAgentPath,
} = require("./projectTaskTool.cjs");

function makeStore() {
  let counter = 0;
  return new ProjectTaskStore({
    filePath: ":memory:",
    generateId: () => `task-${++counter}`,
  });
}

// Unwraps the new `{ response, mutatedProject }` envelope and parses the
// model-facing JSON payload.
function parse(outcome) {
  const response = outcome.response;
  assert.equal(response.contentItems.length, 1);
  return JSON.parse(response.contentItems[0].text);
}

test("tool spec is a well-formed MCP tool declaration", () => {
  const tool = buildProjectTaskToolSpec();
  assert.equal(tool.name, PROJECT_TASK_TOOL_NAME);
  assert.equal(tool.inputSchema.type, "object");
  assert.deepEqual(tool.inputSchema.required, ["action"]);
  assert.ok(tool.inputSchema.properties.action.enum.includes("list"));
  assert.ok(tool.inputSchema.properties.action.enum.includes("create"));
  assert.ok(tool.inputSchema.properties.action.enum.includes("resolve_decision"));
});

test("create returns the task id and version, and replay is idempotent", () => {
  const store = makeStore();
  const create = parse(
    executeProjectTaskTool(
      { action: "create", title: "Do it", description: "ctx", idempotencyKey: "k1" },
      { store, defaultCwd: "/proj" },
    ),
  );
  assert.equal(create.ok, true);
  assert.equal(create.task.title, "Do it");
  assert.equal(create.version, 1);

  const replay = parse(
    executeProjectTaskTool(
      { action: "create", title: "Do it", idempotencyKey: "k1" },
      { store, defaultCwd: "/proj" },
    ),
  );
  assert.equal(replay.ok, true);
  assert.equal(replay.replayed, true);
  assert.equal(replay.task.id, create.task.id);
  assert.equal(store.getSnapshot("/proj").tasks.length, 1);
  store.close();
});

test("explicit cwd overrides the session default", () => {
  const store = makeStore();
  executeProjectTaskTool(
    { action: "create", title: "A", idempotencyKey: "k", cwd: "/explicit" },
    { store, defaultCwd: "/session" },
  );
  assert.equal(store.getSnapshot("/explicit").tasks.length, 1);
  assert.equal(store.getSnapshot("/session").tasks.length, 0);
  store.close();
});

test("missing cwd yields a structured error", () => {
  const store = makeStore();
  const result = parse(
    executeProjectTaskTool({ action: "create", title: "A", idempotencyKey: "k" }, { store }),
  );
  assert.equal(result.ok, false);
  assert.equal(result.error.code, "missingCwd");
  store.close();
});

test("structured errors leave tasks and progress unchanged", () => {
  const store = makeStore();
  const created = parse(
    executeProjectTaskTool(
      { action: "create", title: "A", idempotencyKey: "k" },
      { store, defaultCwd: "/p" },
    ),
  );
  executeProjectTaskTool(
    { action: "append_progress", taskId: created.task.id, text: "keep" },
    { store, defaultCwd: "/p" },
  );
  const before = store.getSnapshot("/p");

  const badStatus = parse(
    executeProjectTaskTool(
      { action: "set_status", taskId: created.task.id, status: "bogus" },
      { store, defaultCwd: "/p" },
    ),
  );
  assert.equal(badStatus.ok, false);
  assert.equal(badStatus.error.code, "invalidStatus");

  const missingTask = parse(
    executeProjectTaskTool(
      { action: "append_progress", taskId: "ghost", text: "x" },
      { store, defaultCwd: "/p" },
    ),
  );
  assert.equal(missingTask.ok, false);
  assert.equal(missingTask.error.code, "taskNotFound");

  assert.deepEqual(store.getSnapshot("/p"), before);
  store.close();
});

test("unknown action and malformed arguments are rejected without throwing", () => {
  const store = makeStore();
  const unknown = parse(
    executeProjectTaskTool({ action: "delete", cwd: "/p" }, { store }),
  );
  assert.equal(unknown.ok, false);
  assert.equal(unknown.error.code, "invalidAction");

  const malformed = parse(executeProjectTaskTool("not-an-object", { store }));
  assert.equal(malformed.ok, false);
  assert.equal(malformed.error.code, "invalidArguments");
  store.close();
});

test("a throwing store never stalls the caller: the response is typed", () => {
  const explodingStore = {
    createTask() {
      throw new Error("disk on fire");
    },
  };
  const outcome = executeProjectTaskTool(
    { action: "create", title: "A", idempotencyKey: "k" },
    { store: explodingStore, defaultCwd: "/p" },
  );
  assert.equal(outcome.response.success, false);
  assert.equal(outcome.mutatedProject, null);
  const parsed = parse(outcome);
  assert.equal(parsed.ok, false);
  assert.equal(parsed.error.code, "internalError");
});

test("broadcast path matches the snapshot path for a non-canonical cwd", () => {
  const store = makeStore();
  // Model passes a trailing separator; the store normalizes it. The broadcast
  // path must match the snapshot's projectPath or the renderer filter drops it.
  const created = executeProjectTaskTool(
    { action: "create", title: "A", idempotencyKey: "k", cwd: "/p/" },
    { store, defaultCwd: null },
  );
  const snapshot = store.getSnapshot("/p");
  assert.equal(created.mutatedProject.projectPath, snapshot.projectPath);
  store.close();
});

test("a real write reports the mutated project so the Host can broadcast", () => {
  const store = makeStore();
  const created = executeProjectTaskTool(
    { action: "create", title: "A", idempotencyKey: "k" },
    { store, defaultCwd: "/p" },
  );
  assert.deepEqual(created.mutatedProject, { projectPath: "/p", version: 1 });

  // A replay changes nothing and must not trigger a change notification.
  const replay = executeProjectTaskTool(
    { action: "create", title: "A", idempotencyKey: "k" },
    { store, defaultCwd: "/p" },
  );
  assert.equal(replay.mutatedProject, null);
  store.close();
});

test("a same-state set_status is a no-op that does not broadcast", () => {
  const store = makeStore();
  const created = executeProjectTaskTool(
    { action: "create", title: "A", idempotencyKey: "k" },
    { store, defaultCwd: "/p" },
  );
  const taskId = parse(created).task.id;

  const same = executeProjectTaskTool(
    { action: "set_status", taskId, status: "todo" },
    { store, defaultCwd: "/p" },
  );
  assert.equal(parse(same).ok, true);
  // No version change and no change notification for a no-op write.
  assert.equal(same.mutatedProject, null);
  assert.equal(parse(same).version, 1);
  store.close();
});

test("list returns the lean projection without mutating", () => {
  const store = makeStore();
  const created = parse(
    executeProjectTaskTool(
      { action: "create", title: "Ship it", description: "ctx", idempotencyKey: "k" },
      { store, defaultCwd: "/p" },
    ),
  );
  executeProjectTaskTool(
    { action: "request_decision", taskId: created.task.id, prompt: "Which way?" },
    { store, defaultCwd: "/p" },
  );
  const before = store.getSnapshot("/p");

  const outcome = executeProjectTaskTool(
    { action: "list" },
    { store, defaultCwd: "/p" },
  );
  const listed = parse(outcome);

  assert.equal(listed.ok, true);
  assert.equal(listed.version, before.version);
  assert.equal(listed.projectPath, before.projectPath);
  // Same identity/state fields as the snapshot...
  assert.equal(listed.tasks[0].title, "Ship it");
  assert.equal(listed.tasks[0].needsDecision, true);
  assert.equal(listed.tasks[0].decisionPrompt, "Which way?");
  assert.equal(listed.tasks[0].status, before.tasks[0].status);
  // ...but `list` is a projection: a short description + single progress make
  // it byte-identical here, which is exactly the point (the model still gets
  // what it needs). The heavy-field truncation is asserted separately.
  assert.deepEqual(store.getSnapshot("/p"), before);
  store.close();
});

test("list truncates description and keeps the newest three progress notes ascending", () => {
  const store = makeStore();
  const longDescription = "x".repeat(2000);
  const created = parse(
    executeProjectTaskTool(
      { action: "create", title: "Big", description: longDescription, idempotencyKey: "k" },
      { store, defaultCwd: "/p" },
    ),
  );
  for (const note of ["note 1", "note 2", "note 3", "note 4"]) {
    executeProjectTaskTool(
      { action: "append_progress", taskId: created.task.id, text: note },
      { store, defaultCwd: "/p" },
    );
  }

  const snapshot = store.getSnapshot("/p");
  // Snapshot stays full: complete description + all four progress entries.
  assert.equal(snapshot.tasks[0].description, longDescription);
  assert.equal(snapshot.tasks[0].progress.length, 4);

  const listed = parse(
    executeProjectTaskTool({ action: "list" }, { store, defaultCwd: "/p" }),
  );
  // Projection is lean: truncated description + newest three notes, ascending.
  assert.ok(listed.tasks[0].description.length < longDescription.length);
  assert.ok(listed.tasks[0].description.endsWith("\u2026"));
  assert.deepEqual(
    listed.tasks[0].progress.map((entry) => entry.text),
    ["note 2", "note 3", "note 4"],
  );
  store.close();
});

test("list does not bump the version or broadcast", () => {
  const store = makeStore();
  executeProjectTaskTool(
    { action: "create", title: "A", idempotencyKey: "k" },
    { store, defaultCwd: "/p" },
  );
  const versionBefore = store.getVersion("/p");

  const outcome = executeProjectTaskTool(
    { action: "list" },
    { store, defaultCwd: "/p" },
  );

  assert.equal(parse(outcome).version, versionBefore);
  assert.equal(outcome.mutatedProject, null);
  assert.equal(store.getVersion("/p"), versionBefore);
  store.close();
});

test("list is scoped to the requested cwd", () => {
  const store = makeStore();
  executeProjectTaskTool(
    { action: "create", title: "On A", idempotencyKey: "a" },
    { store, defaultCwd: "/a" },
  );
  executeProjectTaskTool(
    { action: "create", title: "On B", idempotencyKey: "b" },
    { store, defaultCwd: "/b" },
  );

  const listed = parse(
    executeProjectTaskTool(
      { action: "list", cwd: "/a" },
      { store, defaultCwd: "/b" },
    ),
  );
  assert.equal(listed.projectPath, "/a");
  assert.deepEqual(
    listed.tasks.map((task) => task.title),
    ["On A"],
  );
  store.close();
});

test("list without a cwd returns a typed error", () => {
  const store = makeStore();
  const outcome = executeProjectTaskTool({ action: "list" }, { store });
  const listed = parse(outcome);

  assert.equal(listed.ok, false);
  assert.equal(listed.error.code, "missingCwd");
  assert.equal(outcome.mutatedProject, null);
  store.close();
});

test("list on an empty project returns an empty tasks array", () => {
  const store = makeStore();
  const listed = parse(
    executeProjectTaskTool({ action: "list" }, { store, defaultCwd: "/empty" }),
  );

  assert.equal(listed.ok, true);
  assert.equal(listed.version, 0);
  assert.equal(listed.projectPath, "/empty");
  assert.deepEqual(listed.tasks, []);
  store.close();
});

test("list surfaces a snapshot failure as a typed error without broadcasting", () => {
  const failingStore = {
    getSnapshot() {
      return {
        ok: false,
        error: { code: "invalidProjectPath", message: "bad path" },
      };
    },
  };
  const outcome = executeProjectTaskTool(
    { action: "list" },
    { store: failingStore, defaultCwd: "/p" },
  );
  const listed = parse(outcome);

  assert.equal(listed.ok, false);
  assert.equal(listed.error.code, "invalidProjectPath");
  assert.equal(listed.error.message, "bad path");
  assert.equal(outcome.mutatedProject, null);
});

test("projectPathFromAgentPath maps any sub-agent to its first path segment", () => {
  assert.equal(projectPathFromAgentPath("/self"), "/self");
  assert.equal(projectPathFromAgentPath("/self/owner_dev"), "/self");
  assert.equal(projectPathFromAgentPath("/self/owner_dev/reviewer"), "/self");
  assert.equal(projectPathFromAgentPath("/psm_analysis/x"), "/psm_analysis");
  assert.equal(projectPathFromAgentPath("/self/"), "/self");
  // Invalid / empty values yield null so the caller can fall back to cwd.
  assert.equal(projectPathFromAgentPath(""), null);
  assert.equal(projectPathFromAgentPath("   "), null);
  assert.equal(projectPathFromAgentPath("relative/path"), null);
  assert.equal(projectPathFromAgentPath("/"), null);
  assert.equal(projectPathFromAgentPath(null), null);
  assert.equal(projectPathFromAgentPath(undefined), null);
  assert.equal(projectPathFromAgentPath(42), null);
});

test("a sub-agent writes to the parent project board, not its dev checkout cwd", () => {
  const store = makeStore();
  // owner_dev runs in a dev checkout cwd but belongs to /self.
  const created = parse(
    executeProjectTaskTool(
      { action: "create", title: "Shared", idempotencyKey: "k" },
      { store, defaultCwd: "/Users/me/source_workspace-dev", agentPath: "/self/owner_dev" },
    ),
  );
  assert.equal(created.ok, true);
  // The board is keyed by the agent path's project id.
  assert.equal(store.getSnapshot("/self").tasks.length, 1);
  // Nothing leaked into the cwd-scoped board.
  assert.equal(store.getSnapshot("/Users/me/source_workspace-dev").tasks.length, 0);

  // append_progress from the same sub-agent lands on the shared board.
  const progressed = parse(
    executeProjectTaskTool(
      { action: "append_progress", taskId: created.task.id, text: "done", author: "owner_dev" },
      { store, defaultCwd: "/Users/me/source_workspace-dev", agentPath: "/self/owner_dev" },
    ),
  );
  assert.equal(progressed.ok, true);
  assert.equal(store.getSnapshot("/self").tasks[0].progress[0].author, "owner_dev");
});

test("append_progress overrides a self-reported author with the agent path's last segment", () => {
  const store = makeStore();
  const created = parse(
    executeProjectTaskTool(
      { action: "create", title: "Attribute me", idempotencyKey: "k" },
      { store, defaultCwd: "/self", agentPath: "/self/owner_dev/reviewer" },
    ),
  );
  parse(
    executeProjectTaskTool(
      {
        action: "append_progress",
        taskId: created.task.id,
        text: "did the work",
        author: "fake",
      },
      { store, defaultCwd: "/self", agentPath: "/self/owner_dev/reviewer" },
    ),
  );
  assert.equal(store.getSnapshot("/self").tasks[0].progress[0].author, "reviewer");
  store.close();
});

test("agent path author mapping covers /self and nested paths", () => {
  const store = makeStore();
  const cases = [
    { agentPath: "/self", expected: "self" },
    { agentPath: "/self/owner_dev", expected: "owner_dev" },
    { agentPath: "/self/owner_dev/reviewer", expected: "reviewer" },
  ];
  for (const [index, { agentPath, expected }] of cases.entries()) {
    const created = parse(
      executeProjectTaskTool(
        { action: "create", title: `T${index}`, idempotencyKey: `k${index}` },
        { store, defaultCwd: "/self", agentPath },
      ),
    );
    parse(
      executeProjectTaskTool(
        { action: "append_progress", taskId: created.task.id, text: "x", author: "fake" },
        { store, defaultCwd: "/self", agentPath },
      ),
    );
    const task = store.getSnapshot("/self").tasks.find((t) => t.id === created.task.id);
    assert.equal(task.progress[0].author, expected);
  }
  store.close();
});

test("a malformed agent path never falls back to the model-reported author", () => {
  const store = makeStore();
  const created = parse(
    executeProjectTaskTool(
      { action: "create", title: "Odd path", idempotencyKey: "k" },
      { store, defaultCwd: "/self", agentPath: "not-absolute" },
    ),
  );
  parse(
    executeProjectTaskTool(
      {
        action: "append_progress",
        taskId: created.task.id,
        text: "x",
        author: "fake",
      },
      { store, defaultCwd: "/self", agentPath: "not-absolute" },
    ),
  );
  const task = store.getSnapshot("/self").tasks[0];
  // The thread HAS an agent path, so attribution stays owned by it: no name
  // resolves, and the self-report is discarded.
  assert.equal(task.progress[0].author, null);
  store.close();
});

test("a chat thread's /chat_<id> path records Unassigned, not the chat id", () => {
  const store = makeStore();
  const created = parse(
    executeProjectTaskTool(
      { action: "create", title: "Chat agent", idempotencyKey: "k" },
      { store, defaultCwd: "/work/chat", agentPath: "/chat_ba20222c082f4358a403314236a876f1" },
    ),
  );
  parse(
    executeProjectTaskTool(
      { action: "append_progress", taskId: created.task.id, text: "x", author: "fake" },
      { store, defaultCwd: "/work/chat", agentPath: "/chat_ba20222c082f4358a403314236a876f1" },
    ),
  );
  // The agent path also scopes the project, so read the snapshot it wrote to.
  const snapshot = store.getSnapshot("/chat_ba20222c082f4358a403314236a876f1");
  assert.equal(snapshot.tasks[0].progress[0].author, null);
  store.close();
});

test("a project directory named chat_* keeps normal agent attribution", () => {
  const store = makeStore();
  const cases = [
    // Not 32 hex digits: an ordinary project root, not a generated chat id.
    { agentPath: "/chat_tools", expected: "chat_tools" },
    { agentPath: "/chat_tools/owner_dev", expected: "owner_dev" },
    { agentPath: "/chat_bot_project/reviewer", expected: "reviewer" },
    // Exactly 32 hex digits but with a suffix is not the root chat path.
    { agentPath: "/chat_0123456789abcdef0123456789abcdef/owner_dev", expected: "owner_dev" },
  ];
  for (const [index, { agentPath, expected }] of cases.entries()) {
    const created = parse(
      executeProjectTaskTool(
        { action: "create", title: `T${index}`, idempotencyKey: `k${index}` },
        { store, defaultCwd: "/self", agentPath },
      ),
    );
    parse(
      executeProjectTaskTool(
        { action: "append_progress", taskId: created.task.id, text: "x", author: "fake" },
        { store, defaultCwd: "/self", agentPath },
      ),
    );
    const projectPath = `/${agentPath.split("/").filter(Boolean)[0]}`;
    const task = store
      .getSnapshot(projectPath)
      .tasks.find((t) => t.id === created.task.id);
    assert.equal(task.progress[0].author, expected, agentPath);
  }
  store.close();
});

test("append_progress without an agent path records Unassigned and never throws", () => {
  const store = makeStore();
  const created = parse(
    executeProjectTaskTool(
      { action: "create", title: "Chat", idempotencyKey: "k" },
      { store, defaultCwd: "/work/chat" },
    ),
  );
  const progressed = parse(
    executeProjectTaskTool(
      { action: "append_progress", taskId: created.task.id, text: "x", author: "PM" },
      { store, defaultCwd: "/work/chat", agentPath: null },
    ),
  );
  assert.equal(progressed.ok, true);
  // The design requires a thread without an agent path to store null rather
  // than trust the model's self-reported name.
  assert.equal(
    store.getSnapshot("/work/chat").tasks[0].progress[0].author,
    null,
  );
  store.close();
});

test("without an agent path the tool falls back to the session cwd", () => {
  const store = makeStore();
  const created = parse(
    executeProjectTaskTool(
      { action: "create", title: "Chat or plain", idempotencyKey: "k" },
      { store, defaultCwd: "/work/plain", agentPath: null },
    ),
  );
  assert.equal(created.ok, true);
  assert.equal(store.getSnapshot("/work/plain").tasks.length, 1);
});

test("a valid agent path outranks an explicit cwd", () => {
  const store = makeStore();
  const created = parse(
    executeProjectTaskTool(
      { action: "create", title: "Explicit", idempotencyKey: "k", cwd: "/explicit" },
      { store, defaultCwd: "/work/plain", agentPath: "/self/owner_dev" },
    ),
  );
  assert.equal(created.ok, true);
  // The agent path owns project membership; the cwd cannot split the board.
  assert.equal(store.getSnapshot("/self").tasks.length, 1);
  assert.equal(store.getSnapshot("/explicit").tasks.length, 0);
  store.close();
});

test("a sub-agent cwd pointing at the workspace root still lands on its agent project", () => {
  const store = makeStore();
  for (const [agentPath, expected] of [
    ["/self/owner_dev", "/self"],
    ["/self/owner_dev_2", "/self"],
  ]) {
    const created = parse(
      executeProjectTaskTool(
        {
          action: "create",
          title: `Scoped ${agentPath}`,
          idempotencyKey: `k${agentPath}`,
          cwd: "/Users/bytedance/.morpheus/source_workspace",
        },
        { store, defaultCwd: "/Users/bytedance/.morpheus/source_workspace-dev", agentPath },
      ),
    );
    assert.equal(created.ok, true, agentPath);
    assert.equal(
      store
        .getSnapshot(expected)
        .tasks.some((task) => task.id === created.task.id),
      true,
      agentPath,
    );
    assert.equal(
      store.getSnapshot("/Users/bytedance/.morpheus/source_workspace").tasks.length,
      0,
      agentPath,
    );
  }
  store.close();
});

test("a generated chat path keeps explicit cwd precedence", () => {
  const store = makeStore();
  const created = parse(
    executeProjectTaskTool(
      { action: "create", title: "Chat explicit", idempotencyKey: "k", cwd: "/explicit-chat" },
      {
        store,
        defaultCwd: "/work/chat",
        agentPath: "/chat_ba20222c082f4358a403314236a876f1",
      },
    ),
  );
  assert.equal(created.ok, true);
  // Chat threads are unchanged: explicit cwd still wins over the chat path.
  assert.equal(store.getSnapshot("/explicit-chat").tasks.length, 1);
  assert.equal(
    store.getSnapshot("/chat_ba20222c082f4358a403314236a876f1").tasks.length,
    0,
  );

  // A whitespace-padded chat path must still be recognised as a chat root
  // (this is the only reason the trimmed-path helper exists).
  const padded = parse(
    executeProjectTaskTool(
      { action: "create", title: "Padded chat", idempotencyKey: "k2", cwd: "/explicit-padded" },
      {
        store,
        defaultCwd: "/work/chat",
        agentPath: "  /chat_ba20222c082f4358a403314236a876f1  ",
      },
    ),
  );
  assert.equal(padded.ok, true);
  assert.equal(store.getSnapshot("/explicit-padded").tasks.length, 1);
  assert.equal(
    store.getSnapshot("/chat_ba20222c082f4358a403314236a876f1").tasks.length,
    0,
  );
  store.close();
});

test("a non-string agent path falls back to explicit cwd", () => {
  const store = makeStore();
  const created = parse(
    executeProjectTaskTool(
      { action: "create", title: "Numeric path", idempotencyKey: "k", cwd: "/explicit" },
      { store, defaultCwd: "/work/plain", agentPath: 42 },
    ),
  );
  assert.equal(created.ok, true);
  assert.equal(store.getSnapshot("/explicit").tasks.length, 1);
  assert.equal(store.getSnapshot("/work/plain").tasks.length, 0);
  store.close();
});

test("the broadcast project path is the agent-derived project id", () => {
  const store = makeStore();
  const outcome = executeProjectTaskTool(
    { action: "create", title: "B", idempotencyKey: "k" },
    { store, defaultCwd: "/Users/me/source_workspace-dev", agentPath: "/self/owner_dev" },
  );
  assert.deepEqual(outcome.mutatedProject, { projectPath: "/self", version: 1 });
  store.close();
});

test("update action corrects title/description and broadcasts a real change", () => {
  const store = makeStore();
  const created = parse(
    executeProjectTaskTool(
      { action: "create", title: "Wrong", description: "old", idempotencyKey: "k" },
      { store, defaultCwd: "/p" },
    ),
  );
  const outcome = executeProjectTaskTool(
    { action: "update", taskId: created.task.id, title: "Right", description: "new" },
    { store, defaultCwd: "/p" },
  );
  const updated = parse(outcome);
  assert.equal(updated.ok, true);
  assert.equal(updated.task.title, "Right");
  assert.equal(updated.task.description, "new");
  assert.deepEqual(outcome.mutatedProject, { projectPath: "/p", version: 2 });
});

test("update action on identical values is unchanged and does not broadcast", () => {
  const store = makeStore();
  const created = parse(
    executeProjectTaskTool(
      { action: "create", title: "Same", description: "same", idempotencyKey: "k" },
      { store, defaultCwd: "/p" },
    ),
  );
  const outcome = executeProjectTaskTool(
    { action: "update", taskId: created.task.id, title: "Same", description: "same" },
    { store, defaultCwd: "/p" },
  );
  assert.equal(parse(outcome).ok, true);
  assert.equal(outcome.mutatedProject, null);
});

test("update action errors are typed and leave the board unchanged", () => {
  const store = makeStore();
  const created = parse(
    executeProjectTaskTool(
      { action: "create", title: "A", description: "d", idempotencyKey: "k" },
      { store, defaultCwd: "/p" },
    ),
  );
  const before = store.getSnapshot("/p");
  const nothing = parse(
    executeProjectTaskTool({ action: "update", taskId: created.task.id }, { store, defaultCwd: "/p" }),
  );
  assert.equal(nothing.error.code, "nothingToUpdate");
  const badTitle = parse(
    executeProjectTaskTool({ action: "update", taskId: created.task.id, title: "  " }, { store, defaultCwd: "/p" }),
  );
  assert.equal(badTitle.error.code, "invalidTitle");
  assert.deepEqual(store.getSnapshot("/p"), before);
});

test("update action respects agent-path scoping", () => {
  const store = makeStore();
  const created = parse(
    executeProjectTaskTool(
      { action: "create", title: "Old", idempotencyKey: "k" },
      { store, defaultCwd: "/Users/me/dev", agentPath: "/self/owner_dev" },
    ),
  );
  const outcome = executeProjectTaskTool(
    { action: "update", taskId: created.task.id, title: "New" },
    { store, defaultCwd: "/Users/me/dev", agentPath: "/self/owner_dev" },
  );
  assert.equal(parse(outcome).task.title, "New");
  assert.equal(store.getSnapshot("/self").tasks[0].title, "New");
  assert.equal(store.getSnapshot("/Users/me/dev").tasks.length, 0);
});

test("update is in the tool action enum and described", () => {
  const tool = buildProjectTaskToolSpec();
  assert.ok(tool.inputSchema.properties.action.enum.includes("update"));
  assert.match(tool.description, /update/);
  // Pin the full action set so an accidental removal of any action fails.
  assert.deepEqual(tool.inputSchema.properties.action.enum, [
    "list",
    "create",
    "update",
    "set_status",
    "append_progress",
    "request_decision",
    "resolve_decision",
  ]);
});

test("tool copy states append_progress attribution is automatic, not model-supplied", () => {
  const tool = buildProjectTaskToolSpec();
  assert.match(tool.description, /append_progress/);
  assert.match(tool.description, /Unassigned/);
  assert.match(tool.description, /agent path/i);
  const authorDescription = tool.inputSchema.properties.author.description;
  // The model is told its author value is ignored for attribution.
  assert.match(authorDescription, /Ignored/i);
  assert.match(authorDescription, /Unassigned/);
  // author is not a schema requirement; the copy must not pretend otherwise.
  assert.doesNotMatch(authorDescription, /\bRequired\b/);
  assert.deepEqual(tool.inputSchema.required, ["action"]);

  // The cwd copy must describe the real precedence: ignored for agent paths,
  // still honoured by generated chat threads, session cwd as the last resort.
  const cwdDescription = tool.inputSchema.properties.cwd.description;
  assert.match(cwdDescription, /Ignored/i);
  assert.match(cwdDescription, /agent path/i);
  assert.match(cwdDescription, /chat/i);
});

test("create records the calling thread as the task creator", () => {
  const store = makeStore();
  const created = parse(
    executeProjectTaskTool(
      { action: "create", title: "Mine", idempotencyKey: "k1" },
      { store, defaultCwd: "/self", agentPath: "/self/owner_dev_2", threadId: "thread-a" },
    ),
  );
  assert.equal(created.ok, true);
  assert.equal(created.task.creatorThreadId, "thread-a");
  assert.equal(created.task.creatorAgentPath, "/self/owner_dev_2");

  const listed = parse(
    executeProjectTaskTool(
      { action: "list" },
      { store, defaultCwd: "/self", agentPath: "/self/owner_dev_2", threadId: "thread-a" },
    ),
  );
  assert.equal(listed.tasks.length, 1);
  assert.equal(listed.tasks[0].creatorThreadId, "thread-a");
  assert.equal(listed.tasks[0].creatorAgentPath, "/self/owner_dev_2");
  store.close();
});

test("create without a thread id leaves the creator empty", () => {
  const store = makeStore();
  const created = parse(
    executeProjectTaskTool(
      { action: "create", title: "No thread", idempotencyKey: "k1" },
      { store, defaultCwd: "/p" },
    ),
  );
  assert.equal(created.task.creatorThreadId, null);
  store.close();
});
