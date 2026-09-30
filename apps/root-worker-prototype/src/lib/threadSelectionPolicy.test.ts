import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

import {
  decideThreadSelectionAction,
  isSelectedThreadLoading,
  nextThreadReadRequestId,
  shouldApplyThreadReadSnapshot,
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

function appSourceBetween(startPattern: string, endPattern: string) {
  const appSource = readFileSync(
    new URL("../App.tsx", import.meta.url),
    "utf8",
  );
  const start = appSource.indexOf(startPattern);
  assert.notEqual(start, -1);
  const end = appSource.indexOf(endPattern, start);
  assert.notEqual(end, -1);
  return appSource.slice(start, end);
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

test("running plan updates do not start read hydration that can race live deltas", () => {
  const planUpdateSource = appCaseSource(
    'case "turn/plan/updated": {',
    'case "skills/changed": {',
  );

  assert.match(planUpdateSource, /updateThreadPlanLocally\(notification\)/);
  assert.doesNotMatch(planUpdateSource, /loadThread\(/);
});

test("live turn and compact item notifications do not start read hydration", () => {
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
  assert.match(itemNotificationSource, /updateThreadItem/);
  assert.doesNotMatch(itemNotificationSource, /loadThread\(/);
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
    /applyQueuedThreadUpdates\(\s*normalizeThreadSnapshot\(thread\),?\s*\)/,
  );
  assert.doesNotMatch(readReplaceSource, /upsertThread\(/);
  assert.doesNotMatch(readReplaceSource, /mergeThreadSnapshot/);
  assert.doesNotMatch(readReplaceSource, /candidate\.turns/);
  assert.doesNotMatch(markThreadLiveSource, /bumpThreadConversationEpoch/);
});

test("thread read snapshots replace the display baseline before pending live replay", () => {
  const loadThreadSource = appFunctionSource(
    "loadThread",
    "openWorkspaceProject",
  );

  assert.match(
    loadThreadSource,
    /replaceThreadWithPending\(current, payload\.thread\)/,
  );
  assert.doesNotMatch(
    loadThreadSource,
    /upsertThreadWithPending\(current, payload\.thread\)/,
  );
});

test("compact initial anchor cleanup uses guarded state updaters", () => {
  const appSource = readFileSync(
    new URL("../App.tsx", import.meta.url),
    "utf8",
  );
  const focusedCleanupSource = appFunctionSource(
    "clearFocusedConversationItem",
    "clearCompactInitialAnchorLoad",
  );
  const anchorCleanupSource = appFunctionSource(
    "clearCompactInitialAnchorLoad",
    "clearCompactInitialAnchorLoadForThread",
  );
  const anchorThreadCleanupSource = appSourceBetween(
    "function clearCompactInitialAnchorLoadForThread",
    "threadsRef.current",
  );

  assert.match(focusedCleanupSource, /setFocusedConversationItem/);
  assert.match(focusedCleanupSource, /current === null \? current : null/);
  assert.match(anchorCleanupSource, /setCompactInitialAnchorLoad/);
  assert.match(anchorCleanupSource, /current === null \? current : null/);
  assert.match(anchorThreadCleanupSource, /setCompactInitialAnchorLoad/);
  assert.match(anchorThreadCleanupSource, /current\?\.threadId === threadId/);
  assert.match(anchorThreadCleanupSource, /\? null : current/);
  assert.doesNotMatch(appSource, /setFocusedConversationItem\(null\)/);
  assert.doesNotMatch(appSource, /setCompactInitialAnchorLoad\(null\)/);
});

test("selection policy does nothing for a loaded and subscribed thread", () => {
  assert.equal(
    decideThreadSelectionAction({
      selectedThreadId: "thread-1",
      hasLocalThread: true,
      isLoaded: true,
      isSubscribed: true,
      isLoading: false,
      hasLiveCache: false,
    }),
    "none",
  );
});

test("selection policy uses loaded subscribed threads as fresh on selection change", () => {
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
    "none",
  );
});

test("selection policy trusts subscribed live cache updates when switching back", () => {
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

test("selection policy does not duplicate refresh for selected thread already loading", () => {
  assert.equal(
    decideThreadSelectionAction({
      selectedThreadId: "thread-1",
      hasLocalThread: true,
      isLoaded: true,
      isSubscribed: true,
      isLoading: true,
      hasLiveCache: false,
      selectionChanged: true,
    }),
    "none",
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
    shouldApplyThreadReadSnapshot({
      threadId: "thread-a",
      selectedThreadId: "thread-a",
      requestId: 2,
      latestRequestId: 2,
      wasLoadedAtRequestStart: false,
      conversationEpochAtRequestStart: 0,
      currentConversationEpoch: 1,
    }),
    true,
  );

  assert.equal(
    shouldApplyThreadReadSnapshot({
      threadId: "thread-a",
      selectedThreadId: "thread-b",
      requestId: 2,
      latestRequestId: 2,
      wasLoadedAtRequestStart: false,
      conversationEpochAtRequestStart: 0,
      currentConversationEpoch: 0,
    }),
    false,
  );

  assert.equal(
    shouldApplyThreadReadSnapshot({
      threadId: "thread-a",
      selectedThreadId: "thread-a",
      requestId: 1,
      latestRequestId: 2,
      wasLoadedAtRequestStart: false,
      conversationEpochAtRequestStart: 0,
      currentConversationEpoch: 0,
    }),
    false,
  );

  assert.equal(
    shouldApplyThreadReadSnapshot({
      threadId: "thread-a",
      selectedThreadId: "thread-a",
      requestId: 2,
      latestRequestId: 2,
      wasLoadedAtRequestStart: true,
      conversationEpochAtRequestStart: 4,
      currentConversationEpoch: 4,
    }),
    true,
  );
});

test("loaded thread read snapshots do not overwrite newer live facts", () => {
  assert.equal(
    shouldApplyThreadReadSnapshot({
      threadId: "thread-a",
      selectedThreadId: "thread-a",
      requestId: 2,
      latestRequestId: 2,
      wasLoadedAtRequestStart: true,
      conversationEpochAtRequestStart: 4,
      currentConversationEpoch: 5,
    }),
    false,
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
    shouldApplyThreadReadSnapshot({
      threadId: "thread-a",
      selectedThreadId: "thread-a",
      requestId: threadARequestId,
      latestRequestId: requestIdsByThreadId.get("thread-a") ?? null,
      wasLoadedAtRequestStart: false,
      conversationEpochAtRequestStart: 0,
      currentConversationEpoch: 0,
    }),
    true,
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
