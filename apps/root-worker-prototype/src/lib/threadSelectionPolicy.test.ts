import test from "node:test";
import assert from "node:assert/strict";
import ts from "typescript";
import {
  assertIdentifiersAbsent,
  assertMarkerOrder,
  compactText,
  findNodes,
  functionBody,
  jsxElements,
  jsxPropExpression,
  namedCalls,
  parseSourceFile,
  resolvedCaseClause,
} from "../test/tsxSource";

import {
  compactCompletionConvergenceAction,
  decideThreadSelectionAction,
  isSelectedThreadLoading,
  nextThreadReadRequestId,
  resolveThreadReadSnapshotDecision,
  shouldFinalizeThreadReadRequest,
} from "./threadSelectionPolicy";

const appFile = parseSourceFile(new URL("../App.tsx", import.meta.url));

// The notification switch case body for a label (a case clause's statements
// run until the next label).
function appCaseSource(caseLabel: string) {
  const clause = findNodes(appFile, ts.isCaseClause).find(
    (candidate) => candidate.expression.getText() === `"${caseLabel}"`,
  );
  assert.ok(clause, `case ${caseLabel}`);
  // Fall-through labels (`case "a": case "b": body`) share one body.
  return resolvedCaseClause(clause!);
}

test("conversation thread idle unsubscribe is scheduled after ten minutes", () => {
  const idle = findNodes(appFile, ts.isVariableDeclaration).find(
    (declaration) => declaration.name.getText() === "THREAD_SUBSCRIPTION_IDLE_UNSUBSCRIBE_MS",
  );
  assert.ok(idle, "idle unsubscribe constant");
  assert.equal(compactText(idle!.initializer!), "10*60*1000");

  const timeout = namedCalls(appFile, "setTimeout").find(
    (call) => call.arguments[1]?.getText() === "THREAD_SUBSCRIPTION_IDLE_UNSUBSCRIBE_MS",
  );
  assert.ok(timeout, "setTimeout uses the idle constant");
});

test("idle unsubscribe becomes non-fresh before its request can race reselection", () => {
  const unsubscribe = functionBody(appFile, "scheduleThreadIdleUnsubscribe");

  // Non-fresh first, then the RPC.
  assertMarkerOrder(unsubscribe, ["subscribedThreadIdsRef", "unsubscribeThread"]);
  assert.ok(compactText(unsubscribe).includes("subscribedThreadIdsRef.current.delete(threadId)"));

  // Success: a re-selected thread re-prepares hydration.
  const thenCallback = findNodes(unsubscribe, ts.isArrowFunction).find((fn) =>
    compactText(fn).includes("selectedThreadIdRef.current===threadId") &&
    compactText(fn).includes("prepareThreadSelectionHydration(threadId)"),
  );
  assert.ok(thenCallback, "success callback re-prepares a re-selected thread");

  // Failure: the .catch handler resubscribes.
  const catchHandler = findNodes(unsubscribe, ts.isArrowFunction).find((fn) =>
    compactText(fn).includes("ensureThreadSubscribed(threadId)"),
  );
  assert.ok(catchHandler, "unsubscribe failure handler resubscribes");
});

test("bootstrap existing-thread recovery prepares hydration before selection", () => {
  const bootstrap = functionBody(appFile, "loadBootstrap");
  for (const thread of ["rendererRetryThread", "preferredProjectThread"]) {
    assertMarkerOrder(bootstrap, ["prepareThreadSelectionHydration", "setSelectedThreadId"]);
    assert.ok(
      namedCalls(bootstrap, "prepareThreadSelectionHydration").some(
        (call) => call.arguments[0]?.getText() === `${thread}.id`,
      ),
      `${thread} prepares hydration`,
    );
    assert.ok(
      namedCalls(bootstrap, "setSelectedThreadId").some(
        (call) => call.arguments[0]?.getText() === `${thread}.id`,
      ),
      `${thread} is selected after hydration prep`,
    );
  }
});

test("live notifications hydrate only through compact convergence", () => {
  const turnStarted = appCaseSource("turn/started");
  const itemStarted = appCaseSource("item/started");

  // Turn notifications update in place and never rehydrate the whole thread;
  // the queued strip refreshes from a metadata-only read instead.
  assert.ok(namedCalls(turnStarted, "updateThreadTurnNotification").length >= 1);
  assert.equal(namedCalls(turnStarted, "loadThread").length, 0, "no loadThread in turn/started");
  assert.ok(namedCalls(turnStarted, "refreshQueuedInputSnapshot").length >= 1);
  assert.ok(namedCalls(itemStarted, "updateThreadItemNotification").length >= 1);
  // A queued next-turn message admitted into the running turn (retry recovery)
  // refreshes the queued strip from the backend projection.
  const completedBranch = findNodes(itemStarted, ts.isIfStatement).find((statement) =>
    compactText(statement.expression).includes('method==="item/completed"'),
  );
  assert.ok(completedBranch, "item/completed branch");
  assert.ok(
    compactText(completedBranch!.thenStatement).includes("refreshQueuedInputSnapshot"),
    "queued strip refreshes after a completed item",
  );
  assert.ok(namedCalls(itemStarted, "convergeSelectedThreadAfterCompaction").length >= 1);
});

test("compaction clears the thread's retry card before convergence", () => {
  const itemStarted = appCaseSource("item/started");
  // The contextCompaction branch clears the retry card, then convergence runs.
  const compactionBranch = findNodes(itemStarted, ts.isIfStatement).find((statement) =>
    statement.expression.getText().includes('"contextCompaction"'),
  );
  assert.ok(compactionBranch, "contextCompaction branch");
  assert.equal(namedCalls(compactionBranch!.thenStatement, "clearRetryRowForThread").length, 1);
  assert.ok(
    compactionBranch!.getStart() <
      namedCalls(itemStarted, "convergeSelectedThreadAfterCompaction")[0]!.getStart(),
    "clear retry card before convergence",
  );
});

test("retry/attempt rejects stale turns when no turn is active", () => {
  const retry = appCaseSource("retry/attempt");
  assert.ok(compactText(retry).includes("constexistingCard=current[notification.threadId]"));
  const accept = namedCalls(retry, "shouldAcceptRetryAttemptForActiveTurn")[0];
  assert.ok(accept, "consults shouldAcceptRetryAttemptForActiveTurn");
  const acceptText = compactText(accept!);
  for (const arg of [
    "activeTurnId:activeTurn?.id??null",
    "existingTurnId:existingCard?.turnId",
    "existingPhase:existingCard?.phase",
  ]) {
    assert.ok(acceptText.includes(arg), `passes ${arg}`);
  }
});

test("manual compact clears the retry card before the RPC starts", () => {
  const sendMessage = functionBody(appFile, "sendComposerMessage");
  const compactIf = findNodes(sendMessage, ts.isIfStatement).find((statement) =>
    compactText(statement.expression).includes("isCompactComposerCommand"),
  );
  assert.ok(compactIf, "compact command guard");
  assertMarkerOrder(compactIf!.thenStatement, ["clearRetryRowForThread", "compactThread"]);
});

test("compact convergence hydrates each completed compact id at most once", () => {
  const seenCompactionIds = new Set<string>();
  const base = {
    selectedThreadId: "thread-a",
    threadId: "thread-a",
    method: "item/completed" as const,
    itemType: "contextCompaction",
    seenCompactionIds,
  };

  assert.equal(
    compactCompletionConvergenceAction({
      ...base,
      itemId: "compact-a",
    }),
    "hydrate",
  );
  seenCompactionIds.add("compact-a");
  assert.equal(
    compactCompletionConvergenceAction({
      ...base,
      itemId: "compact-b",
    }),
    "hydrate",
  );
  seenCompactionIds.add("compact-b");
  assert.equal(
    compactCompletionConvergenceAction({
      ...base,
      itemId: "compact-a",
    }),
    "none",
  );
});

test("compact convergence marks nonselected threads stale without hydrating", () => {
  const base = {
    selectedThreadId: "thread-b",
    threadId: "thread-a",
    method: "item/completed" as const,
    itemType: "contextCompaction",
    itemId: "compact-a",
    seenCompactionIds: undefined,
  };

  assert.equal(
    compactCompletionConvergenceAction(base),
    "markStale",
  );
  assert.equal(
    compactCompletionConvergenceAction({
      ...base,
      method: "item/started",
    }),
    "none",
  );
  assert.equal(
    compactCompletionConvergenceAction({
      ...base,
      itemType: "agentMessage",
    }),
    "none",
  );
  assert.equal(
    decideThreadSelectionAction({
      selectedThreadId: "thread-a",
      hasLocalThread: true,
      isLoaded: true,
      isSubscribed: true,
      isLoading: false,
      hasLiveCache: true,
      isHydrationStale: true,
      selectionChanged: true,
    }),
    "readAndSubscribe",
  );
});

test("compact convergence reuses an in-flight read instead of starting another", () => {
  const converge = functionBody(appFile, "convergeSelectedThreadAfterCompaction");
  const text = compactText(converge);
  assert.ok(text.includes("staleThreadHydrationIdsRef.current.add(threadId)"));
  // An in-flight read short-circuits; otherwise it starts one.
  const loadingGuard = findNodes(converge, ts.isIfStatement).find(
    (statement) =>
      compactText(statement.expression).includes("loadingThreadIdsRef.current.has(threadId)") &&
      compactText(statement.thenStatement).includes("return"),
  );
  assert.ok(loadingGuard, "in-flight read returns early");
  assert.equal(namedCalls(converge, "loadThread").length, 1);
});

test("conversation updates no longer gate authoritative thread reads on an epoch", () => {
  // Live conversation updates keep applying through the initialized path, and
  // the read path no longer bumps or compares a conversation epoch: the
  // snapshot merges monotonically instead of retrying and failing.
  for (const label of [
    "item/started",
    "item/agentMessage/delta",
    "item/commandExecution/outputDelta",
  ]) {
    const clause = appCaseSource(label);
    assert.ok(
      namedCalls(clause, "updateInitializedThreadLocally").length >= 1,
      `${label} updates the initialized thread`,
    );
  }
  const replace = functionBody(appFile, "replaceThreadWithPending");
  assert.equal(namedCalls(replace, "upsertThread").length, 0, "no legacy upsertThread");
  const accept = namedCalls(replace, "acceptAuthoritativeThreadSnapshot")[0];
  assert.ok(accept, "replaces through acceptAuthoritativeThreadSnapshot");
  assert.ok(compactText(accept!).includes("pendingThreadUpdatesRef.current"));
  assert.ok(namedCalls(replace, "find").length >= 1, "finds the existing thread");
  assertIdentifiersAbsent(appFile, [
    "bumpThreadConversationEpoch",
    "conversationEpochsByThreadIdRef",
    "threadReadEpochRetryStateByThreadIdRef",
    "hasExhaustedThreadReadEpochRetries",
    "shouldRetryThreadReadAfterConversationChange",
    "shouldStartScheduledThreadReadRetry",
    "THREAD_READ_EPOCH_RETRY_DELAY_MS",
  ]);
  assert.equal(
    compactText(appFile).includes("refreshConflict"),
    false,
    "no refreshConflict error path",
  );
});

test("thread read snapshots replace the display baseline and discard covered pending updates", () => {
  const loadThread = functionBody(appFile, "loadThread");
  const replace = namedCalls(loadThread, "replaceThreadWithPending")[0];
  assert.ok(replace, "loadThread replaces through replaceThreadWithPending");
  assert.ok(compactText(replace!).includes("payload.thread"));
  assert.equal(namedCalls(loadThread, "upsertThreadWithPending").length, 0);
});

test("an applied authoritative read establishes a reusable live cache baseline", () => {
  const markThreadLoaded = functionBody(appFile, "markThreadLoaded");
  assertMarkerOrder(markThreadLoaded, ["loadedThreadIdsRef", "markThreadLive", "staleThreadHydrationIdsRef"]);
  const loadThread = functionBody(appFile, "loadThread");
  assertMarkerOrder(loadThread, ["markThreadLoaded", "replaceThreadWithPending"]);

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
  assert.equal(
    decideThreadSelectionAction({
      selectedThreadId: "thread-a",
      hasLocalThread: true,
      isLoaded: true,
      isSubscribed: true,
      isLoading: false,
      hasLiveCache: true,
      isHydrationStale: false,
      selectionChanged: false,
    }),
    "none",
  );
});

test("thread read hydration does not create an implicit compact history focus", () => {
  assertIdentifiersAbsent(appFile, [
    "compactInitialAnchorLoad",
    "resolveConversationInitialAnchorForLoad",
  ]);
  assert.ok(
    compactText(appFile).includes(
      "focusedConversationItem?.threadId===selectedThreadId",
    ),
  );
});

test("rejected thread reads remain stale even when the subscription succeeds", () => {
  assert.equal(
    decideThreadSelectionAction({
      selectedThreadId: "thread-a",
      hasLocalThread: true,
      isLoaded: true,
      isSubscribed: true,
      isLoading: false,
      hasLiveCache: true,
      isHydrationStale: true,
      selectionChanged: true,
    }),
    "readAndSubscribe",
  );
});

test("selection policy does nothing for a loaded and subscribed thread", () => {
  assert.equal(
    decideThreadSelectionAction({
      selectedThreadId: "thread-1",
      hasLocalThread: true,
      isLoaded: true,
      isSubscribed: true,
      isLoading: false,
      hasLiveCache: true,
    }),
    "none",
  );
});

test("selection policy reads loaded subscribed threads without live cache", () => {
  assert.equal(
    decideThreadSelectionAction({
      selectedThreadId: "thread-1",
      hasLocalThread: true,
      isLoaded: true,
      isSubscribed: true,
      isLoading: false,
      hasLiveCache: false,
      selectionChanged: true,
    }),
    "readAndSubscribe",
  );
});

test("selection policy reuses subscribed live cache when switching back", () => {
  assert.equal(
    decideThreadSelectionAction({
      selectedThreadId: "thread-1",
      hasLocalThread: true,
      isLoaded: true,
      isSubscribed: true,
      isLoading: false,
      hasLiveCache: true,
      selectionChanged: true,
    }),
    "none",
  );
});

test("thread selection withholds cached cells only when policy requires hydration", () => {
  const selectThread = functionBody(appFile, "selectThread");
  assertMarkerOrder(selectThread, ["prepareThreadSelectionHydration", "setSelectedThreadId"]);

  const prepare = functionBody(appFile, "prepareThreadSelectionHydration");
  const prepareText = compactText(prepare);
  assert.ok(prepareText.includes("selectedThreadGenerationRef.current+=1"), "bumps selection generation");
  assert.ok(namedCalls(prepare, "decideThreadSelectionAction").length === 1);
  assert.ok(prepareText.includes("isHydrationStale:"), "passes the stale flag to the decision");
  assert.ok(
    findNodes(prepare, ts.isIfStatement).some(
      (statement) =>
        compactText(statement.expression) === "requiresHydration" &&
        compactText(statement.thenStatement).includes("staleThreadHydrationIdsRef.current.add(threadId)"),
    ),
    "hydration-required marks the thread stale",
  );
  assert.equal(namedCalls(prepare, "setIsSelectedThreadHydrationStale").length, 1);
  assert.ok(
    namedCalls(prepare, "setThreadSelectionActivation").some((call) =>
      compactText(call).includes("current+1"),
    ),
    "bumps the selection activation",
  );
});

test("selection policy replaces an older in-flight read after A/B/A selection", () => {
  assert.equal(
    decideThreadSelectionAction({
      selectedThreadId: "thread-1",
      hasLocalThread: true,
      isLoaded: true,
      isSubscribed: false,
      isLoading: true,
      hasLiveCache: false,
      selectionChanged: true,
    }),
    "readAndSubscribe",
  );
});

test("selection policy reads to subscribe loaded local threads", () => {
  assert.equal(
    decideThreadSelectionAction({
      selectedThreadId: "thread-1",
      hasLocalThread: true,
      isLoaded: true,
      isSubscribed: false,
      isLoading: false,
      hasLiveCache: false,
    }),
    "readAndSubscribe",
  );
});

test("selection policy reads idle-unsubscribed threads when switching back", () => {
  assert.equal(
    decideThreadSelectionAction({
      selectedThreadId: "thread-1",
      hasLocalThread: true,
      isLoaded: true,
      isSubscribed: false,
      isLoading: false,
      hasLiveCache: true,
      selectionChanged: true,
    }),
    "readAndSubscribe",
  );
});

test("selection policy reads and subscribes missing threads", () => {
  assert.equal(
    decideThreadSelectionAction({
      selectedThreadId: "thread-1",
      hasLocalThread: false,
      isLoaded: false,
      isSubscribed: false,
      isLoading: false,
      hasLiveCache: true,
    }),
    "readAndSubscribe",
  );
  assert.equal(
    decideThreadSelectionAction({
      selectedThreadId: "thread-1",
      hasLocalThread: true,
      isLoaded: false,
      isSubscribed: false,
      isLoading: false,
      hasLiveCache: false,
    }),
    "readAndSubscribe",
  );
});

test("selection policy reads subscribed local live threads before initialization", () => {
  assert.equal(
    decideThreadSelectionAction({
      selectedThreadId: "thread-1",
      hasLocalThread: true,
      isLoaded: false,
      isSubscribed: true,
      isLoading: false,
      hasLiveCache: true,
    }),
    "readAndSubscribe",
  );
});

test("selection policy ignores threads already being loaded", () => {
  assert.equal(
    decideThreadSelectionAction({
      selectedThreadId: "thread-1",
      hasLocalThread: true,
      isLoaded: false,
      isSubscribed: true,
      isLoading: true,
      hasLiveCache: true,
    }),
    "none",
  );
});

test("selection policy reads local live cached threads before initialization", () => {
  assert.equal(
    decideThreadSelectionAction({
      selectedThreadId: "thread-1",
      hasLocalThread: true,
      isLoaded: false,
      isSubscribed: false,
      isLoading: false,
      hasLiveCache: true,
    }),
    "readAndSubscribe",
  );
});

test("selection policy reads initialized live cached threads before subscribing", () => {
  assert.equal(
    decideThreadSelectionAction({
      selectedThreadId: "thread-1",
      hasLocalThread: true,
      isLoaded: true,
      isSubscribed: false,
      isLoading: false,
      hasLiveCache: true,
    }),
    "readAndSubscribe",
  );
});

test("thread read snapshots apply only to the current latest request", () => {
  assert.equal(
    resolveThreadReadSnapshotDecision({
      threadId: "thread-a",
      selectedThreadId: "thread-a",
      requestId: 2,
      latestRequestId: 2,
      selectionGeneration: 3,
      currentSelectionGeneration: 3,
    }),
    "apply",
  );

  assert.equal(
    resolveThreadReadSnapshotDecision({
      threadId: "thread-a",
      selectedThreadId: "thread-b",
      requestId: 2,
      latestRequestId: 2,
      selectionGeneration: 3,
      currentSelectionGeneration: 3,
    }),
    "staleSelection",
  );

  assert.equal(
    resolveThreadReadSnapshotDecision({
      threadId: "thread-a",
      selectedThreadId: "thread-a",
      requestId: 1,
      latestRequestId: 2,
      selectionGeneration: 3,
      currentSelectionGeneration: 3,
    }),
    "superseded",
  );
});

test("thread read snapshots apply while live updates keep arriving", () => {
  // A running thread receives live notifications while `thread/read` is in
  // flight. The read must still apply (merging monotonically with the newer
  // live state) rather than being rejected and retried into a refresh conflict.
  const loadThread = functionBody(appFile, "loadThread");
  const decisionCall = namedCalls(loadThread, "resolveThreadReadSnapshotDecision")[0];
  assert.ok(decisionCall, "loadThread resolves the snapshot decision");
  assert.ok(
    !compactText(decisionCall!).includes("conversationEpoch"),
    "the decision does not depend on a conversation epoch",
  );
  assert.equal(namedCalls(loadThread, "setTimeout").length, 0, "no epoch retry timer");
  assert.equal(
    compactText(loadThread).includes("refreshConflict"),
    false,
    "no refresh conflict error",
  );
});

test("thread read request ids are scoped per thread for switch away and back", () => {
  const requestIdsByThreadId = new Map<string, number>();
  const threadARequestId = nextThreadReadRequestId(
    requestIdsByThreadId,
    "thread-a",
  );
  requestIdsByThreadId.set("thread-a", threadARequestId);

  const threadBRequestId = nextThreadReadRequestId(
    requestIdsByThreadId,
    "thread-b",
  );
  requestIdsByThreadId.set("thread-b", threadBRequestId);

  assert.equal(threadARequestId, 1);
  assert.equal(threadBRequestId, 1);
  assert.equal(
    resolveThreadReadSnapshotDecision({
      threadId: "thread-a",
      selectedThreadId: "thread-a",
      requestId: threadARequestId,
      latestRequestId: requestIdsByThreadId.get("thread-a") ?? null,
      selectionGeneration: 3,
      currentSelectionGeneration: 3,
    }),
    "apply",
  );
});

test("thread read snapshots reject stale A/B/A selection generations", () => {
  assert.equal(
    resolveThreadReadSnapshotDecision({
      threadId: "thread-a",
      selectedThreadId: "thread-a",
      requestId: 1,
      latestRequestId: 1,
      selectionGeneration: 1,
      currentSelectionGeneration: 3,
    }),
    "staleSelection",
  );
});

test("A/B/A replacement reads own finalization independently", () => {
  const requestCountersByThreadId = new Map<string, number>();
  const activeRequestIdsByThreadId = new Map<string, number>();
  const firstARequestId = nextThreadReadRequestId(
    requestCountersByThreadId,
    "thread-a",
  );
  requestCountersByThreadId.set("thread-a", firstARequestId);
  activeRequestIdsByThreadId.set("thread-a", firstARequestId);
  const replacementARequestId = nextThreadReadRequestId(
    requestCountersByThreadId,
    "thread-a",
  );
  requestCountersByThreadId.set("thread-a", replacementARequestId);
  activeRequestIdsByThreadId.set("thread-a", replacementARequestId);

  assert.equal(
    resolveThreadReadSnapshotDecision({
      threadId: "thread-a",
      selectedThreadId: "thread-a",
      requestId: firstARequestId,
      latestRequestId: activeRequestIdsByThreadId.get("thread-a") ?? null,
      selectionGeneration: 1,
      currentSelectionGeneration: 3,
    }),
    "staleSelection",
  );
  assert.equal(
    shouldFinalizeThreadReadRequest({
      requestId: firstARequestId,
      latestRequestId: activeRequestIdsByThreadId.get("thread-a") ?? null,
    }),
    false,
  );
  assert.equal(
    shouldFinalizeThreadReadRequest({
      requestId: replacementARequestId,
      latestRequestId: activeRequestIdsByThreadId.get("thread-a") ?? null,
    }),
    true,
  );

  activeRequestIdsByThreadId.delete("thread-a");
  const thirdARequestId = nextThreadReadRequestId(
    requestCountersByThreadId,
    "thread-a",
  );
  requestCountersByThreadId.set("thread-a", thirdARequestId);
  activeRequestIdsByThreadId.set("thread-a", thirdARequestId);

  assert.equal(firstARequestId, 1);
  assert.equal(replacementARequestId, 2);
  assert.equal(thirdARequestId, 3);
  assert.equal(
    shouldFinalizeThreadReadRequest({
      requestId: firstARequestId,
      latestRequestId: activeRequestIdsByThreadId.get("thread-a") ?? null,
    }),
    false,
  );
});

test("selected thread loading is derived only from the current selected thread", () => {
  const loadingThreadIds = new Set(["thread-a"]);

  assert.equal(isSelectedThreadLoading("thread-a", loadingThreadIds), true);
  assert.equal(isSelectedThreadLoading("thread-b", loadingThreadIds), false);
  assert.equal(isSelectedThreadLoading(null, loadingThreadIds), false);

  loadingThreadIds.delete("thread-a");
  loadingThreadIds.add("thread-c");

  assert.equal(isSelectedThreadLoading("thread-c", loadingThreadIds), true);
  assert.equal(isSelectedThreadLoading("thread-a", loadingThreadIds), false);
});
