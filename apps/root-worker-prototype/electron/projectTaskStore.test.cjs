const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

const { ProjectTaskStore, normalizeProjectPath } = require("./projectTaskStore.cjs");

function makeStore(overrides = {}) {
  let counter = 0;
  let clock = 1000;
  const store = new ProjectTaskStore({
    filePath: ":memory:",
    generateId: () => `task-${++counter}`,
    now: () => ++clock,
    ...overrides,
  });
  return store;
}

test("create is idempotent per idempotency key", () => {
  const store = makeStore();
  const first = store.createTask({
    projectPath: "/proj/a",
    title: "First",
    description: "desc",
    idempotencyKey: "key-1",
  });
  const replay = store.createTask({
    projectPath: "/proj/a",
    title: "First",
    description: "desc",
    idempotencyKey: "key-1",
  });

  assert.equal(first.ok, true);
  assert.equal(replay.ok, true);
  assert.equal(replay.replayed, true);
  assert.equal(replay.task.id, first.task.id);
  // Replaying must not create a second row or bump the version again.
  assert.equal(store.getSnapshot("/proj/a").tasks.length, 1);
  assert.equal(replay.version, first.version);
  store.close();
});

test("different idempotency keys create distinct tasks", () => {
  const store = makeStore();
  store.createTask({ projectPath: "/p", title: "A", idempotencyKey: "k1" });
  store.createTask({ projectPath: "/p", title: "B", idempotencyKey: "k2" });
  assert.equal(store.getSnapshot("/p").tasks.length, 2);
  store.close();
});

test("a duplicate key rejected by the unique index replays instead of duplicating", () => {
  const store = makeStore();
  const first = store.createTask({
    projectPath: "/p",
    title: "A",
    idempotencyKey: "k1",
  });
  // Simulate a concurrent writer: the mapping exists but the fast pre-check
  // would have missed it, so the INSERT hits UNIQUE(project_path,
  // idempotency_key) and the catch-path replay must return the same task.
  const realPrepare = store.db.prepare.bind(store.db);
  let precheckServed = false;
  store.db.prepare = (sql) => {
    if (!precheckServed && sql.includes("FROM project_task_idempotency")) {
      precheckServed = true;
      // First idempotency lookup (the pre-check) misses; later ones hit.
      return { get: () => undefined, all: () => [], run: () => ({}) };
    }
    return realPrepare(sql);
  };

  const replay = store.createTask({
    projectPath: "/p",
    title: "A",
    idempotencyKey: "k1",
  });

  assert.equal(replay.ok, true);
  assert.equal(replay.replayed, true);
  assert.equal(replay.task.id, first.task.id);
  assert.equal(store.getSnapshot("/p").tasks.length, 1);
  store.close();
});

test("tasks are isolated per cwd and trailing separators normalize", () => {
  const store = makeStore();
  store.createTask({ projectPath: "/proj/a", title: "A", idempotencyKey: "k" });
  store.createTask({ projectPath: "/proj/b", title: "B", idempotencyKey: "k" });

  const a = store.getSnapshot("/proj/a");
  const b = store.getSnapshot("/proj/b");
  assert.equal(a.tasks.length, 1);
  assert.equal(a.tasks[0].title, "A");
  assert.equal(b.tasks.length, 1);
  assert.equal(b.tasks[0].title, "B");
  // Same idempotency key in a different project is a different task.
  assert.notEqual(a.tasks[0].id, b.tasks[0].id);

  // Trailing separator must not fork the project.
  const aWithSlash = store.getSnapshot("/proj/a/");
  assert.equal(aWithSlash.tasks.length, 1);
  assert.equal(aWithSlash.projectPath, normalizeProjectPath("/proj/a"));
  store.close();
});

test("status advances only forward and rejects illegal transitions without writing", () => {
  const store = makeStore();
  const created = store.createTask({
    projectPath: "/p",
    title: "T",
    idempotencyKey: "k",
  });
  const taskId = created.task.id;

  const toDoing = store.setStatus({ projectPath: "/p", taskId, status: "doing" });
  assert.equal(toDoing.ok, true);
  assert.equal(toDoing.task.status, "doing");

  // done -> doing is backwards and must be rejected.
  const toDone = store.setStatus({ projectPath: "/p", taskId, status: "done" });
  assert.equal(toDone.ok, true);
  const backwards = store.setStatus({
    projectPath: "/p",
    taskId,
    status: "doing",
  });
  assert.equal(backwards.ok, false);
  assert.equal(backwards.error.code, "invalidStatusTransition");

  // An unknown status is rejected and leaves the stored status intact.
  const before = store.getSnapshot("/p").version;
  const bogus = store.setStatus({
    projectPath: "/p",
    taskId,
    status: "archived",
  });
  assert.equal(bogus.ok, false);
  assert.equal(bogus.error.code, "invalidStatus");
  assert.equal(store.getTask("/p", taskId).status, "done");
  assert.equal(store.getSnapshot("/p").version, before);
  store.close();
});

test("re-asserting the current status is a no-op that does not bump the version", () => {
  const store = makeStore();
  const { task } = store.createTask({
    projectPath: "/p",
    title: "T",
    idempotencyKey: "k",
  });
  const before = store.getSnapshot("/p").version;

  // todo -> todo is an idempotent no-op, not an illegal transition.
  const same = store.setStatus({
    projectPath: "/p",
    taskId: task.id,
    status: "todo",
  });
  assert.equal(same.ok, true);
  assert.equal(same.unchanged, true);
  assert.equal(store.getSnapshot("/p").version, before);

  // Backwards movement is still rejected.
  store.setStatus({ projectPath: "/p", taskId: task.id, status: "done" });
  const backwards = store.setStatus({
    projectPath: "/p",
    taskId: task.id,
    status: "doing",
  });
  assert.equal(backwards.ok, false);
  assert.equal(backwards.error.code, "invalidStatusTransition");
  store.close();
});

test("progress is append-only, newest first, and bumps the version monotonically", () => {
  const store = makeStore();
  const { task } = store.createTask({
    projectPath: "/p",
    title: "T",
    idempotencyKey: "k",
  });
  const v1 = store.getSnapshot("/p").version;
  const first = store.appendProgress({
    projectPath: "/p",
    taskId: task.id,
    text: "step one",
    author: "agent",
  });
  const v2 = store.getSnapshot("/p").version;
  const second = store.appendProgress({
    projectPath: "/p",
    taskId: task.id,
    text: "step two",
  });
  const v3 = store.getSnapshot("/p").version;

  assert.equal(first.ok, true);
  assert.equal(second.ok, true);
  assert.ok(v2 > v1);
  assert.ok(v3 > v2);

  const progress = store.getTask("/p", task.id).progress;
  assert.equal(progress.length, 2);
  // Newest first.
  assert.equal(progress[0].text, "step two");
  assert.equal(progress[1].text, "step one");
  assert.equal(progress[1].author, "agent");
  // Sequence numbers are strictly increasing in insertion order.
  assert.ok(progress[0].seq > progress[1].seq);
  store.close();
});

test("decision overlay sets and clears without changing status", () => {
  const store = makeStore();
  const { task } = store.createTask({
    projectPath: "/p",
    title: "T",
    idempotencyKey: "k",
  });
  store.setStatus({ projectPath: "/p", taskId: task.id, status: "doing" });

  const requested = store.requestDecision({
    projectPath: "/p",
    taskId: task.id,
    prompt: "Which API shape?",
  });
  assert.equal(requested.ok, true);
  assert.equal(requested.task.needsDecision, true);
  assert.equal(requested.task.decisionPrompt, "Which API shape?");
  // A doing task can simultaneously need a decision.
  assert.equal(requested.task.status, "doing");

  const resolved = store.resolveDecision({ projectPath: "/p", taskId: task.id });
  assert.equal(resolved.ok, true);
  assert.equal(resolved.task.needsDecision, false);
  assert.equal(resolved.task.decisionPrompt, null);
  assert.equal(resolved.task.status, "doing");
  store.close();
});

test("failed writes leave tasks and progress unchanged", () => {
  const store = makeStore();
  const { task } = store.createTask({
    projectPath: "/p",
    title: "T",
    idempotencyKey: "k",
  });
  store.appendProgress({ projectPath: "/p", taskId: task.id, text: "keep me" });
  const before = store.getSnapshot("/p");

  // Missing task id, empty title, and empty progress all fail.
  assert.equal(
    store.setStatus({ projectPath: "/p", taskId: "nope", status: "doing" }).ok,
    false,
  );
  assert.equal(
    store.createTask({ projectPath: "/p", title: "   ", idempotencyKey: "k2" }).ok,
    false,
  );
  assert.equal(
    store.appendProgress({ projectPath: "/p", taskId: task.id, text: "" }).ok,
    false,
  );

  const after = store.getSnapshot("/p");
  assert.deepEqual(after, before);
  store.close();
});

test("snapshot version is 0 and status is uninitialized for an untouched project", () => {
  const store = makeStore();
  const snapshot = store.getSnapshot("/never");
  assert.equal(snapshot.ok, true);
  assert.equal(snapshot.version, 0);
  assert.equal(snapshot.tasks.length, 0);
  store.close();
});

test("store persists to a real file and survives reopen", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "project-tasks-db-"));
  const filePath = path.join(dir, "project-tasks.sqlite");
  const first = new ProjectTaskStore({ filePath });
  first.createTask({ projectPath: "/p", title: "Persisted", idempotencyKey: "k" });
  first.close();

  const reopened = new ProjectTaskStore({ filePath });
  const snapshot = reopened.getSnapshot("/p");
  assert.equal(snapshot.tasks.length, 1);
  assert.equal(snapshot.tasks[0].title, "Persisted");
  reopened.close();
  fs.rmSync(dir, { recursive: true, force: true });
});

test("invalid project paths are rejected", () => {
  const store = makeStore();
  assert.equal(store.getSnapshot("").ok, false);
  assert.equal(
    store.createTask({ projectPath: null, title: "x", idempotencyKey: "k" }).ok,
    false,
  );
  store.close();
});
