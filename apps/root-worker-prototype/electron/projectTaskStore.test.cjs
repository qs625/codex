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

test("self workspace tasks migrate to /self once, keeping ids and version", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "project-task-migrate-"));
  const filePath = path.join(dir, "tasks.sqlite");
  const selfWorkspace = "/Users/me/.morpheus/source_workspace";
  try {
    let store = new ProjectTaskStore({ filePath, generateId: () => "task-1" });
    // Seed a task under the OLD cwd identity, then close before migrating.
    const seeded = store.createTask({
      projectPath: selfWorkspace,
      title: "Old board task",
      idempotencyKey: "k1",
    });
    assert.equal(seeded.ok, true);
    const oldVersion = store.getVersion(selfWorkspace);
    store.close();

    // First open runs the migration.
    store = new ProjectTaskStore({ filePath });
    const migrated = store.migrateSelfProjectPath(selfWorkspace);
    assert.deepEqual(migrated, { ok: true, migrated: 1 });
    const snapshot = store.getSnapshot("/self");
    assert.equal(snapshot.tasks.length, 1);
    assert.equal(snapshot.tasks[0].id, "task-1");
    // Version is carried over, not bumped.
    assert.equal(snapshot.version, oldVersion);
    // The old cwd board is now empty.
    assert.equal(store.getSnapshot(selfWorkspace).tasks.length, 0);

    // Re-running is idempotent: nothing left to move, no throw.
    assert.deepEqual(store.migrateSelfProjectPath(selfWorkspace), { ok: true, migrated: 0 });
    assert.equal(store.getSnapshot("/self").tasks.length, 1);

    // A fresh open must also be a no-op (migration already applied).
    store.close();
    store = new ProjectTaskStore({ filePath });
    assert.deepEqual(store.migrateSelfProjectPath(selfWorkspace), { ok: true, migrated: 0 });
    assert.equal(store.getSnapshot("/self").tasks.length, 1);
    store.close();
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("self migration keeps the higher version when /self already exists", () => {
  const store = makeStore();
  const selfWorkspace = "/Users/me/.morpheus/source_workspace";
  // /self already has two mutations (version 2)...
  store.createTask({ projectPath: "/self", title: "Existing", idempotencyKey: "a" });
  store.createTask({ projectPath: "/self", title: "Existing 2", idempotencyKey: "b" });
  // ...while the old cwd board has one (version 1).
  store.createTask({ projectPath: selfWorkspace, title: "Old", idempotencyKey: "c" });
  assert.equal(store.getVersion("/self"), 2);
  assert.equal(store.getVersion(selfWorkspace), 1);

  store.migrateSelfProjectPath(selfWorkspace);
  assert.equal(store.getSnapshot("/self").tasks.length, 3);
  // Never rolls the target version backwards.
  assert.equal(store.getVersion("/self"), 2);
  assert.equal(store.getVersion(selfWorkspace), 0);
});

test("self migration skips cleanly when there is no self workspace", () => {
  const store = makeStore();
  assert.deepEqual(store.migrateSelfProjectPath(null), { ok: true, migrated: 0 });
  assert.deepEqual(store.migrateSelfProjectPath(""), { ok: true, migrated: 0 });
  assert.deepEqual(store.migrateSelfProjectPath("/self"), { ok: true, migrated: 0 });
});

test("updateTask changes only the title and bumps the version once", () => {
  const store = makeStore();
  const created = store.createTask({ projectPath: "/p", title: "Old", description: "keep", idempotencyKey: "k" });
  const before = store.getSnapshot("/p");
  const updated = store.updateTask({ projectPath: "/p", taskId: created.task.id, title: "New" });
  assert.equal(updated.ok, true);
  assert.equal(updated.task.title, "New");
  assert.equal(updated.task.description, "keep");
  assert.equal(updated.task.status, "todo");
  assert.equal(updated.version, before.version + 1);
});

test("updateTask can change only the description and can clear it with an empty string", () => {
  const store = makeStore();
  const created = store.createTask({ projectPath: "/p", title: "T", description: "old desc", idempotencyKey: "k" });
  const changed = store.updateTask({ projectPath: "/p", taskId: created.task.id, description: "new desc" });
  assert.equal(changed.task.title, "T");
  assert.equal(changed.task.description, "new desc");
  const cleared = store.updateTask({ projectPath: "/p", taskId: created.task.id, description: "" });
  assert.equal(cleared.task.description, "");
  // A whitespace-only description also clears it (boundedText trims).
  const reset = store.updateTask({ projectPath: "/p", taskId: created.task.id, description: "back" });
  assert.equal(reset.task.description, "back");
  const blanked = store.updateTask({ projectPath: "/p", taskId: created.task.id, description: "   " });
  assert.equal(blanked.task.description, "");
});

test("updateTask changing both fields bumps the version only once", () => {
  const store = makeStore();
  const created = store.createTask({ projectPath: "/p", title: "A", description: "a", idempotencyKey: "k" });
  const v = store.getVersion("/p");
  const updated = store.updateTask({ projectPath: "/p", taskId: created.task.id, title: "B", description: "b" });
  assert.equal(updated.task.title, "B");
  assert.equal(updated.task.description, "b");
  assert.equal(updated.version, v + 1);
});

test("updateTask with nothing to change is a typed error and leaves the store untouched", () => {
  const store = makeStore();
  const created = store.createTask({ projectPath: "/p", title: "A", idempotencyKey: "k" });
  const before = store.getSnapshot("/p");
  const result = store.updateTask({ projectPath: "/p", taskId: created.task.id });
  assert.equal(result.ok, false);
  assert.equal(result.error.code, "nothingToUpdate");
  assert.deepEqual(store.getSnapshot("/p"), before);
});

test("updateTask rejects an empty or whitespace title without touching the task", () => {
  const store = makeStore();
  const created = store.createTask({ projectPath: "/p", title: "A", idempotencyKey: "k" });
  const before = store.getSnapshot("/p");
  for (const title of ["", "   "]) {
    const result = store.updateTask({ projectPath: "/p", taskId: created.task.id, title });
    assert.equal(result.error.code, "invalidTitle");
  }
  assert.deepEqual(store.getSnapshot("/p"), before);
});

test("updateTask with identical values is unchanged and does not bump", () => {
  const store = makeStore();
  const created = store.createTask({ projectPath: "/p", title: "A", description: "d", idempotencyKey: "k" });
  const v = store.getVersion("/p");
  const result = store.updateTask({ projectPath: "/p", taskId: created.task.id, title: "A", description: "d" });
  assert.equal(result.ok, true);
  assert.equal(result.unchanged, true);
  assert.equal(result.version, v);
  assert.equal(store.getVersion("/p"), v);
});

test("updateTask on a missing task returns taskNotFound", () => {
  const store = makeStore();
  const result = store.updateTask({ projectPath: "/p", taskId: "ghost", title: "X" });
  assert.equal(result.error.code, "taskNotFound");
});

test("status, progress and decision writes report taskNotFound when the row vanishes mid-write", () => {
  const cases = [
    {
      run: (store, taskId) => store.setStatus({ projectPath: "/p", taskId, status: "doing" }),
      marker: "SET status = ?",
    },
    {
      run: (store, taskId) => store.appendProgress({ projectPath: "/p", taskId, text: "note" }),
      marker: "SET updated_at = ? WHERE id = ?",
    },
    {
      run: (store, taskId) => store.requestDecision({ projectPath: "/p", taskId, prompt: "pick" }),
      marker: "SET needs_decision = ?",
    },
  ];
  for (const { run, marker } of cases) {
    const store = makeStore();
    const created = store.createTask({ projectPath: "/p", title: "A", idempotencyKey: "k" });
    const versionBefore = store.getVersion("/p");
    const realPrepare = store.db.prepare.bind(store.db);
    let intercepted = false;
    store.db.prepare = (sql) => {
      const statement = realPrepare(sql);
      if (!intercepted && sql.includes(marker)) {
        intercepted = true;
        return { ...statement, run: () => ({ changes: 0 }) };
      }
      return statement;
    };
    const result = run(store, created.task.id);
    assert.equal(intercepted, true, marker);
    assert.equal(result.ok, false, marker);
    assert.equal(result.error.code, "taskNotFound", marker);
    assert.equal(store.getVersion("/p"), versionBefore, marker);
    // A rolled-back progress insert must not leave an orphan row behind.
    assert.equal(store.getSnapshot("/p").tasks[0].progress.length, 0, marker);
    store.close();
  }
});

test("updateTask treats null title/description as not provided", () => {
  const store = makeStore();
  const created = store.createTask({ projectPath: "/p", title: "A", description: "keep", idempotencyKey: "k" });
  // null description must NOT clear the field.
  const withNull = store.updateTask({ projectPath: "/p", taskId: created.task.id, description: null });
  assert.equal(withNull.ok, false);
  assert.equal(withNull.error.code, "nothingToUpdate");
  assert.equal(store.getSnapshot("/p").tasks[0].description, "keep");
  // null title alongside a real description edit only changes the description.
  const mixed = store.updateTask({ projectPath: "/p", taskId: created.task.id, title: null, description: "new" });
  assert.equal(mixed.ok, true);
  assert.equal(mixed.task.title, "A");
  assert.equal(mixed.task.description, "new");
});

test("getListProjection is lean while getSnapshot stays full", () => {
  const store = makeStore();
  const longDescription = "d".repeat(3000);
  const created = store.createTask({
    projectPath: "/p",
    title: "T",
    description: longDescription,
    idempotencyKey: "k",
  });
  // Four progress notes: the projection keeps the newest three, ascending, and
  // the oldest (p1) must be dropped.
  store.appendProgress({ projectPath: "/p", taskId: created.task.id, text: "p1", author: "a" });
  store.appendProgress({ projectPath: "/p", taskId: created.task.id, text: "p2", author: "b" });
  store.appendProgress({ projectPath: "/p", taskId: created.task.id, text: "p3", author: "c" });
  store.appendProgress({ projectPath: "/p", taskId: created.task.id, text: "p4", author: "d" });
  const longPrompt = "q".repeat(900);
  store.requestDecision({ projectPath: "/p", taskId: created.task.id, prompt: longPrompt });

  const snapshot = store.getSnapshot("/p").tasks[0];
  assert.equal(snapshot.description, longDescription);
  assert.equal(snapshot.progress.length, 4);

  const projection = store.getListProjection("/p").tasks[0];
  assert.ok(projection.description.length < longDescription.length);
  assert.ok(projection.description.endsWith("\u2026"));
  // Newest three, oldest-to-newest (ascending seq): p2, p3, p4. p1 is dropped.
  assert.deepEqual(
    projection.progress.map((entry) => entry.text),
    ["p2", "p3", "p4"],
  );
  assert.deepEqual(
    projection.progress.map((entry) => entry.author),
    ["b", "c", "d"],
  );
  // Ordering contract: the two surfaces expose the same-named `progress` array
  // in opposite orders. The UI's current-owner display reads
  // `getSnapshot().progress[0]` (newest), while the list projection is
  // oldest-to-newest (newest last). Flipping either surface's order turns this
  // red, so a future UI switch to the projection can't silently show the
  // oldest author as the current owner.
  const snapshotNewest = snapshot.progress[0];
  const projectionNewest = projection.progress[projection.progress.length - 1];
  assert.equal(
    snapshotNewest.seq,
    projectionNewest.seq,
    "both surfaces agree on the newest entry",
  );
  assert.equal(snapshotNewest.text, projectionNewest.text);
  // Same type on both surfaces (numbers, not stringified).
  assert.equal(typeof snapshotNewest.seq, "number");
  assert.equal(typeof projectionNewest.seq, "number");
  // The newest entry sits at opposite ends: index 0 vs last.
  assert.notEqual(snapshot.progress[0].seq, projection.progress[0].seq);
  // decisionPrompt is never truncated (it is the action item).
  assert.equal(projection.decisionPrompt, longPrompt);
  // Identity/state fields are preserved verbatim.
  assert.equal(projection.id, snapshot.id);
  assert.equal(projection.status, snapshot.status);
  assert.equal(projection.needsDecision, snapshot.needsDecision);
  assert.equal(projection.createdAt, snapshot.createdAt);
  assert.equal(projection.updatedAt, snapshot.updatedAt);
  store.close();
});

test("getListProjection truncates each progress note to 400 chars with an ellipsis", () => {
  const store = makeStore();
  const created = store.createTask({
    projectPath: "/p",
    title: "T",
    idempotencyKey: "k",
  });
  const longNote = "x".repeat(1000);
  store.appendProgress({ projectPath: "/p", taskId: created.task.id, text: longNote, author: "a" });
  store.appendProgress({ projectPath: "/p", taskId: created.task.id, text: "short", author: "b" });

  const projection = store.getListProjection("/p").tasks[0];
  // Newest first-then-reversed: [longNote, "short"].
  assert.equal(projection.progress.length, 2);
  const truncated = projection.progress[0];
  assert.equal(truncated.text.length, 400);
  assert.ok(truncated.text.endsWith("\u2026"));
  // seq/at/author are preserved on the truncated entry.
  assert.equal(truncated.author, "a");
  assert.equal(typeof truncated.seq, "number");
  assert.equal(typeof truncated.at, "number");
  // Short notes pass through untouched.
  assert.equal(projection.progress[1].text, "short");
  store.close();
});

test("createTask records the creating thread and agent path on both projections", () => {
  const store = makeStore();
  const created = store.createTask({
    projectPath: "/self",
    title: "Scoped",
    idempotencyKey: "k",
    creatorThreadId: "thread-a",
    creatorAgentPath: "/self/owner_dev_2",
  });
  assert.equal(created.task.creatorThreadId, "thread-a");
  assert.equal(created.task.creatorAgentPath, "/self/owner_dev_2");

  const snapshot = store.getSnapshot("/self").tasks[0];
  assert.equal(snapshot.creatorThreadId, "thread-a");
  assert.equal(snapshot.creatorAgentPath, "/self/owner_dev_2");

  const listed = store.getListProjection("/self").tasks[0];
  assert.equal(listed.creatorThreadId, "thread-a");
  assert.equal(listed.creatorAgentPath, "/self/owner_dev_2");

  // Replay returns the same creator.
  const replay = store.createTask({
    projectPath: "/self",
    title: "Scoped",
    idempotencyKey: "k",
    creatorThreadId: "thread-b",
  });
  assert.equal(replay.replayed, true);
  assert.equal(replay.task.creatorThreadId, "thread-a");
  store.close();
});

test("tasks without a creator thread keep null creator fields", () => {
  const store = makeStore();
  const created = store.createTask({
    projectPath: "/p",
    title: "Legacy",
    idempotencyKey: "k",
  });
  assert.equal(created.task.creatorThreadId, null);
  assert.equal(created.task.creatorAgentPath, null);
  assert.equal(store.getSnapshot("/p").tasks[0].creatorThreadId, null);
  store.close();
});

test("opening an old store adds the creator columns idempotently", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "project-task-migrate-"));
  const filePath = path.join(dir, "tasks.sqlite");
  // Simulate a store created before creator columns existed.
  const { DatabaseSync } = require("node:sqlite");
  const legacy = new DatabaseSync(filePath);
  legacy.exec(`
    CREATE TABLE project_tasks (
      id TEXT PRIMARY KEY NOT NULL,
      project_path TEXT NOT NULL,
      title TEXT NOT NULL,
      description TEXT,
      status TEXT NOT NULL DEFAULT 'todo'
        CHECK (status IN ('todo', 'doing', 'done')),
      needs_decision INTEGER NOT NULL DEFAULT 0,
      decision_prompt TEXT,
      position INTEGER NOT NULL DEFAULT 0,
      created_at INTEGER NOT NULL,
      updated_at INTEGER NOT NULL
    );
  `);
  legacy
    .prepare(
      `INSERT INTO project_tasks
         (id, project_path, title, description, status, needs_decision,
          decision_prompt, position, created_at, updated_at)
       VALUES ('old-1', '/self', 'Old task', '', 'todo', 0, NULL, 0, 1, 1)`,
    )
    .run();
  legacy.close();

  const store = new ProjectTaskStore({ filePath });
  const snapshot = store.getSnapshot("/self");
  assert.equal(snapshot.ok, true);
  assert.equal(snapshot.tasks.length, 1);
  assert.equal(snapshot.tasks[0].title, "Old task");
  assert.equal(snapshot.tasks[0].creatorThreadId, null);
  // Reopening is idempotent: no duplicate-column error.
  store.close();
  const reopened = new ProjectTaskStore({ filePath });
  assert.equal(reopened.getSnapshot("/self").tasks[0].creatorThreadId, null);
  reopened.close();
  fs.rmSync(dir, { recursive: true, force: true });
});
