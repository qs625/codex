import test from "node:test";
import assert from "node:assert/strict";

import { localeStore } from "../i18n";
import { cloudLoginErrorMessage, requestCloudLogin } from "./cloudLogin";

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

test("requestCloudLogin maps missing bridge, typed failure and success", async () => {
  const previousLocale = localeStore.getSnapshot().preference;
  localeStore.setPreference("zh-CN");
  try {
    const missing = installFakeWindow(undefined);
    try {
      assert.deepEqual(await requestCloudLogin(), {
        ok: false,
        message: cloudLoginErrorMessage("not_configured"),
      });
    } finally {
      missing.restore();
    }

    const failed = installFakeWindow({
      cloudLogin: async () => ({ ok: false, code: "timeout" }),
    });
    try {
      assert.deepEqual(await requestCloudLogin(), {
        ok: false,
        message: cloudLoginErrorMessage("timeout"),
      });
    } finally {
      failed.restore();
    }

    const thrown = installFakeWindow({
      cloudLogin: async () => {
        throw new Error("boom");
      },
    });
    try {
      assert.deepEqual(await requestCloudLogin(), {
        ok: false,
        message: cloudLoginErrorMessage(undefined),
      });
    } finally {
      thrown.restore();
    }

    const ok = installFakeWindow({
      cloudLogin: async () => ({ ok: true, username: " alice " }),
    });
    try {
      assert.deepEqual(await requestCloudLogin(), { ok: true, username: "alice" });
    } finally {
      ok.restore();
    }
  } finally {
    localeStore.setPreference(previousLocale);
  }
});
