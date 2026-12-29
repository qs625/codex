import test from "node:test";
import assert from "node:assert/strict";
import { createClientUpdateStore } from "./clientUpdateStore";
import type { ClientUpdateCheckState } from "./clientUpdate";

function available(version = "1.0.1"): ClientUpdateCheckState {
  return {
    kind: "available",
    version,
    zipUrl: "https://example.test/app.zip",
    sha512: "abc==",
  };
}

function installFakeBrowser() {
  const previousWindow = Object.getOwnPropertyDescriptor(globalThis, "window");
  const previousDocument = Object.getOwnPropertyDescriptor(globalThis, "document");
  const fakeWindow = { addEventListener() {}, removeEventListener() {} };
  const fakeDocument = {
    visibilityState: "visible",
    addEventListener() {},
    removeEventListener() {},
  };
  Object.defineProperty(globalThis, "window", { configurable: true, value: fakeWindow });
  Object.defineProperty(globalThis, "document", { configurable: true, value: fakeDocument });
  return {
    restore() {
      if (previousWindow) Object.defineProperty(globalThis, "window", previousWindow);
      else Reflect.deleteProperty(globalThis, "window");
      if (previousDocument) Object.defineProperty(globalThis, "document", previousDocument);
      else Reflect.deleteProperty(globalThis, "document");
    },
  };
}

async function waitFor(check: () => boolean, label: string) {
  for (let attempt = 0; attempt < 20; attempt += 1) {
    if (check()) {
      return;
    }
    await Promise.resolve();
  }
  assert.fail(`timed out waiting for ${label}`);
}

test("shared update store keeps one snapshot and one scheduler across consumers", async () => {
  const browser = installFakeBrowser();
  let checks = 0;
  let cleared = 0;
  try {
    const store = createClientUpdateStore({
      check: async () => {
        checks += 1;
        return available();
      },
      install: async () => ({
        kind: "installed",
        activationId: "capsule-1",
        restartRequired: true,
        restartSuggested: false,
      }),
      scheduleInterval: () => 7,
      cancelInterval: () => {
        cleared += 1;
      },
    });
    const snapshots: number[] = [];
    const unsubscribeA = store.subscribe(() => snapshots.push(snapshots.length + 1));
    const unsubscribeB = store.subscribe(() => snapshots.push(snapshots.length + 1));

    // Sidebar + Application page each retain the scheduler: only one starts.
    const releaseA = store.retainScheduler();
    const releaseB = store.retainScheduler();
    await waitFor(() => store.getSnapshot().checkState?.kind === "available", "initial check");
    assert.equal(checks, 1, "one scheduler serves both entries");
    assert.equal(store.getSnapshot().checkState?.kind, "available");

    // Installing through the shared store updates the single snapshot seen by both.
    await store.install();
    const shared = store.getSnapshot();
    assert.equal(shared.installState?.kind, "installed");
    assert.equal(shared.installing, false);
    assert.ok(snapshots.length >= 3, "both subscribers were notified");

    // Releasing one consumer keeps the scheduler alive for the other.
    releaseA();
    assert.equal(cleared, 0);
    releaseB();
    assert.equal(cleared, 1, "last release disposes the single scheduler");
    unsubscribeA();
    unsubscribeB();
  } finally {
    browser.restore();
  }
});

test("shared update store surfaces restart failure and clears it on retry", async () => {
  const browser = installFakeBrowser();
  try {
    let relaunchCalls = 0;
    const store = createClientUpdateStore({
      check: async () => available(),
      install: async () => ({
        kind: "installed",
        activationId: "capsule-1",
        restartRequired: true,
        restartSuggested: false,
      }),
      relaunch: async () => {
        relaunchCalls += 1;
        return relaunchCalls === 1
          ? { ok: false as const, message: "Could not restart the application" }
          : { ok: true as const, relaunching: true as const };
      },
      scheduleInterval: () => 7,
      cancelInterval: () => {},
    });
    const release = store.retainScheduler();
    await waitFor(() => store.getSnapshot().checkState?.kind === "available", "initial check");
    await store.install();

    const failed = await store.restart();
    assert.equal(failed?.ok, false);
    assert.equal(store.getSnapshot().restarting, false);
    assert.equal(store.getSnapshot().restartError, "Could not restart the application");

    const retried = await store.restart();
    assert.equal(retried?.ok, true);
    assert.equal(store.getSnapshot().restarting, true);
    assert.equal(store.getSnapshot().restartError, null, "retry clears the restart error");
    assert.equal(relaunchCalls, 2);
    release();
  } finally {
    browser.restore();
  }
});
