const assert = require("node:assert/strict");
const test = require("node:test");

const {
  createBrowserPanelDevToolsController,
} = require("./browserPanelDevTools.cjs");

class FakeWebContents {
  constructor() {
    this.closeCalls = 0;
    this.destroyed = false;
    this.devToolsOpened = false;
    this.devToolsWebContents = { id: "managed-devtools" };
    this.openCalls = [];
  }

  closeDevTools() {
    this.closeCalls += 1;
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
}

function createTab(id) {
  return {
    id,
    view: {
      webContents: new FakeWebContents(),
    },
  };
}

test("opens Electron-managed DevTools docked to the exact tab", () => {
  const controller = createBrowserPanelDevToolsController();
  const tab = createTab("tab-1");

  const devToolsWebContents = controller.openForTab(tab);

  assert.equal(devToolsWebContents, tab.view.webContents.devToolsWebContents);
  assert.deepEqual(tab.view.webContents.openCalls, [
    {
      mode: "right",
      activate: true,
    },
  ]);
});

test("reopening a tab reuses its managed DevTools without affecting another tab", () => {
  const controller = createBrowserPanelDevToolsController();
  const first = createTab("tab-1");
  const second = createTab("tab-2");

  controller.openForTab(first);
  controller.openForTab(second);
  controller.openForTab(first);

  assert.equal(first.view.webContents.openCalls.length, 2);
  assert.equal(first.view.webContents.closeCalls, 0);
  assert.equal(second.view.webContents.openCalls.length, 1);
  assert.equal(second.view.webContents.devToolsOpened, true);
  assert.equal(second.view.webContents.closeCalls, 0);
});

test("opening a destroyed tab fails without touching DevTools", () => {
  const controller = createBrowserPanelDevToolsController();
  const tab = createTab("tab-1");
  tab.view.webContents.destroyed = true;

  assert.throws(
    () => controller.openForTab(tab),
    /Browser tab is no longer available/,
  );
  assert.equal(tab.view.webContents.openCalls.length, 0);
});

test("closeForTab closes only a live open DevTools instance", () => {
  const controller = createBrowserPanelDevToolsController();
  const open = createTab("tab-open");
  const closed = createTab("tab-closed");
  const destroyed = createTab("tab-destroyed");
  open.view.webContents.devToolsOpened = true;
  destroyed.view.webContents.devToolsOpened = true;
  destroyed.view.webContents.destroyed = true;

  controller.closeForTab(open);
  controller.closeForTab(closed);
  controller.closeForTab(destroyed);

  assert.equal(open.view.webContents.closeCalls, 1);
  assert.equal(closed.view.webContents.closeCalls, 0);
  assert.equal(destroyed.view.webContents.closeCalls, 0);
});

test("closeAll explicitly closes every live open tab without cross-tab leakage", () => {
  const controller = createBrowserPanelDevToolsController();
  const first = createTab("tab-1");
  const second = createTab("tab-2");
  const destroyed = createTab("tab-destroyed");
  first.view.webContents.devToolsOpened = true;
  second.view.webContents.devToolsOpened = true;
  destroyed.view.webContents.devToolsOpened = true;
  destroyed.view.webContents.destroyed = true;

  controller.closeAll([first, second, destroyed]);

  assert.equal(first.view.webContents.closeCalls, 1);
  assert.equal(second.view.webContents.closeCalls, 1);
  assert.equal(destroyed.view.webContents.closeCalls, 0);
});
