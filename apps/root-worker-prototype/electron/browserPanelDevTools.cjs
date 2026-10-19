const DEVICE_MODE_TOOLBOX_PATH = "/bundled/device_mode_emulation_frame.html";

function isAllowedDeviceModeToolboxUrl(value) {
  try {
    const url = new URL(value);
    return (
      url.protocol === "devtools:" &&
      url.hostname === "devtools" &&
      url.pathname === DEVICE_MODE_TOOLBOX_PATH
    );
  } catch {
    return false;
  }
}

function secureDevToolsWebPreferences(partition) {
  return {
    contextIsolation: true,
    nodeIntegration: false,
    sandbox: true,
    webSecurity: true,
    partition,
  };
}

function windowIsLive(window) {
  return window && !window.isDestroyed();
}

function createBrowserPanelDevToolsController({
  BrowserWindow,
  logger = console,
}) {
  let nextGeneration = 0;
  const recordsByTabId = new Map();

  function isCurrent(record) {
    return recordsByTabId.get(record.tab.id) === record;
  }

  function destroyWindow(window) {
    if (windowIsLive(window)) {
      window.destroy();
    }
  }

  function disposeRecord(record, { closeInspected = true } = {}) {
    if (record.disposed) {
      return;
    }
    record.disposed = true;
    if (isCurrent(record)) {
      recordsByTabId.delete(record.tab.id);
    }
    const inspectedWebContents = record.tab.view.webContents;
    inspectedWebContents.removeListener?.(
      "devtools-closed",
      record.onDevToolsClosed,
    );
    inspectedWebContents.removeListener?.("destroyed", record.onTabDestroyed);
    for (const child of record.toolboxWindows) {
      destroyWindow(child);
    }
    record.toolboxWindows.clear();
    if (
      closeInspected &&
      !inspectedWebContents.isDestroyed() &&
      inspectedWebContents.isDevToolsOpened?.()
    ) {
      inspectedWebContents.closeDevTools();
    }
    destroyWindow(record.devToolsWindow);
  }

  function closeForTab(tab) {
    const record = recordsByTabId.get(tab.id);
    if (record) {
      disposeRecord(record);
    }
  }

  function openForTab(tab) {
    const inspectedWebContents = tab.view.webContents;
    const existing = recordsByTabId.get(tab.id);
    if (existing && windowIsLive(existing.devToolsWindow)) {
      existing.devToolsWindow.show();
      existing.devToolsWindow.focus();
      return existing.devToolsWindow;
    }
    if (existing) {
      disposeRecord(existing);
    }

    const generation = ++nextGeneration;
    const partition = `browser-devtools-${tab.id}-${generation}`;
    const devToolsWindow = new BrowserWindow({
      width: 1000,
      height: 760,
      show: true,
      title: "Browser DevTools",
      webPreferences: secureDevToolsWebPreferences(partition),
    });
    const record = {
      tab,
      generation,
      devToolsWindow,
      toolboxWindows: new Set(),
      disposed: false,
      onDevToolsClosed: null,
      onTabDestroyed: null,
    };
    recordsByTabId.set(tab.id, record);

    devToolsWindow.webContents.setWindowOpenHandler((details) => {
      if (!isCurrent(record) || !isAllowedDeviceModeToolboxUrl(details.url)) {
        return { action: "deny" };
      }
      return {
        action: "allow",
        overrideBrowserWindowOptions: {
          width: 760,
          height: 760,
          show: true,
          title: "Device Mode",
          webPreferences: secureDevToolsWebPreferences(partition),
        },
      };
    });
    devToolsWindow.webContents.on(
      "did-create-window",
      (toolboxWindow, details) => {
        if (!isCurrent(record) || !isAllowedDeviceModeToolboxUrl(details.url)) {
          destroyWindow(toolboxWindow);
          return;
        }
        record.toolboxWindows.add(toolboxWindow);
        toolboxWindow.webContents.setWindowOpenHandler(() => ({
          action: "deny",
        }));
        const guardNavigation = (event, url) => {
          if (!isAllowedDeviceModeToolboxUrl(url)) {
            event.preventDefault();
          }
        };
        toolboxWindow.webContents.on("will-navigate", guardNavigation);
        toolboxWindow.webContents.on("will-redirect", guardNavigation);
        toolboxWindow.on("closed", () => {
          if (isCurrent(record)) {
            record.toolboxWindows.delete(toolboxWindow);
          }
        });
      },
    );

    record.onDevToolsClosed = () => {
      if (isCurrent(record)) {
        disposeRecord(record, { closeInspected: false });
      }
    };
    record.onTabDestroyed = () => {
      if (isCurrent(record)) {
        disposeRecord(record, { closeInspected: false });
      }
    };
    inspectedWebContents.on("devtools-closed", record.onDevToolsClosed);
    inspectedWebContents.on("destroyed", record.onTabDestroyed);
    devToolsWindow.on("closed", () => {
      if (isCurrent(record)) {
        disposeRecord(record);
      }
    });

    try {
      inspectedWebContents.setDevToolsWebContents(devToolsWindow.webContents);
      inspectedWebContents.openDevTools({
        mode: "undocked",
        activate: true,
        title: "Browser DevTools",
      });
    } catch (error) {
      disposeRecord(record, { closeInspected: false });
      logger.warn?.(
        "[prototype] failed to open controlled Browser DevTools",
        error,
      );
      throw error;
    }
    return devToolsWindow;
  }

  function closeAll() {
    for (const record of [...recordsByTabId.values()]) {
      disposeRecord(record);
    }
  }

  return {
    closeAll,
    closeForTab,
    openForTab,
  };
}

module.exports = {
  DEVICE_MODE_TOOLBOX_PATH,
  createBrowserPanelDevToolsController,
  isAllowedDeviceModeToolboxUrl,
  secureDevToolsWebPreferences,
};
