"use strict";
const {
  BROWSER_PAGE_ANNOTATION_COMMAND_CHANNEL,
  BROWSER_PAGE_ANNOTATION_VERSION,
} = require("./browserPageAnnotation.cjs");

function normalizeUiLocale(locale) {
  if (locale !== "en" && locale !== "zh-CN") {
    throw new TypeError("UI locale must be en or zh-CN");
  }
  return locale;
}

function sendBrowserPageLocale(panel, tab) {
  if (!panel.tabs.includes(tab) || tab.view.webContents.isDestroyed()) return false;
  tab.view.webContents.send(BROWSER_PAGE_ANNOTATION_COMMAND_CHANNEL, {
    version: BROWSER_PAGE_ANNOTATION_VERSION,
    type: "set-locale",
    generation: tab.annotationGeneration,
    locale: normalizeUiLocale(panel.uiLocale),
  });
  return true;
}

// Transient projection of the renderer preference, never another disk authority.
function updateBrowserUiLocale(panel, locale) {
  panel.uiLocale = normalizeUiLocale(locale);
  for (const tab of panel.tabs) sendBrowserPageLocale(panel, tab);
  return panel.uiLocale;
}
module.exports = { normalizeUiLocale, sendBrowserPageLocale, updateBrowserUiLocale };
