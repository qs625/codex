"use strict";

const path = require("node:path");

const browserSessionPartition = "persist:root-worker-browser";

function browserPanelWebPreferences({ preloadPath } = {}) {
  if (preloadPath !== undefined && !path.isAbsolute(preloadPath)) {
    throw new TypeError("Browser panel preload path must be absolute");
  }
  return {
    allowRunningInsecureContent: false,
    contextIsolation: true,
    devTools: true,
    nodeIntegration: false,
    partition: browserSessionPartition,
    ...(preloadPath ? { preload: preloadPath } : {}),
    sandbox: true,
    webSecurity: true,
  };
}

module.exports = {
  browserPanelWebPreferences,
  browserSessionPartition,
};
