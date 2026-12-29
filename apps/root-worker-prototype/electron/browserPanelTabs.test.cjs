const test = require("node:test");
const assert = require("node:assert/strict");
const { readSource, sourceSlice } = require("./sourceAssertions.cjs");

const {
  closeBrowserPanelTabLifecycle,
  createBrowserPanelTabLifecycle,
  createBrowserPanelTabWithNavigation,
  isBrowserPanelTabAlreadyAttached,
  shouldAttachBrowserPanelView,
  shouldDetachAttachedBrowserPanelView,
} = require("./browserPanelTabs.cjs");

const mainSource = readSource("main.cjs");
const surfaceSource = readSource("browserPanelSurface.cjs");

test("UI and MCP concurrent close share disposal and only remove the same destroyed tab", async () => {
  const tab = { id: "one" }, other = { id: "other" };
  const panel = { tabs: [tab, other], activeTabId: "one", visible: false };
  let release, disposals = 0;
  const hooks = {
    detachAttachedView() {}, attachActiveView() {},
    disposeTab: async () => { disposals++; await new Promise(resolve => { release = resolve; }); },
  };
  const first = closeBrowserPanelTabLifecycle(panel, "one", hooks);
  const second = closeBrowserPanelTabLifecycle(panel, "one", hooks);
  await Promise.resolve();
  assert.equal(disposals, 1);
  assert.deepEqual(panel.tabs, [tab, other]);
  // Native destroyed handler can remove the original before disposal resolves.
  const replacement = { id: "one" };
  panel.tabs = [replacement, other];
  release();
  assert.equal(await first, true);
  assert.equal(await second, true);
  assert.deepEqual(panel.tabs, [replacement, other]);
});

test("failed disposal keeps the live tab registered and permits another close attempt", async () => {
  const tab = { id: "one" };
  const panel = { tabs: [tab], activeTabId: "one", visible: false };
  const hooks = { detachAttachedView() {}, attachActiveView() {}, disposeTab: async () => { throw new Error("dispose failed"); } };
  await assert.rejects(closeBrowserPanelTabLifecycle(panel, "one", hooks), /dispose failed/);
  assert.deepEqual(panel.tabs, [tab]);
  hooks.disposeTab = async () => {};
  assert.equal(await closeBrowserPanelTabLifecycle(panel, "one", hooks), true);
  assert.equal(await closeBrowserPanelTabLifecycle(panel, "one", hooks), false);
});

test("browser tabs retain their creation thread across navigation and state replay", () => {
  const createSource = sourceSlice(
    mainSource,
    "async function createBrowserPanelTab(",
    "async function loadBrowserPanelTabUrl(",
  );
  const navigateSource = sourceSlice(
    mainSource,
    'ipcMain.handle("codex:browser:navigate"',
    'ipcMain.handle("codex:browser:newTab"',
  );
  assert.match(
    mainSource,
    /ipcMain\.handle\("codex:browser:newTab"[\s\S]*const threadId =[\s\S]*options\.threadId[\s\S]*createBrowserPanelTabWithNavigation\([\s\S]*threadId[\s\S]*createBrowserPanelTab\(panel, \{ activate, threadId \}\)/,
  );
  assert.match(createSource, /state: \{[\s\S]*threadId,/);
  assert.doesNotMatch(navigateSource, /threadId\s*=/);
  assert.match(
    mainSource,
    /function browserPanelState\(panel\)[\s\S]*tabs: panel\.tabs\.map\([\s\S]*\.\.\.tab\.state/,
  );
  assert.match(
    mainSource,
    /setWindowOpenHandler\([\s\S]*createBrowserPanelTab\(panel, \{[\s\S]*threadId: tab\.state\.threadId/,
    "popup tabs must inherit the exact origin of their opener",
  );
});

function createPanel({ tabIds, activeTabId, attachedTabId = activeTabId }) {
  return {
    tabs: tabIds.map((id) => ({ id })),
    activeTabId,
    attachedTabId,
    visible: true,
    destroying: false,
  };
}

function createCloseLifecycleHooks(events, options = {}) {
  let resolveDispose;
  return {
    hooks: {
      detachAttachedView(targetPanel) {
        events.push(`detach:${targetPanel.attachedTabId}`);
        targetPanel.attachedTabId = null;
      },
      disposeTab(_targetPanel, tab) {
        events.push(`dispose-start:${tab.id}`);
        return new Promise((resolve) => {
          resolveDispose = () => {
            events.push(`dispose-done:${tab.id}`);
            resolve();
          };
        });
      },
      attachActiveView(targetPanel, { raise } = {}) {
        if (options.expectAttach === false) {
          events.push("attach-unexpected");
          return false;
        }
        events.push(`attach:${targetPanel.activeTabId}:raise=${raise}`);
        targetPanel.attachedTabId = targetPanel.activeTabId;
        return true;
      },
    },
    resolveDispose() {
      assert.equal(typeof resolveDispose, "function");
      resolveDispose();
    },
  };
}

test("targeted tab creation navigates without requiring a visible Browser page", async () => {
  const panel = createPanel({
    tabIds: ["tab-a"],
    activeTabId: "tab-a",
  });
  panel.visible = false;
  const calls = [];
  const tab = await createBrowserPanelTabWithNavigation(
    panel,
    {
      activate: true,
      surfaceId: "browser-surface-manager",
      target: "https://example.com/design",
      threadId: "thread-origin",
    },
    {
      createTab: (targetPanel, options) => {
        const created = { id: "tab-b", threadId: options.threadId };
        targetPanel.tabs.push(created);
        targetPanel.activeTabId = created.id;
        calls.push(["create", options]);
        return created;
      },
      loadTabUrl: async (_targetPanel, created, target, options) => {
        calls.push(["navigate", created.id, target, options]);
      },
      closeTab: async () => {
        throw new Error("successful creation must not roll back");
      },
      selectTab: () => {
        throw new Error("successful creation must not restore selection");
      },
    },
  );

  assert.deepEqual(tab, { id: "tab-b", threadId: "thread-origin" });
  assert.equal(panel.activeTabId, "tab-b");
  assert.deepEqual(calls, [
    ["create", { activate: true, threadId: "thread-origin" }],
    [
      "navigate",
      "tab-b",
      "https://example.com/design",
      {
        requireVisiblePanel: false,
        surfaceId: "browser-surface-manager",
      },
    ],
  ]);
});

test("tabs opened from different threads retain independent origins", async () => {
  const panel = createPanel({
    tabIds: [],
    activeTabId: null,
  });
  let nextId = 0;
  const hooks = {
    createTab: (targetPanel, options) => {
      const created = {
        id: `tab-${++nextId}`,
        threadId: options.threadId,
      };
      targetPanel.tabs.push(created);
      targetPanel.activeTabId = created.id;
      return created;
    },
    loadTabUrl: async () => {},
    closeTab: async () => {},
    selectTab: () => true,
  };

  const fromA = await createBrowserPanelTabWithNavigation(
    panel,
    {
      activate: true,
      surfaceId: "browser-surface-manager",
      target: "https://a.example",
      threadId: "thread-a",
    },
    hooks,
  );
  const fromB = await createBrowserPanelTabWithNavigation(
    panel,
    {
      activate: true,
      surfaceId: "browser-surface-manager",
      target: "https://b.example",
      threadId: "thread-b",
    },
    hooks,
  );

  assert.equal(fromA.threadId, "thread-a");
  assert.equal(fromB.threadId, "thread-b");
  assert.deepEqual(
    panel.tabs.map((tab) => [tab.id, tab.threadId]),
    [
      ["tab-1", "thread-a"],
      ["tab-2", "thread-b"],
    ],
  );
});

test("tab creation destroys and unregisters a partial tab when binding fails", async () => {
  const panel = createPanel({
    tabIds: ["tab-a"],
    activeTabId: "tab-a",
  });
  let destroyed = false;

  await assert.rejects(
    createBrowserPanelTabLifecycle(
      panel,
      { activate: true },
      {
        allocateTab: () => ({ id: "tab-b" }),
        bindTab: () => {
          throw new Error("bind failure");
        },
        selectTab: () => {
          throw new Error("selection must not run");
        },
        disposeTab: async (_targetPanel, tab) => {
          assert.equal(tab.id, "tab-b");
          destroyed = true;
        },
      },
    ),
    /bind failure/,
  );

  assert.equal(destroyed, true);
  assert.deepEqual(panel.tabs.map((tab) => tab.id), ["tab-a"]);
  assert.equal(panel.activeTabId, "tab-a");
});

test("tab creation destroys a partial tab and restores A after activation attach fails", async () => {
  const panel = createPanel({
    tabIds: ["tab-a"],
    activeTabId: "tab-a",
  });
  let destroyed = false;
  const selections = [];

  await assert.rejects(
    createBrowserPanelTabLifecycle(
      panel,
      { activate: true },
      {
        allocateTab: () => ({ id: "tab-b" }),
        bindTab: () => {},
        selectTab: (targetPanel, tabId) => {
          selections.push(tabId);
          targetPanel.activeTabId = tabId;
          if (tabId === "tab-b") {
            throw new Error("attach failure");
          }
        },
        disposeTab: async (_targetPanel, tab) => {
          assert.equal(tab.id, "tab-b");
          destroyed = true;
        },
      },
    ),
    /attach failure/,
  );

  assert.equal(destroyed, true);
  assert.deepEqual(panel.tabs.map((tab) => tab.id), ["tab-a"]);
  assert.equal(panel.activeTabId, "tab-a");
  assert.deepEqual(selections, ["tab-b", "tab-a"]);
});

test("tab creation preserves the original error when disposal rejects", async () => {
  const panel = createPanel({
    tabIds: ["tab-a"],
    activeTabId: "tab-a",
  });
  const originalError = new Error("attach failure");
  let rejection;

  try {
    await createBrowserPanelTabLifecycle(
      panel,
      { activate: true },
      {
        allocateTab: () => ({ id: "tab-b" }),
        bindTab: () => {},
        selectTab: (targetPanel, tabId) => {
          targetPanel.activeTabId = tabId;
          if (tabId === "tab-b") {
            throw originalError;
          }
        },
        disposeTab: async () => {
          throw new Error("web contents disposal failure");
        },
      },
    );
  } catch (error) {
    rejection = error;
  }

  assert.equal(rejection, originalError);
  assert.match(String(rejection.cause), /Browser tab creation rollback failed/);
  assert.deepEqual(panel.tabs.map((tab) => tab.id), ["tab-a"]);
  assert.equal(panel.activeTabId, "tab-a");
});

test("failed targeted tab creation removes the partial tab and restores active state", async () => {
  const panel = createPanel({
    tabIds: ["tab-a", "tab-other"],
    activeTabId: "tab-a",
  });
  const calls = [];

  await assert.rejects(
    createBrowserPanelTabWithNavigation(
      panel,
      {
        activate: true,
        surfaceId: "browser-surface-manager",
        target: "https://invalid.example",
      },
      {
        createTab: (targetPanel) => {
          const created = { id: "tab-b" };
          targetPanel.tabs.push(created);
          targetPanel.activeTabId = created.id;
          return created;
        },
        loadTabUrl: async () => {
          throw new Error("typed navigation failure");
        },
        closeTab: async (targetPanel, tabId) => {
          calls.push(`close:${tabId}`);
          targetPanel.tabs = targetPanel.tabs.filter((tab) => tab.id !== tabId);
          targetPanel.activeTabId = "tab-other";
        },
        selectTab: (targetPanel, tabId) => {
          calls.push(`select:${tabId}`);
          targetPanel.activeTabId = tabId;
          return true;
        },
      },
    ),
    /typed navigation failure/,
  );

  assert.deepEqual(panel.tabs.map((tab) => tab.id), ["tab-a", "tab-other"]);
  assert.equal(panel.activeTabId, "tab-a");
  assert.deepEqual(calls, ["close:tab-b", "select:tab-a"]);
});

test("failed targeted navigation restores the prior tab when disposal rejects", async () => {
  const panel = createPanel({
    tabIds: ["tab-a"],
    activeTabId: "tab-a",
  });

  const navigationError = new Error("typed navigation failure");
  let rejection;
  try {
    await createBrowserPanelTabWithNavigation(
      panel,
      {
        activate: true,
        surfaceId: "browser-surface-manager",
        target: "https://invalid.example",
      },
      {
        createTab: (targetPanel) => {
          const created = { id: "tab-b" };
          targetPanel.tabs.push(created);
          targetPanel.activeTabId = created.id;
          return created;
        },
        loadTabUrl: async () => {
          throw navigationError;
        },
        closeTab: async (targetPanel, tabId) => {
          targetPanel.tabs = targetPanel.tabs.filter((tab) => tab.id !== tabId);
          targetPanel.activeTabId = null;
          throw new Error("web contents disposal failure");
        },
        selectTab: (targetPanel, tabId) => {
          targetPanel.activeTabId = tabId;
          return true;
        },
      },
    );
  } catch (error) {
    rejection = error;
  }

  assert.equal(rejection, navigationError);
  assert.match(String(rejection.cause), /Browser tab navigation rollback failed/);
  assert.deepEqual(panel.tabs.map((tab) => tab.id), ["tab-a"]);
  assert.equal(panel.activeTabId, "tab-a");
});

test("shouldDetachAttachedBrowserPanelView skips destroyed windows and tabs", () => {
  assert.equal(
    shouldDetachAttachedBrowserPanelView({
      attachedTabId: "tab-a",
      tabDestroyed: false,
      windowDestroyed: false,
    }),
    true,
  );
  assert.equal(
    shouldDetachAttachedBrowserPanelView({
      attachedTabId: "tab-a",
      tabDestroyed: false,
      windowDestroyed: true,
    }),
    false,
  );
  assert.equal(
    shouldDetachAttachedBrowserPanelView({
      attachedTabId: "tab-a",
      tabDestroyed: true,
      windowDestroyed: false,
    }),
    false,
  );
  assert.equal(
    shouldDetachAttachedBrowserPanelView({
      attachedTabId: null,
      tabDestroyed: false,
      windowDestroyed: false,
    }),
    false,
  );
});

test("shouldAttachBrowserPanelView requires a visible panel with visible bounds", () => {
  assert.equal(
    shouldAttachBrowserPanelView({
      boundsVisible: true,
      tabMissing: false,
      tabDestroyed: false,
      panelVisible: true,
      windowDestroyed: false,
    }),
    true,
  );
  assert.equal(
    shouldAttachBrowserPanelView({
      boundsVisible: true,
      tabMissing: false,
      tabDestroyed: false,
      panelVisible: false,
      windowDestroyed: false,
    }),
    false,
  );
  assert.equal(
    shouldAttachBrowserPanelView({
      boundsVisible: false,
      tabMissing: false,
      tabDestroyed: false,
      panelVisible: true,
      windowDestroyed: false,
    }),
    false,
  );
  assert.equal(
    shouldAttachBrowserPanelView({
      boundsVisible: true,
      tabMissing: true,
      tabDestroyed: false,
      panelVisible: true,
      windowDestroyed: false,
    }),
    false,
  );
  assert.equal(
    shouldAttachBrowserPanelView({
      boundsVisible: true,
      tabMissing: false,
      tabDestroyed: true,
      panelVisible: true,
      windowDestroyed: false,
    }),
    false,
  );
  assert.equal(
    shouldAttachBrowserPanelView({
      boundsVisible: true,
      tabMissing: false,
      tabDestroyed: false,
      panelVisible: true,
      windowDestroyed: true,
    }),
    false,
  );
});

test("isBrowserPanelTabAlreadyAttached detects stable same-tab refreshes", () => {
  assert.equal(
    isBrowserPanelTabAlreadyAttached({
      attachedTabId: "browser-tab-1",
      tabId: "browser-tab-1",
    }),
    true,
  );
  assert.equal(
    isBrowserPanelTabAlreadyAttached({
      attachedTabId: "browser-tab-1",
      tabId: "browser-tab-2",
    }),
    false,
  );
  assert.equal(
    isBrowserPanelTabAlreadyAttached({
      attachedTabId: null,
      tabId: "browser-tab-2",
    }),
    false,
  );
});

test("closeBrowserPanelTabLifecycle keeps the panel empty after closing its last tab", async () => {
  const events = [];
  const panel = createPanel({
    tabIds: ["loaded-tab"],
    activeTabId: "loaded-tab",
  });
  const lifecycle = createCloseLifecycleHooks(events);

  const closePromise = closeBrowserPanelTabLifecycle(
    panel,
    "loaded-tab",
    lifecycle.hooks,
  );

  await Promise.resolve();
  assert.deepEqual(events, ["detach:loaded-tab", "dispose-start:loaded-tab"]);
  assert.deepEqual(panel.tabs, [{ id: "loaded-tab" }]);
  assert.equal(panel.activeTabId, "loaded-tab");
  assert.equal(panel.attachedTabId, null);

  lifecycle.resolveDispose();
  assert.equal(await closePromise, true);
  assert.deepEqual(events, [
    "detach:loaded-tab",
    "dispose-start:loaded-tab",
    "dispose-done:loaded-tab",
  ]);
  assert.deepEqual(panel.tabs, []);
  assert.equal(panel.activeTabId, null);
  assert.equal(panel.attachedTabId, null);
});

test("closeBrowserPanelTabLifecycle waits for active tab disposal before attaching neighbor", async () => {
  const events = [];
  const panel = createPanel({
    tabIds: ["loaded-tab", "blank-tab"],
    activeTabId: "loaded-tab",
  });
  const lifecycle = createCloseLifecycleHooks(events);

  const closePromise = closeBrowserPanelTabLifecycle(
    panel,
    "loaded-tab",
    lifecycle.hooks,
  );

  await Promise.resolve();
  assert.deepEqual(events, ["detach:loaded-tab", "dispose-start:loaded-tab"]);
  assert.deepEqual(panel.tabs, [{ id: "loaded-tab" }, { id: "blank-tab" }]);
  assert.equal(panel.activeTabId, "loaded-tab");
  assert.equal(panel.attachedTabId, null);

  lifecycle.resolveDispose();
  assert.equal(await closePromise, true);
  assert.deepEqual(events, [
    "detach:loaded-tab",
    "dispose-start:loaded-tab",
    "dispose-done:loaded-tab",
    "attach:blank-tab:raise=true",
  ]);
  assert.equal(panel.activeTabId, "blank-tab");
  assert.equal(panel.attachedTabId, "blank-tab");
});

test("closeBrowserPanelTabLifecycle passes the active closing tab to detach", async () => {
  const detached = [];
  const panel = createPanel({
    tabIds: ["tab-a", "tab-b"],
    activeTabId: "tab-a",
  });

  assert.equal(
    await closeBrowserPanelTabLifecycle(panel, "tab-a", {
      detachAttachedView: (_targetPanel, tab) => detached.push(tab.id),
      disposeTab: async () => {},
      attachActiveView: () => {},
    }),
    true,
  );

  assert.deepEqual(detached, ["tab-a"]);
});

test("closeBrowserPanelTabLifecycle selects the previous neighbor when closing the active last tab", async () => {
  const panel = createPanel({
    tabIds: ["tab-a", "tab-b", "tab-c"],
    activeTabId: "tab-c",
  });

  assert.equal(
    await closeBrowserPanelTabLifecycle(panel, "tab-c", {
      detachAttachedView: () => {},
      disposeTab: async () => {},
      attachActiveView: () => {},
    }),
    true,
  );

  assert.deepEqual(panel.tabs, [{ id: "tab-a" }, { id: "tab-b" }]);
  assert.equal(panel.activeTabId, "tab-b");
});

test("closeBrowserPanelTabLifecycle leaves the active visible tab alone when closing background", async () => {
  const events = [];
  const panel = createPanel({
    tabIds: ["active-tab", "background-tab"],
    activeTabId: "active-tab",
  });
  const lifecycle = createCloseLifecycleHooks(events, {
    expectAttach: false,
  });

  const closePromise = closeBrowserPanelTabLifecycle(
    panel,
    "background-tab",
    lifecycle.hooks,
  );

  await Promise.resolve();
  assert.deepEqual(events, ["dispose-start:background-tab"]);
  assert.deepEqual(panel.tabs, [{ id: "active-tab" }, { id: "background-tab" }]);
  assert.equal(panel.activeTabId, "active-tab");
  assert.equal(panel.attachedTabId, "active-tab");

  lifecycle.resolveDispose();
  assert.equal(await closePromise, true);
  assert.deepEqual(events, [
    "dispose-start:background-tab",
    "dispose-done:background-tab",
  ]);
  assert.equal(panel.activeTabId, "active-tab");
  assert.equal(panel.attachedTabId, "active-tab");
});

test("browser panel native view lifecycle raises only on explicit show or tab actions", () => {
  assert.match(
    mainSource,
    /ipcMain\.handle\("codex:browser:openDevTools"[\s\S]*browserPanelForEvent\(event\)[\s\S]*openBrowserPanelDevToolsForSurface\(panel, options\)[\s\S]*browserPanelState\(panel\)/,
    "DevTools IPC must resolve the sender window panel and delegate exact surface/tab validation",
  );
  assert.match(
    surfaceSource,
    /function openBrowserPanelDevToolsForSurface\(panel, payload\)[\s\S]*attachedTabIdBySurfaceId\.get\(surfaceId\) !== tabId[\s\S]*panel\.tabs\.find\(\(candidate\) => candidate\.id === tabId\)[\s\S]*isDestroyed\(\)[\s\S]*panel\.openDevToolsForTab\(tab\)/,
    "DevTools must delegate only the exact live WebContentsView owned by the requested surface",
  );
  assert.doesNotMatch(
    sourceSlice(
      surfaceSource,
      "function openBrowserPanelDevToolsForSurface(",
      "function updateBrowserPanelAttachedTabId(",
    ),
    /activeBrowserPanelTab|panel\.activeTabId|tabs\[0\]/,
    "stale DevTools targets must not retarget to another Browser tab",
  );
  assert.match(
    mainSource,
    /ipcMain\.handle\("codex:browser:show"[\s\S]*const surfaceId = browserSurfaceIdFromPayload\(bounds\);[\s\S]*const tabId = browserTabIdFromPayload\(bounds\);[\s\S]*setBrowserPanelBounds\(panel, browserBoundsFromPayload\(bounds\), \{[\s\S]*surfaceId,[\s\S]*tabId,[\s\S]*\}\);[\s\S]*attachBrowserPanel\(panel, \{[\s\S]*surfaceId,[\s\S]*tabId,[\s\S]*\}\);/,
  );
  assert.match(
    mainSource,
    /ipcMain\.handle\("codex:browser:capture"[\s\S]*const surfaceId = browserSurfaceIdFromPayload\(options\);[\s\S]*const tabId =[\s\S]*browserTabIdFromPayload\(options\)[\s\S]*panel\.attachedTabIdBySurfaceId\.get\(surfaceId\)[\s\S]*const tab = tabId[\s\S]*activeBrowserPanelTab\(panel\);[\s\S]*tab\.view\.webContents\.capturePage\(\);[\s\S]*image\.toDataURL\(\)/,
  );
  assert.match(surfaceSource, /visibleSurfaceIds: new Set\(\)/);
  assert.match(
    surfaceSource,
    /boundsBySurfaceId: new Map\(\[[\s\S]*DEFAULT_BROWSER_SURFACE_ID[\s\S]*initialBoundsUpdate\.bounds/,
  );
  assert.match(surfaceSource, /attachedTabIdBySurfaceId: new Map\(\)/);
  assert.match(
    mainSource,
    /function attachBrowserPanel\([\s\S]*surfaceId = DEFAULT_BROWSER_SURFACE_ID[\s\S]*showBrowserPanelSurface\(panel, surfaceId\);[\s\S]*attachBrowserPanelTabView\(panel, \{[\s\S]*surfaceId,[\s\S]*tab:[\s\S]*tabId[\s\S]*activeBrowserPanelTab\(panel\),[\s\S]*raise,[\s\S]*\}\);/,
  );
  assert.match(
    mainSource,
    /function detachBrowserPanel\(panel, \{ surfaceId = null \} = \{\}\) \{[\s\S]*hideBrowserPanelSurface\(panel, surfaceId\);[\s\S]*detachAttachedBrowserPanelView\(panel, \{ surfaceId \}\);[\s\S]*detachAllBrowserPanelViews\(panel\);/,
  );
  assert.match(
    mainSource,
    /function setBrowserPanelBounds\([\s\S]*surfaceId = DEFAULT_BROWSER_SURFACE_ID[\s\S]*tabId = null[\s\S]*panel\.boundsBySurfaceId\.set\(surfaceId, update\.bounds\);[\s\S]*panel\.visibleSurfaceIds\.has\(surfaceId\)[\s\S]*attachBrowserPanelTabView\(panel, \{ surfaceId, tab \}\);/,
  );
  assert.doesNotMatch(
    sourceSlice(
      mainSource,
      "function setBrowserPanelBounds(",
      "function sendBrowserPanelState(panel)",
    ),
    /attachActiveBrowserPanelView\(panel, \{ raise: true \}\)/,
    "passive Browser bounds refresh must not raise the native view and steal focus",
  );
  assert.match(
    mainSource,
    /function attachActiveBrowserPanelView\([\s\S]*surfaceId = DEFAULT_BROWSER_SURFACE_ID/,
  );
  const attachFunction = sourceSlice(
    mainSource,
    "function attachBrowserPanelTabView(",
    "function ensureBrowserPanelTabAttachedForNavigation",
  );
  assert.match(
    attachFunction,
    /const bounds = browserPanelBoundsForSurface\(panel, surfaceId\);[\s\S]*const boundsVisible = browserPanelBoundsAreVisible\(bounds\);[\s\S]*shouldAttachBrowserPanelView\(\{[\s\S]*boundsVisible,[\s\S]*panelVisible: panel\.visibleSurfaceIds\.has\(surfaceId\),[\s\S]*\}\)[\s\S]*rememberBrowserPanelAttachedTab\(panel, surfaceId, tab\.id\);[\s\S]*compositionForWindow\(panel\.window\)\.syncBrowserViews\(\)/,
    "surface authorization must precede foreground composition",
  );
  assert.match(
    attachFunction,
    /if \(!boundsVisible\) \{[\s\S]*detachAttachedBrowserPanelView\(panel, \{ surfaceId \}\);[\s\S]*\}/,
    "native Browser views must detach when bounds stop being visible",
  );
  assert.match(
    attachFunction,
    /isBrowserPanelTabAlreadyAttached\(\{[\s\S]*attachedTabId: panel\.attachedTabIdBySurfaceId\.get\(surfaceId\) \?\? null,[\s\S]*tabId: tab\.id,[\s\S]*\}\)[\s\S]*compositionForWindow\(panel\.window\)\.syncBrowserViews\(\);[\s\S]*return true;/,
    "same-tab BrowserView refreshes must not remove and re-add the WebContentsView before navigation",
  );
  assert.doesNotMatch(
    attachFunction.slice(
      attachFunction.indexOf("isBrowserPanelTabAlreadyAttached"),
      attachFunction.indexOf(
        "return true;",
        attachFunction.indexOf("isBrowserPanelTabAlreadyAttached"),
      ) + "return true;".length,
    ),
    /tab\.view\.setBounds\(/,
    "same-tab bounds refresh must go through syncBrowserViews' deduped setBoundsIfChanged",
  );
  assert.doesNotMatch(
    attachFunction.slice(
      attachFunction.indexOf("isBrowserPanelTabAlreadyAttached"),
      attachFunction.indexOf(
        "return true;",
        attachFunction.indexOf("isBrowserPanelTabAlreadyAttached"),
      ) + "return true;".length,
    ),
    /removeChildView|addChildView|detachBrowserPanelTabView|detachAttachedBrowserPanelView/,
    "same-tab raises should avoid native view reparenting churn",
  );
  assert.match(
    mainSource,
    /function ensureBrowserPanelTabAttachedForNavigation\([\s\S]*surfaceId = DEFAULT_BROWSER_SURFACE_ID[\s\S]*attachBrowserPanelTabView\(panel, \{ surfaceId, tab, raise \}\)/,
  );
  const ensureAttachedFunction = sourceSlice(
    mainSource,
    "function ensureBrowserPanelTabAttachedForNavigation(",
    "function detachAttachedBrowserPanelView",
  );
  assert.match(
    ensureAttachedFunction,
    /assertBrowserPanelSurfaceVisible\(panel, surfaceId\);[\s\S]*attachBrowserPanelTabView\(panel, \{ surfaceId, tab, raise \}\)/,
  );
  const assertVisibleFunction = sourceSlice(
    mainSource,
    "function assertBrowserPanelSurfaceVisible(",
    "function detachAttachedBrowserPanelView",
  );
  assert.match(
    assertVisibleFunction,
    /if \(!panel\.visibleSurfaceIds\.has\(surfaceId\)\) \{[\s\S]*throw new Error\("Browser page is not visible in the panel"\);/,
  );
  assert.match(
    assertVisibleFunction,
    /browserPanelBoundsAreVisible\([\s\S]*browserPanelBoundsForSurface\(panel, surfaceId\),[\s\S]*\)[\s\S]*throw new Error\("Browser page has no visible panel bounds"\);/,
  );
  const visibleNavigationTargetFunction = sourceSlice(
    mainSource,
    "async function waitForBrowserPanelVisibleNavigationTarget(",
    "async function waitForBrowserPanelNavigationTarget",
  );
  assert.match(
    visibleNavigationTargetFunction,
    /ensureBrowserPanelTabAttachedForNavigation\(panel, tab, \{[\s\S]*raise: true,[\s\S]*surfaceId,[\s\S]*\}\);/,
    "visible Browser navigation must still require a visible attached native view",
  );
  assert.match(
    visibleNavigationTargetFunction,
    /try \{[\s\S]*await waitForBrowserPanelDevToolsTarget\(tab\.view\.webContents\);[\s\S]*\} catch \(error\) \{[\s\S]*console\.warn\([\s\S]*"Browser panel DevTools target was not published for visible navigation"[\s\S]*error,[\s\S]*\);[\s\S]*\}/,
    "visible Browser navigation must not fail user page display when DevTools target publication is unavailable",
  );
  assert.match(
    mainSource,
    /async function loadBrowserPanelTabUrl\([\s\S]*\{ requireVisiblePanel = true, surfaceId = DEFAULT_BROWSER_SURFACE_ID, signal \} = \{\},[\s\S]*tab\.pendingNavigationSurfaceId = surfaceId;[\s\S]*stopBrowserPanelWebContentsLoad\(tab\);[\s\S]*if \(requireVisiblePanel\) \{[\s\S]*ensureBrowserPanelTabAttachedForNavigation\(panel, tab, \{[\s\S]*raise: true,[\s\S]*surfaceId,[\s\S]*\}\);[\s\S]*tab\.view\.webContents\.loadURL\(normalized\.url\)[\s\S]*completeBrowserPanelNavigationOrFail\([\s\S]*\{ requireVisiblePanel, surfaceId \}[\s\S]*navigationSequence,[\s\S]*normalized\.url/,
  );
  assert.match(
    mainSource,
    /async function completeBrowserPanelNavigationOrFail\([\s\S]*await waitForBrowserPanelNavigationTarget\(panel, tab, \{[\s\S]*requireVisiblePanel,[\s\S]*surfaceId,[\s\S]*\}\);[\s\S]*completeBrowserPanelNavigation\(panel, tab, navigationSequence\);[\s\S]*failBrowserPanelNavigation\(panel, tab, \{[\s\S]*validatedUrl,[\s\S]*\}\);[\s\S]*throw visibilityError;/,
    "committed navigation completion must still require the visible target before completing",
  );
  assert.match(
    mainSource,
    /ipcMain\.handle\("codex:browser:newTab"[\s\S]*const surfaceId = browserSurfaceIdForVisibleAction\([\s\S]*options,[\s\S]*panel\.visibleSurfaceIds,[\s\S]*\);[\s\S]*createBrowserPanelTabWithNavigation\([\s\S]*surfaceId,[\s\S]*target: normalized\.url/,
    "targeted tab creation must use the transactional controller without requiring a visible surface",
  );
  assert.match(
    mainSource,
    /tab\.view\.webContents\.on\("did-stop-loading", \(\) => \{[\s\S]*void completeBrowserPanelNavigationWhenTargetReady\([\s\S]*tab\.pendingNavigationSequence,[\s\S]*\);[\s\S]*return;/,
  );
  assert.match(
    mainSource,
    /tab\.view\.webContents\.on\("did-finish-load", \(\) => \{[\s\S]*void completeBrowserPanelNavigationWhenTargetReady\([\s\S]*tab\.pendingNavigationSequence,[\s\S]*\);[\s\S]*return;/,
  );
  assert.match(
    mainSource,
    /ipcMain\.handle\("codex:browser:reload"[\s\S]*tab\.pendingNavigationSequence = navigationSequence;[\s\S]*tab\.pendingNavigationRequiresVisiblePanel = true;[\s\S]*tab\.pendingNavigationSurfaceId = browserSurfaceIdFromPayload\(options\);[\s\S]*tab\.pendingNavigationTarget = tab\.view\.webContents\.getURL\(\) \|\| null;/,
  );
  assert.match(
    mainSource,
    /tab\.view\.webContents\.on\("did-start-loading", \(\) => \{[\s\S]*tab\.pendingNavigationSequence = navigationSequence;[\s\S]*tab\.pendingNavigationRequiresVisiblePanel = true;[\s\S]*tab\.pendingNavigationSurfaceId =[\s\S]*attachedTabId\]\) => attachedTabId === tab\.id,[\s\S]*tab\.pendingNavigationTarget = currentUrl \|\| null;/,
  );
  assert.match(
    mainSource,
    /function stopBrowserPanelNavigation\(tab\) \{[\s\S]*clearBrowserPanelPendingNavigation\(tab\);[\s\S]*stopBrowserPanelWebContentsLoad\(tab\);/,
  );
  assert.match(
    mainSource,
    /function clearBrowserPanelPendingNavigation\(tab\) \{[\s\S]*tab\.pendingNavigationSequence = null;[\s\S]*tab\.pendingNavigationRequiresVisiblePanel = true;[\s\S]*tab\.pendingNavigationSurfaceId = DEFAULT_BROWSER_SURFACE_ID;[\s\S]*tab\.pendingNavigationTarget = null;/,
  );
  assert.match(
    mainSource,
    /function detachBrowserPanelTabFromAllSurfaces\(panel, tab\)/,
  );
  assert.match(mainSource, /function detachAllBrowserPanelViews\(panel\)/);
});

test("direct CDP-created Browser tabs do not force native attach while hidden", () => {
  const createTargetFunction = sourceSlice(
    mainSource,
    "async function createBrowserPanelDebugTarget(target)",
    "async function loadBrowserPanelTabAboutBlankBootstrap",
  );

  assert.match(
    createTargetFunction,
    /createBrowserPanelTab\(panel, \{ activate: true \}\)/,
    "direct CDP target creation still creates Browser-panel-managed tab state",
  );
  assert.match(
    createTargetFunction,
    /loadBrowserPanelTabUrl\(panel, tab, targetRequest\.url, \{\s*requireVisiblePanel: false,\s*\}\)/,
    "direct CDP target navigation must not require the panel to be visible",
  );
  assert.doesNotMatch(
    createTargetFunction,
    /ensureBrowserPanelTabAttachedForNavigation|attachActiveBrowserPanelView/,
    "direct CDP target creation must not directly attach or raise the native view",
  );
  assert.match(
    sourceSlice(
      mainSource,
      "async function waitForBrowserPanelNavigationTarget(",
      "function fetchRemoteDebuggingJson",
    ),
    /surfaceId = DEFAULT_BROWSER_SURFACE_ID[\s\S]*if \(requireVisiblePanel\) \{[\s\S]*await waitForBrowserPanelVisibleNavigationTarget\(panel, tab, surfaceId\);[\s\S]*return;[\s\S]*\}[\s\S]*if \(!remoteDebuggingConfig\.enabled\) \{[\s\S]*return;[\s\S]*\}[\s\S]*await waitForBrowserPanelDevToolsTarget\(tab\.view\.webContents\);/,
    "hidden CDP-created Browser targets must still require DevTools target publication",
  );
});

test("closing Browser tabs destroys webContents without creating replacement tabs", () => {
  const createPanelFunction = sourceSlice(
    mainSource,
    "function browserPanelForWindow(window)",
    "function startRemoteDebuggingCompatibilityProxy",
  );
  const closeFunction = sourceSlice(
    mainSource,
    "function closeBrowserPanelTab(panel, tabId)",
    "function removeDestroyedBrowserPanelTab",
  );
  const removeDestroyedTabFunction = sourceSlice(
    mainSource,
    "function removeDestroyedBrowserPanelTab(panel, tab)",
    "function disposeBrowserPanelTab(panel, tab)",
  );
  const destroyPanelFunction = sourceSlice(
    mainSource,
    "function destroyBrowserPanel(window)",
    "function setBrowserPanelBounds",
  );
  const disposeFunction = sourceSlice(
    mainSource,
    "function disposeBrowserPanelTab(panel, tab)",
    "function attachActiveBrowserPanelView",
  );
  const destroyTabWebContentsFunction = sourceSlice(
    mainSource,
    "function destroyBrowserPanelTabWebContents(tab)",
    "function attachActiveBrowserPanelView",
  );
  const stateFunction = sourceSlice(
    mainSource,
    "function browserPanelState(panel)",
    "function emptyBrowserPanelTabState()",
  );

  assert.match(
    mainSource,
    /ipcMain\.handle\("codex:browser:closeTab"[\s\S]*await closeBrowserPanelTab\(panel, tabId\)/,
    "close-tab IPC must wait for old WebContents teardown before returning empty state",
  );
  assert.doesNotMatch(
    sourceSlice(
      mainSource,
      'ipcMain.handle("codex:browser:closeTab"',
      'ipcMain.handle("codex:browser:goBack"',
    ),
    /Browser tab not found/,
    "closing an already-missing tab must return authoritative state for reconciliation",
  );
  assert.match(
    mainSource,
    /async function closeBrowserPanelTab\(panel, tabId\)/,
    "closeBrowserPanelTab must be async so callers can await tab disposal",
  );
  assert.match(
    closeFunction,
    /return closeBrowserPanelTabLifecycle\(panel, tabId, \{[\s\S]*detachAttachedView: detachBrowserPanelTabFromAllSurfaces,[\s\S]*disposeTab: disposeBrowserPanelTab,[\s\S]*attachActiveView: attachActiveBrowserPanelView,/,
    "closed tabs must use the async lifecycle helper so empty/neighbor selection waits for disposal",
  );
  assert.doesNotMatch(
    closeFunction,
    /createBrowserPanelTab/,
    "closing the last tab must not create a replacement",
  );
  assert.doesNotMatch(
    createPanelFunction,
    /createBrowserPanelTab/,
    "creating a Browser panel must preserve its initial empty tab state",
  );
  assert.match(
    createPanelFunction,
    /tabs: \[\],[\s\S]*activeTabId: null,[\s\S]*stateRevision: 0/,
    "new Browser panels must publish a real empty state",
  );
  assert.match(
    stateFunction,
    /panel\.stateRevision \+= 1;[\s\S]*revision: panel\.stateRevision/,
    "every main-owned Browser state publication must carry a monotonic revision",
  );
  assert.doesNotMatch(
    removeDestroyedTabFunction,
    /createBrowserPanelTab/,
    "destroying the last tab must not create a replacement",
  );
  assert.match(
    removeDestroyedTabFunction,
    /const nextTab =[\s\S]*panel\.activeTabId = nextTab\?\.id \?\? null/,
    "destroying the active tab must select a neighbor or preserve a null active tab",
  );
  assert.match(
    destroyPanelFunction,
    /panel\.devToolsController\.closeAll\(panel\.tabs\);[\s\S]*for \(const tab of \[\.\.\.panel\.tabs\]\) \{[\s\S]*panel\.tabs = \[\];/,
    "window teardown must close managed DevTools for the explicit tab collection before disposing and clearing tabs",
  );
  assert.match(
    destroyPanelFunction,
    /for \(const tab of \[\.\.\.panel\.tabs\]\) \{[\s\S]*void disposeBrowserPanelTab\(panel, tab\)\.catch\(\(error\) => \{[\s\S]*console\.warn\(/,
    "window teardown must dispose a tab snapshot with a rejection handler because destroy events can mutate panel.tabs",
  );
  assert.match(
    destroyPanelFunction,
    /failed to dispose Browser tab during window teardown/,
    "window teardown disposal failures must leave bounded diagnostic evidence",
  );
  assert.match(
    disposeFunction,
    /detachBrowserPanelTabFromAllSurfaces\(panel, tab\);[\s\S]*stopBrowserPanelNavigation\(tab\);[\s\S]*await destroyBrowserPanelTabWebContents\(tab\);/,
    "Browser tab disposal must detach native views, cancel pending navigation, and await WebContents destruction",
  );
  assert.match(
    destroyTabWebContentsFunction,
    /webContents\.once\("destroyed", cleanup\);[\s\S]*webContents\.destroy\(\);[\s\S]*if \(webContents\.isDestroyed\(\)\) \{[\s\S]*cleanup\(\);[\s\S]*\}/,
    "Browser tab disposal must resolve only after the old WebContents has reached destroyed state",
  );
  assert.doesNotMatch(
    disposeFunction,
    /webContents\.close/,
    "closing a Browser tab must not leave WebContentsView lifetime to page close semantics",
  );
});
