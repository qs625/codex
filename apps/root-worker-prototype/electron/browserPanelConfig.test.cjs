const test = require("node:test");
const assert = require("node:assert/strict");

const {
  browserPanelWebPreferences,
  browserSessionPartition,
} = require("./browserPanelConfig.cjs");

test("browser panel keeps isolated sandboxed webContents preferences", () => {
  assert.deepEqual(browserPanelWebPreferences({ preloadPath: "/app/browserPagePreload.cjs" }), {
    allowRunningInsecureContent: false,
    contextIsolation: true,
    devTools: true,
    nodeIntegration: false,
    partition: browserSessionPartition,
    preload: "/app/browserPagePreload.cjs",
    sandbox: true,
    webSecurity: true,
  });
  assert.equal(browserSessionPartition, "persist:root-worker-browser");
});

test("browser panel omits preload only when no absolute path is supplied", () => {
  assert.equal("preload" in browserPanelWebPreferences(), false);
  assert.throws(
    () => browserPanelWebPreferences({ preloadPath: "browserPagePreload.cjs" }),
    /must be absolute/,
  );
});
