const assert = require("node:assert/strict");
const { EventEmitter } = require("node:events");
const test = require("node:test");

const {
  createBrowserPanelDevToolsController,
  isAllowedDeviceModeToolboxUrl,
} = require("./browserPanelDevTools.cjs");

class FakeWebContents extends EventEmitter {
  constructor() {
    super();
    this.destroyed = false;
    this.devToolsOpened = false;
    this.openHandler = null;
    this.openCalls = [];
    this.devToolsWebContents = null;
  }

  closeDevTools() {
    this.devToolsOpened = false;
  }

  isDestroyed() {
    return this.destroyed;
  }

  isDevToolsOpened() {
    return this.devToolsOpened;
  }

  openDevTools(options) {
    this.devToolsOpened = true;
    this.openCalls.push(options);
  }

  setDevToolsWebContents(webContents) {
    this.devToolsWebContents = webContents;
  }

  setWindowOpenHandler(handler) {
    this.openHandler = handler;
  }
}

class FakeBrowserWindow extends EventEmitter {
  static instances = [];

  constructor(options) {
    super();
    this.options = options;
    this.destroyed = false;
    this.focusCalls = 0;
    this.showCalls = 0;
    this.webContents = new FakeWebContents();
    FakeBrowserWindow.instances.push(this);
  }

  destroy() {
    this.destroyed = true;
  }

  focus() {
    this.focusCalls += 1;
  }

  isDestroyed() {
    return this.destroyed;
  }

  show() {
    this.showCalls += 1;
  }
}

function createTab(id) {
  return {
    id,
    view: {
      webContents: new FakeWebContents(),
    },
  };
}

test("device mode toolbox URL allowlist is exact", () => {
  assert.equal(
    isAllowedDeviceModeToolboxUrl(
      "devtools://devtools/bundled/device_mode_emulation_frame.html?can_dock=true#x",
    ),
    true,
  );
  for (const url of [
    "https://devtools/bundled/device_mode_emulation_frame.html",
    "devtools://evil/bundled/device_mode_emulation_frame.html",
    "devtools://devtools/bundled/device_mode_emulation_frame.html/extra",
    "devtools://devtools/bundled/devtools_app.html",
    "not a url",
  ]) {
    assert.equal(isAllowedDeviceModeToolboxUrl(url), false, url);
  }
});

test("controlled DevTools installs a narrow toolbox handler before opening", () => {
  FakeBrowserWindow.instances = [];
  const controller = createBrowserPanelDevToolsController({
    BrowserWindow: FakeBrowserWindow,
  });
  const tab = createTab("tab-1");

  const window = controller.openForTab(tab);

  assert.equal(tab.view.webContents.devToolsWebContents, window.webContents);
  assert.deepEqual(tab.view.webContents.openCalls, [
    {
      mode: "undocked",
      activate: true,
      title: "Browser DevTools",
    },
  ]);
  assert.equal(typeof window.webContents.openHandler, "function");
  assert.equal(
    window.webContents.openHandler({ url: "https://example.com" }).action,
    "deny",
  );
  const allowed = window.webContents.openHandler({
    url: "devtools://devtools/bundled/device_mode_emulation_frame.html?x=1",
  });
  assert.equal(allowed.action, "allow");
  assert.deepEqual(allowed.overrideBrowserWindowOptions.webPreferences, {
    contextIsolation: true,
    nodeIntegration: false,
    sandbox: true,
    webSecurity: true,
    partition: "browser-devtools-tab-1-1",
  });
  assert.equal(
    "preload" in allowed.overrideBrowserWindowOptions.webPreferences,
    false,
  );
});

test("toolbox handler is installed before DevTools binding and open", () => {
  const events = [];
  class OrderedBrowserWindow extends FakeBrowserWindow {
    constructor(options) {
      super(options);
      const setWindowOpenHandler = this.webContents.setWindowOpenHandler.bind(
        this.webContents,
      );
      this.webContents.setWindowOpenHandler = (handler) => {
        events.push("handler");
        setWindowOpenHandler(handler);
      };
    }
  }
  const controller = createBrowserPanelDevToolsController({
    BrowserWindow: OrderedBrowserWindow,
  });
  const tab = createTab("tab-1");
  tab.view.webContents.setDevToolsWebContents = () => events.push("bind");
  tab.view.webContents.openDevTools = () => events.push("open");

  controller.openForTab(tab);

  assert.deepEqual(events, ["handler", "bind", "open"]);
});

test("toolbox blocks popup chains and later non-allowlisted navigation", () => {
  FakeBrowserWindow.instances = [];
  const controller = createBrowserPanelDevToolsController({
    BrowserWindow: FakeBrowserWindow,
  });
  const tab = createTab("tab-1");
  const devToolsWindow = controller.openForTab(tab);
  const toolboxWindow = new FakeBrowserWindow({});
  const toolboxUrl =
    "devtools://devtools/bundled/device_mode_emulation_frame.html?x=1";

  devToolsWindow.webContents.emit("did-create-window", toolboxWindow, {
    url: toolboxUrl,
  });

  assert.equal(toolboxWindow.webContents.openHandler({}).action, "deny");
  let prevented = false;
  toolboxWindow.webContents.emit(
    "will-navigate",
    { preventDefault: () => (prevented = true) },
    "https://example.com",
  );
  assert.equal(prevented, true);
  prevented = false;
  toolboxWindow.webContents.emit(
    "will-navigate",
    { preventDefault: () => (prevented = true) },
    toolboxUrl,
  );
  assert.equal(prevented, false);
});

test("unexpected created windows are destroyed", () => {
  const controller = createBrowserPanelDevToolsController({
    BrowserWindow: FakeBrowserWindow,
  });
  const tab = createTab("tab-1");
  const devToolsWindow = controller.openForTab(tab);
  const unexpectedWindow = new FakeBrowserWindow({});

  devToolsWindow.webContents.emit("did-create-window", unexpectedWindow, {
    url: "https://example.com",
  });

  assert.equal(unexpectedWindow.destroyed, true);
});

test("records are per-tab, reused while live, and close independently", () => {
  FakeBrowserWindow.instances = [];
  const controller = createBrowserPanelDevToolsController({
    BrowserWindow: FakeBrowserWindow,
  });
  const first = createTab("tab-1");
  const second = createTab("tab-2");

  const firstWindow = controller.openForTab(first);
  assert.equal(controller.openForTab(first), firstWindow);
  assert.equal(firstWindow.showCalls, 1);
  assert.equal(firstWindow.focusCalls, 1);

  const secondWindow = controller.openForTab(second);
  controller.closeForTab(first);
  assert.equal(firstWindow.destroyed, true);
  assert.equal(secondWindow.destroyed, false);
});

test("closeAll destroys every tab record without cross-tab leakage", () => {
  const controller = createBrowserPanelDevToolsController({
    BrowserWindow: FakeBrowserWindow,
  });
  const firstWindow = controller.openForTab(createTab("tab-1"));
  const secondWindow = controller.openForTab(createTab("tab-2"));

  controller.closeAll();

  assert.equal(firstWindow.destroyed, true);
  assert.equal(secondWindow.destroyed, true);
});

test("old-generation events cannot clear a reopened record", () => {
  FakeBrowserWindow.instances = [];
  const controller = createBrowserPanelDevToolsController({
    BrowserWindow: FakeBrowserWindow,
  });
  const tab = createTab("tab-1");
  const firstWindow = controller.openForTab(tab);
  firstWindow.destroyed = true;
  const secondWindow = controller.openForTab(tab);

  firstWindow.emit("closed");
  assert.equal(controller.openForTab(tab), secondWindow);
  assert.equal(secondWindow.destroyed, false);
});

test("closing the DevTools window permits a fresh reopen", () => {
  const controller = createBrowserPanelDevToolsController({
    BrowserWindow: FakeBrowserWindow,
  });
  const tab = createTab("tab-1");
  const firstWindow = controller.openForTab(tab);

  firstWindow.emit("closed");
  const secondWindow = controller.openForTab(tab);

  assert.notEqual(secondWindow, firstWindow);
  assert.equal(firstWindow.destroyed, true);
  assert.equal(secondWindow.destroyed, false);
});

test("failed open cleans the record so retry creates a fresh window", () => {
  const controller = createBrowserPanelDevToolsController({
    BrowserWindow: FakeBrowserWindow,
    logger: { warn() {} },
  });
  const tab = createTab("tab-1");
  tab.view.webContents.openDevTools = () => {
    throw new Error("open failed");
  };

  assert.throws(() => controller.openForTab(tab), /open failed/);
  const failedWindow = FakeBrowserWindow.instances.at(-1);
  assert.equal(failedWindow.destroyed, true);

  tab.view.webContents.openDevTools = FakeWebContents.prototype.openDevTools;
  const retryWindow = controller.openForTab(tab);
  assert.notEqual(retryWindow, failedWindow);
});

test("DevTools close and tab destruction converge on idempotent cleanup", () => {
  FakeBrowserWindow.instances = [];
  const controller = createBrowserPanelDevToolsController({
    BrowserWindow: FakeBrowserWindow,
  });
  const tab = createTab("tab-1");
  const devToolsWindow = controller.openForTab(tab);
  const toolboxWindow = new FakeBrowserWindow({});
  devToolsWindow.webContents.emit("did-create-window", toolboxWindow, {
    url: "devtools://devtools/bundled/device_mode_emulation_frame.html",
  });

  tab.view.webContents.emit("devtools-closed");
  tab.view.webContents.emit("destroyed");

  assert.equal(devToolsWindow.destroyed, true);
  assert.equal(toolboxWindow.destroyed, true);
});
