import test from "node:test";
import assert from "node:assert/strict";

import {
  broadcastCloudAuthChanged,
  setCloudAuthStatusForTests,
  subscribeCloudAuthStatusForTests,
} from "./useCloudAuthStatus";

function installFakeWindow(
  cloudStatus?: () => Promise<{ loggedIn: boolean; username: string | null }>,
) {
  const listeners = new Map<string, Set<(event: Event) => void>>();
  const statusCalls: string[] = [];
  const fakeWindow = {
    codexDesktop: {
      cloudStatus: async () => {
        statusCalls.push("cloudStatus");
        return cloudStatus
          ? cloudStatus()
          : { loggedIn: false, username: null };
      },
    },
    addEventListener(type: string, listener: (event: Event) => void) {
      const current = listeners.get(type) ?? new Set();
      current.add(listener);
      listeners.set(type, current);
    },
    removeEventListener(type: string, listener: (event: Event) => void) {
      listeners.get(type)?.delete(listener);
    },
    dispatchEvent(event: Event) {
      for (const listener of listeners.get(event.type) ?? []) listener(event);
      return true;
    },
  };
  const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: fakeWindow,
  });
  return {
    statusCalls,
    restore() {
      if (previous) Object.defineProperty(globalThis, "window", previous);
      else Reflect.deleteProperty(globalThis, "window");
    },
  };
}

async function flushPromises() {
  await Promise.resolve();
  await Promise.resolve();
}

test("broadcastCloudAuthChanged refreshes once when listeners are present", async () => {
  const fake = installFakeWindow();
  setCloudAuthStatusForTests({ state: "loading", username: null });
  const unsubscribeFirst = subscribeCloudAuthStatusForTests(() => {});
  const unsubscribeSecond = subscribeCloudAuthStatusForTests(() => {});
  try {
    await flushPromises();
    fake.statusCalls.length = 0;

    broadcastCloudAuthChanged();
    await flushPromises();

    assert.deepEqual(fake.statusCalls, ["cloudStatus"]);
  } finally {
    unsubscribeFirst();
    unsubscribeSecond();
    fake.restore();
  }
});

test("only the first subscriber triggers a refresh", async () => {
  const fake = installFakeWindow();
  setCloudAuthStatusForTests({ state: "loading", username: null });
  const unsubscribeFirst = subscribeCloudAuthStatusForTests(() => {});
  try {
    await flushPromises();
    assert.deepEqual(fake.statusCalls, ["cloudStatus"]);

    const unsubscribeSecond = subscribeCloudAuthStatusForTests(() => {});
    await flushPromises();
    assert.deepEqual(fake.statusCalls, ["cloudStatus"]);
    unsubscribeSecond();
  } finally {
    unsubscribeFirst();
    fake.restore();
  }
});

test("a stale cloudStatus refresh cannot overwrite a direct auth status update", async () => {
  let resolveStatus: (
    value: { loggedIn: boolean; username: string | null },
  ) => void = () => {};
  const pendingStatus = new Promise<{
    loggedIn: boolean;
    username: string | null;
  }>((resolve) => {
    resolveStatus = resolve;
  });
  const fake = installFakeWindow(() => pendingStatus);
  setCloudAuthStatusForTests({ state: "loading", username: null });
  let notifications = 0;
  const unsubscribe = subscribeCloudAuthStatusForTests(() => {
    notifications += 1;
  });
  try {
    await flushPromises();
    assert.deepEqual(fake.statusCalls, ["cloudStatus"]);

    setCloudAuthStatusForTests({ state: "loggedIn", username: "alice" });
    assert.equal(notifications, 1);
    notifications = 0;

    resolveStatus({ loggedIn: false, username: null });
    await flushPromises();

    assert.equal(notifications, 0);
  } finally {
    unsubscribe();
    fake.restore();
  }
});

test("setCloudAuthStatus deduplicates identical updates", () => {
  setCloudAuthStatusForTests({ state: "loggedOut", username: null });
  let notifications = 0;
  const unsubscribe = subscribeCloudAuthStatusForTests(() => {
    notifications += 1;
  });
  try {
    setCloudAuthStatusForTests({ state: "loggedIn", username: "alice" });
    assert.equal(notifications, 1);
    setCloudAuthStatusForTests({ state: "loggedIn", username: "alice" });
    assert.equal(notifications, 1);
  } finally {
    unsubscribe();
  }
});
