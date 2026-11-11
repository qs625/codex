import assert from "node:assert/strict";
import test from "node:test";
import { localeStore, getTranslator } from "../i18n";
import { UiError, displayUiError, toErrorMessage, isThreadNotFoundError } from "./shared";

test("renderer UI error identity reprojects display while diagnostic messages stay exact", () => {
  const error = new UiError("RAW_STABLE_DIAGNOSTIC", () => getTranslator("common")("settings"));
  try {
    localeStore.setPreference("en");
    assert.equal(displayUiError(error), "Settings");
    localeStore.setPreference("zh-CN");
    assert.equal(displayUiError(error), "设置");
    assert.equal(error.message, "RAW_STABLE_DIAGNOSTIC");
    assert.equal(toErrorMessage(error), "RAW_STABLE_DIAGNOSTIC");
    assert.equal(displayUiError(new Error("RAW_SERVER_ERROR")), "RAW_SERVER_ERROR");
    assert.equal(displayUiError("RAW_STRING"), "RAW_STRING");
    assert.equal(isThreadNotFoundError("thread a0-f1 not found"), true);
  } finally { localeStore.setPreference("en"); }
});
