import test from "node:test";
import assert from "node:assert/strict";

import { localeStore } from "../i18n";
import {
  clientUpdateErrorMessage,
  clientUpdateView,
  mapClientUpdateCheck,
  mapClientUpdateInstall,
  requestClientUpdateCheck,
  requestClientUpdateInstall,
  requestClientUpdateRelaunch,
} from "./clientUpdate";

function installFakeWindow(bridge: unknown) {
  const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: { codexDesktop: bridge },
  });
  return {
    restore() {
      if (previous) Object.defineProperty(globalThis, "window", previous);
      else Reflect.deleteProperty(globalThis, "window");
    },
  };
}

test("mapClientUpdateCheck maps available, up-to-date, disabled and errors", () => {
  assert.deepEqual(
    mapClientUpdateCheck({
      ok: true,
      available: true,
      version: "1.4.0",
      zipUrl: "https://example.test/app.zip",
      sha512: "abc==",
      size: 42,
    }),
    {
      kind: "available",
      version: "1.4.0",
      zipUrl: "https://example.test/app.zip",
      sha512: "abc==",
      size: 42,
    },
  );
  assert.deepEqual(
    mapClientUpdateCheck({ ok: true, available: false, reason: "up_to_date", version: "1.3.0" }),
    { kind: "upToDate", version: "1.3.0" },
  );
  assert.deepEqual(mapClientUpdateCheck({ ok: true, available: false, reason: "disabled" }), {
    kind: "unavailable",
    reason: "disabled",
  });
  assert.deepEqual(mapClientUpdateCheck({ ok: true, available: false, reason: "not_configured" }), {
    kind: "unavailable",
    reason: "not_configured",
  });
  // An available result without the feed facts cannot be installed.
  assert.equal(mapClientUpdateCheck({ ok: true, available: true, version: "1.4.0" }).kind, "error");
  assert.equal(mapClientUpdateCheck({ ok: false, code: "feed_http_error" }).kind, "error");
  assert.equal(mapClientUpdateCheck(null).kind, "error");
});

test("mapClientUpdateInstall maps success and typed failures", () => {
  assert.deepEqual(
    mapClientUpdateInstall({ ok: true, activationId: "capsule-1" }),
    {
      kind: "installed",
      activationId: "capsule-1",
      restartRequired: true,
      restartSuggested: false,
    },
  );
  assert.deepEqual(
    mapClientUpdateInstall({
      ok: true,
      activationId: "capsule-2",
      restartRequired: false,
      restartSuggested: true,
    }),
    {
      kind: "installed",
      activationId: "capsule-2",
      restartRequired: false,
      restartSuggested: true,
    },
  );
  const failed = mapClientUpdateInstall({ ok: false, code: "sha512_mismatch" });
  assert.equal(failed.kind, "error");
  if (failed.kind === "error") {
    assert.equal(failed.message, clientUpdateErrorMessage("sha512_mismatch", "install"));
  }
  assert.equal(mapClientUpdateInstall(null).kind, "error");
});

test("clientUpdateErrorMessage maps download, signature and feed codes without echoing raw text", () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
  assert.equal(clientUpdateErrorMessage("download_failed", "install"), "Download failed");
  assert.equal(clientUpdateErrorMessage("sha512_mismatch", "install"), "Download failed");
  assert.equal(clientUpdateErrorMessage("authority_mismatch", "install"), "Update signature verification failed");
  assert.equal(clientUpdateErrorMessage("adhoc_signature", "install"), "Update signature verification failed");
  assert.equal(clientUpdateErrorMessage("unpack_failed", "install"), "Could not unpack the update");
  assert.equal(clientUpdateErrorMessage("incoming_already_exists", "install"), "The staged update is already present; retry the install");
  assert.equal(clientUpdateErrorMessage("feed_http_error", "check"), "Could not check for updates");
  assert.equal(clientUpdateErrorMessage(undefined, "check"), "Could not check for updates");
  assert.equal(clientUpdateErrorMessage("unexpected", "install"), "Update failed");
  } finally {
    localeStore.setPreference(previous);
  }
});

test("clientUpdateView maps check/install state into the visible status and actions", () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
  const upToDate = clientUpdateView({
    checkState: { kind: "upToDate", version: "1.3.0" },
    installState: null,
    checking: false,
    installing: false,
  });
  assert.deepEqual(upToDate.status, { tone: "muted", text: "Up to date" });
  assert.equal(upToDate.availableVersion, null);
  assert.equal(upToDate.showInstall, false);
  assert.equal(upToDate.checkLabel, "checkForUpdates");

  const available = clientUpdateView({
    checkState: { kind: "available", version: "1.4.0", zipUrl: "https://example.test/app.zip", sha512: "abc==" },
    installState: null,
    checking: false,
    installing: false,
  });
  assert.equal(available.status, null);
  assert.equal(available.availableVersion, "1.4.0");
  assert.equal(available.showInstall, true);
  assert.equal(available.installLabel, "downloadAndInstall");
  assert.equal(available.busy, false);

  const installing = clientUpdateView({
    checkState: { kind: "available", version: "1.4.0", zipUrl: "https://example.test/app.zip", sha512: "abc==" },
    installState: null,
    checking: false,
    installing: true,
  });
  assert.equal(installing.installLabel, "downloadingUpdate");
  assert.equal(installing.busy, true);

  const installed = clientUpdateView({
    checkState: { kind: "available", version: "1.4.0", zipUrl: "https://example.test/app.zip", sha512: "abc==" },
    installState: {
      kind: "installed",
      activationId: "capsule-1",
      restartRequired: true,
      restartSuggested: true,
    },
    checking: false,
    installing: false,
  });
  assert.deepEqual(installed.status, { tone: "ok", text: "Installed — restart to apply" });
  assert.equal(installed.availableVersion, null);
  assert.equal(installed.showInstall, false);
  assert.equal(installed.showRestart, true);

  const installedNoRestart = clientUpdateView({
    checkState: { kind: "available", version: "1.4.0", zipUrl: "https://example.test/app.zip", sha512: "abc==" },
    installState: {
      kind: "installed",
      activationId: "capsule-1",
      restartRequired: false,
      restartSuggested: false,
    },
    checking: false,
    installing: false,
  });
  assert.equal(installedNoRestart.showRestart, false, "restartRequired/restartSuggested gate the restart action");

  const installError = clientUpdateView({
    checkState: { kind: "available", version: "1.4.0", zipUrl: "https://example.test/app.zip", sha512: "abc==" },
    installState: { kind: "error", message: "Download failed" },
    checking: false,
    installing: false,
  });
  assert.deepEqual(installError.status, { tone: "error", text: "Download failed" });
  assert.equal(installError.showInstall, true);

  const unavailable = clientUpdateView({
    checkState: { kind: "unavailable", reason: "disabled" },
    installState: null,
    checking: false,
    installing: false,
  });
  assert.deepEqual(unavailable.status, { tone: "muted", text: "Updates are disabled" });
  assert.equal(unavailable.showInstall, false);
  } finally {
    localeStore.setPreference(previous);
  }
});

test("requestClientUpdateCheck forwards the bridge result and maps failures", async () => {
  const previousLocale = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const missing = installFakeWindow(undefined);
    try {
      assert.deepEqual(await requestClientUpdateCheck(), {
        kind: "error",
        message: "Could not check for updates",
      });
    } finally {
      missing.restore();
    }

    const checked: unknown[] = [];
    const ok = installFakeWindow({
      clientUpdateCheck: async (options: unknown) => {
        checked.push(options);
        return {
          ok: true,
          available: true,
          version: "1.4.0",
          zipUrl: "https://example.test/app.zip",
          sha512: "abc==",
        };
      },
    });
    try {
      const result = await requestClientUpdateCheck();
      assert.equal(result.kind, "available");
      assert.deepEqual(checked, [undefined]);
    } finally {
      ok.restore();
    }

    const thrown = installFakeWindow({
      clientUpdateCheck: async () => {
        throw new Error("boom");
      },
    });
    try {
      assert.deepEqual(await requestClientUpdateCheck(), {
        kind: "error",
        message: "Could not check for updates",
      });
    } finally {
      thrown.restore();
    }
  } finally {
    localeStore.setPreference(previousLocale);
  }
});

test("requestClientUpdateInstall forwards only the feed facts and never downloads in the renderer", async () => {
  const calls: unknown[] = [];
  const ok = installFakeWindow({
    clientUpdateInstall: async (options: unknown) => {
      calls.push(options);
      return { ok: true, activationId: "capsule-1", restartRequired: true };
    },
  });
  try {
    const result = await requestClientUpdateInstall({
      version: "1.4.0",
      zipUrl: "https://example.test/app.zip",
      sha512: "abc==",
      size: 42,
    });
    assert.deepEqual(result, {
      kind: "installed",
      activationId: "capsule-1",
      restartRequired: true,
      restartSuggested: false,
    });
    assert.deepEqual(calls, [
      { zipUrl: "https://example.test/app.zip", sha512: "abc==", size: 42 },
    ]);
  } finally {
    ok.restore();
  }

  const missing = installFakeWindow(undefined);
  try {
    assert.equal((await requestClientUpdateInstall({
      zipUrl: "https://example.test/app.zip",
      sha512: "abc==",
    })).kind, "error");
  } finally {
    missing.restore();
  }
});

test("requestClientUpdateRelaunch forwards the bridge result and maps failures", async () => {
  const missing = installFakeWindow(undefined);
  try {
    assert.equal((await requestClientUpdateRelaunch()).ok, false);
  } finally {
    missing.restore();
  }

  const ok = installFakeWindow({
    clientUpdateRelaunch: async () => ({ ok: true, relaunching: true }),
  });
  try {
    assert.deepEqual(await requestClientUpdateRelaunch(), { ok: true, relaunching: true });
  } finally {
    ok.restore();
  }

  const failed = installFakeWindow({
    clientUpdateRelaunch: async () => ({ ok: false, relaunching: false, reason: "busy" }),
  });
  try {
    const result = await requestClientUpdateRelaunch();
    assert.equal(result.ok, false);
    if (!result.ok) {
      assert.equal(result.message, "Could not restart the application");
    }
  } finally {
    failed.restore();
  }
});
