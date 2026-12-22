import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { sourceIndex } from "../test/sourceAssertions";

import {
  MAX_THREAD_READ_EPOCH_RETRIES,
  compactCompletionConvergenceAction,
  decideThreadSelectionAction,
  hasExhaustedThreadReadEpochRetries,
  isSelectedThreadLoading,
  nextThreadReadRequestId,
  resolveThreadReadSnapshotDecision,
  shouldFinalizeThreadReadRequest,
  shouldRetryThreadReadAfterConversationChange,
  shouldStartScheduledThreadReadRetry,
} from "./threadSelectionPolicy";

function appCaseSource(startCase: string, endCase: string) {
  const appSource = readFileSync(
    new URL("../App.tsx", import.meta.url),
    "utf8",
  );
  const start = appSource.indexOf(startCase);
  assert.notEqual(start, -1);
  const end = appSource.indexOf(endCase, start);
  assert.notEqual(end, -1);
  return appSource.slice(start, end);
}

function appFunctionSource(functionName: string, nextFunctionName: string) {
  return appCaseSource(
    `function ${functionName}`,
    `function ${nextFunctionName}`,
  );
}

test("conversation thread idle unsubscribe is scheduled after ten minutes", () => {
  const appSource = readFileSync(
    new URL("../App.tsx", import.meta.url),
    "utf8",
  );

  assert.match(
    appSource,
    /const THREAD_SUBSCRIPTION_IDLE_UNSUBSCRIBE_MS = 10 \* 60 \* 1000;/,
  );
  assert.match(
    appSource,
    /setTimeout\(\(\) => \{[\s\S]*\}, THREAD_SUBSCRIPTION_IDLE_UNSUBSCRIBE_MS\)/,
  );
});

test("idle unsubscribe becomes non-fresh before its request can race reselection", () => {
  const unsubscribeSource = appFunctionSource(
    "scheduleThreadIdleUnsubscribe",
    "ensureThreadSubscribed",
  );

  assert.ok(
    unsubscribeSource.indexOf(
      "subscribedThreadIdsRef.current.delete(threadId)",
    ) < unsubscribeSource.indexOf(".unsubscribeThread(threadId)"),
  );
  assert.match(
    unsubscribeSource,
    /\.then\(\(\) => \{[\s\S]*selectedThreadIdRef\.current === threadId[\s\S]*prepareThreadSelectionHydration\(threadId\)/,
  );
  assert.match(
    unsubscribeSource,
    /\.catch\(\(unsubscribeError\) => \{[\s\S]*ensureThreadSubscribed\(threadId\)/,
  );
});

test("bootstrap existing-thread recovery prepares hydration before selection", () => {
  const bootstrapSource = appFunctionSource(
    "loadBootstrap",
    "markThreadLoaded",
  );

  assert.match(
    bootstrapSource,
    /prepareThreadSelectionHydration\(rendererRetryThread\.id\);[\s\S]*setSelectedThreadId\(rendererRetryThread\.id\)/,
  );
  assert.match(
    bootstrapSource,
    /prepareThreadSelectionHydration\(preferredProjectThread\.id\);[\s\S]*setSelectedThreadId\(preferredProjectThread\.id\)/,
  );
});

test("live notifications hydrate only through compact convergence", () => {
  const turnNotificationSource = appCaseSource(
    'case "turn/started":',
    'case "item/started":',
  );
  const itemNotificationSource = appCaseSource(
    'case "item/started":',
    'case "item/agentMessage/delta":',
  );

  assert.match(turnNotificationSource, /updateThreadTurnNotification/);
  assert.doesNotMatch(turnNotificationSource, /loadThread\(/);
  // The queued-input strip refreshes from a metadata-only read after a turn
  // ends; it must not rehydrate the whole conversation.
  assert.match(turnNotificationSource, /refreshQueuedInputSnapshot\(/);
  assert.match(itemNotificationSource, /updateThreadItem/);
  // A queued next-turn message admitted into the running turn (retry
  // recovery) must refresh the queued strip from the backend projection.
  assert.match(
    itemNotificationSource,
    /method === "item\/completed"[\s\S]*userMessage[\s\S]*refreshQueuedInputSnapshot/,
  );
  assert.match(
    itemNotificationSource,
    /convergeSelectedThreadAfterCompaction/,
  );
});

test("compaction clears the thread's retry card before convergence", () => {
  const itemNotificationSource = appCaseSource(
    'case "item/started":',
    'case "item/retracted":',
  );
  const compactionIndex = sourceIndex(
    itemNotificationSource,
    'notification.item.type === "contextCompaction"',
  );
  const clearIndex = sourceIndex(
    itemNotificationSource,
    "clearRetryRowForThread(current, notification.threadId)",
    compactionIndex,
  );
  const convergeIndex = sourceIndex(
    itemNotificationSource,
    "convergeSelectedThreadAfterCompaction(",
    clearIndex,
  );
  assert.ok(compactionIndex < clearIndex && clearIndex < convergeIndex);
});

test("retry/attempt rejects stale turns when no turn is active", () => {
  const retrySource = appCaseSource(
    'case "retry/attempt":',
    'case "turn/started":',
  );
  assert.match(retrySource, /const existingCard = current\[notification\.threadId\]/);
  assert.match(retrySource, /shouldAcceptRetryAttemptForActiveTurn\(/);
  assert.match(retrySource, /activeTurnId: activeTurn\?\.id \?\? null/);
  assert.match(retrySource, /existingTurnId: existingCard\?\.turnId/);
  assert.match(retrySource, /existingPhase: existingCard\?\.phase/);
});

test("manual compact clears the retry card before the RPC starts", () => {
  const sendMessageSource = appFunctionSource(
    "sendComposerMessage",
    "submitComposerDraftToThread",
  );
  const compactGuardIndex = sourceIndex(
    sendMessageSource,
    'if (isCompactComposerCommand(draftToSend)) {',
  );
  const clearIndex = sourceIndex(
    sendMessageSource,
    "clearRetryRowForThread(current, threadId)",
    compactGuardIndex,
  );
  const rpcIndex = sourceIndex(
    sendMessageSource,
    "await window.codexDesktop.compactThread(threadId);",
    clearIndex,
  );
  assert.ok(compactGuardIndex < clearIndex && clearIndex < rpcIndex);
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

test("compact convergence reuses an in-flight epoch-aware read instead of starting another", () => {
  const convergenceSource = appFunctionSource(
    "convergeSelectedThreadAfterCompaction",
    "updateSelectedComposerDraft",
  );

  assert.match(
    convergenceSource,
    /staleThreadHydrationIdsRef\.current\.add\(threadId\)/,
  );
  assert.match(
    convergenceSource,
    /if \(loadingThreadIdsRef\.current\.has\(threadId\)\) \{[\s\S]*return;/,
  );
  assert.match(convergenceSource, /void loadThread\(threadId\)/);
});

test("item completion and deltas advance the conversation epoch during initial hydration", () => {
  const itemNotificationSource = appCaseSource(
    'case "item/started":',
    'case "item/retracted":',
  );
  const agentDeltaSource = appCaseSource(
    'case "item/agentMessage/delta":',
    'case "item/commandExecution/outputDelta":',
  );
  const commandDeltaSource = appCaseSource(
    'case "item/commandExecution/outputDelta":',
    'default:',
  );

  assert.match(itemNotificationSource, /updateInitializedThreadLocally/);
  assert.match(agentDeltaSource, /updateInitializedThreadLocally/);
  assert.match(commandDeltaSource, /updateInitializedThreadLocally/);
});

test("read snapshot epochs track conversation updates instead of metadata updates", () => {
  const metadataUpdateSource = appFunctionSource(
    "updateThreadLocally",
    "updateInitializedThreadLocally",
  );
  const conversationUpdateSource = appFunctionSource(
    "updateInitializedThreadLocally",
    "replaceThreadWithPending",
  );
  const readReplaceSource = appFunctionSource(
    "replaceThreadWithPending",
    "upsertThreadWithPending",
  );
  const markThreadLiveSource = appFunctionSource(
    "markThreadLive",
    "bumpThreadConversationEpoch",
  );

  assert.doesNotMatch(metadataUpdateSource, /bumpThreadConversationEpoch/);
  assert.match(conversationUpdateSource, /bumpThreadConversationEpoch/);
  assert.match(
    readReplaceSource,
    /acceptAuthoritativeThreadSnapshot\(\s*existing,\s*thread,\s*pendingThreadUpdatesRef\.current,?\s*\)/,
  );
  assert.doesNotMatch(readReplaceSource, /upsertThread\(/);
  assert.match(readReplaceSource, /current\.find/);
  assert.doesNotMatch(markThreadLiveSource, /bumpThreadConversationEpoch/);
});

test("thread read snapshots replace the display baseline and discard covered pending updates", () => {
  const loadThreadSource = appFunctionSource(
    "loadThread",
    "submitNewThreadDraft",
  );

  assert.match(
    loadThreadSource,
    /replaceThreadWithPending\(current, payload\.thread, measurement\)/,
  );
  assert.doesNotMatch(
    loadThreadSource,
    /upsertThreadWithPending\(current, payload\.thread\)/,
  );
});

test("an applied authoritative read establishes a reusable live cache baseline", () => {
  const markThreadLoadedSource = appFunctionSource(
    "markThreadLoaded",
    "markThreadSubscribed",
  );
  const loadThreadSource = appFunctionSource(
    "loadThread",
    "submitNewThreadDraft",
  );

  assert.match(
    markThreadLoadedSource,
    /loadedThreadIdsRef\.current\.add\(threadId\);[\s\S]*markThreadLive\(threadId\);[\s\S]*staleThreadHydrationIdsRef\.current\.delete\(threadId\)/,
  );
  assert.ok(
    loadThreadSource.indexOf("markThreadLoaded(threadId)") <
      loadThreadSource.indexOf(
        "replaceThreadWithPending(current, payload.thread, measurement)",
      ),
  );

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
  const appSource = readFileSync(
    new URL("../App.tsx", import.meta.url),
    "utf8",
  );

  assert.doesNotMatch(appSource, /compactInitialAnchorLoad/);
  assert.doesNotMatch(appSource, /resolveConversationInitialAnchorForLoad/);
  assert.match(appSource, /focusedConversationItem=\{null\}/);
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
  const selectThreadSource = appFunctionSource("selectThread", "prepareThreadSelectionHydration");
  const prepareHydrationSource = appFunctionSource(
    "prepareThreadSelectionHydration",
    "handleServerRequest",
  );

  assert.match(
    selectThreadSource,
    /prepareThreadSelectionHydration\(threadId\)/,
  );
  assert.ok(
    selectThreadSource.indexOf("prepareThreadSelectionHydration(threadId)") <
      selectThreadSource.indexOf("setSelectedThreadId(threadId)"),
  );
  assert.match(
    prepareHydrationSource,
    /selectedThreadGenerationRef\.current \+= 1/,
  );
  assert.match(prepareHydrationSource, /decideThreadSelectionAction\(\{/);
  assert.match(prepareHydrationSource, /isHydrationStale:/);
  assert.match(
    prepareHydrationSource,
    /if \(requiresHydration\) \{[\s\S]*staleThreadHydrationIdsRef\.current\.add\(threadId\)/,
  );
  assert.match(
    prepareHydrationSource,
    /setIsSelectedThreadHydrationStale\(requiresHydration\)/,
  );
  assert.match(
    prepareHydrationSource,
    /setThreadSelectionActivation\(\(current\) => current \+ 1\)/,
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
      conversationEpochAtRequestStart: 0,
      currentConversationEpoch: 1,
    }),
    "conversationChanged",
  );

  assert.equal(
    resolveThreadReadSnapshotDecision({
      threadId: "thread-a",
      selectedThreadId: "thread-b",
      requestId: 2,
      latestRequestId: 2,
      selectionGeneration: 3,
      currentSelectionGeneration: 3,
      conversationEpochAtRequestStart: 0,
      currentConversationEpoch: 0,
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
      conversationEpochAtRequestStart: 0,
      currentConversationEpoch: 0,
    }),
    "superseded",
  );

  assert.equal(
    resolveThreadReadSnapshotDecision({
      threadId: "thread-a",
      selectedThreadId: "thread-a",
      requestId: 2,
      latestRequestId: 2,
      selectionGeneration: 3,
      currentSelectionGeneration: 3,
      conversationEpochAtRequestStart: 4,
      currentConversationEpoch: 4,
    }),
    "apply",
  );
});

test("thread read snapshots never overwrite newer live facts", () => {
  assert.equal(
    resolveThreadReadSnapshotDecision({
      threadId: "thread-a",
      selectedThreadId: "thread-a",
      requestId: 2,
      latestRequestId: 2,
      selectionGeneration: 3,
      currentSelectionGeneration: 3,
      conversationEpochAtRequestStart: 4,
      currentConversationEpoch: 5,
    }),
    "conversationChanged",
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
      conversationEpochAtRequestStart: 0,
      currentConversationEpoch: 0,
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
      conversationEpochAtRequestStart: 0,
      currentConversationEpoch: 0,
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
      conversationEpochAtRequestStart: 4,
      currentConversationEpoch: 4,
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

test("initial hydration epoch rejection retries within a bounded budget", () => {
  const decision = resolveThreadReadSnapshotDecision({
    threadId: "thread-a",
    selectedThreadId: "thread-a",
    requestId: 2,
    latestRequestId: 2,
    selectionGeneration: 3,
    currentSelectionGeneration: 3,
    conversationEpochAtRequestStart: 0,
    currentConversationEpoch: 1,
  });

  assert.equal(decision, "conversationChanged");
  assert.equal(
    shouldRetryThreadReadAfterConversationChange({
      decision,
      retryCount: 0,
      maxRetries: MAX_THREAD_READ_EPOCH_RETRIES,
    }),
    true,
  );
  assert.equal(
    shouldRetryThreadReadAfterConversationChange({
      decision,
      retryCount: MAX_THREAD_READ_EPOCH_RETRIES - 1,
      maxRetries: MAX_THREAD_READ_EPOCH_RETRIES,
    }),
    true,
  );
  assert.equal(
    shouldRetryThreadReadAfterConversationChange({
      decision,
      retryCount: MAX_THREAD_READ_EPOCH_RETRIES,
      maxRetries: MAX_THREAD_READ_EPOCH_RETRIES,
    }),
    false,
  );
  assert.equal(
    shouldRetryThreadReadAfterConversationChange({
      decision: "staleSelection",
      retryCount: 0,
      maxRetries: MAX_THREAD_READ_EPOCH_RETRIES,
    }),
    false,
  );
});

test("epoch retry exhaustion is scoped to one selection generation", () => {
  const retryState = {
    selectionGeneration: 3,
    retryCount: MAX_THREAD_READ_EPOCH_RETRIES,
  };

  assert.equal(
    hasExhaustedThreadReadEpochRetries({
      retryState,
      selectionGeneration: 3,
      maxRetries: MAX_THREAD_READ_EPOCH_RETRIES,
    }),
    true,
  );
  assert.equal(
    hasExhaustedThreadReadEpochRetries({
      retryState,
      selectionGeneration: 4,
      maxRetries: MAX_THREAD_READ_EPOCH_RETRIES,
    }),
    false,
  );
});

test("scheduled epoch retry remains bound to its request and retry state", () => {
  const baseInput = {
    isMounted: true,
    threadId: "thread-a",
    selectedThreadId: "thread-a",
    requestId: 4,
    latestRequestId: 4,
    selectionGeneration: 3,
    currentSelectionGeneration: 3,
    scheduledRetryState: {
      selectionGeneration: 3,
      retryCount: 2,
    },
    currentRetryState: {
      selectionGeneration: 3,
      retryCount: 2,
    },
    isHydrationStale: true,
  };

  assert.equal(shouldStartScheduledThreadReadRetry(baseInput), true);
  assert.equal(
    shouldStartScheduledThreadReadRetry({
      ...baseInput,
      latestRequestId: 5,
    }),
    false,
  );
  assert.equal(
    shouldStartScheduledThreadReadRetry({
      ...baseInput,
      currentRetryState: undefined,
      isHydrationStale: false,
    }),
    false,
  );
  assert.equal(
    shouldStartScheduledThreadReadRetry({
      ...baseInput,
      selectedThreadId: "thread-b",
    }),
    false,
  );
  assert.equal(
    shouldStartScheduledThreadReadRetry({
      ...baseInput,
      isMounted: false,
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
