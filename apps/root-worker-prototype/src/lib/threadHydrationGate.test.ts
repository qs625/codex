import test from "node:test";
import assert from "node:assert/strict";

import { readSource, sourceIndex, sourceSlice } from "../test/sourceAssertions";
import {
  createThreadHydrationGate,
  shouldDeferSubscribeToHydration,
} from "./threadHydrationGate";

const appSource = readSource(new URL("../App.tsx", import.meta.url));
const mainSource = readSource(new URL("../../electron/main.cjs", import.meta.url));

test("opening an unloaded thread issues one thread/read instead of a hydration read plus a subscribe read", async () => {
  const gate = createThreadHydrationGate();
  const readCalls: string[] = [];
  let subscribeCalls = 0;
  const subscribed = new Set<string>();
  let markHydrationSubscribed = true;

  // `loadThread` announces its read synchronously, then awaits the RPC.
  async function loadThread(threadId: string) {
    gate.begin(threadId);
    try {
      readCalls.push(`read:${threadId}`);
      await new Promise((resolve) => setTimeout(resolve, 5));
      if (markHydrationSubscribed) {
        subscribed.add(threadId);
      }
    } finally {
      gate.release(threadId);
    }
  }

  async function ensureThreadSubscribed(threadId: string) {
    if (subscribed.has(threadId)) {
      return true;
    }
    const pendingHydration = gate.waitFor(threadId);
    const deferred =
      pendingHydration &&
      shouldDeferSubscribeToHydration({
        isSubscribed: subscribed.has(threadId),
        isHydrationPending: true,
      })
        ? pendingHydration.then(() => subscribed.has(threadId))
        : Promise.resolve(false);
    const alreadySubscribed = await deferred;
    if (alreadySubscribed) {
      return true;
    }
    subscribeCalls += 1;
    readCalls.push(`subscribe:${threadId}`);
    subscribed.add(threadId);
    return true;
  }

  // `prepareThreadSelectionHydration` announces the hydration before React
  // runs the browser-panel effect that requests a subscription.
  gate.begin("thread-a");
  const hydration = loadThread("thread-a");
  const subscription = ensureThreadSubscribed("thread-a");
  await Promise.all([hydration, subscription]);

  assert.deepEqual(readCalls, ["read:thread-a"]);
  assert.equal(subscribeCalls, 0, "the subscribe path must reuse the hydration read");
  assert.equal(subscribed.has("thread-a"), true);
});

test("a browser-related thread with no hydration read still subscribes", async () => {
  const gate = createThreadHydrationGate();
  const readCalls: string[] = [];
  const subscribed = new Set<string>();

  async function ensureThreadSubscribed(threadId: string) {
    if (subscribed.has(threadId)) {
      return true;
    }
    const pendingHydration = gate.waitFor(threadId);
    const deferred =
      pendingHydration &&
      shouldDeferSubscribeToHydration({
        isSubscribed: subscribed.has(threadId),
        isHydrationPending: true,
      })
        ? pendingHydration.then(() => subscribed.has(threadId))
        : Promise.resolve(false);
    const alreadySubscribed = await deferred;
    if (alreadySubscribed) {
      return true;
    }
    readCalls.push(`subscribe:${threadId}`);
    subscribed.add(threadId);
    return true;
  }

  await ensureThreadSubscribed("thread-b");

  assert.deepEqual(readCalls, ["subscribe:thread-b"]);
  assert.equal(subscribed.has("thread-b"), true);
});

test("a stale or superseded hydration that did not subscribe falls back to a real subscribe", async () => {
  const gate = createThreadHydrationGate();
  const readCalls: string[] = [];
  const subscribed = new Set<string>();

  async function loadThread(threadId: string, applySnapshot: boolean) {
    gate.begin(threadId);
    try {
      readCalls.push(`read:${threadId}`);
      await new Promise((resolve) => setTimeout(resolve, 5));
      if (applySnapshot) {
        subscribed.add(threadId);
      }
    } finally {
      gate.release(threadId);
    }
  }

  async function ensureThreadSubscribed(threadId: string) {
    if (subscribed.has(threadId)) {
      return true;
    }
    const pendingHydration = gate.waitFor(threadId);
    const deferred =
      pendingHydration &&
      shouldDeferSubscribeToHydration({
        isSubscribed: subscribed.has(threadId),
        isHydrationPending: true,
      })
        ? pendingHydration.then(() => subscribed.has(threadId))
        : Promise.resolve(false);
    const alreadySubscribed = await deferred;
    if (alreadySubscribed) {
      return true;
    }
    readCalls.push(`subscribe:${threadId}`);
    subscribed.add(threadId);
    return true;
  }

  gate.begin("thread-c");
  const hydration = loadThread("thread-c", false);
  const subscription = ensureThreadSubscribed("thread-c");
  await Promise.all([hydration, subscription]);

  assert.deepEqual(readCalls, ["read:thread-c", "subscribe:thread-c"]);
  assert.equal(subscribed.has("thread-c"), true);
});

test("App wires hydration announcement, deferred subscribe, and release on every exit", () => {
  const loadThread = sourceSlice(
    appSource,
    "  async function loadThread(",
    "  async function openWorkspaceProject(",
  );
  assert.match(
    loadThread,
    /threadHydrationGateRef\.current\.begin\(threadId\)/,
  );
  assert.match(
    loadThread,
    /finally \{[\s\S]*threadHydrationGateRef\.current\.release\(threadId\)/,
  );

  const prepare = sourceSlice(
    appSource,
    "  function prepareThreadSelectionHydration(",
    "  function handleServerRequest(",
  );
  assert.match(
    prepare,
    /threadHydrationGateRef\.current\.releaseAllExcept\(threadId\)/,
  );
  assert.match(prepare, /threadHydrationGateRef\.current\.begin\(threadId\)/);

  const ensureSubscribed = sourceSlice(
    appSource,
    "  async function ensureThreadSubscribed(",
    "  function subscribeThreadNow(",
  );
  const waitIndex = sourceIndex(
    ensureSubscribed,
    "threadHydrationGateRef.current.waitFor(threadId)",
  );
  const deferIndex = sourceIndex(
    ensureSubscribed,
    "shouldDeferSubscribeToHydration({",
    waitIndex,
  );
  const fallbackIndex = sourceIndex(
    ensureSubscribed,
    "subscribeThreadNow(threadId)",
    deferIndex,
  );
  assert.ok(
    waitIndex < deferIndex && deferIndex < fallbackIndex,
    "the subscribe path must wait on hydration, then fall back to a real subscribe",
  );

  const selectionEffect = sourceSlice(
    appSource,
    'if (action === "readAndSubscribe") {',
    "  }, [selectedThreadId, threadSelectionActivation, threads]);",
  );
  assert.match(
    selectionEffect,
    /if \(!loadingThreadIdsRef\.current\.has\(selectedThreadId\)\) \{\s*threadHydrationGateRef\.current\.release\(selectedThreadId\);/,
    "a hydration marker that no read will consume must be released so subscribers fall back",
  );
});

test("a hydration read that stands in for subscribe keeps run-config bookkeeping", () => {
  const readThread = sourceSlice(
    mainSource,
    "async function readThread(",
    "async function subscribeThread(",
  );
  assert.match(
    readThread,
    /rememberThreadRuntime\(/,
    "readThread must record the runtime like subscribeThread so threadRuntimeById is unchanged",
  );
  assert.match(
    readThread,
    /resolveRuntimeForResume\(\s*threadRuntimeById\.get\(threadId\)/,
  );
});
