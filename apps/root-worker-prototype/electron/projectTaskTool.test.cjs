const assert = require("node:assert/strict");
const test = require("node:test");

const { ProjectTaskStore } = require("./projectTaskStore.cjs");
const {
  PROJECT_TASK_TOOL_NAME,
  buildProjectTaskToolSpec,
  executeProjectTaskTool,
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

test("list returns the project snapshot without mutating", () => {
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
  assert.deepEqual(listed.tasks, before.tasks);
  assert.equal(listed.tasks[0].title, "Ship it");
  assert.equal(listed.tasks[0].needsDecision, true);
  assert.deepEqual(store.getSnapshot("/p"), before);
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

test("tool copy asks for an author on append_progress without claiming it is enforced", () => {
  const tool = buildProjectTaskToolSpec();
  assert.match(tool.description, /author/i);
  assert.match(tool.description, /append_progress/);
  assert.match(tool.description, /Unassigned/);
  const authorDescription = tool.inputSchema.properties.author.description;
  assert.match(authorDescription, /append_progress/);
  assert.match(authorDescription, /Unassigned/);
  // author is not a schema requirement; the copy must not pretend otherwise.
  assert.doesNotMatch(authorDescription, /\bRequired\b/);
  assert.deepEqual(tool.inputSchema.required, ["action"]);
});
