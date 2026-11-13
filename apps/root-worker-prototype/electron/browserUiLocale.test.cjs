"use strict";
const assert = require("node:assert/strict");
const test = require("node:test");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const { normalizeUiLocale, sendBrowserPageLocale, updateBrowserUiLocale } = require("./browserUiLocale.cjs");
const catalog = require("../shared/nativeUiCatalog.json");

test("native catalog parity and strict effective locale boundary", () => {
  assert.deepEqual(Object.keys(catalog.en).sort(), Object.keys(catalog["zh-CN"]).sort());
  for (const labels of Object.values(catalog)) {
    for (const value of Object.values(labels)) {
      assert.equal(typeof value, "string");
      assert.doesNotMatch(value, /{{/);
    }
  }
  for (const value of ["system", "zh", "zh-Hant", "fr", null, {}, ""]) assert.throws(() => normalizeUiLocale(value));
  assert.equal(normalizeUiLocale("en"), "en");
  assert.equal(normalizeUiLocale("zh-CN"), "zh-CN");
});

test("transient locale reaches only owned live tabs; new pages use the current fact", () => {
  const messages = [];
  const tab = (id, destroyed = false) => ({
    id, annotationGeneration: 7,
    view: { webContents: {
      isDestroyed: () => destroyed,
      send: (channel, command) => messages.push({ id, channel, command }),
    } },
  });
  const first = tab("first"), disposed = tab("disposed", true), foreign = tab("foreign");
  const panel = { uiLocale: "en", tabs: [first, disposed] };
  assert.equal(updateBrowserUiLocale(panel, "zh-CN"), "zh-CN");
  assert.equal(sendBrowserPageLocale(panel, foreign), false);
  assert.deepEqual(messages.map(value => value.id), ["first"]);
  assert.deepEqual(messages[0].command, { version: 1, type: "set-locale", generation: 7, locale: "zh-CN" });
  const fresh = tab("fresh");
  panel.tabs.push(fresh);
  sendBrowserPageLocale(panel, fresh);
  assert.equal(messages.at(-1).command.locale, "zh-CN");
  assert.equal(fresh.annotationGeneration, 7);
  assert.throws(() => updateBrowserUiLocale(panel, "system"));
  assert.equal(panel.uiLocale, "zh-CN");
  const main = readFileSync(join(__dirname, "main.cjs"), "utf8");
  assert.match(main, /rootContentsForWindow\(window\) !== event\.sender[\s\S]*event\.senderFrame !== event\.sender\.mainFrame/);
  assert.match(main, /on\("dom-ready", \(\) => \{[\s\S]*sendBrowserPageAnnotationCommand\(tab, panel\.uiLocale\)/);
  assert.match(main, /locale: normalizeUiLocale\(locale\)/);
});
