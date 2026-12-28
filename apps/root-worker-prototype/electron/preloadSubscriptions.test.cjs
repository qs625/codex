const assert = require("node:assert/strict");
const test = require("node:test");
const { EventEmitter } = require("node:events");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const vm = require("node:vm");

test("subscribeIpcState ignores invalid listeners", () => {
  const preloadSource = readFileSync(join(__dirname, "preload.cjs"), "utf8");
  for (const [method, channel] of [
    ["subscribeBrowserState", "codex:browser:state"],
    ["subscribeBrowserAnnotation", "codex:browser:annotation"],
    ["subscribeReviewImagePreview", "codex:browser:review-image"],
    ["subscribeTerminalState", "codex:terminal:state"],
    ["subscribeLocalDirectoryChanges", "codex:fileTree:change"],
    ["subscribeUserInputRequests", "codex:userInput:request"],
    ["subscribeUserInputResolved", "codex:userInput:resolved"],
  ]) {
    const ipcRenderer = new EventEmitter();
    ipcRenderer.invoke = async () => ({ ok: true });
    let exposedApi = null;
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
    for (const listener of [undefined, null, 1, "invalid"]) {
      const unsubscribe = exposedApi[method](listener);
      assert.equal(typeof unsubscribe, "function");
      assert.doesNotThrow(() => ipcRenderer.emit(channel, {}, { loading: false }));
      assert.doesNotThrow(() => unsubscribe());
      assert.equal(ipcRenderer.listenerCount(channel), 0);
    }
  }
});

test("subscribeIpcState delivers valid state and unsubscribes cleanly", () => {
  const preloadSource = readFileSync(join(__dirname, "preload.cjs"), "utf8");
  for (const [method, channel] of [
    ["subscribeBrowserState", "codex:browser:state"],
    ["subscribeBrowserAnnotation", "codex:browser:annotation"],
    ["subscribeReviewImagePreview", "codex:browser:review-image"],
    ["subscribeTerminalState", "codex:terminal:state"],
    ["subscribeLocalDirectoryChanges", "codex:fileTree:change"],
    ["subscribeUserInputRequests", "codex:userInput:request"],
    ["subscribeUserInputResolved", "codex:userInput:resolved"],
  ]) {
    const ipcRenderer = new EventEmitter();
    ipcRenderer.invoke = async () => ({ ok: true });
    let exposedApi = null;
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
    const received = [];
    const otherReceived = [];
    const otherChannelReceived = [];
    const otherChannel = `${channel}:unrelated`;
    ipcRenderer.on(otherChannel, (state) => otherChannelReceived.push(state));
    const unsubscribe = exposedApi[method](function (state) {
      assert.equal(arguments.length, 1);
      received.push(state);
    });
    const registeredListener = ipcRenderer.listeners(channel)[0];
    const unsubscribeOther = exposedApi[method]((state) => otherReceived.push(state));
    const first = { url: "https://example.com/" };
    const second = { loading: false };
    const afterCleanup = { url: "https://ignored.test/" };
    ipcRenderer.emit(channel, { electronEvent: true }, first);
    ipcRenderer.emit(channel, { electronEvent: true }, second);
    assert.equal(received[0], first);
    assert.equal(received[1], second);
    unsubscribe();
    assert.equal(ipcRenderer.listeners(channel).includes(registeredListener), false);
    assert.equal(ipcRenderer.listenerCount(channel), 1);
    ipcRenderer.emit(channel, {}, afterCleanup);
    ipcRenderer.emit(otherChannel, first);
    assert.deepEqual(received, [first, second]);
    assert.deepEqual(otherReceived, [first, second, afterCleanup]);
    assert.deepEqual(otherChannelReceived, [first]);
    unsubscribeOther();
    assert.equal(ipcRenderer.listenerCount(channel), 0);
    assert.equal(ipcRenderer.listenerCount(otherChannel), 1);
  }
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
  assert.equal(typeof exposedApi.clientUpdateRelaunch, "function");
  await exposedApi.bootstrap();

  assert.deepEqual(invocations, [{ channel: "codex:bootstrap", args: [] }]);
  assert.doesNotMatch(mainSource, /["']codex:health["']/);
  assert.doesNotMatch(mainSource, /codex:listThreads/);
  assert.doesNotMatch(mainSource, /["']codex:relaunchApp["']/);
  assert.match(mainSource, /registerIpcHandler\("codex:clientUpdateRelaunch"/);
  // agentType/list was retired with agent types; neither bridge nor IPC remains.
  assert.equal(exposedApi.listAgentTypes, undefined);
  assert.doesNotMatch(mainSource, /codex:listAgentTypes/);
  assert.doesNotMatch(mainSource, /agentType\/list/);
});

test("Main scopes Runtime-fatal exits to the main renderer recovery path", () => {
  const mainSource = readFileSync(join(__dirname, "main.cjs"), "utf8");

  assert.match(
    mainSource,
    /rootContents\.on\("preload-error"[\s\S]*rendererRecovery\.handleFatal/,
  );
  assert.match(
    mainSource,
    /rootContents\.on\(\s*"did-fail-load"[\s\S]*!isMainFrame[\s\S]*rendererRecovery\.handleFatal/,
  );
  assert.match(
    mainSource,
    /rootContents\.on\("render-process-gone"[\s\S]*rendererRecovery[\s\S]*\.handleRenderProcessGone/,
  );
  assert.doesNotMatch(
    mainSource,
    /process\.on\("(?:uncaughtException|unhandledRejection)", requestFatalPayloadExit\)/,
  );
});

test("packaged preload reads config and omits removed IPC bridges", async () => {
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

  assert.equal(exposedApi.writeConfigValue, undefined);
  assert.equal(exposedApi.reattachTerminalTabs, undefined);
  assert.equal(exposedApi.batchWriteConfig, undefined);
  await exposedApi.readConfig({ includeLayers: true, cwd: "/work" });

  assert.deepEqual(invocations, [
    { channel: "codex:readConfig", args: [{ includeLayers: true, cwd: "/work" }] },
  ]);
  assert.doesNotMatch(mainSource, /["']codex:writeConfigValue["']/);
  assert.doesNotMatch(mainSource, /["']codex:terminal:reattach["']/);
  assert.doesNotMatch(mainSource, /["']codex:batchWriteConfig["']/);
});


test("packaged preload exposes the user input answer and cancel channels", async () => {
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
  await exposedApi.respondUserInputRequest({ requestId: "req-1", answers: {} });
  await exposedApi.cancelUserInputRequest({ requestId: "req-1" });
  assert.deepEqual(invocations, [
    { channel: "codex:userInput:respond", args: [{ requestId: "req-1", answers: {} }] },
    { channel: "codex:userInput:cancel", args: [{ requestId: "req-1" }] },
  ]);
  assert.match(mainSource, /ipcMain\.handle\("codex:userInput:respond"/);
  assert.match(mainSource, /ipcMain\.handle\("codex:userInput:cancel"/);
  assert.match(mainSource, /userInputBroker\.request\(/);
});
