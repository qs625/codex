import test from "node:test";
import assert from "node:assert/strict";

import { readSource, sourceSlice } from "../test/sourceAssertions";
import {
  createThreadHydrationGate,
  createThreadSubscriptionCoordinator,
} from "./threadHydrationGate";

const appSource = readSource(new URL("../App.tsx", import.meta.url));
const mainSource = readSource(new URL("../../electron/main.cjs", import.meta.url));

function harness({
  subscribeImpl,
  subscribed = new Set<string>(),
  readImpl,
}: {
  subscribeImpl?: (threadId: string) => Promise<{ thread?: unknown }>;
  subscribed?: Set<string>;
  readImpl?: (threadId: string) => Promise<{ thread?: unknown }>;
}) {
  const reads: string[] = [];
  const subscribes: string[] = [];
  const errors: unknown[] = [];
  const lifecycleSeen: unknown[] = [];
  const lifecycleAtStart = { type: "active" };
  const coordinator = createThreadSubscriptionCoordinator({
    isSubscribed: (threadId) => subscribed.has(threadId),
    lifecycleStatus: () => lifecycleAtStart,
    subscribeThread: (threadId) => {
      subscribes.push(threadId);
      return subscribeImpl
        ? subscribeImpl(threadId)
        : Promise.resolve({ thread: { id: threadId } });
    },
    onSubscribed: (threadId, _thread, lifecycleAtRequestStart) => {
      subscribed.add(threadId);
      lifecycleSeen.push(lifecycleAtRequestStart);
    },
    onError: (error) => {
      errors.push(error);
    },
  });

  // Stand-in for `loadThread`: announce, run the read, then finish.
  async function loadThread(threadId: string) {
    coordinator.beginHydration(threadId);
    try {
      reads.push(threadId);
      const response = readImpl
        ? await readImpl(threadId)
        : await Promise.resolve({ thread: { id: threadId } });
      subscribed.add(threadId);
      return response;
    } finally {
      coordinator.finishHydration(threadId);
    }
  }

  return {
    coordinator,
    reads,
    subscribes,
    errors,
    subscribed,
    loadThread,
    lifecycleSeen,
    lifecycleAtStart,
  };
}

const tick = () => new Promise<void>((resolve) => setImmediate(resolve));

test("opening an unloaded thread issues one read and no subscribe", async () => {
  const h = harness({});
  h.coordinator.reserveHydration("thread-a");
  const opening = h.loadThread("thread-a");
  const subscription = h.coordinator.ensureSubscribed("thread-a");
  await Promise.all([opening, subscription]);

  assert.deepEqual(h.reads, ["thread-a"]);
  assert.deepEqual(h.subscribes, []);
  assert.equal(await subscription, true);
});

test("a browser-related thread with no hydration read still subscribes", async () => {
  const h = harness({});
  assert.equal(await h.coordinator.ensureSubscribed("thread-b"), true);
  assert.deepEqual(h.subscribes, ["thread-b"]);
  assert.equal(h.subscribed.has("thread-b"), true);
});

test("a failed hydration that did not subscribe falls back to a real subscribe", async () => {
  const h = harness({});
  h.coordinator.reserveHydration("thread-c");
  const hydration = (async () => {
    h.coordinator.beginHydration("thread-c");
    try {
      throw new Error("thread read failed");
    } finally {
      h.coordinator.finishHydration("thread-c");
    }
  })().catch(() => undefined);
  const subscription = h.coordinator.ensureSubscribed("thread-c");
  await Promise.all([hydration, subscription]);

  assert.deepEqual(h.subscribes, ["thread-c"]);
  assert.equal(await subscription, true);
});

test("a superseded hydration that never subscribed falls back", async () => {
  const h = harness({});
  h.coordinator.reserveHydration("thread-d");
  // A stale snapshot discards the read without marking the thread subscribed.
  const hydration = (async () => {
    h.coordinator.beginHydration("thread-d");
    await tick();
    h.coordinator.finishHydration("thread-d");
  })();
  const subscription = h.coordinator.ensureSubscribed("thread-d");
  await Promise.all([hydration, subscription]);

  assert.deepEqual(h.subscribes, ["thread-d"]);
});

test("a hydration that never reaches loadThread does not hang subscribers", async () => {
  const h = harness({});
  h.coordinator.reserveHydration("thread-e");
  const subscription = h.coordinator.ensureSubscribed("thread-e");
  // The selection effect notices nothing is loading and drops the marker.
  h.coordinator.dropHydration("thread-e");
  assert.equal(await subscription, true);
  assert.deepEqual(h.subscribes, ["thread-e"]);
});

test("concurrent reads keep the marker until the last one finishes", async () => {
  const gate = createThreadHydrationGate();
  gate.begin("thread-f");
  gate.begin("thread-f");
  let settled = false;
  void gate.waitFor("thread-f")?.then(() => {
    settled = true;
  });

  gate.release("thread-f");
  await tick();
  assert.equal(settled, false, "a concurrent read must keep the marker alive");

  gate.release("thread-f");
  await tick();
  assert.equal(settled, true);
});

test("concurrent ensureSubscribed calls share one subscribe RPC", async () => {
  let release!: () => void;
  const pending = new Promise<void>((resolve) => {
    release = resolve;
  });
  const h = harness({
    subscribeImpl: async (threadId) => {
      await pending;
      return { thread: { id: threadId } };
    },
  });
  const first = h.coordinator.ensureSubscribed("thread-g");
  const second = h.coordinator.ensureSubscribed("thread-g");
  release();
  assert.deepEqual(await Promise.all([first, second]), [true, true]);
  assert.deepEqual(h.subscribes, ["thread-g"]);
});

test("a failed subscribe can be retried and surfaces the error", async () => {
  let attempts = 0;
  const h = harness({
    subscribeImpl: async (threadId) => {
      attempts += 1;
      if (attempts === 1) {
        throw new Error("subscribe failed");
      }
      return { thread: { id: threadId } };
    },
  });
  assert.equal(await h.coordinator.ensureSubscribed("thread-h"), false);
  assert.equal(h.errors.length, 1);
  assert.equal(await h.coordinator.ensureSubscribed("thread-h"), true);
  assert.deepEqual(h.subscribes, ["thread-h", "thread-h"]);
});

test("a removed thread never issues a subscribe and stays silent", async () => {
  const h = harness({});
  h.coordinator.reserveHydration("thread-i");
  const subscription = h.coordinator.ensureSubscribed("thread-i");
  h.coordinator.forget("thread-i");

  assert.equal(await subscription, false);
  assert.deepEqual(h.subscribes, []);
  assert.deepEqual(h.errors, []);
  assert.equal(await h.coordinator.ensureSubscribed("thread-i"), false);
  assert.deepEqual(h.subscribes, []);
});

test("switching selection drops other hydrations but keeps the new one", async () => {
  const h = harness({});
  h.coordinator.reserveHydration("thread-old");
  const stale = h.coordinator.ensureSubscribed("thread-old");
  h.coordinator.dropOtherHydrations("thread-new");

  assert.equal(await stale, true);
  assert.deepEqual(h.subscribes, ["thread-old"]);
});

test("forgetting one thread does not wake waiters of another thread", async () => {
  const gate = createThreadHydrationGate();
  gate.begin("thread-keep");
  gate.begin("thread-drop");
  let otherSettled = false;
  void gate.waitFor("thread-keep")?.then(() => {
    otherSettled = true;
  });

  gate.cancel("thread-drop");
  await tick();
  assert.equal(otherSettled, false, "another thread's waiter must stay pending");

  gate.release("thread-keep");
  await tick();
  assert.equal(otherSettled, true);
});

test("a reservation taken over by two reads keeps waiting until both release", async () => {
  const gate = createThreadHydrationGate();
  gate.reserve("thread-x");
  let settled = false;
  void gate.waitFor("thread-x")?.then(() => {
    settled = true;
  });
  // Reservation taken over by the first read, then a second concurrent read.
  gate.begin("thread-x");
  gate.begin("thread-x");
  gate.release("thread-x");
  await tick();
  assert.equal(settled, false, "the second read still owns the marker");
  gate.release("thread-x");
  await tick();
  assert.equal(settled, true);
});

test("cancel settles a thread even while several reads are in flight", async () => {
  const gate = createThreadHydrationGate();
  gate.begin("thread-y");
  gate.begin("thread-y");
  let settled = false;
  void gate.waitFor("thread-y")?.then(() => {
    settled = true;
  });
  await tick();
  assert.equal(settled, false);

  // A dropped selection must not leave a waiter blocked on a read whose result
  // will be discarded.
  gate.cancel("thread-y");
  await tick();
  assert.equal(settled, true);

  // Late finishes of the abandoned reads are no-ops, not double settles.
  gate.release("thread-y");
  gate.release("thread-y");
  await tick();
  assert.equal(settled, true);
});

test("dropping one thread's hydration leaves other threads untouched", async () => {
  const gate = createThreadHydrationGate();
  gate.begin("thread-keep");
  gate.begin("thread-drop");
  let keepSettled = false;
  void gate.waitFor("thread-keep")?.then(() => {
    keepSettled = true;
  });

  gate.cancel("thread-drop");
  await tick();
  assert.equal(keepSettled, false);
});

test("subscribe records the lifecycle status captured before the RPC", async () => {
  const h = harness({});
  await h.coordinator.ensureSubscribed("thread-life");
  assert.deepEqual(h.lifecycleSeen, [h.lifecycleAtStart]);
});

test("a subscribed thread that still carries a removal marker is treated as subscribed", async () => {
  const subscribed = new Set<string>();
  const h = harness({ subscribed });
  h.coordinator.forget("thread-j");
  assert.equal(await h.coordinator.ensureSubscribed("thread-j"), false);

  // `thread/started` subscribes the thread without going through hydration.
  subscribed.add("thread-j");
  assert.equal(await h.coordinator.ensureSubscribed("thread-j"), true);
  assert.deepEqual(h.subscribes, []);
});

test("App wires reserve, begin, finish, and removal through the coordinator", () => {
  const loadThread = sourceSlice(
    appSource,
    "  async function loadThread(",
    "  async function submitNewThreadDraft(",
  );
  assert.match(loadThread, /threadSubscriptionRef\.current\.beginHydration\(threadId\)/);
  assert.match(
    loadThread,
    /finally \{[\s\S]*threadSubscriptionRef\.current\.finishHydration\(threadId\)/,
  );
  const beginIndex = loadThread.indexOf("threadSubscriptionRef.current.beginHydration");
  const tryIndex = loadThread.indexOf("    try {");
  assert.ok(tryIndex !== -1 && beginIndex > tryIndex, "begin must be inside try");

  const prepare = sourceSlice(
    appSource,
    "  function prepareThreadSelectionHydration(",
    "  function handleServerRequest(",
  );
  assert.match(prepare, /threadSubscriptionRef\.current\.reserveHydration\(threadId\)/);
  assert.match(
    prepare,
    /threadSubscriptionRef\.current\.dropOtherHydrations\(threadId\)/,
  );

  const remove = sourceSlice(
    appSource,
    "  function removeThreadLocally(",
    "  function updateThreadLifecycleStatusLocally(",
  );
  assert.match(remove, /threadSubscriptionRef\.current\.forget\(threadId\)/);

  const ensure = sourceSlice(
    appSource,
    "  async function ensureThreadSubscribed(",
    "  function updateThreadLocally(",
  );
  assert.match(ensure, /threadSubscriptionRef\.current\.ensureSubscribed\(threadId\)/);
});

test("a hydration read that stands in for subscribe keeps run-config bookkeeping", () => {
  const readThread = sourceSlice(
    mainSource,
    "async function readThread(",
    "async function subscribeThread(",
  );
  assert.match(readThread, /rememberThreadRuntime\(/);
  assert.match(
    readThread,
    /resolveRuntimeForResume\(\s*threadRuntimeById\.get\(threadId\)/,
  );
});
