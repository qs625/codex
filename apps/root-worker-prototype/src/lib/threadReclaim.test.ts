import test from "node:test";
import assert from "node:assert/strict";
import ts from "typescript";
import {
  compactText,
  findBlockContaining,
  findNodes,
  functionBody,
  namedCalls,
  parseSourceFile,
} from "../test/tsxSource";

import { canReclaimIdleThreadTurns, reclaimThreadTurns } from "./thread";
import { decideThreadSelectionAction } from "./threadSelectionPolicy";
import type { Thread, ThreadLifecycleStatus, Turn } from "../types";

function makeTurn(
  id: string,
  status: string,
  completedAt: number | null,
): Turn {
  return {
    id,
    items: [],
    itemsView: "full",
    status,
    error: null,
    startedAt: null,
    completedAt,
    durationMs: null,
  };
}

function makeThread(
  id: string,
  turns: Turn[],
  lifecycleStatus: ThreadLifecycleStatus = {
    type: "final",
    result: { type: "completed" },
  },
): Thread {
  return {
    id,
    threadId: id,
    sessionId: `session-${id}`,
    forkedFromId: null,
    preview: "",
    ephemeral: false,
    modelProvider: "openai",
    model: "gpt-5",
    reasoningEffort: "medium",
    createdAt: 1,
    updatedAt: 1,
    lifecycleStatus,
    path: "/self",
    cwd: "/tmp",
    cliVersion: "test",
    source: "appServer",
    threadSource: null,
    agentNickname: null,
    agentRole: null,
    gitInfo: null,
    name: "Reclaim fixture",
    skills: [],
    turns,
  };
}

const completedTurn = () => makeTurn("turn-1", "completed", 100);

test("reclaims a non-selected idle thread with completed turns", () => {
  const thread = makeThread("thread-a", [completedTurn()]);
  assert.equal(
    canReclaimIdleThreadTurns({
      thread,
      selectedThreadId: "thread-b",
      hasPendingApproval: false,
      hasQueuedUpdate: false,
    }),
    true,
  );
});

test("never reclaims the selected thread", () => {
  const thread = makeThread("thread-a", [completedTurn()]);
  assert.equal(
    canReclaimIdleThreadTurns({
      thread,
      selectedThreadId: "thread-a",
      hasPendingApproval: false,
      hasQueuedUpdate: false,
    }),
    false,
  );
});

test("does not reclaim a thread with a pending approval", () => {
  const thread = makeThread("thread-a", [completedTurn()]);
  assert.equal(
    canReclaimIdleThreadTurns({
      thread,
      selectedThreadId: "thread-b",
      hasPendingApproval: true,
      hasQueuedUpdate: false,
    }),
    false,
  );
});

test("does not reclaim a thread with a pending user-input request", () => {
  const thread = makeThread("thread-a", [completedTurn()]);
  assert.equal(
    canReclaimIdleThreadTurns({
      thread,
      selectedThreadId: "thread-b",
      hasPendingApproval: false,
      hasPendingUserInput: true,
      hasQueuedUpdate: false,
    }),
    false,
  );
});

test("does not reclaim a thread with a queued update", () => {
  const thread = makeThread("thread-a", [completedTurn()]);
  assert.equal(
    canReclaimIdleThreadTurns({
      thread,
      selectedThreadId: "thread-b",
      hasPendingApproval: false,
      hasQueuedUpdate: true,
    }),
    false,
  );
});

test("does not reclaim a thread with an in-flight turn", () => {
  const running = makeThread("thread-a", [
    makeTurn("turn-running", "running", null),
  ]);
  assert.equal(
    canReclaimIdleThreadTurns({
      thread: running,
      selectedThreadId: "thread-b",
      hasPendingApproval: false,
      hasQueuedUpdate: false,
    }),
    false,
  );
  // Even a terminal-lifecycle thread with a raw in-flight turn is left alone:
  // reclaim requires no live work at all.
  const terminalRunning = makeThread(
    "thread-a",
    [makeTurn("turn-running", "inProgress", null)],
    { type: "systemError", message: "x" },
  );
  assert.equal(
    canReclaimIdleThreadTurns({
      thread: terminalRunning,
      selectedThreadId: "thread-b",
      hasPendingApproval: false,
      hasQueuedUpdate: false,
    }),
    false,
  );
});

test("does not reclaim a thread that has no turns to drop", () => {
  const thread = makeThread("thread-a", []);
  assert.equal(
    canReclaimIdleThreadTurns({
      thread,
      selectedThreadId: "thread-b",
      hasPendingApproval: false,
      hasQueuedUpdate: false,
    }),
    false,
  );
});

test("does not reclaim a missing thread", () => {
  assert.equal(
    canReclaimIdleThreadTurns({
      thread: null,
      selectedThreadId: "thread-b",
      hasPendingApproval: false,
      hasQueuedUpdate: false,
    }),
    false,
  );
});

test("does not reclaim a thread whose lifecycle is still active", () => {
  const thread = makeThread("thread-a", [completedTurn()], {
    type: "active",
    activeFlags: ["running"],
  });
  assert.equal(
    canReclaimIdleThreadTurns({
      thread,
      selectedThreadId: "thread-b",
      hasPendingApproval: false,
      hasQueuedUpdate: false,
    }),
    false,
  );
});

test("reclaimThreadTurns drops only turns and preserves every other field", () => {
  const base = makeThread("thread-a", [completedTurn()]);
  const rich: Thread = {
    ...base,
    stats: { turnCount: 3 } as unknown as Thread["stats"],
    activeCommandItems: [
      {
        type: "commandExecution",
        id: "cmd-1",
        command: "sleep 100",
        cwd: "/tmp",
        status: "running",
        aggregatedOutput: "streaming output",
      } as unknown as NonNullable<Thread["activeCommandItems"]>[number],
    ],
    activeSubscriptionItems: [],
    effectiveInitContext: { id: "init-1", effectiveFromTurnId: "turn-1" },
  };
  const reclaimed = reclaimThreadTurns(rich);
  assert.deepEqual(reclaimed.turns, []);
  // Everything except `turns` must be identical (same references / deep equal).
  assert.deepEqual(
    { ...reclaimed, turns: undefined },
    { ...rich, turns: undefined },
  );
  assert.equal(reclaimed.activeCommandItems, rich.activeCommandItems);
  assert.equal(reclaimed.stats, rich.stats);
  assert.equal(reclaimed.effectiveInitContext, rich.effectiveInitContext);
});

test("re-selecting a reclaimed thread re-reads via the cold-load path", () => {
  // After reclaim the thread is no longer loaded and its live cache marker is
  // gone, so the selection policy must ask for a fresh thread/read instead of
  // showing the (now empty) local snapshot.
  assert.equal(
    decideThreadSelectionAction({
      selectedThreadId: "thread-a",
      hasLocalThread: true,
      isLoaded: false,
      isSubscribed: false,
      isLoading: false,
      hasLiveCache: false,
      isHydrationStale: true,
      selectionChanged: true,
    }),
    "readAndSubscribe",
  );
});

// --- App wiring: the reclaim must be reachable only from the unsubscribe
// success branch, must guard selection, and must clear the loaded/live markers
// so re-selection re-reads. ---

const appFile = parseSourceFile(new URL("../App.tsx", import.meta.url));

test("unsubscribe success reclaims idle turns without preparing hydration", () => {
  const unsubscribe = functionBody(appFile, "scheduleThreadIdleUnsubscribe");
  // In the success callback, a still-selected thread re-prepares hydration and
  // returns early; everything else reclaims idle turns.
  const reclaim = findBlockContaining(unsubscribe, [
    "selectedThreadIdRef.current===threadId",
    "prepareThreadSelectionHydration(threadId)",
    "reclaimIdleThreadTurns(threadId)",
  ]);
  assert.ok(reclaim, "success callback guards selection then reclaims");
  const text = compactText(reclaim!);
  assert.ok(
    text.indexOf("selectedThreadIdRef.current===threadId") < text.indexOf("return") &&
      text.indexOf("return") < text.indexOf("reclaimIdleThreadTurns(threadId)"),
    "selected thread returns before reclaim",
  );
});

test("reclaim clears loaded and live markers and marks hydration stale", () => {
  const reclaim = functionBody(appFile, "reclaimIdleThreadTurns");
  const text = compactText(reclaim);
  assert.ok(text.includes("threadId===selectedThreadIdRef.current"), "guards the selected thread");
  const guard = namedCalls(reclaim, "canReclaimIdleThreadTurns")[0];
  assert.ok(guard, "consults canReclaimIdleThreadTurns");
  const guardText = compactText(guard!);
  assert.ok(guardText.includes("hasPendingApproval:hasPendingApprovalRequestForThread(threadId)"));
  assert.ok(guardText.includes("hasPendingUserInput:hasPendingUserInputRequestForThread(threadId)"));
  // Re-selection must re-read: loaded/live markers cleared, hydration stale.
  assert.ok(text.includes("loadedThreadIdsRef.current.delete(threadId)"));
  assert.ok(text.includes("liveThreadIdsRef.current.delete(threadId)"));
  assert.ok(text.includes("staleThreadHydrationIdsRef.current.add(threadId)"));
  // The reducer is the pure `reclaimThreadTurns` helper (deep-equality tested
  // above); App must route the turn drop through it, not an inline `turns: []`.
  assert.equal(namedCalls(reclaim, "reclaimThreadTurns").length, 1);
});

test("reclaim only runs after the subscription is released", () => {
  const unsubscribe = functionBody(appFile, "scheduleThreadIdleUnsubscribe");
  // The unsubscribe RPC resolves before reclaim; a catch path never reclaims.
  const rpc = namedCalls(unsubscribe, "unsubscribeThread")[0];
  const reclaim = namedCalls(unsubscribe, "reclaimIdleThreadTurns")[0];
  assert.ok(rpc && reclaim, "unsubscribe RPC and reclaim call");
  assert.ok(rpc!.getStart() < reclaim!.getStart(), "unsubscribe resolves before reclaim");

  // No catch handler reclaims.
  for (const clause of findNodes(unsubscribe, ts.isCatchClause)) {
    assert.equal(namedCalls(clause, "reclaimIdleThreadTurns").length, 0, "catch never reclaims");
  }
});
