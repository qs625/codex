const assert = require("node:assert/strict");
const test = require("node:test");
const { readFileSync } = require("node:fs");
const vm = require("node:vm");
const { EventEmitter } = require("node:events");
const path = require("node:path");
const { pathToFileURL } = require("node:url");
const { createRendererOutputCapture } = require("./rendererOutputCapture.cjs");

test("actual main entry callers grant the first primary document only", async () => {
  const src = readFileSync(require.resolve("./main.cjs"), "utf8");
  const capture = await createRendererOutputCapture("/fixture", {
    async open() { return { async stat() { return { isFile: () => true, size: 1 }; },
      async read(buf) { buf[0] = 50; return { bytesRead: 1 }; }, async close() {} }; },
  });
  const loads = [];
  let id = 0;
  function window() {
    const contents = Object.assign(new EventEmitter(), {
      isDestroyed: () => false,
      async loadFile(_file, options) {
        loads.push(options?.query?.rendererOutputTrace);
        this.emit("did-frame-navigate", {}, "", 0, "", true);
        this.emit("did-finish-load");
      },
    });
    return Object.assign(new EventEmitter(), { id: ++id, contents, isDestroyed: () => false, showInactive() {} });
  }
  const ctx = vm.createContext({ isDev: false,
    Menu: {}, BaseWindow: {}, WebContentsView: {}, process, path, pathToFileURL, __dirname,
    createApplicationWindow() { const win = window(); win.contents.id = win.id; return {window:win, rootContents:win.contents}; },
    adaptApplicationMenu() {}, createRendererCrashRecoveryController: (options) => options,
    getRendererRecoveryBudget() {}, requestFatalPayloadExit() {}, rendererRecoveryByWindowId: new Map(),
    windows: new Set(), browserNavigationPersistence: { register() {}, takeStartupWindows: () => [{}, {}] },
    cancelBrowserQuitAfterBeforeUnload() {}, restoreBrowserWindowTabs() {},
    quittingAfterAppServerStop: false, fatalPayloadExitRequested: false, browserStartupRestorePromise: null,
    getRendererOutputCapture: async () => capture, rootContentsForWindow: (win) => win.contents,
    builtRendererPath: () => "/fixture/index.html", ensureBuiltRenderer: async () => {},
  });
  const entry = src.slice(src.indexOf("async function loadRendererEntry("), src.indexOf("function normalizeRendererGeneration("));
  const reloadAt = src.indexOf("function reloadWindowRenderer(");
  const reload = src.slice(reloadAt, src.indexOf("\n}", reloadAt) + 2);
  const creation = src.slice(src.indexOf("async function createWindow("), src.indexOf("async function validateBrowserRestoreThread("));
  await vm.runInContext(`${creation}\n${entry}\n${reload}\n(async () => {
    const primary = await restoreBrowserStartupWindows();
    await rendererRecoveryByWindowId.get(primary.id).reloadRenderer({generation:2});
    await reloadWindowRenderer(primary);
  })()`, ctx);
  assert.deepEqual(loads, ["2", undefined, undefined, undefined]);
});
