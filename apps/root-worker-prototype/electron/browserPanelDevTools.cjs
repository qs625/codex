function inspectedWebContentsForTab(tab) {
  return tab?.view?.webContents ?? null;
}

function closeDevToolsForTab(tab) {
  const inspectedWebContents = inspectedWebContentsForTab(tab);
  if (
    !inspectedWebContents ||
    inspectedWebContents.isDestroyed() ||
    !inspectedWebContents.isDevToolsOpened?.()
  ) {
    return;
  }
  inspectedWebContents.closeDevTools();
}

function createBrowserPanelDevToolsController() {
  function openForTab(tab) {
    const inspectedWebContents = inspectedWebContentsForTab(tab);
    if (!inspectedWebContents || inspectedWebContents.isDestroyed()) {
      throw new Error("Browser tab is no longer available");
    }
    inspectedWebContents.openDevTools({
      mode: "right",
      activate: true,
    });
    return inspectedWebContents.devToolsWebContents ?? null;
  }

  function closeForTab(tab) {
    closeDevToolsForTab(tab);
  }

  function closeAll(tabs) {
    for (const tab of tabs) {
      closeDevToolsForTab(tab);
    }
  }

  return {
    closeAll,
    closeForTab,
    openForTab,
  };
}

module.exports = {
  createBrowserPanelDevToolsController,
};
