import assert from "node:assert/strict";
import test from "node:test";
import { localeStore, getTranslator } from "../i18n";
import { UiError, displayUiError, toErrorMessage, isThreadNotFoundError, formatByteSize } from "./shared";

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

test("byte size labels keep preview and Init Context tabs aligned", () => {
  assert.equal(formatByteSize(0), "0 B");
  assert.equal(formatByteSize(1024), "1.0 KB");
  assert.equal(formatByteSize(10 * 1024), "10 KB");
  assert.equal(formatByteSize(1_572_864), "1.5 MB");
});

test("IPC rejection envelopes keep the underlying diagnostic visible", () => {
  assert.equal(
    toErrorMessage(
      new Error(
        "Error invoking remote method 'codex:createThread': Error: Agent path /source_workspace is already in use by thread acp-1.",
      ),
    ),
    "Agent path /source_workspace is already in use by thread acp-1.",
  );
  assert.equal(toErrorMessage(new Error("RAW_STABLE_DIAGNOSTIC")), "RAW_STABLE_DIAGNOSTIC");
});
