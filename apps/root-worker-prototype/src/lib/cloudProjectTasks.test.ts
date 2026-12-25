import test from "node:test";
import assert from "node:assert/strict";

import {
  cloudProjectTaskCreateResult,
  cloudProjectTaskSnapshotResult,
} from "./cloudProjectTasks";

const wireTask = {
  id: "t1",
  title: "Ship it",
  description: "details",
  status: "doing",
  needsDecision: true,
  decisionPrompt: "Which shape?",
  creatorThreadId: "thread-1",
  creatorAgentPath: "/qs_bot",
  createdAt: 100,
  updatedAt: 200,
  progress: [
    { seq: 2, text: "newer", author: "agent", at: 150 },
    { seq: 1, text: "older", author: null, at: 120 },
  ],
};

test("cloudProjectTaskSnapshotResult maps the control snapshot into the local shape", () => {
  const result = cloudProjectTaskSnapshotResult({
    ok: true,
    structured: {
      ok: true,
      version: 7,
      projectPath: "/qs_bot",
      tasks: [wireTask],
    },
  });
  assert.deepEqual(result, {
    ok: true,
    version: 7,
    projectPath: "/qs_bot",
    tasks: [wireTask],
  });
});

test("cloudProjectTaskSnapshotResult surfaces control and envelope failures", () => {
  assert.deepEqual(
    cloudProjectTaskSnapshotResult({ ok: false, code: "login_required", message: "Sign in" }),
    { ok: false, error: { code: "login_required", message: "Sign in" } },
  );
  assert.deepEqual(
    cloudProjectTaskSnapshotResult({
      ok: true,
      structured: { ok: false, code: "project_unavailable", message: "no board" },
    }),
    { ok: false, error: { code: "project_unavailable", message: "no board" } },
  );
  assert.equal(cloudProjectTaskSnapshotResult({ ok: true }).ok, false);
  assert.equal(
    cloudProjectTaskSnapshotResult({
      ok: true,
      structured: { ok: true, version: 1, projectPath: "/qs_bot", tasks: [{}] },
    }).ok,
    false,
  );
});

test("cloudProjectTaskCreateResult maps the created task and replay flag", () => {
  const result = cloudProjectTaskCreateResult({
    ok: true,
    structured: { ok: true, version: 8, replayed: true, task: wireTask },
  });
  assert.deepEqual(result, {
    ok: true,
    version: 8,
    replayed: true,
    task: wireTask,
  });
  assert.equal(cloudProjectTaskCreateResult({ ok: true, structured: { ok: true, version: 1 } }).ok, false);
});
