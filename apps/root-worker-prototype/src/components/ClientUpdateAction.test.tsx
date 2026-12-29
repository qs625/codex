import test from "node:test";
import assert from "node:assert/strict";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { localeStore } from "../i18n";
import { assertCssDeclarations, readCss } from "../test/cssSource";
import { jsxElements, parseSourceFile } from "../test/tsxSource";
import {
  clientUpdateErrorMessage,
  type ClientUpdateCheckState,
  type ClientUpdateInstallState,
} from "../lib/clientUpdate";
import type { ClientUpdateActionState } from "./ClientUpdateAction";

(globalThis as typeof globalThis & { React: typeof React }).React = React;
const {
  CLIENT_UPDATE_CHECK_INTERVAL_MS,
  CLIENT_UPDATE_FOCUS_MIN_INTERVAL_MS,
  ClientUpdateAction,
  ClientUpdateActionContent,
  INITIAL_CLIENT_UPDATE_ACTION_STATE,
  clientUpdateActionView,
  reduceClientUpdateActionState,
  runClientUpdateActionInstall,
  runClientUpdateActionRestart,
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
      { mode: "hidden", label: "", actionLabel: "", disabled: true, error: null },
    );
    assert.deepEqual(
      clientUpdateActionView({
        ...base,
        checkState: { kind: "unavailable", reason: "disabled" },
      }),
      { mode: "hidden", label: "", actionLabel: "", disabled: true, error: null },
    );
    assert.deepEqual(
      clientUpdateActionView({
        ...base,
        checkState: { kind: "error", message: "Could not check for updates" },
      }),
      { mode: "hidden", label: "", actionLabel: "", disabled: true, error: null },
    );
    assert.deepEqual(
      clientUpdateActionView({ ...base, checkState: available("1.0.1") }),
      {
        mode: "install",
        label: "Update available: v1.0.1",
        actionLabel: "Update",
        disabled: false,
        error: null,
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
        error: null,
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
      { mode: "restart", label: "Restart", actionLabel: "Restart", disabled: false, error: null },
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
        error: null,
      },
    );
    const installError = clientUpdateActionView({
      ...base,
      checkState: available("1.0.1"),
      installState: {
        kind: "error",
        message: clientUpdateErrorMessage("download_failed", "install"),
      },
    });
    assert.deepEqual(installError, {
      mode: "install",
      label: "Update available: v1.0.1",
      actionLabel: "Retry",
      disabled: false,
      error: "Download failed",
    });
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
    const errorView = clientUpdateActionView({
      checkState: available("1.0.1"),
      installState: {
        kind: "error",
        message: clientUpdateErrorMessage("download_failed", "install"),
      },
      installing: false,
      restarting: false,
      webRuntime: false,
    });
    assert.equal(errorView.actionLabel, "重试");
    assert.equal(errorView.error, "下载失败");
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
  assert.match(source.getText(), /useClientUpdateState\(/);
  assert.match(source.getText(), /state\.install\(/);
  assert.match(source.getText(), /state\.restart\(/);
  assert.match(source.getText(), /clientUpdateView\(/);
  assert.match(source.getText(), /app-update-action-error/);
  assert.match(source.getText(), /role="alert"/);
  const store = parseSourceFile(new URL("../lib/clientUpdateStore.ts", import.meta.url));
  assert.match(store.getText(), /startClientUpdateCheckScheduler\(/);
  assert.match(store.getText(), /runClientUpdateActionInstall\(/);
  assert.match(store.getText(), /runClientUpdateActionRestart\(/);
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
    "align-items": "center",
    gap: "6px",
    "min-width": "0",
    "padding-right": "10px",
  });
  assertCssDeclarations(css, ".app-update-action-label", {
    "text-overflow": "ellipsis",
    "white-space": "nowrap",
  });
  assertCssDeclarations(css, ".app-update-action-error", {
    "max-width": "120px",
    overflow: "hidden",
    "text-overflow": "ellipsis",
    "white-space": "nowrap",
    color: "var(--status-danger)",
    "font-size": "var(--text-xs)",
  });
});

test("ClientUpdateActionContent shows install errors beside a retryable button", () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const errorView = clientUpdateActionView({
      checkState: available("1.0.1"),
      installState: {
        kind: "error",
        message: clientUpdateErrorMessage("download_failed", "install"),
      },
      installing: false,
      restarting: false,
      webRuntime: false,
    });
    const markup = renderToStaticMarkup(
      <ClientUpdateActionContent
        view={errorView}
        onInstall={() => {}}
        onRestart={() => {}}
      />,
    );
    assert.match(markup, /class="app-update-action-error"/);
    assert.match(markup, /role="alert"/);
    assert.match(markup, /title="Download failed"/);
    assert.match(markup, />Download failed</);
    assert.match(markup, /Update available: v1\.0\.1/);
    assert.match(markup, />Retry</);
    assert.doesNotMatch(markup, /disabled/);

    const cleanView = clientUpdateActionView({
      checkState: available("1.0.1"),
      installState: null,
      installing: false,
      restarting: false,
      webRuntime: false,
    });
    const cleanMarkup = renderToStaticMarkup(
      <ClientUpdateActionContent
        view={cleanView}
        onInstall={() => {}}
        onRestart={() => {}}
      />,
    );
    assert.doesNotMatch(cleanMarkup, /app-update-action-error/);
    assert.match(cleanMarkup, />Update</);
  } finally {
    localeStore.setPreference(previous);
  }
});

test("ClientUpdateAction install errors surface and retry clears them before calling again", async () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    let state = reduceClientUpdateActionState(INITIAL_CLIENT_UPDATE_ACTION_STATE, {
      type: "check",
      state: available("1.0.1"),
    });
    const actions: string[] = [];
    const dispatch = (action: Parameters<typeof reduceClientUpdateActionState>[1]) => {
      actions.push(action.type);
      state = reduceClientUpdateActionState(state, action);
    };
    const installCalls: unknown[] = [];

    await runClientUpdateActionInstall({
      state,
      dispatch,
      install: async (update) => {
        installCalls.push(update);
        return {
          kind: "error",
          message: clientUpdateErrorMessage("download_failed", "install"),
        };
      },
    });
    assert.deepEqual(installCalls, [available("1.0.1")]);
    assert.equal(state.installState?.kind, "error");
    const failedView = clientUpdateActionView({
      checkState: state.checkState,
      installState: state.installState,
      installing: state.installing,
      restarting: state.restarting,
      webRuntime: false,
    });
    assert.equal(failedView.error, "Download failed");
    assert.equal(failedView.actionLabel, "Retry");

    let resolveRetry: ((value: ClientUpdateInstallState) => void) | undefined;
    const retryResult = new Promise<ClientUpdateInstallState>((resolve) => {
      resolveRetry = resolve;
    });
    const retry = runClientUpdateActionInstall({
      state,
      dispatch,
      install: async (update) => {
        installCalls.push(update as ClientUpdateCheckState);
        return retryResult;
      },
    });
    assert.equal(state.installing, true);
    assert.equal(state.installState, null);
    const retryingView = clientUpdateActionView({
      checkState: state.checkState,
      installState: state.installState,
      installing: state.installing,
      restarting: state.restarting,
      webRuntime: false,
    });
    assert.equal(retryingView.mode, "installing");
    assert.equal(retryingView.error, null);

    resolveRetry?.({
      kind: "installed",
      activationId: "capsule-1",
      restartRequired: true,
      restartSuggested: false,
    });
    await retry;
    assert.equal(installCalls.length, 2);
    const settledState: ClientUpdateActionState = state;
    assert.equal(settledState.installState?.kind, "installed");
    assert.equal(state.installing, false);
    const restartView = clientUpdateActionView({
      checkState: state.checkState,
      installState: state.installState,
      installing: state.installing,
      restarting: state.restarting,
      webRuntime: false,
    });
    assert.deepEqual(restartView, {
      mode: "restart",
      label: "Restart",
      actionLabel: "Restart",
      disabled: false,
      error: null,
    });
    assert.ok(actions.includes("installStarted"));
  } finally {
    localeStore.setPreference(previous);
  }
});

test("ClientUpdateAction restart flow still runs and resets after relaunch failure", async () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    let state = reduceClientUpdateActionState(INITIAL_CLIENT_UPDATE_ACTION_STATE, {
      type: "check",
      state: available("1.0.1"),
    });
    state = reduceClientUpdateActionState(state, {
      type: "installSettled",
      state: {
        kind: "installed",
        activationId: "capsule-1",
        restartRequired: true,
        restartSuggested: false,
      },
    });
    const actions: string[] = [];
    const dispatch = (action: Parameters<typeof reduceClientUpdateActionState>[1]) => {
      actions.push(action.type);
      state = reduceClientUpdateActionState(state, action);
    };
    let relaunchCalls = 0;

    await runClientUpdateActionRestart({
      state,
      dispatch,
      relaunch: async () => {
        relaunchCalls += 1;
        return { ok: false, message: "Could not restart the application" };
      },
    });
    assert.equal(relaunchCalls, 1);
    assert.equal(state.restarting, false);
    assert.deepEqual(actions, ["restartStarted", "restartFailed"]);
    const failedRestartView = clientUpdateActionView({
      checkState: state.checkState,
      installState: state.installState,
      installing: state.installing,
      restarting: state.restarting,
      restartError: state.restartError,
      webRuntime: false,
    });
    assert.equal(failedRestartView.mode, "restart");
    assert.equal(failedRestartView.error, "Could not restart the application");
    assert.equal(state.restartError, "Could not restart the application");

    await runClientUpdateActionRestart({
      state,
      dispatch,
      relaunch: async () => {
        relaunchCalls += 1;
        return { ok: true, relaunching: true };
      },
    });
    assert.equal(relaunchCalls, 2);
    assert.equal(state.restarting, true);
    assert.equal(state.restartError, null, "a retry clears the previous restart error");
    assert.deepEqual(actions, ["restartStarted", "restartFailed", "restartStarted"]);
  } finally {
    localeStore.setPreference(previous);
  }
});

test("ClientUpdateActionContent renders the restart error beside the retryable restart button", () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const view = clientUpdateActionView({
      checkState: available("1.0.1"),
      installState: { kind: "installed", restartRequired: true, restartSuggested: true },
      installing: false,
      restarting: false,
      restartError: "Could not restart the application",
      webRuntime: false,
    });
    assert.equal(view.mode, "restart");
    assert.equal(view.disabled, false);
    assert.equal(view.error, "Could not restart the application");
    const markup = renderToStaticMarkup(
      <ClientUpdateActionContent view={view} onInstall={() => {}} onRestart={() => {}} />,
    );
    assert.match(markup, /class="app-update-action-error"/);
    assert.match(markup, />Could not restart the application</);
    assert.doesNotMatch(markup, /disabled/);
  } finally {
    localeStore.setPreference(previous);
  }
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
