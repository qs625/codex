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

async function closeBrowserPanelTabLifecycle(
  panel,
  tabId,
  { detachAttachedView, disposeTab, attachActiveView },
) {
  const index = panel.tabs.findIndex((tab) => tab.id === tabId);
  if (index === -1) {
    return false;
  }
  const tab = panel.tabs[index];
  const wasActive = panel.activeTabId === tab.id;
  const nextActiveTabId = nextBrowserTabIdAfterClose(
    panel.tabs,
    panel.activeTabId,
    tab.id,
  );
  if (wasActive) {
    detachAttachedView(panel, tab);
  }
  panel.tabs.splice(index, 1);
  if (wasActive) {
    panel.activeTabId = nextActiveTabId;
  }
  await disposeTab(panel, tab);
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
      if (cleanupErrors.length > 0 && error instanceof Error) {
        error.cause = new AggregateError(
          cleanupErrors,
          "Browser tab navigation rollback failed",
        );
      }
    }
    throw error;
  }
}

async function createBrowserPanelTabLifecycle(
  panel,
  { activate },
  { allocateTab, bindTab, disposeTab, selectTab },
) {
  const previousActiveTabId = panel.activeTabId;
  const tab = allocateTab();
  panel.tabs.push(tab);
  try {
    bindTab(panel, tab);
    if (activate || !panel.activeTabId) {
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
    if (cleanupErrors.length > 0 && error instanceof Error) {
      error.cause = new AggregateError(
        cleanupErrors,
        "Browser tab creation rollback failed",
      );
    }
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
