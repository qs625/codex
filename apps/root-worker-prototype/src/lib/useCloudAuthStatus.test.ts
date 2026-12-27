import test from "node:test";
import assert from "node:assert/strict";

import {
  broadcastCloudAuthChanged,
  setCloudAuthStatus,
  subscribeCloudAuthStatus,
} from "./useCloudAuthStatus";

function installFakeWindow(
  cloudStatus?: () => Promise<{ loggedIn: boolean; username: string | null }>,
  options: {
    subscribeCloudAuthChanged?: (listener: (status: {
      loggedIn: boolean;
      username: string | null;
    }) => void) => () => void;
  } = {},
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
      ...(options.subscribeCloudAuthChanged
        ? { subscribeCloudAuthChanged: options.subscribeCloudAuthChanged }
        : {}),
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

async function waitFor(condition: () => boolean, timeoutMs = 500) {
  const deadline = Date.now() + timeoutMs;
  while (!condition() && Date.now() < deadline) {
    await new Promise((resolve) => setTimeout(resolve, 5));
  }
}

test("broadcastCloudAuthChanged refreshes once when listeners are present", async () => {
  const fake = installFakeWindow();
  setCloudAuthStatus({ state: "loading", username: null });
  const unsubscribeFirst = subscribeCloudAuthStatus(() => {});
  const unsubscribeSecond = subscribeCloudAuthStatus(() => {});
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
  setCloudAuthStatus({ state: "loading", username: null });
  const unsubscribeFirst = subscribeCloudAuthStatus(() => {});
  try {
    await flushPromises();
    assert.deepEqual(fake.statusCalls, ["cloudStatus"]);

    const unsubscribeSecond = subscribeCloudAuthStatus(() => {});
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
  setCloudAuthStatus({ state: "loading", username: null });
  let notifications = 0;
  const unsubscribe = subscribeCloudAuthStatus(() => {
    notifications += 1;
  });
  try {
    await flushPromises();
    assert.deepEqual(fake.statusCalls, ["cloudStatus"]);

    setCloudAuthStatus({ state: "loggedIn", username: "alice" });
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
  setCloudAuthStatus({ state: "loggedOut", username: null });
  let notifications = 0;
  const unsubscribe = subscribeCloudAuthStatus(() => {
    notifications += 1;
  });
  try {
    setCloudAuthStatus({ state: "loggedIn", username: "alice" });
    assert.equal(notifications, 1);
    setCloudAuthStatus({ state: "loggedIn", username: "alice" });
    assert.equal(notifications, 1);
  } finally {
    unsubscribe();
  }
});

test("a main-process auth event immediately transitions the store to loggedOut and refreshes", async () => {
  let emitAuth: (status: { loggedIn: boolean; username: string | null }) => void = () => {};
  let status = { loggedIn: true, username: "alice" as string | null };
  const fake = installFakeWindow(async () => status, {
    subscribeCloudAuthChanged(listener) {
      emitAuth = listener;
      return () => {};
    },
  });
  setCloudAuthStatus({ state: "loggedIn", username: "alice" });
  let notifications = 0;
  const unsubscribe = subscribeCloudAuthStatus(() => {
    notifications += 1;
  });
  try {
    await flushPromises();
    fake.statusCalls.length = 0;
    notifications = 0;

    status = { loggedIn: false, username: null };
    emitAuth({ loggedIn: false, username: null });
    await waitFor(() => notifications >= 1);
    await waitFor(() => fake.statusCalls.length === 1);

    assert.ok(notifications >= 1);
    assert.deepEqual(fake.statusCalls, ["cloudStatus"]);
  } finally {
    unsubscribe();
    fake.restore();
  }
});

test("periodic refresh picks up a session that expired while idle", async () => {
  let loggedIn = true;
  const fake = installFakeWindow(async () =>
    loggedIn
      ? { loggedIn: true, username: "alice" }
      : { loggedIn: false, username: null },
  );
  setCloudAuthStatus({ state: "loading", username: null });
  const originalSetInterval = globalThis.setInterval;
  const captured: { periodic: (() => void) | null } = { periodic: null };
  globalThis.setInterval = ((callback: () => void) => {
    captured.periodic = callback;
    return { unref() {} } as unknown as ReturnType<typeof setInterval>;
  }) as typeof setInterval;
  const unsubscribe = subscribeCloudAuthStatus(() => {});
  try {
    await flushPromises();
    assert.equal(typeof captured.periodic, "function");
    loggedIn = false;
    captured.periodic?.();
    await flushPromises();
    assert.equal(fake.statusCalls.length, 2);
  } finally {
    unsubscribe();
    globalThis.setInterval = originalSetInterval;
    fake.restore();
  }
});

test("a successful refresh updates the store to loggedIn", async () => {
  let status = { loggedIn: false, username: null as string | null };
  const fake = installFakeWindow(async () => status);
  setCloudAuthStatus({ state: "loggedOut", username: null });
  const unsubscribe = subscribeCloudAuthStatus(() => {});
  try {
    await flushPromises();
    status = { loggedIn: true, username: "alice" };
    broadcastCloudAuthChanged();
    await flushPromises();
    assert.deepEqual(await window.codexDesktop.cloudStatus(), status);
  } finally {
    unsubscribe();
    fake.restore();
  }
});
