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

  function syncBrowserViews() {
    if (window.isDestroyed() || disposing) return;
    const size = window.getContentBounds();
    rootView.setBounds({ x: 0, y: 0, width: size.width, height: size.height });
    const panel = getPanel(window);
    if (!panel) return;
    const live = panel.tabs.filter(tab => tab.view.webContents && !tab.view.webContents.isDestroyed());
    const surfaces = Array.from(panel.attachedTabIdBySurfaceId)
      .filter(([surfaceId]) => panel.visibleSurfaceIds.has(surfaceId));
    const preferred = [panel.bounds, ...panel.boundsBySurfaceId.values()]
      .find(bounds => bounds?.width > 0 && bounds?.height > 0) ?? size;
    const background = {
      x: 0, y: 0,
      width: Math.max(1, Math.min(preferred.width, size.width)),
      height: Math.max(1, Math.min(preferred.height, size.height)),
    };
    // Reorder within the same parent. Never detach a live background page.
    for (const tab of live) {
      const visible = surfaces.some(([, id]) => id === tab.id);
      if (!visible) {
        window.contentView.addChildView(tab.view, 0);
        tab.view.setBounds(background);
      }
    }
    window.contentView.addChildView(rootView);
    for (const [surfaceId, tabId] of surfaces) {
      const tab = live.find(candidate => candidate.id === tabId);
      const bounds = panel.boundsBySurfaceId.get(surfaceId) ?? panel.bounds;
      if (tab && bounds?.width > 0 && bounds?.height > 0) {
        window.contentView.addChildView(tab.view);
        tab.view.setBounds(bounds);
      }
    }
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
  window.on("resize", syncBrowserViews);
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
    window.removeListener("resize", syncBrowserViews);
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
