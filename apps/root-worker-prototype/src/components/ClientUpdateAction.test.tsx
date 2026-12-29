import test from "node:test";
import assert from "node:assert/strict";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { localeStore } from "../i18n";
import { assertCssDeclarations, readCss } from "../test/cssSource";
import { jsxElements, parseSourceFile } from "../test/tsxSource";
import type { ClientUpdateCheckState } from "../lib/clientUpdate";

(globalThis as typeof globalThis & { React: typeof React }).React = React;
const {
  CLIENT_UPDATE_CHECK_INTERVAL_MS,
  CLIENT_UPDATE_FOCUS_MIN_INTERVAL_MS,
  ClientUpdateAction,
  clientUpdateActionView,
  startClientUpdateCheckScheduler,
} = await import("./ClientUpdateAction");

function available(version = "1.0.1"): ClientUpdateCheckState {
  return {
    kind: "available",
    version,
    zipUrl: "https://example.test/app.zip",
    sha512: "abc==",
  };
}

test("ClientUpdateAction view is hidden unless an update is available", () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const base = {
      installState: null,
      installing: false,
      restarting: false,
      webRuntime: false,
    };
    assert.deepEqual(
      clientUpdateActionView({ ...base, checkState: { kind: "upToDate" } }),
      { mode: "hidden", label: "", actionLabel: "", disabled: true },
    );
    assert.deepEqual(
      clientUpdateActionView({
        ...base,
        checkState: { kind: "unavailable", reason: "disabled" },
      }),
      { mode: "hidden", label: "", actionLabel: "", disabled: true },
    );
    assert.deepEqual(
      clientUpdateActionView({
        ...base,
        checkState: { kind: "error", message: "Could not check for updates" },
      }),
      { mode: "hidden", label: "", actionLabel: "", disabled: true },
    );
    assert.deepEqual(
      clientUpdateActionView({ ...base, checkState: available("1.0.1") }),
      {
        mode: "install",
        label: "Update available: v1.0.1",
        actionLabel: "Update",
        disabled: false,
      },
    );
    assert.deepEqual(
      clientUpdateActionView({
        ...base,
        checkState: available("1.0.1"),
        installing: true,
      }),
      {
        mode: "installing",
        label: "Downloading…",
        actionLabel: "Downloading…",
        disabled: true,
      },
    );
    assert.deepEqual(
      clientUpdateActionView({
        ...base,
        checkState: available("1.0.1"),
        installState: {
          kind: "installed",
          restartRequired: true,
          restartSuggested: true,
        },
      }),
      { mode: "restart", label: "Restart", actionLabel: "Restart", disabled: false },
    );
    assert.deepEqual(
      clientUpdateActionView({
        ...base,
        checkState: available("1.0.1"),
        installState: {
          kind: "installed",
          restartRequired: true,
          restartSuggested: true,
        },
        restarting: true,
      }),
      {
        mode: "restarting",
        label: "Restarting…",
        actionLabel: "Restarting…",
        disabled: true,
      },
    );
    assert.equal(
      clientUpdateActionView({ ...base, checkState: available(), webRuntime: true }).mode,
      "hidden",
    );
    assert.equal(
      clientUpdateActionView({ ...base, checkState: { kind: "upToDate" }, installing: true }).mode,
      "hidden",
    );
  } finally {
    localeStore.setPreference(previous);
  }
});

test("ClientUpdateAction localizes the available and restart labels", () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("zh-CN");
  try {
    const view = clientUpdateActionView({
      checkState: available("1.0.1"),
      installState: null,
      installing: false,
      restarting: false,
      webRuntime: false,
    });
    assert.equal(view.label, "有新版本 v1.0.1");
    assert.equal(view.actionLabel, "更新");
    assert.equal(
      clientUpdateActionView({
        checkState: available("1.0.1"),
        installState: { kind: "installed", restartRequired: true, restartSuggested: true },
        installing: false,
        restarting: false,
        webRuntime: false,
      }).label,
      "重启",
    );
  } finally {
    localeStore.setPreference(previous);
  }
});

test("ClientUpdateAction renders no action until an update is available", () => {
  const markup = renderToStaticMarkup(<ClientUpdateAction />);
  assert.equal(markup, "");
  const source = parseSourceFile(new URL("./ClientUpdateAction.tsx", import.meta.url));
  assert.equal(jsxElements(source, "Button").length, 1);
  assert.match(source.getText(), /view\.mode === "hidden"[\s\S]*return null/);
  assert.match(source.getText(), /requestClientUpdateInstall\(checkState\)/);
  assert.match(source.getText(), /requestClientUpdateRelaunch\(\)/);
  assert.match(source.getText(), /startClientUpdateCheckScheduler\(/);
  assert.match(source.getText(), /clientUpdateView\(/);
  const preferences = parseSourceFile(new URL("./AppPreferences.tsx", import.meta.url));
  const updateAction = jsxElements(preferences, "ClientUpdateAction")[0];
  const settingsButton = jsxElements(preferences, "button")[0];
  assert.ok(updateAction, "AppPreferences renders the compact update action");
  assert.ok(settingsButton, "AppPreferences renders the settings button");
  assert.ok(
    settingsButton.getStart() < updateAction.getStart(),
    "the update action follows the settings button in the same row",
  );
  assert.match(settingsButton.getText(), /className="sidebar-footer"/);
  const css = readCss(new URL("./AppPreferences.css", import.meta.url));
  assertCssDeclarations(css, ".app-preferences", {
    display: "flex",
    "align-items": "center",
    "border-top": "1px solid rgba(0, 0, 0, 0.08)",
  });
  assertCssDeclarations(css, ".app-preferences > .sidebar-footer", {
    "border-top": "0",
  });
  assertCssDeclarations(css, ".app-update-action", {
    flex: "0 1 auto",
    "min-width": "0",
    "padding-right": "10px",
  });
  assertCssDeclarations(css, ".app-update-action-label", {
    "text-overflow": "ellipsis",
    "white-space": "nowrap",
  });
});

test("ClientUpdateAction runs initial, interval, focus-throttled and deduplicated checks", async () => {
  const listeners = new Map<string, Set<() => void>>();
  const previousWindow = Object.getOwnPropertyDescriptor(globalThis, "window");
  const previousDocument = Object.getOwnPropertyDescriptor(globalThis, "document");
  const fakeWindow = {
    addEventListener(type: string, listener: () => void) {
      const current = listeners.get(type) ?? new Set();
      current.add(listener);
      listeners.set(type, current);
    },
    removeEventListener(type: string, listener: () => void) {
      listeners.get(type)?.delete(listener);
    },
  };
  const fakeDocument = {
    visibilityState: "visible",
    addEventListener(type: string, listener: () => void) {
      const current = listeners.get(type) ?? new Set();
      current.add(listener);
      listeners.set(type, current);
    },
    removeEventListener(type: string, listener: () => void) {
      listeners.get(type)?.delete(listener);
    },
  };
  Object.defineProperty(globalThis, "window", { configurable: true, value: fakeWindow });
  Object.defineProperty(globalThis, "document", { configurable: true, value: fakeDocument });

  let checks = 0;
  const handles: {
    resolveFirst?: (state: ClientUpdateCheckState) => void;
    intervalCallback?: () => void;
  } = {};
  let cleared = false;
  let currentTime = 1_000_000;
  const states: ClientUpdateCheckState[] = [];
  try {
    const scheduler = startClientUpdateCheckScheduler({
      check: () => {
        checks += 1;
        if (checks === 1) {
          return new Promise<ClientUpdateCheckState>((resolve) => {
            handles.resolveFirst = resolve;
          });
        }
        return Promise.resolve(available("1.0.2"));
      },
      onState: (state) => states.push(state),
      scheduleInterval: (callback, ms) => {
        assert.equal(ms, CLIENT_UPDATE_CHECK_INTERVAL_MS);
        handles.intervalCallback = callback;
        return 7;
      },
      cancelInterval: (handle) => {
        assert.equal(handle, 7);
        cleared = true;
      },
      now: () => currentTime,
    });

    assert.equal(checks, 1, "starts one check immediately");
    assert.equal(typeof handles.intervalCallback, "function");

    // A focus while the initial check is still in flight must not duplicate it.
    listeners.get("focus")?.forEach((listener) => listener());
    assert.equal(checks, 1);

    handles.resolveFirst?.(available("1.0.1"));
    await Promise.resolve();
    await Promise.resolve();
    assert.equal(states.length, 1);

    // Within five minutes, focus does not trigger another check.
    currentTime += CLIENT_UPDATE_FOCUS_MIN_INTERVAL_MS - 1;
    listeners.get("focus")?.forEach((listener) => listener());
    await Promise.resolve();
    assert.equal(checks, 1);

    // Hidden -> visible within five minutes does not trigger another check.
    fakeDocument.visibilityState = "hidden";
    listeners.get("visibilitychange")?.forEach((listener) => listener());
    await Promise.resolve();
    assert.equal(checks, 1);
    fakeDocument.visibilityState = "visible";
    listeners.get("visibilitychange")?.forEach((listener) => listener());
    await Promise.resolve();
    assert.equal(checks, 1);

    // After five minutes, visibility restoration triggers one check.
    currentTime += CLIENT_UPDATE_FOCUS_MIN_INTERVAL_MS;
    listeners.get("visibilitychange")?.forEach((listener) => listener());
    await Promise.resolve();
    await Promise.resolve();
    assert.equal(checks, 2);

    // After five minutes, focus triggers one check.
    currentTime += CLIENT_UPDATE_FOCUS_MIN_INTERVAL_MS;
    listeners.get("focus")?.forEach((listener) => listener());
    await Promise.resolve();
    await Promise.resolve();
    assert.equal(checks, 3);

    // The periodic timer always triggers a check.
    currentTime += CLIENT_UPDATE_CHECK_INTERVAL_MS;
    handles.intervalCallback?.();
    await Promise.resolve();
    await Promise.resolve();
    assert.equal(checks, 4);

    scheduler.dispose();
    assert.equal(cleared, true, "cleanup clears the interval");
    assert.equal(listeners.get("focus")?.size ?? 0, 0);
    assert.equal(listeners.get("visibilitychange")?.size ?? 0, 0);
    listeners.get("focus")?.forEach((listener) => listener());
    await Promise.resolve();
    assert.equal(checks, 4, "disposed scheduler ignores later events");
  } finally {
    if (previousWindow) Object.defineProperty(globalThis, "window", previousWindow);
    else Reflect.deleteProperty(globalThis, "window");
    if (previousDocument) Object.defineProperty(globalThis, "document", previousDocument);
    else Reflect.deleteProperty(globalThis, "document");
  }
});

test("ClientUpdateAction scheduler stays silent when a check rejects", async () => {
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
  try {
    let states = 0;
    const scheduler = startClientUpdateCheckScheduler({
      check: async () => {
        throw new Error("offline");
      },
      onState: () => {
        states += 1;
      },
      scheduleInterval: () => 1,
      cancelInterval: () => {},
    });
    await Promise.resolve();
    await Promise.resolve();
    assert.equal(states, 0, "a failed check never publishes an error state");
    scheduler.dispose();
  } finally {
    if (previousWindow) Object.defineProperty(globalThis, "window", previousWindow);
    else Reflect.deleteProperty(globalThis, "window");
    if (previousDocument) Object.defineProperty(globalThis, "document", previousDocument);
    else Reflect.deleteProperty(globalThis, "document");
  }
});
