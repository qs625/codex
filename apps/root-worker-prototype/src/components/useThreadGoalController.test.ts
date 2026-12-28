import assert from "node:assert/strict";
import ts from "typescript";
import {
  assertIdentifiersAbsent,
  findNodes,
  namedCalls,
  parseSourceFile,
} from "../test/tsxSource";
import test from "node:test";

import type { ThreadGoal } from "../types";
import { createThreadGoalController } from "./useThreadGoalController";
import { consumeSubmittedComposerDraft, type ComposerDraftsByThreadId } from "../lib/composerDraft";
import { displayUiError, toErrorMessage, UiError } from "../lib/shared";
import { getTranslator, localeStore } from "../i18n";
import "../i18n/catalogs/composer";

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((resolvePromise, rejectPromise) => {
    resolve = resolvePromise;
    reject = rejectPromise;
  });
  return { promise, reject, resolve };
}

test("goal showError retains UiError identity for invalid composer messages and raw strings unchanged", () => {
  const harness = createHarness();
  const error = new UiError("Enter a goal objective.", () => getTranslator("composer")("enterGoal"));
  try {
    localeStore.setPreference("en");
    harness.controller.showError(error);
    assert.equal(harness.rawErrors.get("thread-a"), error);
    assert.equal(displayUiError(harness.rawErrors.get("thread-a")), "Enter a goal objective.");
    localeStore.setPreference("zh-CN");
    assert.equal(displayUiError(harness.rawErrors.get("thread-a")), "请输入目标。");
    assert.equal(toErrorMessage(error), "Enter a goal objective.");
    harness.controller.showError("RAW_DIAGNOSTIC");
    assert.equal(harness.rawErrors.get("thread-a"), "RAW_DIAGNOSTIC");
    assert.deepEqual(harness.actions.size, 0);
    assert.deepEqual(harness.goals.size, 0);
  } finally { localeStore.setPreference("en"); }
});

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
  captureComposerDraftCleanup,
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
  captureComposerDraftCleanup?: (threadId: string) => () => void;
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
  const rawErrors = new Map<string, unknown>();
  const events: string[] = [];
  const controller = createThreadGoalController({
    applyGoal: (threadId, nextGoal) => {
      events.push(`goal:${threadId}:${nextGoal?.status ?? "null"}`);
      goals.set(threadId, nextGoal);
    },
    captureComposerDraftCleanup: captureComposerDraftCleanup ??
      ((threadId) => () => { events.push(`draft:${threadId}`); }),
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
      events.push(`error:${threadId}:${error == null ? "null" : toErrorMessage(error)}`);
      errors.set(threadId, error == null ? null : displayUiError(error));
      rawErrors.set(threadId, error);
    },
    setThreadGoal,
  });

  return {
    actions,
    controller,
    errors,
    rawErrors,
    events,
    goals,
    select: (threadId: string | null) => {
      selectedThreadId = threadId;
    },
  };
}

test("pending goal set and clear consume only their captured draft, preserving later files and text", async () => {
  for (const action of ["set", "clear"] as const) {
    const pending = deferred<{ goal: ThreadGoal }>();
    const pendingClear = deferred<{ cleared: boolean }>();
    let drafts: ComposerDraftsByThreadId = {
      "thread-a": { text: "/goal original", skills: [], images: [] },
    };
    const consumedFileIds: string[] = [];
    const harness = createHarness({
      setThreadGoal: () => pending.promise,
      clearThreadGoal: () => pendingClear.promise,
      captureComposerDraftCleanup: (threadId) => {
        const snapshot = drafts[threadId];
        return () => {
          const consumption = consumeSubmittedComposerDraft(drafts, threadId, snapshot);
          drafts = consumption.draftsByThreadId;
          consumedFileIds.push(...consumption.consumedFiles.map((file) => file.id));
        };
      },
    });
    const completion = action === "set"
      ? harness.controller.runCommand({ type: "set", objective: "original", status: "active" })
      : harness.controller.clear();
    const laterFile = new File(["later"], "later.txt");
    drafts = {
      ...drafts,
      "thread-a": {
        ...drafts["thread-a"],
        text: "/goal original and later",
        files: [{ id: "later", name: laterFile.name, byteSize: laterFile.size, file: laterFile }],
      },
      "thread-b": { text: "other thread", skills: [], images: [] },
    };
    harness.select("thread-b");
    if (action === "set") pending.resolve({ goal: goal("thread-a") });
    else pendingClear.resolve({ cleared: true });
    await completion;
    assert.equal(drafts["thread-a"].text, " and later");
    assert.deepEqual(drafts["thread-a"].files?.map((file) => file.id), ["later"]);
    assert.equal(drafts["thread-b"].text, "other thread");
    assert.deepEqual(consumedFileIds, []);
  }
});

test("refresh applies only selected successes and keeps the goal on a failed read", async () => {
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

  // Seed a goal, then let a refresh fail: a transient read error must not
  // blank the goal strip (only a successful `null` means "no goal").
  harness.select("thread-a");
  harness.goals.set("thread-a", goal("thread-a"));
  const staleFailure = harness.controller.refresh("thread-a");
  second.reject(new Error("offline"));
  await staleFailure;
  assert.equal(harness.goals.get("thread-a")?.objective, "Goal for thread-a");
  assert.equal(harness.actions.get("thread-a"), undefined);
  assert.equal(harness.errors.get("thread-a"), "offline");
});

test("refresh silently ignores a disconnected cloud thread and keeps the current goal state", async () => {
  const coded = Object.assign(
    new Error("the cloud thread is not connected; its app-server is unavailable"),
    { code: "remote_not_connected" },
  );
  const withGoal = createHarness({
    getThreadGoal: async () => {
      throw coded;
    },
  });
  withGoal.goals.set("thread-a", goal("thread-a"));

  await withGoal.controller.refresh("thread-a");

  assert.equal(withGoal.goals.get("thread-a")?.objective, "Goal for thread-a");
  assert.equal(withGoal.errors.has("thread-a"), false);
  assert.deepEqual(withGoal.events, []);

  const messageOnly = createHarness({
    getThreadGoal: async () => {
      throw new Error(
        "Error invoking remote method 'codex:getThreadGoal': Error: the cloud thread is not connected; its app-server is unavailable",
      );
    },
  });

  await messageOnly.controller.refresh("thread-a");

  assert.equal(messageOnly.goals.has("thread-a"), false);
  assert.equal(messageOnly.errors.has("thread-a"), false);
  assert.deepEqual(messageOnly.events, []);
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
    "draft:thread-a",
    "action:thread-a:null",
  ]);
});

test("a stale concurrent goal action cannot clear the newer action", async () => {
  const first = deferred<{ goal: ThreadGoal }>();
  const second = deferred<{ goal: ThreadGoal }>();
  const requests = [first, second];
  const harness = createHarness({
    setThreadGoal: () => requests.shift()!.promise,
  });
  harness.goals.set("thread-a", goal("thread-a"));

  const firstAction = harness.controller.runCommand({ type: "status", status: "paused" });
  assert.equal(harness.actions.get("thread-a"), "pause");
  const secondAction = harness.controller.runCommand({ type: "status", status: "active" });
  assert.equal(harness.actions.get("thread-a"), "resume");

  first.resolve({ goal: goal("thread-a", "paused") });
  await firstAction;
  assert.equal(
    harness.actions.get("thread-a"),
    "resume",
    "the older completion must not clear the newer action",
  );

  second.resolve({ goal: goal("thread-a", "active") });
  await secondAction;
  assert.equal(harness.actions.get("thread-a"), null);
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

test("existing local goal errors reproject while raw diagnostic identity stays stable", async () => {
  const harness = createHarness();
  try {
    localeStore.setPreference("en");
    await harness.controller.runCommand({ type: "status", status: "paused" });
    const error = harness.rawErrors.get("thread-a");
    localeStore.setPreference("zh-CN");
    assert.equal(displayUiError(error), "没有可暂停的活跃目标。");
    assert.equal(toErrorMessage(error), "No active goal to pause.");
  } finally { localeStore.setPreference("en"); }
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
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));
  const controller = parseSourceFile(new URL("./useThreadGoalController.ts", import.meta.url));

  // Goal state lives in the controller, not in the shell.
  assertIdentifiersAbsent(app, [
    "getThreadGoal",
    "setThreadGoal",
    "clearThreadGoal",
    "goalsByThreadId",
    "goalActionByThreadId",
  ]);
  for (const [kind, handler] of [
    ["thread/goal/updated", "handleThreadGoalUpdated"],
    ["thread/goal/cleared", "handleThreadGoalCleared"],
  ] as const) {
    const clause = findNodes(app, ts.isCaseClause).find(
      (candidate) => candidate.expression.getText() === `"${kind}"`,
    );
    assert.ok(clause, `${kind} case`);
    assert.equal(namedCalls(clause!, handler).length, 1, `${kind} calls ${handler}`);
  }
  // Goal refresh hook must remain after selected-thread hydration registration.
  const selectionCall = namedCalls(app, "decideThreadSelectionAction")[0];
  const goalHookCall = namedCalls(app, "useThreadGoalController")[0];
  assert.ok(selectionCall && goalHookCall, "selection decision and goal hook calls");
  assert.ok(
    selectionCall!.getStart() < goalHookCall!.getStart(),
    "goal hook follows selected-thread hydration registration",
  );
  // The controller mirrors the selected thread and goal map into refs.
  const layoutEffect = namedCalls(controller, "useLayoutEffect")[0];
  assert.ok(layoutEffect, "controller syncs refs in a layout effect");
  const text = layoutEffect!.arguments[0]?.getText().replace(/\s+/g, "") ?? "";
  assert.ok(text.includes("selectedThreadIdRef.current=selectedThreadId"));
  assert.ok(text.includes("goalsByThreadIdRef.current=goalsByThreadId"));
});
