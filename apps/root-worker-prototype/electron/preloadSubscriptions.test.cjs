const assert = require("node:assert/strict");
const test = require("node:test");
const { EventEmitter } = require("node:events");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const vm = require("node:vm");

const { subscribeIpcState } = require("./preloadSubscriptions.cjs");

test("subscribeIpcState ignores invalid listeners", () => {
  const ipcRenderer = new EventEmitter();

  const unsubscribe = subscribeIpcState(
    ipcRenderer,
    "codex:browser:state",
    undefined,
  );

  assert.equal(typeof unsubscribe, "function");
  assert.doesNotThrow(() => {
    ipcRenderer.emit("codex:browser:state", {}, { loading: false });
  });
  assert.doesNotThrow(() => unsubscribe());
  assert.equal(ipcRenderer.listenerCount("codex:browser:state"), 0);
});

test("subscribeIpcState delivers valid state and unsubscribes cleanly", () => {
  const ipcRenderer = new EventEmitter();
  const received = [];
  const unsubscribe = subscribeIpcState(
    ipcRenderer,
    "codex:browser:state",
    (state) => received.push(state),
  );

  ipcRenderer.emit("codex:browser:state", {}, { url: "https://example.com/" });
  unsubscribe();
  ipcRenderer.emit("codex:browser:state", {}, { url: "https://ignored.test/" });

  assert.deepEqual(received, [{ url: "https://example.com/" }]);
  assert.equal(ipcRenderer.listenerCount("codex:browser:state"), 0);
});

test("preload entry keeps subscription helper self-contained for sandbox", () => {
  const preloadSource = readFileSync(join(__dirname, "preload.cjs"), "utf8");

  assert.doesNotMatch(preloadSource, /require\("\.\//);
  assert.doesNotMatch(
    preloadSource,
    /require\("\.\/preloadSubscriptions\.cjs"\)/,
  );
  assert.match(
    preloadSource,
    /function subscribeIpcState\(channel, listener\)/,
  );
  assert.match(preloadSource, /typeof listener !== "function"/);
  assert.match(
    preloadSource,
    /subscribeBrowserState\(listener\) \{[\s\S]*subscribeIpcState\("codex:browser:state", listener\)/,
  );
  assert.match(
    preloadSource,
    /subscribeTerminalState\(listener\) \{[\s\S]*subscribeIpcState\("codex:terminal:state", listener\)/,
  );
  assert.match(
    preloadSource,
    /subscribeBrowserAnnotation\(listener\) \{[\s\S]*subscribeIpcState\("codex:browser:annotation", listener\)/,
  );
  assert.match(preloadSource, /setBrowserAnnotationMode:annotation:set/);
  assert.match(
    preloadSource,
    /setBrowserAnnotationSelections:annotation:selections/,
  );
});

test("packaged preload invokes the exact registered browser annotation channels", async () => {
  const preloadSource = readFileSync(join(__dirname, "preload.cjs"), "utf8");
  const invocations = [];
  let exposedApi = null;
  const ipcRenderer = new EventEmitter();
  ipcRenderer.invoke = async (channel, ...args) => {
    invocations.push({ channel, args });
    return { ok: true };
  };

  vm.runInNewContext(preloadSource, {
    require(specifier) {
      assert.equal(specifier, "electron");
      return {
        contextBridge: {
          exposeInMainWorld(name, api) {
            assert.equal(name, "codexDesktop");
            exposedApi = api;
          },
        },
        ipcRenderer,
      };
    },
  });

  const mode = {
    enabled: true,
    surfaceId: "right-panel",
    tabId: "browser-tab-1",
  };
  const selections = {
    surfaceId: "right-panel",
    tabId: "browser-tab-1",
    retainedSelectionIds: ["2:1"],
    previewSelectionId: null,
  };
  await exposedApi.setBrowserAnnotationMode(mode);
  await exposedApi.setBrowserAnnotationSelections(selections);

  assert.deepEqual(invocations, [
    {
      channel: "codex:browser:annotation:set",
      args: [mode],
    },
    {
      channel: "codex:browser:annotation:selections",
      args: [selections],
    },
  ]);
});

test("packaged preload exposes bootstrap without the legacy thread-list bridge", async () => {
  const preloadSource = readFileSync(join(__dirname, "preload.cjs"), "utf8");
  const mainSource = readFileSync(join(__dirname, "main.cjs"), "utf8");
  const invocations = [];
  let exposedApi = null;
  const ipcRenderer = new EventEmitter();
  ipcRenderer.invoke = async (channel, ...args) => {
    invocations.push({ channel, args });
    return { threads: [] };
  };

  vm.runInNewContext(preloadSource, {
    require(specifier) {
      assert.equal(specifier, "electron");
      return {
        contextBridge: {
          exposeInMainWorld(name, api) {
            assert.equal(name, "codexDesktop");
            exposedApi = api;
          },
        },
        ipcRenderer,
      };
    },
  });

  assert.equal(typeof exposedApi.bootstrap, "function");
  assert.equal(exposedApi.health, undefined);
  assert.equal(exposedApi.listThreads, undefined);
  assert.equal(exposedApi.relaunchApp, undefined);
  await exposedApi.bootstrap();

  assert.deepEqual(invocations, [{ channel: "codex:bootstrap", args: [] }]);
  assert.doesNotMatch(mainSource, /["']codex:health["']/);
  assert.doesNotMatch(mainSource, /codex:listThreads/);
  assert.doesNotMatch(mainSource, /["']codex:relaunchApp["']/);
});

test("Main scopes Runtime-fatal exits to the main renderer recovery path", () => {
  const mainSource = readFileSync(join(__dirname, "main.cjs"), "utf8");

  assert.match(
    mainSource,
    /window\.webContents\.on\("preload-error"[\s\S]*rendererRecovery\.handleFatal/,
  );
  assert.match(
    mainSource,
    /window\.webContents\.on\(\s*"did-fail-load"[\s\S]*!isMainFrame[\s\S]*rendererRecovery\.handleFatal/,
  );
  assert.match(
    mainSource,
    /window\.webContents\.on\("render-process-gone"[\s\S]*rendererRecovery[\s\S]*\.handleRenderProcessGone/,
  );
  assert.doesNotMatch(
    mainSource,
    /process\.on\("(?:uncaughtException|unhandledRejection)", requestFatalPayloadExit\)/,
  );
});

test("packaged preload keeps batch config write and omits removed IPC bridges", async () => {
  const preloadSource = readFileSync(join(__dirname, "preload.cjs"), "utf8");
  const mainSource = readFileSync(join(__dirname, "main.cjs"), "utf8");
  const invocations = [];
  let exposedApi = null;
  const ipcRenderer = new EventEmitter();
  ipcRenderer.invoke = async (channel, ...args) => {
    invocations.push({ channel, args });
    return { ok: true };
  };

  vm.runInNewContext(preloadSource, {
    require(specifier) {
      assert.equal(specifier, "electron");
      return {
        contextBridge: {
          exposeInMainWorld(name, api) {
            assert.equal(name, "codexDesktop");
            exposedApi = api;
          },
        },
        ipcRenderer,
      };
    },
  });

  const payload = {
    edits: [
      {
        keyPath: "desktop.theme",
        value: "dark",
        mergeStrategy: "upsert",
      },
    ],
  };
  assert.equal(exposedApi.writeConfigValue, undefined);
  assert.equal(exposedApi.reattachTerminalTabs, undefined);
  await exposedApi.batchWriteConfig(payload);

  assert.deepEqual(invocations, [
    { channel: "codex:batchWriteConfig", args: [payload] },
  ]);
  assert.doesNotMatch(mainSource, /["']codex:writeConfigValue["']/);
  assert.doesNotMatch(mainSource, /["']codex:terminal:reattach["']/);
});
