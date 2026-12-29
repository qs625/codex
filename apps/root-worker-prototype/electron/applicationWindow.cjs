"use strict";

// Native composition only. Thread/tab/surface authorization stays with main's
// window registry and Browser panel maps.
const compositions = new WeakMap();
const patchedMenus = new WeakSet();

function rootContentsForWindow(window) {
  return compositions.get(window)?.rootContents ?? null;
}

function applicationWindowForEvent(windows, event) {
  if (!event.senderFrame || event.senderFrame !== event.sender.mainFrame) return null;
  for (const window of windows) {
    if (!window.isDestroyed() && rootContentsForWindow(window) === event.sender) return window;
  }
  return null;
}

function createApplicationWindow({ BaseWindow, WebContentsView, options, webPreferences, getPanel }) {
  const window = new BaseWindow({ ...options, show: false });
  // Match BrowserWindow's public JS identity lifetime: native getters are
  // unavailable by the time "closed" runs, but teardown still owns this ID.
  Object.defineProperty(window, "id", { value: window.id, writable: false });
  const rootView = new WebContentsView({ webPreferences });
  const rootContents = rootView.webContents;
  rootView.setBackgroundColor(options.backgroundColor);
  window.contentView.addChildView(rootView);
  let focusedContents = rootContents;
  let disposing = false;
  // Last bounds applied to each native view. A resize fires many times while
  // the macOS titlebar zoom animates; re-applying identical bounds or
  // re-ordering children on every tick is wasted native work.
  const lastAppliedBounds = new WeakMap();
  let pendingResizeSync = null;
  let lastResizeContentSize = null;

  function setBoundsIfChanged(view, bounds) {
    const previous = lastAppliedBounds.get(view);
    if (
      previous &&
      previous.x === bounds.x &&
      previous.y === bounds.y &&
      previous.width === bounds.width &&
      previous.height === bounds.height
    ) {
      return;
    }
    lastAppliedBounds.set(view, { x: bounds.x, y: bounds.y, width: bounds.width, height: bounds.height });
    view.setBounds(bounds);
  }

  // The original reorder pass moves every background tab to index 0, then
  // raises the root, then raises each visible surface tab in map order. When
  // the current children already equal that result, skip the native reorder
  // calls entirely. `moveTo` mirrors addChildView's move-or-insert semantics.
  function expectedChildOrder(backgroundTabs, surfaceTabs) {
    const order = [];
    const moveTo = (view, index) => {
      const current = order.indexOf(view);
      if (current >= 0) order.splice(current, 1);
      if (index === undefined) order.push(view);
      else order.splice(index, 0, view);
    };
    for (const tab of backgroundTabs) moveTo(tab.view, 0);
    moveTo(rootView);
    for (const tab of surfaceTabs) moveTo(tab.view);
    return order;
  }

  function childOrderMatches(backgroundTabs, surfaceTabs) {
    const children = window.contentView.children;
    if (!Array.isArray(children)) return false;
    const expected = expectedChildOrder(backgroundTabs, surfaceTabs);
    return (
      children.length === expected.length &&
      expected.every((view, index) => children[index] === view)
    );
  }

  function syncBrowserViews() {
    if (window.isDestroyed() || disposing) return;
    const size = window.getContentBounds();
    setBoundsIfChanged(rootView, { x: 0, y: 0, width: size.width, height: size.height });
    const panel = getPanel(window);
    if (!panel) return;
    const live = panel.tabs.filter(tab => tab.view.webContents && !tab.view.webContents.isDestroyed());
    const surfaces = Array.from(panel.attachedTabIdBySurfaceId)
      .filter(([surfaceId]) => panel.visibleSurfaceIds.has(surfaceId));
    const surfaceTabs = [];
    for (const [, tabId] of surfaces) {
      const tab = live.find(candidate => candidate.id === tabId);
      if (tab) surfaceTabs.push(tab);
    }
    const surfaceTabIds = new Set(surfaceTabs.map(tab => tab.id));
    const backgroundTabs = live.filter(tab => !surfaceTabIds.has(tab.id));
    const preferred = [panel.bounds, ...panel.boundsBySurfaceId.values()]
      .find(bounds => bounds?.width > 0 && bounds?.height > 0) ?? size;
    const background = {
      x: 0, y: 0,
      width: Math.max(1, Math.min(preferred.width, size.width)),
      height: Math.max(1, Math.min(preferred.height, size.height)),
    };
    if (!childOrderMatches(backgroundTabs, surfaceTabs)) {
      // Reorder within the same parent. Never detach a live background page.
      for (const tab of backgroundTabs) {
        window.contentView.addChildView(tab.view, 0);
      }
      window.contentView.addChildView(rootView);
      for (const tab of surfaceTabs) {
        window.contentView.addChildView(tab.view);
      }
    }
    for (const tab of backgroundTabs) {
      setBoundsIfChanged(tab.view, background);
    }
    for (const [surfaceId, tabId] of surfaces) {
      const tab = live.find(candidate => candidate.id === tabId);
      const bounds = panel.boundsBySurfaceId.get(surfaceId) ?? panel.bounds;
      if (tab && bounds?.width > 0 && bounds?.height > 0) {
        setBoundsIfChanged(tab.view, bounds);
      }
    }
  }

  // Coalesce the burst of native resize events into one sync after the current
  // event-loop turn. Main-process Electron has no rAF, so a zero-delay timer
  // plays that role; a single pending handle means at most one sync per tick.
  function scheduleBrowserViewsSync() {
    if (pendingResizeSync !== null) return;
    pendingResizeSync = setTimeout(() => {
      pendingResizeSync = null;
      syncBrowserViews();
    }, 0);
  }

  function onResize() {
    if (window.isDestroyed() || disposing) return;
    const size = window.getContentBounds();
    const key = `${size.width}x${size.height}`;
    // Duplicate resize events with an unchanged content size must not schedule
    // another native-view pass.
    if (key === lastResizeContentSize) return;
    lastResizeContentSize = key;
    scheduleBrowserViewsSync();
  }

  const onFocus = () => {
    const panel = getPanel(window);
    const mayRestoreGuest = panel && Array.from(panel.attachedTabIdBySurfaceId)
      .some(([surfaceId, tabId]) => panel.visibleSurfaceIds.has(surfaceId) &&
        panel.tabs.some(tab => tab.id === tabId && tab.view.webContents === focusedContents));
    const contents = mayRestoreGuest ? focusedContents : rootContents;
    if (!contents.isDestroyed()) contents.focus();
  };
  const observeFocus = contents => {
    const focused = () => { focusedContents = contents; };
    contents.on("focus", focused);
    contents.once("destroyed", () => {
      contents.removeListener("focus", focused);
      if (focusedContents === contents) focusedContents = rootContents;
    });
  };
  observeFocus(rootContents);
  window.on("focus", onFocus);
  window.on("resize", onResize);
  // Public close() honors the root page's beforeunload/unload. A prevented
  // unload leaves this exact native window, root and guest pages alive.
  window.on("close", event => {
    if (!rootContents.isDestroyed()) {
      event.preventDefault();
      rootContents.close({ waitForBeforeUnload: true });
    }
  });
  rootContents.on("page-title-updated", (_event, title) => {
    if (!window.isDestroyed()) window.setTitle(title);
  });
  rootContents.once("destroyed", () => {
    if (!window.isDestroyed()) window.destroy();
  });
  window.once("closed", () => {
    disposing = true;
    window.removeListener("focus", onFocus);
    window.removeListener("resize", onResize);
    if (pendingResizeSync !== null) {
      clearTimeout(pendingResizeSync);
      pendingResizeSync = null;
    }
    if (!rootContents.isDestroyed()) rootContents.destroy();
  });
  const composition = { window, rootView, rootContents, syncBrowserViews, observeFocus };
  compositions.set(window, composition);
  syncBrowserViews();
  if (options.show !== false) window.show();
  return composition;
}

function compositionForWindow(window) {
  return compositions.get(window);
}

// Electron's default reload roles explicitly require instanceof BrowserWindow.
// Keep the existing menu/accelerators and replace only those root-page actions.
function adaptApplicationMenu(Menu, BaseWindow) {
  const menu = Menu.getApplicationMenu();
  if (!menu || patchedMenus.has(menu)) return;
  patchedMenus.add(menu);
  const walk = items => {
    for (const item of items) {
      if (item.submenu) walk(item.submenu.items);
      const role = item.role?.toLowerCase();
      if (!["reload", "forcereload", "toggledevtools"].includes(role)) continue;
      const original = item.click;
      item.click = (...args) => {
        const window = BaseWindow.getFocusedWindow();
        const contents = rootContentsForWindow(window);
        if (!contents || contents.isDestroyed()) return original?.(...args);
        if (role === "reload") contents.reload();
        else if (role === "forcereload") contents.reloadIgnoringCache();
        else contents.toggleDevTools();
      };
    }
  };
  walk(menu.items);
}

module.exports = {
  adaptApplicationMenu, applicationWindowForEvent, compositionForWindow,
  createApplicationWindow, rootContentsForWindow,
};
