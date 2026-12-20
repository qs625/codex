import test from "node:test";
import assert from "node:assert/strict";

import {
  broadcastCloudAuthChanged,
  setCloudAuthStatusForTests,
  subscribeCloudAuthStatusForTests,
} from "./useCloudAuthStatus";

function installFakeWindow() {
  const listeners = new Map<string, Set<(event: Event) => void>>();
  const statusCalls: string[] = [];
  const fakeWindow = {
    codexDesktop: {
      cloudStatus: async () => {
        statusCalls.push("cloudStatus");
        return { loggedIn: false, username: null };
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
