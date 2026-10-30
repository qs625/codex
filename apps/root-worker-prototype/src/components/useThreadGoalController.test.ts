import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

import type { ThreadGoal } from "../types";
import { createThreadGoalController } from "./useThreadGoalController";

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((resolvePromise, rejectPromise) => {
    resolve = resolvePromise;
    reject = rejectPromise;
  });
  return { promise, reject, resolve };
}

function goal(threadId: string, status: ThreadGoal["status"] = "active") {
  return {
    threadId,
    objective: `Goal for ${threadId}`,
    status,
    tokenBudget: null,
    tokensUsed: 0,
    timeUsedSeconds: 0,
    createdAt: 1,
    updatedAt: 1,
  } satisfies ThreadGoal;
}

function createHarness({
  clearThreadGoal = async () => ({ cleared: true }),
  getThreadGoal = async (threadId: string) => ({ goal: goal(threadId) }),
  setThreadGoal = async ({
    threadId,
    status,
  }: {
    threadId: string;
    objective?: string;
    status: ThreadGoal["status"];
  }) => ({ goal: goal(threadId, status) }),
}: {
  clearThreadGoal?: (threadId: string) => Promise<{ cleared: boolean }>;
  getThreadGoal?: (
    threadId: string,
  ) => Promise<{ goal: ThreadGoal | null }>;
  setThreadGoal?: (request: {
    threadId: string;
    objective?: string;
    status: ThreadGoal["status"];
  }) => Promise<{ goal: ThreadGoal }>;
} = {}) {
  let selectedThreadId: string | null = "thread-a";
  const goals = new Map<string, ThreadGoal | null>();
  const actions = new Map<string, string | null>();
  const errors = new Map<string, string | null>();
  const events: string[] = [];
  const controller = createThreadGoalController({
    applyGoal: (threadId, nextGoal) => {
      events.push(`goal:${threadId}:${nextGoal?.status ?? "null"}`);
      goals.set(threadId, nextGoal);
    },
    clearComposerDraft: (threadId) => events.push(`draft:${threadId}`),
    clearGlobalError: () => events.push("global-error:null"),
    clearThreadGoal,
    formatError: (error) =>
      error instanceof Error ? error.message : String(error),
    getGoal: (threadId) => goals.get(threadId) ?? null,
    getSelectedThreadId: () => selectedThreadId,
    getThreadGoal,
    setAction: (threadId, action) => {
      events.push(`action:${threadId}:${action ?? "null"}`);
      actions.set(threadId, action);
    },
    setActionError: (threadId, error) => {
      events.push(`error:${threadId}:${error ?? "null"}`);
      errors.set(threadId, error);
    },
    setThreadGoal,
  });

  return {
    actions,
    controller,
    errors,
    events,
    goals,
    select: (threadId: string | null) => {
      selectedThreadId = threadId;
    },
  };
}

test("refresh applies only selected successes but preserves unfenced failure cleanup", async () => {
  const first = deferred<{ goal: ThreadGoal | null }>();
  const second = deferred<{ goal: ThreadGoal | null }>();
  const requests = [first, second];
  const harness = createHarness({
    getThreadGoal: () => requests.shift()!.promise,
  });

  const staleSuccess = harness.controller.refresh("thread-a");
  harness.select("thread-b");
  first.resolve({ goal: goal("thread-a") });
  await staleSuccess;
  assert.equal(harness.goals.has("thread-a"), false);

  const staleFailure = harness.controller.refresh("thread-a");
  second.reject(new Error("offline"));
  await staleFailure;
  assert.equal(harness.goals.get("thread-a"), null);
  assert.equal(harness.actions.get("thread-a"), null);
  assert.equal(harness.errors.get("thread-a"), null);
});

test("set command preserves pending, update, draft, and final cleanup ordering", async () => {
  const harness = createHarness();

  await harness.controller.runCommand({
    type: "set",
    objective: "Ship it",
    status: "active",
  });

  assert.deepEqual(harness.events, [
    "action:thread-a:set",
    "error:thread-a:null",
    "global-error:null",
    "goal:thread-a:active",
    "error:thread-a:null",
    "action:thread-a:null",
    "draft:thread-a",
    "action:thread-a:null",
  ]);
});

test("failed set keeps the goal and reports the scoped error", async () => {
  const existingGoal = goal("thread-a");
  const harness = createHarness({
    setThreadGoal: async () => {
      throw new Error("set failed");
    },
  });
  harness.goals.set("thread-a", existingGoal);

  await harness.controller.runCommand({ type: "status", status: "paused" });

  assert.equal(harness.goals.get("thread-a"), existingGoal);
  assert.equal(harness.errors.get("thread-a"), "set failed");
  assert.equal(harness.actions.get("thread-a"), null);
  assert.equal(harness.events.includes("draft:thread-a"), false);
});

test("missing goal and no-op clear retain exact messages and draft cleanup", async () => {
  const harness = createHarness({
    clearThreadGoal: async () => ({ cleared: false }),
  });

  await harness.controller.runCommand({ type: "status", status: "paused" });
  assert.equal(harness.errors.get("thread-a"), "No active goal to pause.");
  assert.deepEqual(harness.events, [
    "error:thread-a:No active goal to pause.",
    "draft:thread-a",
  ]);

  harness.events.length = 0;
  await harness.controller.clear();
  assert.equal(harness.errors.get("thread-a"), "No active goal to cancel.");
  assert.equal(harness.goals.get("thread-a"), null);
  assert.equal(harness.events.at(-2), "draft:thread-a");
  assert.equal(harness.events.at(-1), "action:thread-a:null");
});

test("typed notifications update any thread and clear its action state", () => {
  const harness = createHarness();

  harness.controller.handleUpdated("thread-b", goal("thread-b", "paused"));
  assert.equal(harness.goals.get("thread-b")?.status, "paused");
  assert.equal(harness.actions.get("thread-b"), null);
  assert.equal(harness.errors.get("thread-b"), null);

  harness.controller.handleCleared("thread-b");
  assert.equal(harness.goals.get("thread-b"), null);
});

test("App delegates goal ownership while retaining typed notification ordering", () => {
  const appSource = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
  const controllerSource = readFileSync(
    new URL("./useThreadGoalController.ts", import.meta.url),
    "utf8",
  );

  assert.doesNotMatch(
    appSource,
    /getThreadGoal\(|setThreadGoal\(|clearThreadGoal\(|goalsByThreadId|goalActionByThreadId/,
  );
  assert.match(
    appSource,
    /case "thread\/goal\/updated"[\s\S]*handleThreadGoalUpdated\(notification\.threadId, notification\.goal\)/,
  );
  assert.match(
    appSource,
    /case "thread\/goal\/cleared"[\s\S]*handleThreadGoalCleared\(notification\.threadId\)/,
  );
  assert.ok(
    appSource.indexOf("decideThreadSelectionAction({") <
      appSource.indexOf("useThreadGoalController({"),
    "goal refresh hook must remain after selected-thread hydration registration",
  );
  assert.match(
    controllerSource,
    /useLayoutEffect\(\(\) => \{[\s\S]*selectedThreadIdRef\.current = selectedThreadId;[\s\S]*goalsByThreadIdRef\.current = goalsByThreadId;/,
  );
});
