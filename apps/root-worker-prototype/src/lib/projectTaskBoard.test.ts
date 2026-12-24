import test from "node:test";
import assert from "node:assert/strict";

import {
  beginProjectTaskComposerSubmit,
  buildProjectTaskMessage,
  createProjectTaskIdempotencyKey,
  createProjectTask,
  createProjectTaskRefreshGate,
  deliverProjectTaskMessage,
  filterProjectTasksForThread,
  finishProjectTaskComposerSubmit,
  initialProjectTaskComposerState,
  isProjectTaskRootThread,
  isProjectTaskSnapshotCurrent,
  projectTaskAgentParts,
  projectTaskBoardStateFromSnapshot,
  projectTaskCardSummary,
  projectTaskComposerCanSubmit,
  projectTaskDecisionHeadline,
  projectTaskInlineText,
  projectPathFromAgentPath,
  resolveProjectTaskScope,
  projectTaskStatusGlyph,
  projectTaskTimelineEntries,
  updateProjectTaskComposerText,
} from "./projectTaskBoard";
import type { ProjectTask, ProjectTaskSnapshotResult } from "../types";

test("isProjectTaskRootThread is true only for the project root or an agentless thread", () => {
  assert.equal(isProjectTaskRootThread("/self", "/self"), true);
  assert.equal(isProjectTaskRootThread("/self/owner_dev", "/self"), false);
  assert.equal(isProjectTaskRootThread("/self/owner_dev/reviewer", "/self"), false);
  assert.equal(isProjectTaskRootThread(null, "/self"), true);
  assert.equal(isProjectTaskRootThread("", "/self"), true);
  assert.equal(isProjectTaskRootThread("/self/owner_dev", null), false);
});

test("filterProjectTasksForThread keeps only the thread's tasks and root-thread history", () => {
  const task = (id: string, creatorThreadId: string | null): ProjectTask => ({
    id,
    title: id,
    description: "",
    status: "doing",
    needsDecision: false,
    decisionPrompt: null,
    creatorThreadId,
    createdAt: 1,
    updatedAt: 1,
    progress: [],
  });
  const tasks = [
    task("self-task", "thread-self"),
    task("dev-task", "thread-dev"),
    task("legacy", null),
  ];
  // The root thread sees its own tasks plus pre-scope history.
  assert.deepEqual(
    filterProjectTasksForThread(tasks, { threadId: "thread-self", isRootThread: true })
      .map((entry) => entry.id),
    ["self-task", "legacy"],
  );
  // A sub-agent sees only its own tasks; the root's and legacy tasks stay hidden.
  assert.deepEqual(
    filterProjectTasksForThread(tasks, { threadId: "thread-dev", isRootThread: false })
      .map((entry) => entry.id),
    ["dev-task"],
  );
  // Another sub-agent sees nothing it did not create.
  assert.deepEqual(
    filterProjectTasksForThread(tasks, { threadId: "thread-other", isRootThread: false }),
    [],
  );
});

test("projectPathFromAgentPath maps sub-agents to their first path segment", () => {
  assert.equal(projectPathFromAgentPath("/self"), "/self");
  assert.equal(projectPathFromAgentPath("/self/owner_dev"), "/self");
  assert.equal(projectPathFromAgentPath("/self/owner_dev/reviewer"), "/self");
  assert.equal(projectPathFromAgentPath("/psm_analysis/x"), "/psm_analysis");
  assert.equal(projectPathFromAgentPath(""), null);
  assert.equal(projectPathFromAgentPath("relative"), null);
  assert.equal(projectPathFromAgentPath("/"), null);
  assert.equal(projectPathFromAgentPath(null), null);
  assert.equal(projectPathFromAgentPath(undefined), null);
});

test("resolveProjectTaskScope prefers the agent path and falls back to cwd", () => {
  // Sub-agent: agent path wins over its dev checkout cwd.
  assert.equal(
    resolveProjectTaskScope("/self/owner_dev", "/Users/me/source_workspace-dev"),
    "/self",
  );
  // No agent path (chat / plain thread): use cwd.
  assert.equal(resolveProjectTaskScope(null, "/work/plain"), "/work/plain");
  assert.equal(resolveProjectTaskScope(undefined, "/work/plain"), "/work/plain");
  // Neither: null (caller renders the no-project state).
  assert.equal(resolveProjectTaskScope(null, null), null);
  assert.equal(resolveProjectTaskScope("relative", "  "), null);
});

function makeTask(overrides: Partial<ProjectTask> = {}): ProjectTask {
  return {
    id: "t1",
    title: "Task",
    description: "",
    status: "todo",
    needsDecision: false,
    decisionPrompt: null,
    createdAt: 1,
    updatedAt: 1,
    progress: [],
    ...overrides,
  };
}

function snapshot(
  tasks: ProjectTask[],
  version = 1,
): ProjectTaskSnapshotResult {
  return { ok: true, version, projectPath: "/p", tasks };
}

test("snapshot with tasks is ready and carries the version", () => {
  const state = projectTaskBoardStateFromSnapshot(snapshot([makeTask()], 3));
  assert.equal(state.status, "ready");
  if (state.status === "ready") {
    assert.equal(state.version, 3);
    assert.equal(state.tasks.length, 1);
  }
});

test("empty project at version 0 is uninitialized, not empty", () => {
  const state = projectTaskBoardStateFromSnapshot(snapshot([], 0));
  assert.equal(state.status, "uninitialized");
});

test("stale (older-version) snapshots are dropped", () => {
  const applied = projectTaskBoardStateFromSnapshot(snapshot([makeTask()], 5));
  const stale = projectTaskBoardStateFromSnapshot(
    snapshot([makeTask({ id: "other" })], 4),
    applied,
  );
  // The older snapshot must not replace the newer board.
  assert.equal(stale, applied);
});

test("a snapshot for a different project is accepted even at a lower version", () => {
  // Project A is at version 3 with tasks.
  const projectA = projectTaskBoardStateFromSnapshot({
    ok: true,
    version: 3,
    projectPath: "/proj/a",
    tasks: [makeTask({ id: "a1" })],
  });
  assert.equal(projectA.status, "ready");

  // Switching to empty project B (version 0) must NOT be dropped as "stale":
  // versions are per-project and not comparable across projects.
  const projectB = projectTaskBoardStateFromSnapshot(
    { ok: true, version: 0, projectPath: "/proj/b", tasks: [] },
    projectA,
  );
  assert.equal(projectB.status, "uninitialized");
  if (projectB.status === "uninitialized") {
    assert.equal(projectB.projectPath, "/proj/b");
    assert.equal(projectB.tasks.length, 0);
  }

  // A newly created task in B (version 1 < A's 3) must still appear.
  const projectBWithTask = projectTaskBoardStateFromSnapshot(
    {
      ok: true,
      version: 1,
      projectPath: "/proj/b",
      tasks: [makeTask({ id: "b1" })],
    },
    projectB,
  );
  assert.equal(projectBWithTask.status, "ready");
  if (projectBWithTask.status === "ready") {
    assert.equal(projectBWithTask.tasks[0].id, "b1");
  }
});

test("within the same project, a lower version is still dropped", () => {
  const applied = projectTaskBoardStateFromSnapshot({
    ok: true,
    version: 5,
    projectPath: "/proj/a",
    tasks: [makeTask()],
  });
  const staleSameProject = projectTaskBoardStateFromSnapshot(
    { ok: true, version: 4, projectPath: "/proj/a", tasks: [] },
    applied,
  );
  assert.equal(staleSameProject, applied);
});

test("equal-version snapshots are accepted (idempotent re-read)", () => {
  const applied = projectTaskBoardStateFromSnapshot(snapshot([makeTask()], 5));
  const same = projectTaskBoardStateFromSnapshot(
    snapshot([makeTask({ title: "renamed" })], 5),
    applied,
  );
  assert.equal(same.status, "ready");
  if (same.status === "ready") {
    assert.equal(same.tasks[0].title, "renamed");
  }
});

test("a failed snapshot keeps the previous state", () => {
  const applied = projectTaskBoardStateFromSnapshot(snapshot([makeTask()], 2));
  const failed = projectTaskBoardStateFromSnapshot(
    { ok: false, error: { code: "boom", message: "boom" } },
    applied,
  );
  assert.equal(failed, applied);
});

test("auto message body is only title and description", () => {
  assert.equal(
    buildProjectTaskMessage({ title: "Fix login", description: "SSO path" }),
    "Fix login\n\nSSO path",
  );
  assert.equal(
    buildProjectTaskMessage({ title: "Fix login", description: "  " }),
    "Fix login",
  );
});

test("idempotency key is prefixed and stable per uuid", () => {
  assert.equal(
    createProjectTaskIdempotencyKey(() => "abc"),
    "project-task-abc",
  );
});

test("message delivery failure never throws and reports not-delivered", async () => {
  const ok = await deliverProjectTaskMessage(async () => {}, "hello");
  assert.deepEqual(ok, { delivered: true });

  const failed = await deliverProjectTaskMessage(async () => {
    throw new Error("network down");
  }, "hello");
  // A send failure must not roll back the already-persisted task.
  assert.deepEqual(failed, { delivered: false });

  const unavailable = await deliverProjectTaskMessage(undefined, "hello");
  assert.deepEqual(unavailable, { delivered: false });
});

const createFixtureTask: ProjectTask = {
  id: "t1",
  title: "Fix login",
  description: "SSO path",
  status: "todo",
  needsDecision: false,
  decisionPrompt: null,
  createdAt: 1,
  updatedAt: 1,
  progress: [],
};

test("createProjectTask refetches on success and announces the new task", async () => {
  const calls: Array<Record<string, unknown>> = [];
  let refreshed = 0;
  const sent: string[] = [];
  const result = await createProjectTask(
    { cwd: "/work/project", title: "Fix login", description: "SSO path" },
    {
      client: {
        create: async (payload) => {
          calls.push(payload);
          return { ok: true, version: 2, task: createFixtureTask };
        },
      },
      refresh: async () => {
        refreshed += 1;
      },
      sendTaskMessage: async (text) => {
        sent.push(text);
      },
      createIdempotencyKey: () => "project-task-key-1",
      fallbackError: "boom",
    },
  );
  assert.deepEqual(result, { ok: true });
  // Exactly one create, with the resolved scope and a generated key.
  assert.deepEqual(calls, [
    {
      cwd: "/work/project",
      title: "Fix login",
      description: "SSO path",
      idempotencyKey: "project-task-key-1",
    },
  ]);
  // The list is refetched from the server (no optimistic insert), then the
  // plain new-task message is delivered once.
  assert.equal(refreshed, 1);
  assert.deepEqual(sent, ["Fix login\n\nSSO path"]);
});

test("createProjectTask surfaces the backend error and does not refetch", async () => {
  let refreshed = 0;
  let sent = 0;
  const result = await createProjectTask(
    { cwd: "/work/project", title: "x", description: "" },
    {
      client: {
        create: async () => ({
          ok: false,
          error: { code: "denied", message: "permission denied" },
        }),
      },
      refresh: async () => {
        refreshed += 1;
      },
      sendTaskMessage: async () => {
        sent += 1;
      },
      createIdempotencyKey: () => "k",
      fallbackError: "fallback message",
    },
  );
  assert.deepEqual(result, { ok: false, error: "permission denied" });
  assert.equal(refreshed, 0);
  assert.equal(sent, 0);
});

test("createProjectTask falls back to the provided error when the backend omits one", async () => {
  const result = await createProjectTask(
    { cwd: "/work/project", title: "x", description: "" },
    {
      client: { create: async () => ({ ok: false }) },
      refresh: async () => {},
      createIdempotencyKey: () => "k",
      fallbackError: "Could not create the task: ",
    },
  );
  assert.deepEqual(result, { ok: false, error: "Could not create the task: " });
});

test("createProjectTask turns a rejected create into a visible error", async () => {
  let refreshed = 0;
  let sent = 0;
  const result = await createProjectTask(
    { cwd: "/work/project", title: "x", description: "" },
    {
      client: {
        create: async () => {
          throw new Error("ipc invoke failed");
        },
      },
      refresh: async () => {
        refreshed += 1;
      },
      sendTaskMessage: async () => {
        sent += 1;
      },
      createIdempotencyKey: () => "k",
      fallbackError: "fallback",
    },
  );
  // A rejected IPC call must surface a retryable error, not throw and wedge the
  // submit button in "pending".
  assert.deepEqual(result, { ok: false, error: "ipc invoke failed" });
  assert.equal(refreshed, 0);
  assert.equal(sent, 0);
});

test("createProjectTask fails visibly with no project or no client", async () => {
  const noProject = await createProjectTask(
    { cwd: null, title: "x", description: "" },
    {
      client: { create: async () => ({ ok: true }) },
      refresh: async () => {},
      fallbackError: "e",
    },
  );
  assert.deepEqual(noProject, { ok: false, error: "No project selected." });

  const noClient = await createProjectTask(
    { cwd: "/work/project", title: "x", description: "" },
    { client: null, refresh: async () => {}, fallbackError: "e" },
  );
  assert.deepEqual(noClient, {
    ok: false,
    error: "Task storage is unavailable.",
  });
});

test("createProjectTask generates a fresh idempotency key per call", async () => {
  const keys: string[] = [];
  const deps = {
    client: {
      create: async (payload: { idempotencyKey: string }) => {
        keys.push(payload.idempotencyKey);
        return { ok: true, version: 1, task: createFixtureTask };
      },
    },
    refresh: async () => {},
    fallbackError: "e",
  };
  await createProjectTask({ cwd: "/p", title: "a", description: "" }, deps);
  await createProjectTask({ cwd: "/p", title: "b", description: "" }, deps);
  assert.equal(keys.length, 2);
  // The default key generator mints a distinct key each call, so two submits
  // are two distinct creates rather than one deduplicated write.
  assert.notEqual(keys[0], keys[1]);
});

test("refresh gate fires once per active/cwd and ignores repeat renders", () => {
  const gate = createProjectTaskRefreshGate();
  // First activation loads.
  assert.equal(gate.shouldRefresh(true, "/p"), true);
  // Every subsequent render with the same inputs (state updates, new `t`)
  // must NOT reload; this is the infinite-loop guard.
  assert.equal(gate.shouldRefresh(true, "/p"), false);
  assert.equal(gate.shouldRefresh(true, "/p"), false);
  // Switching project reloads.
  assert.equal(gate.shouldRefresh(true, "/p2"), true);
  assert.equal(gate.shouldRefresh(true, "/p2"), false);
  // An explicit invalidation (live update) forces exactly one more load.
  gate.invalidate();
  assert.equal(gate.shouldRefresh(true, "/p2"), true);
  assert.equal(gate.shouldRefresh(true, "/p2"), false);
});

test("refresh gate never issues IPC when inactive", () => {
  const gate = createProjectTaskRefreshGate();
  assert.equal(gate.shouldRefresh(false, "/p"), false);
  assert.equal(gate.shouldRefresh(false, "/p"), false);
  // Becoming active loads.
  assert.equal(gate.shouldRefresh(true, "/p"), true);
});

test("A -> no project -> A reloads on return (component invalidates on null)", () => {
  // Mirrors the component's real call order. While cwd is null the component
  // does NOT call shouldRefresh; it only resets local state and invalidates the
  // gate. Without that invalidation, returning to A would be skipped and the
  // board would stay on "Loading".
  const gate = createProjectTaskRefreshGate();
  assert.equal(gate.shouldRefresh(true, "/proj/a"), true);
  assert.equal(gate.shouldRefresh(true, "/proj/a"), false);

  // cwd becomes null: the component invalidates instead of calling the gate.
  gate.invalidate();

  // Back to A: must fetch again.
  assert.equal(gate.shouldRefresh(true, "/proj/a"), true);
  assert.equal(gate.shouldRefresh(true, "/proj/a"), false);
});

test("an in-flight snapshot is discarded once the project changes", () => {
  // Request started for A while A is current: keep it.
  assert.equal(isProjectTaskSnapshotCurrent("/proj/a", "/proj/a"), true);
  // User switched to B before A's response arrived: drop it, or A's tasks
  // would overwrite B's board (versions are not comparable across projects).
  assert.equal(isProjectTaskSnapshotCurrent("/proj/a", "/proj/b"), false);
  // User switched to a chat thread (no project): drop it too.
  assert.equal(isProjectTaskSnapshotCurrent("/proj/a", null), false);
  // Defensive: a response with no request cwd is never current.
  assert.equal(isProjectTaskSnapshotCurrent(null, "/proj/a"), false);
});

test("composer submit is disabled for empty and whitespace-only text", () => {
  assert.equal(
    projectTaskComposerCanSubmit(initialProjectTaskComposerState()),
    false,
  );
  assert.equal(
    projectTaskComposerCanSubmit(
      updateProjectTaskComposerText(initialProjectTaskComposerState(), "   "),
    ),
    false,
  );
  assert.equal(
    projectTaskComposerCanSubmit(
      updateProjectTaskComposerText(initialProjectTaskComposerState(), "hello"),
    ),
    true,
  );
});

test("composer begin trims the text and blocks a second submit while pending", () => {
  const typed = updateProjectTaskComposerText(
    initialProjectTaskComposerState(),
    "  please refine  ",
  );
  const begun = beginProjectTaskComposerSubmit(typed);
  assert.ok(begun);
  assert.equal(begun.text, "please refine");
  assert.equal(begun.state.pending, true);
  // A second submit while pending is dropped, so the message is not sent twice.
  assert.equal(beginProjectTaskComposerSubmit(begun.state), null);
});

test("composer begin refuses empty text", () => {
  assert.equal(
    beginProjectTaskComposerSubmit(initialProjectTaskComposerState()),
    null,
  );
});

test("composer success clears the text; failure keeps it for retry", () => {
  const begun = beginProjectTaskComposerSubmit(
    updateProjectTaskComposerText(initialProjectTaskComposerState(), "do it"),
  );
  assert.ok(begun);

  const cleared = finishProjectTaskComposerSubmit(begun.state, true);
  assert.equal(cleared.text, "");
  assert.equal(cleared.pending, false);
  assert.equal(cleared.failed, false);

  const failed = finishProjectTaskComposerSubmit(begun.state, false);
  assert.equal(failed.text, "do it");
  assert.equal(failed.pending, false);
  assert.equal(failed.failed, true);
  // Retrying is possible again once the failed submit settled.
  assert.equal(projectTaskComposerCanSubmit(failed), true);
});

test("editing after a failure clears the failed flag", () => {
  const failed = finishProjectTaskComposerSubmit(
    { text: "keep", pending: true, failed: false },
    false,
  );
  const edited = updateProjectTaskComposerText(failed, "keep going");
  assert.equal(edited.failed, false);
  assert.equal(edited.text, "keep going");
});

test("status glyphs are distinct and decorative", () => {
  assert.equal(projectTaskStatusGlyph("todo"), "○");
  assert.equal(projectTaskStatusGlyph("doing"), "◐");
  assert.equal(projectTaskStatusGlyph("done"), "✓");
  // All three differ, so the glyph is never the sole carrier of meaning.
  assert.equal(
    new Set(
      (["todo", "doing", "done"] as const).map((status) =>
        projectTaskStatusGlyph(status),
      ),
    ).size,
    3,
  );
});

test("card summary strips inline Markdown and skips structural lines", () => {
  assert.equal(
    projectTaskCardSummary("客户端只消费后端快照，不维护本地任务账本。"),
    "客户端只消费后端快照，不维护本地任务账本。",
  );
  assert.equal(
    projectTaskCardSummary("**粗体** 与 `code` 和 [链接](https://x.test)"),
    "粗体 与 code 和 链接",
  );
  // A leading heading/list/fence is not summary prose; fall through to text.
  assert.equal(projectTaskCardSummary("## 标题\n\n第一段正文。\n\n第二段。"), "第一段正文。");
  assert.equal(projectTaskCardSummary("- 列表项\n\n正文段落。"), "正文段落。");
  assert.equal(projectTaskCardSummary(""), "");
  assert.equal(projectTaskCardSummary(null), "");
  // Emphasis delimiters that are not real emphasis must not eat characters.
  assert.equal(projectTaskCardSummary("a * b * c"), "a * b * c");
  assert.equal(
    projectTaskCardSummary("use snake_case and my_var here"),
    "use snake_case and my_var here",
  );
  assert.equal(projectTaskCardSummary("ratio 2 * 3 * 4 = 24"), "ratio 2 * 3 * 4 = 24");
  assert.equal(projectTaskCardSummary("a_b_c"), "a_b_c");
  // Code spans are literal: their markers never become emphasis delimiters.
  assert.equal(projectTaskCardSummary("run `a*b*c` now"), "run a*b*c now");
  // A link target may contain balanced parentheses.
  assert.equal(
    projectTaskCardSummary("[spec](https://a.test/p_(q)) ok"),
    "spec ok",
  );
});

test("inline card text and decision headline drop Markdown without structural filtering", () => {
  assert.equal(projectTaskInlineText("**Bold** and `code`"), "Bold and code");
  assert.equal(projectTaskInlineText("snake_case stays"), "snake_case stays");
  assert.equal(projectTaskInlineText(null), "");
  // Only the first line of the decision prompt reaches the card.
  assert.equal(
    projectTaskDecisionHeadline("**先做哪个？**\n第二行细节\n第三行"),
    "先做哪个？",
  );
  assert.equal(projectTaskDecisionHeadline("\n\n  首个非空行  \n其余"), "首个非空行");
  assert.equal(projectTaskDecisionHeadline(null), "");
});

test("agent parts split a path into label and full path, and keep free text verbatim", () => {
  assert.deepEqual(projectTaskAgentParts("/self/owner_dev/reviewer"), {
    label: "reviewer",
    path: "/self/owner_dev/reviewer",
  });
  assert.deepEqual(projectTaskAgentParts("/self"), { label: "self", path: "/self" });
  // Last-segment-only writes have no recoverable full path.
  assert.deepEqual(projectTaskAgentParts("owner_dev"), {
    label: "owner_dev",
    path: null,
  });
  // Historical free text is shown as-is, never treated as a path.
  assert.deepEqual(projectTaskAgentParts("PM"), { label: "PM", path: null });
  assert.deepEqual(projectTaskAgentParts(null), { label: null, path: null });
  assert.deepEqual(projectTaskAgentParts("  "), { label: null, path: null });
});

test("timeline entries sort by seq descending without touching the input array", () => {
  const progress = [
    { seq: 1, text: "one", author: null, at: 1 },
    { seq: 3, text: "three", author: null, at: 3 },
    { seq: 2, text: "two", author: null, at: 2 },
  ];
  const ordered = projectTaskTimelineEntries({ progress });
  assert.deepEqual(
    ordered.map((entry) => entry.seq),
    [3, 2, 1],
  );
  // Input order is unchanged (pure projection, no in-place mutation).
  assert.deepEqual(
    progress.map((entry) => entry.seq),
    [1, 3, 2],
  );
  assert.deepEqual(projectTaskTimelineEntries({ progress: [] }), []);
});
