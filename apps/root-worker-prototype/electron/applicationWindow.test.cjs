const { test } = require("node:test");
const assert = require("node:assert/strict");
const { EventEmitter } = require("node:events");
const {
  createApplicationWindow, applicationWindowForEvent, rootContentsForWindow, adaptApplicationMenu,
} = require("./applicationWindow.cjs");

const tick = () => new Promise((resolve) => setTimeout(resolve, 5));

class Contents extends EventEmitter {
  constructor() { super(); this.mainFrame = {}; this.dead = false; this.focusCount = 0; }
  isDestroyed() { return this.dead; }
  focus() { this.focusCount++; this.emit("focus"); }
  close(options) { this.closeOptions = options; if (!this.preventUnload) this.destroy(); }
  destroy() { this.dead = true; this.emit("destroyed"); }
}
class WebContentsView {
  constructor() { this.webContents = new Contents(); }
  setBounds(bounds) { this.bounds = bounds; }
  setBackgroundColor(color) { this.background = color; }
}
class BaseWindow extends EventEmitter {
  get id() {
    if (this.dead) throw new TypeError("Object has been destroyed");
    return 17;
  }
  constructor() {
    super(); this.dead = false; this.bounds = { width: 800, height: 600 }; this.children = [];
    this.contentView = {
      children: this.children,
      addChildView: (view, index) => {
        const current = this.children.indexOf(view);
        if (current >= 0) this.children.splice(current, 1);
        this.children.splice(index ?? this.children.length, 0, view);
      },
    };
  }
  isDestroyed() { return this.dead; }
  getContentBounds() { return this.bounds; }
  setTitle(title) { this.title = title; }
  show() {}
  destroy() { this.dead = true; this.emit("closed"); }
}
function setup() {
  const panel = { tabs: [], bounds: null, boundsBySurfaceId: new Map(),
    visibleSurfaceIds: new Set(), attachedTabIdBySurfaceId: new Map() };
  const composition = createApplicationWindow({ BaseWindow, WebContentsView,
    options: { backgroundColor: "#123456" }, webPreferences: {}, getPanel: () => panel });
  return { ...composition, panel };
}

test("the same immutable native ID remains readable during and after closed cleanup", () => {
  const native = new BaseWindow();
  native.destroy();
  assert.throws(() => native.id, /Object has been destroyed/);
  const { window } = setup();
  const id = window.id;
  let closedId;
  window.on("closed", () => { closedId = window.id; });
  window.destroy();
  assert.equal(closedId, id);
  assert.equal(window.id, id);
  assert.deepEqual(Object.getOwnPropertyDescriptor(window, "id"),
    { value: id, writable: false, enumerable: false, configurable: false });
});

test("only the registered root main frame resolves an application window", () => {
  const { window, rootContents, panel } = setup();
  const guest = new WebContentsView();
  panel.tabs.push({ id: "guest", view: guest });
  const windows = new Set([window]);
  const event = sender => ({ sender, senderFrame: sender.mainFrame });
  assert.equal(applicationWindowForEvent(windows, event(rootContents)), window);
  assert.equal(applicationWindowForEvent(windows, event(guest.webContents)), null);
  assert.equal(applicationWindowForEvent(windows, { sender: rootContents, senderFrame: {} }), null);
  assert.equal(applicationWindowForEvent(new Set(), event(rootContents)), null);
  window.destroy();
  assert.equal(applicationWindowForEvent(windows, event(rootContents)), null);
});

test("physical parenting does not select a surface; two background pages stay below opaque root", async () => {
  const { window, rootView, panel, syncBrowserViews } = setup();
  const a = { id: "A", view: new WebContentsView() }, b = { id: "B", view: new WebContentsView() };
  panel.tabs.push(a, b);
  syncBrowserViews();
  assert.equal(window.children.at(-1), rootView);
  assert.equal(window.children.length, 3);
  assert.equal(panel.attachedTabIdBySurfaceId.size, 0);
  assert.deepEqual(a.view.bounds, { x: 0, y: 0, width: 800, height: 600 });
  assert.equal(a.view.webContents.focusCount, 0);
  panel.bounds = { x: 300, y: 20, width: 450, height: 350 };
  panel.visibleSurfaceIds.add("one");
  panel.attachedTabIdBySurfaceId.set("one", "A");
  syncBrowserViews();
  assert.equal(window.children.at(-1), a.view);
  assert.deepEqual(a.view.bounds, panel.bounds, "a surface without its own bounds retains the existing panel default contract");
  assert.deepEqual(b.view.bounds, { x: 0, y: 0, width: 450, height: 350 });
  panel.boundsBySurfaceId.set("two", { x: 0, y: 20, width: 200, height: 350 });
  panel.visibleSurfaceIds.add("two");
  panel.attachedTabIdBySurfaceId.set("two", "B");
  syncBrowserViews();
  assert.deepEqual(window.children, [rootView, a.view, b.view]);
  panel.visibleSurfaceIds.clear();
  syncBrowserViews();
  assert.equal(window.children.at(-1), rootView);
  assert.equal(window.children.length, 3);
  window.bounds = { width: 320, height: 240 };
  window.emit("resize");
  await tick();
  assert.deepEqual(rootView.bounds, { x: 0, y: 0, width: 320, height: 240 });
  assert.deepEqual(a.view.bounds, rootView.bounds);
});

test("OS reactivation restores a guest only while the existing surface maps permit it", () => {
  const { window, panel, rootContents, observeFocus } = setup();
  const tab = { id: "A", view: new WebContentsView() };
  panel.tabs.push(tab); observeFocus(tab.view.webContents);
  tab.view.webContents.focus();
  window.emit("focus");
  assert.equal(rootContents.focusCount, 1);
  panel.visibleSurfaceIds.add("one"); panel.attachedTabIdBySurfaceId.set("one", "A");
  tab.view.webContents.focus();
  window.emit("focus");
  assert.equal(tab.view.webContents.focusCount, 3);
});

test("close honors prevented root unload; root navigation does not replace window or page identities", () => {
  const { window, rootContents, panel } = setup();
  const tab = { id: "A", view: new WebContentsView() };
  panel.tabs.push(tab);
  rootContents.preventUnload = true;
  let prevented = false;
  window.emit("close", { preventDefault() { prevented = true; } });
  assert(prevented);
  assert.deepEqual(rootContents.closeOptions, { waitForBeforeUnload: true });
  assert(!window.isDestroyed());
  assert.equal(rootContentsForWindow(window), rootContents);
  rootContents.emit("page-title-updated", {}, "Recovered root");
  assert.equal(window.title, "Recovered root");
  assert(!tab.view.webContents.isDestroyed());
  rootContents.preventUnload = false;
  window.emit("close", { preventDefault() {} });
  assert(window.isDestroyed());
  assert(rootContents.isDestroyed());
});

test("default menu root actions use composition identity without changing other menu items", () => {
  const { window, rootContents } = setup();
  let reloaded = 0, other = 0;
  rootContents.reload = () => reloaded++;
  const item = { role: "reload", click: () => other++ };
  const edit = { role: "copy", click: () => other++ };
  BaseWindow.getFocusedWindow = () => window;
  const Menu = { getApplicationMenu: () => menu };
  const menu = { items: [item, edit] };
  adaptApplicationMenu(Menu, BaseWindow);
  item.click(); edit.click();
  assert.equal(reloaded, 1); assert.equal(other, 1);
});

test("resize events coalesce into one sync and an unchanged content size returns early", async () => {
  const { window, rootView, syncBrowserViews } = setup();
  let setBoundsCalls = 0;
  const originalSetBounds = rootView.setBounds.bind(rootView);
  rootView.setBounds = (bounds) => {
    setBoundsCalls += 1;
    originalSetBounds(bounds);
  };
  // The initial sync already applied the 800x600 bounds.
  syncBrowserViews();
  const baseline = setBoundsCalls;

  // Same content size: the resize handler returns early without scheduling.
  window.emit("resize");
  window.emit("resize");
  await tick();
  assert.equal(setBoundsCalls, baseline, "an unchanged content size must not reapply bounds");

  // A real size change emits a burst; only one sync runs for the burst.
  window.bounds = { width: 640, height: 480 };
  window.emit("resize");
  window.emit("resize");
  window.emit("resize");
  assert.equal(setBoundsCalls, baseline, "the sync waits for the coalesced tick");
  await tick();
  assert.equal(setBoundsCalls, baseline + 1, "one sync per resize burst");
  assert.deepEqual(rootView.bounds, { x: 0, y: 0, width: 640, height: 480 });

  // A second burst at the same size stays a no-op.
  window.emit("resize");
  await tick();
  assert.equal(setBoundsCalls, baseline + 1);
});

test("syncBrowserViews skips reordering children and reapplying identical bounds", () => {
  const { window, rootView, panel, syncBrowserViews } = setup();
  const a = { id: "A", view: new WebContentsView() };
  const b = { id: "B", view: new WebContentsView() };
  panel.tabs.push(a, b);
  panel.bounds = { x: 0, y: 0, width: 400, height: 300 };
  panel.visibleSurfaceIds.add("one");
  panel.attachedTabIdBySurfaceId.set("one", "A");
  syncBrowserViews();

  let addChildCalls = 0;
  let setBoundsCalls = 0;
  const addChildView = window.contentView.addChildView;
  window.contentView.addChildView = (...args) => {
    addChildCalls += 1;
    return addChildView(...args);
  };
  for (const view of [rootView, a.view, b.view]) {
    const original = view.setBounds.bind(view);
    view.setBounds = (bounds) => {
      setBoundsCalls += 1;
      original(bounds);
    };
  }

  // Nothing changed: a repeated sync must not reorder or rewrite native bounds.
  syncBrowserViews();
  assert.equal(addChildCalls, 0, "unchanged child order must not call addChildView");
  assert.equal(setBoundsCalls, 0, "unchanged bounds must not call setBounds");

  // Only the visible surface's bounds change: background and root stay put.
  panel.boundsBySurfaceId.set("one", { x: 0, y: 0, width: 200, height: 300 });
  syncBrowserViews();
  assert.equal(addChildCalls, 0, "order is still stable");
  assert.equal(setBoundsCalls, 1, "only the changed view is rewritten");
});
