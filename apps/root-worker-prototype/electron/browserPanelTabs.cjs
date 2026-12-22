function nextBrowserTabIdAfterClose(tabs, activeTabId, closedTabId) {
  const index = tabs.findIndex((tab) => tab.id === closedTabId);
  if (index === -1) {
    return activeTabId;
  }
  if (activeTabId !== closedTabId) {
    return activeTabId;
  }
  const remainingTabs = tabs.filter((tab) => tab.id !== closedTabId);
  if (remainingTabs.length === 0) {
    return null;
  }
  return remainingTabs[Math.min(index, remainingTabs.length - 1)].id;
}

function shouldDetachAttachedBrowserPanelView({
  attachedTabId,
  tabDestroyed,
  windowDestroyed,
}) {
  return Boolean(attachedTabId) && !windowDestroyed && !tabDestroyed;
}

function shouldAttachBrowserPanelView({
  boundsVisible,
  tabMissing,
  tabDestroyed,
  panelVisible,
  windowDestroyed,
}) {
  return (
    !tabMissing &&
    panelVisible &&
    boundsVisible &&
    !windowDestroyed &&
    !tabDestroyed
  );
}

function isBrowserPanelTabAlreadyAttached({ attachedTabId, tabId }) {
  return Boolean(attachedTabId && tabId && attachedTabId === tabId);
}

const closingTabs = new WeakMap();

function attachCleanupErrors(error, cleanupErrors, message) {
  if (cleanupErrors.length > 0 && error instanceof Error) {
    error.cause = new AggregateError(cleanupErrors, message);
  }
}

async function closeBrowserPanelTabLifecycle(panel, tabId, hooks) {
  const tab = panel.tabs.find(candidate => candidate.id === tabId);
  if (!tab) return false;
  const pending = closingTabs.get(tab);
  if (pending) return pending;
  // Register before invoking disposal, which can synchronously emit destroyed.
  const closing = Promise.resolve().then(() => finishCloseBrowserPanelTabLifecycle(panel, tab, hooks));
  closingTabs.set(tab, closing);
  try { return await closing; }
  finally { if (closingTabs.get(tab) === closing) closingTabs.delete(tab); }
}

async function finishCloseBrowserPanelTabLifecycle(
  panel,
  tab,
  { detachAttachedView, disposeTab, attachActiveView },
) {
  const index = panel.tabs.indexOf(tab);
  if (index === -1) {
    return false;
  }
  const wasActive = panel.activeTabId === tab.id;
  const nextActiveTabId = nextBrowserTabIdAfterClose(
    panel.tabs,
    panel.activeTabId,
    tab.id,
  );
  if (wasActive) {
    detachAttachedView(panel, tab);
  }
  await disposeTab(panel, tab);
  // Disposal may emit destroyed and remove the tab through the native event.
  // Failed disposal must leave a live tab in the registry for recovery.
  const remainingIndex = panel.tabs.indexOf(tab);
  if (remainingIndex !== -1) panel.tabs.splice(remainingIndex, 1);
  if (wasActive && panel.activeTabId === tab.id) {
    panel.activeTabId = nextActiveTabId;
  }
  if (wasActive && panel.activeTabId && panel.visible) {
    attachActiveView(panel, { raise: true });
  }
  return true;
}

async function createBrowserPanelTabWithNavigation(
  panel,
  { activate, surfaceId, target, threadId = null },
  { closeTab, createTab, loadTabUrl, selectTab },
) {
  const previousActiveTabId = panel.activeTabId;
  let tab = null;
  try {
    tab = await createTab(panel, { activate, threadId });
    await loadTabUrl(panel, tab, target, {
      requireVisiblePanel: false,
      surfaceId,
    });
    return tab;
  } catch (error) {
    if (tab) {
      const cleanupErrors = [];
      try {
        await closeTab(panel, tab.id);
      } catch (cleanupError) {
        cleanupErrors.push(cleanupError);
      }
      if (
        activate &&
        previousActiveTabId &&
        panel.tabs.some((candidate) => candidate.id === previousActiveTabId)
      ) {
        try {
          selectTab(panel, previousActiveTabId);
        } catch (cleanupError) {
          cleanupErrors.push(cleanupError);
        }
      }
      attachCleanupErrors(
        error,
        cleanupErrors,
        "Browser tab navigation rollback failed",
      );
    }
    throw error;
  }
}

async function createBrowserPanelTabLifecycle(
  panel,
  { activate = true },
  { allocateTab, bindTab, disposeTab, selectTab },
) {
  const previousActiveTabId = panel.activeTabId;
  const tab = allocateTab();
  panel.tabs.push(tab);
  try {
    bindTab(panel, tab);
    if (activate) {
      selectTab(panel, tab.id);
    }
    return tab;
  } catch (error) {
    const index = panel.tabs.findIndex((candidate) => candidate.id === tab.id);
    if (index !== -1) {
      panel.tabs.splice(index, 1);
    }
    const previousTabStillExists =
      previousActiveTabId &&
      panel.tabs.some((candidate) => candidate.id === previousActiveTabId);
    const shouldRestorePreviousTab =
      previousTabStillExists && panel.activeTabId !== previousActiveTabId;
    if (panel.activeTabId === tab.id) {
      panel.activeTabId = previousTabStillExists ? previousActiveTabId : null;
    }
    const cleanupErrors = [];
    try {
      await disposeTab(panel, tab);
    } catch (cleanupError) {
      cleanupErrors.push(cleanupError);
    }
    if (shouldRestorePreviousTab) {
      try {
        panel.activeTabId = previousActiveTabId;
        selectTab(panel, previousActiveTabId);
      } catch (cleanupError) {
        cleanupErrors.push(cleanupError);
      }
    }
    attachCleanupErrors(
      error,
      cleanupErrors,
      "Browser tab creation rollback failed",
    );
    throw error;
  }
}

module.exports = {
  closeBrowserPanelTabLifecycle,
  createBrowserPanelTabLifecycle,
  createBrowserPanelTabWithNavigation,
  isBrowserPanelTabAlreadyAttached,
  shouldAttachBrowserPanelView,
  shouldDetachAttachedBrowserPanelView,
};
