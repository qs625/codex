// Isolated real Electron/HTTP regression using the production composition,
// surface maps, MCP executor, local-file controller and crash-recovery seam.
const { app, BaseWindow, WebContentsView, Menu, ipcMain, protocol, session, net, desktopCapturer } = require("electron");
const fs = require("node:fs");
const path = require("node:path");
const http = require("node:http");
const assert = require("node:assert/strict");
const { createApplicationWindow, applicationWindowForEvent, adaptApplicationMenu } = require("./applicationWindow.cjs");
const { createBrowserMcpTools } = require("./browserMcpTools.cjs");
const { createBrowserMcpServer } = require("./browserMcpServer.cjs");
const { closeBrowserPanelTabLifecycle } = require("./browserPanelTabs.cjs");
const { createBrowserMcpLocalFiles } = require("./browserMcpLocalFiles.cjs");
const { createLocalHtmlDocumentRegistry } = require("./localHtmlDocument.cjs");
const { browserPanelWebPreferences, browserSessionPartition } = require("./browserPanelConfig.cjs");
const { createBrowserPanelSurfaceState, rememberBrowserPanelAttachedTab, showBrowserPanelSurface,
  forgetBrowserPanelTabFromSurfaces } = require("./browserPanelSurface.cjs");
const { createRendererCrashRecoveryController } = require("./appLifecycle.cjs");
const { pageImageFacts, rootImageFacts } = require("./applicationWindow.fixturePixels.cjs");
const out = process.env.R322_OUTPUT;
if (!out) throw new Error("R322_OUTPUT required");
app.setPath("userData", path.join(out, "profile"));
protocol.registerSchemesAsPrivileged([{ scheme: "morpheus-file-preview",
  privileges: { standard: true, secure: true, supportFetchAPI: true } }]);
app.on("window-all-closed", () => {});
let composition, pages, mcp, endpoint;
let closing = false, next = 0;
const contents = [];
const panel = { tabs: [], ...createBrowserPanelSurfaceState({ bounds: null, sequence: 0 }) };
const facts = { versions: process.versions, phases: [] };
function phase(name, data = {}) {
  facts.phases.push({ phase: name, ...data });
  fs.writeFileSync(path.join(out, "facts.next.json"), JSON.stringify(facts, null, 2));
  fs.renameSync(path.join(out, "facts.next.json"), path.join(out, "facts.json"));
  console.error(JSON.stringify({ phase: name, pid: process.pid }));
}
function eventOnce(target, event, action, ms = 2500, predicate = () => true) {
  return new Promise((resolve, reject) => {
    const done = (...args) => {
      if (!predicate(...args)) return;
      clearTimeout(timer); target.removeListener(event, done); resolve(args);
    };
    const timer = setTimeout(() => { target.removeListener(event, done); reject(new Error(`${event} deadline`)); }, ms);
    target.on(event, done);
    try { action?.(); } catch (error) { clearTimeout(timer); target.removeListener(event, done); reject(error); }
  });
}
async function destroy(wc) {
  if (!wc.isDestroyed()) await eventOnce(wc, "destroyed", () => wc.destroy());
  assert(wc.isDestroyed());
}
async function finish(code) {
  if (closing) return;
  closing = true; clearTimeout(deadline);
  try {
    await mcp?.stop();
    await Promise.all(contents.map(destroy));
    if (composition && !composition.window.isDestroyed()) composition.window.destroy();
    pages?.closeAllConnections();
    await new Promise(resolve => pages ? pages.close(resolve) : resolve());
    phase("cleanup", { allDestroyed: contents.every(wc => wc.isDestroyed()),
      remainingWindows: BaseWindow.getAllWindows().length });
  } catch (error) { phase("cleanup-failure", { error: error.stack }); code = 2; }
  app.exit(code);
}
const deadline = setTimeout(() => { phase("deadline"); void finish(2); }, 45000);
phase("script-start");
const frame = wc => wc.executeJavaScript("new Promise(r=>requestAnimationFrame(()=>r(true)))");
const armVisibility = wc => wc.executeJavaScript(`void(window.__r322Visibility = new Promise(resolve => {
  const done = () => { clearTimeout(timer); document.removeEventListener('visibilitychange', done); resolve(document.visibilityState); };
  const timer = setTimeout(done, 3000);
  document.addEventListener('visibilitychange', done);
}))`);
const rootUrl = text => "data:text/html," + encodeURIComponent(
  `<title>${text}</title><style>html,body{margin:0;width:100%;height:100%;background:#202f40;color:white;font:28px sans-serif}</style><h1>${text}</h1><input value="Root stays here">`);
const initialHashes = new Map();
async function screenshot(name, thread, tabId, updated = false) {
  const value = await rpc(thread, "screenshot", { tabId });
  const image = value.content.find(item => item.type === "image");
  assert(image?.data);
  const png = Buffer.from(image.data, "base64");
  fs.writeFileSync(path.join(out, `${name}.png`), png);
  const pixels = pageImageFacts(png, thread, updated);
  if (name.startsWith("initial")) initialHashes.set(thread, pixels.sha256);
  if (updated) assert.notEqual(pixels.sha256, initialHashes.get(thread), "unchanged old frame");
  phase("image", { name, pixels });
}
async function request(body) {
  const response = await fetch(endpoint, { method: "POST",
    headers: { "content-type": "application/json", accept: "application/json, text/event-stream" },
    body: JSON.stringify(body), signal: AbortSignal.timeout(4000) });
  const value = await response.json();
  assert.equal(response.status, 200);
  return value.result;
}
async function rpc(thread, action, args = {}, expectedError) {
  const result = await request({ jsonrpc: "2.0", id: ++next, method: "tools/call",
    params: { name: "browser", arguments: { action, ...args }, _meta: { threadId: thread } } });
  if (expectedError) assert.equal(result.structuredContent.error.code, expectedError);
  else assert.equal(result.isError, false, JSON.stringify(result));
  return result;
}
const data = result => result.structuredContent;
app.whenReady().then(async () => {
  phase("app-ready");
  composition = createApplicationWindow({ BaseWindow, WebContentsView,
    options: { show: true, width: 1000, height: 760, title: "R322 production composition", backgroundColor: "#202f40",
      ...(process.platform === "darwin" ? { titleBarStyle: "hiddenInset", trafficLightPosition: { x: 14, y: 14 } } : {}) },
    webPreferences: { contextIsolation: true, nodeIntegration: false, sandbox: false,
      preload: path.join(__dirname, "preload.cjs") }, getPanel: () => panel });
  const { window, rootContents, rootView, syncBrowserViews } = composition;
  contents.push(rootContents);
  const windows = new Set([window]);
  ipcMain.handle("codex:setUiLocale", event => ({
    allowed: applicationWindowForEvent(windows, event) === window,
  }));
  await rootContents.loadURL(rootUrl("ROOT SURFACE ONLY"));
  assert.deepEqual(await rootContents.executeJavaScript("window.codexDesktop.setUiLocale('en')"), { allowed: true });
  assert.equal(applicationWindowForEvent(windows, { sender: rootContents, senderFrame: {} }), null);
  window.focus(); rootContents.focus();
  await rootContents.executeJavaScript("document.querySelector('input').focus()");
  await frame(rootContents);
  const focus = () => ({ window: window.isFocused(), root: rootContents.isFocused() });
  const baseline = focus();
  const keepFocus = () => assert.deepEqual(focus(), baseline);
  pages = http.createServer((req, res) => {
    const name = req.url === "/A" ? "A" : "B";
    res.setHeader("Content-Type", "text/html");
    res.end(`<title>Background ${name}</title><style>body{background:${name === "A" ? "#f6d36b" : "#80c5f5"};height:2600px;font:24px sans-serif}form{position:sticky;top:0;background:white}</style>
      <h1>BACKGROUND ${name}</h1><form onsubmit="event.preventDefault();document.querySelector('output').textContent='Submitted '+document.querySelector('input').value;document.querySelector('aside').style.background='magenta'">
      <input aria-label="Value"><button type="button" onclick="this.textContent='Clicked'">Click</button><button>Submit</button><output>Waiting</output></form>
      <aside style="position:fixed;right:0;bottom:0;width:90px;height:90px;background:white">FRAME ${name}</aside>`);
  });
  await new Promise(resolve => pages.listen(0, "127.0.0.1", resolve));
  const registry = createLocalHtmlDocumentRegistry({ protocolName: "morpheus-file-preview" });
  for (const target of [protocol, session.fromPartition(browserSessionPartition).protocol]) {
    target.handle("morpheus-file-preview", async req => {
      const resource = await registry.targetForUrl(req.url);
      return resource ? net.fetch(resource.url) : new Response("", { status: 404 });
    });
  }
  const local = createBrowserMcpLocalFiles({ registry, navigate: async ({ tab }, url, signal) => {
    signal.throwIfAborted();
    const stop = () => { if (!tab.view.webContents.isDestroyed()) tab.view.webContents.stop(); };
    signal.addEventListener("abort", stop, { once: true });
    try { await tab.view.webContents.loadURL(url); signal.throwIfAborted(); }
    finally { signal.removeEventListener("abort", stop); }
  } });
  const closeTab = tab => closeBrowserPanelTabLifecycle(panel, tab.id, {
    detachAttachedView: (_panel, target) => forgetBrowserPanelTabFromSurfaces(panel, target.id),
    attachActiveView: syncBrowserViews,
    disposeTab: async (_panel, target) => {
      forgetBrowserPanelTabFromSurfaces(panel, target.id);
      if (!window.isDestroyed()) window.contentView.removeChildView(target.view);
      await destroy(target.view.webContents);
    },
  });
  let windowCloseGuests;
  window.on("closed", () => {
    windowCloseGuests = Promise.all([...panel.tabs].map(closeTab));
  });
  const tools = createBrowserMcpTools({
    entries: () => panel.tabs.map(tab => ({ panel, tab })), evaluateTimeoutMs: 200,
    open: async (url, threadId, signal) => {
      const view = new WebContentsView({ webPreferences: browserPanelWebPreferences({
        preloadPath: path.join(__dirname, "browserPagePreload.bundle.cjs") }) });
      const wc = view.webContents; contents.push(wc);
      const tab = { id: `t${contents.length}`, view, state: { threadId } };
      panel.tabs.push(tab); composition.observeFocus(wc); syncBrowserViews();
      local.manage(tab);
      await local.navigate({ panel, tab }, url, signal);
      return { panel, tab };
    },
    navigate: (entry, url, signal) => local.navigate(entry, url, signal),
    close: async ({ tab }) => {
      await closeTab(tab); syncBrowserViews();
    },
  });
  mcp = createBrowserMcpServer({ ...tools, timeoutMs: 1500 });
  endpoint = await mcp.start();
  const a = data(await rpc("A", "open", { url: `http://127.0.0.1:${pages.address().port}/A` })).tabId;
  const b = data(await rpc("B", "open", { url: `http://127.0.0.1:${pages.address().port}/B` })).tabId;
  await rpc("A", "snapshot", { tabId: b }, "tab_not_found");
  for (const [owner, tabId] of [["A", a], ["B", b]]) {
    const tab = panel.tabs.find(t => t.id === tabId), wc = tab.view.webContents;
    assert.equal(applicationWindowForEvent(windows, { sender: wc, senderFrame: wc.mainFrame }), null);
    assert.equal(await wc.executeJavaScript("typeof window.codexDesktop"), "undefined");
    await frame(wc); await screenshot(`initial-${owner}`, owner, tabId);
    let snapshot = data(await rpc(owner, "snapshot", { tabId }));
    await rpc(owner, "fill", { tabId, snapshotId: snapshot.snapshotId, ref: snapshot.elements.find(e => e.tag === "input").ref, text: `private-${owner}` }); keepFocus();
    snapshot = data(await rpc(owner, "snapshot", { tabId }));
    await rpc(owner, "click", { tabId, snapshotId: snapshot.snapshotId, ref: snapshot.elements.find(e => e.name === "Click").ref }); keepFocus();
    snapshot = data(await rpc(owner, "snapshot", { tabId }));
    await rpc(owner, "press", { tabId, snapshotId: snapshot.snapshotId, ref: snapshot.elements.find(e => e.tag === "input").ref, key: "Enter" }); keepFocus();
    await rpc(owner, "scroll", { tabId, direction: "down", pixels: 300 }); keepFocus();
    const value = data(await rpc(owner, "evaluate", { tabId, code: "()=>({width:innerWidth,height:innerHeight,value:document.querySelector('input').value,clicked:document.querySelector('button[type=button]').textContent,output:document.querySelector('output').textContent,scroll:scrollY})" }));
    const result = JSON.parse(value.resultText);
    assert(result.width > 0 && result.height > 0 && result.scroll === 300);
    assert.equal(result.value, `private-${owner}`); assert.equal(result.clicked, "Clicked");
    assert.equal(result.output, `Submitted private-${owner}`);
    await frame(wc); await screenshot(`updated-${owner}`, owner, tabId, true);
    phase(`http-${owner}`, { ...result, contentsId: wc.id, focus: focus() });
  }
  const source = (await desktopCapturer.getSources({ types: ["window"], thumbnailSize: { width: 1000, height: 760 } }))
    .find(item => item.id === window.getMediaSourceId());
  assert(source && !source.thumbnail.isEmpty());
  const rootPng = source.thumbnail.toPNG();
  fs.writeFileSync(path.join(out, "root-coverage.png"), rootPng);
  phase("root-coverage", { pixels: rootImageFacts(rootPng) });
  const tabA = panel.tabs.find(t => t.id === a), identity = tabA.view.webContents;
  const originalWindowId = window.id;
  panel.boundsBySurfaceId.set("one", { x: 10, y: 20, width: 460, height: 400 });
  showBrowserPanelSurface(panel, "one"); rememberBrowserPanelAttachedTab(panel, "one", a); syncBrowserViews();
  assert.equal(window.contentView.children.at(-1), tabA.view);
  await frame(identity); await screenshot("foreground-A", "A", a, true); keepFocus();
  panel.boundsBySurfaceId.set("two", { x: 490, y: 20, width: 460, height: 400 });
  showBrowserPanelSurface(panel, "two"); rememberBrowserPanelAttachedTab(panel, "two", b); syncBrowserViews();
  assert.deepEqual(window.contentView.children.slice(-2), panel.tabs.map(t => t.view));
  panel.visibleSurfaceIds.clear(); panel.attachedTabIdBySurfaceId.clear(); syncBrowserViews();
  assert.equal(window.contentView.children.at(-1), rootView);
  assert.equal(tabA.view.webContents, identity);
  assert.equal(await identity.executeJavaScript("document.querySelector('input').value"), "private-A");
  phase("surface-continuity", { windowId: originalWindowId, rootId: rootContents.id, guestId: identity.id });
  const menuItems = [];
  const walkMenu = menu => { for (const item of menu.items) { menuItems.push(item); if (item.submenu) walkMenu(item.submenu); } };
  walkMenu(Menu.getApplicationMenu());
  adaptApplicationMenu(Menu, BaseWindow);
  const reload = menuItems.find(item => item.role?.toLowerCase() === "reload");
  assert(reload);
  await eventOnce(rootContents, "did-finish-load", () => reload.click());
  assert.equal(tabA.view.webContents, identity);
  phase("menu-reload");
  const recovery = createRendererCrashRecoveryController({
    showRecoveryShell: () => rootContents.loadURL(rootUrl("Safe root")),
    reloadRenderer: () => rootContents.loadURL(rootUrl("Recovered root")),
  });
  await recovery.handleFatal({ reason: "fixture root fatal", threadId: "A", reportedGeneration: 1 });
  await recovery.retryCurrentThread();
  assert.equal(window.id, originalWindowId); assert.equal(tabA.view.webContents, identity);
  assert.equal(await identity.executeJavaScript("document.querySelector('input').value"), "private-A");
  assert.equal(window.getTitle(), "Recovered root");
  assert.deepEqual(await rootContents.executeJavaScript("window.codexDesktop.setUiLocale('en')"), { allowed: true });
  phase("root-recovery", { windowId: window.id, guestCount: panel.tabs.length });
  window.setContentSize(800, 600); syncBrowserViews();
  await frame(identity);
  assert.deepEqual(await identity.executeJavaScript("[innerWidth,innerHeight]"), [460, 400]);
  const windowState = {};
  for (const state of ["hidden", "minimized"]) {
    windowState[state] = {};
    // Arm a public DOM event before changing native visibility. hide()/minimize()
    // return before the renderer necessarily consumes the native transition.
    await armVisibility(rootContents);
    if (state === "hidden") window.hide();
    else {
      try { await eventOnce(window, "minimize", () => window.minimize()); }
      catch (error) { windowState[state].eventLimitation = error.message; }
      windowState[state].isMinimized = window.isMinimized();
      if (!window.isMinimized()) {
        windowState[state].scope = "native minimize not observed within bounded event wait; capture not claimed";
        continue;
      }
    }
    windowState[state].rootVisibility = await rootContents.executeJavaScript("window.__r322Visibility");
    assert.equal(windowState[state].rootVisibility, "hidden");
    windowState[state].scope = "existing marked page capture; no hidden/minimized new-frame freshness assertion";
    try { await screenshot(state, "A", a, true); windowState[state].capture = true; }
    catch (error) { windowState[state].capture = false; windowState[state].error = error.message; }
    await armVisibility(rootContents);
    if (state === "hidden") window.show();
    else {
      try { await eventOnce(window, "restore", () => window.restore()); }
      catch (error) {
        windowState[state].restoreEventLimitation = error.message;
        assert(!window.isMinimized(), "native restore did not complete");
      }
    }
    assert.equal(await rootContents.executeJavaScript("window.__r322Visibility"), "visible");
  }
  phase("window-states", windowState);
  for (const code of ["() => {while(true){}}", "() => new Promise(()=>{})"]) {
    await rpc("A", "evaluate", { tabId: a, code }, "script_timeout");
    await rpc("A", "evaluate", { tabId: a, code: "() => 42" });
  }
  identity.debugger.attach("1.3");
  await rpc("A", "evaluate", { tabId: a, code: "() => 1" }, "debugger_busy");
  identity.debugger.detach();
  const cancelledId = ++next;
  const markerIs = marker => (...args) => args.some(value => value?.message === marker || value === marker);
  const barrier = eventOnce(identity, "console-message", null, 2500, markerIs("R322_CANCEL"));
  const pending = request({ jsonrpc: "2.0", id: cancelledId, method: "tools/call",
    params: { name: "browser", arguments: { action: "evaluate", tabId: a,
      code: "()=>{console.log('R322_CANCEL');return new Promise(()=>{})}" }, _meta: { threadId: "A" } } });
  await barrier;
  await fetch(endpoint, { method: "POST", headers: { "content-type": "application/json", accept: "application/json,text/event-stream" },
    body: JSON.stringify({ jsonrpc: "2.0", method: "notifications/cancelled", params: { requestId: cancelledId, _meta: { threadId: "A" } } }) });
  assert.equal((await pending).structuredContent.error.code, "cancelled");
  const tabB = panel.tabs.find(t => t.id === b), bContents = tabB.view.webContents;
  const unknownBarrier = eventOnce(bContents, "console-message", null, 2500, markerIs("R322_UNKNOWN"));
  const unknown = rpc("B", "evaluate", { tabId: b,
    code: "()=>{console.log('R322_UNKNOWN');return new Promise(()=>{})}" }, "execution_state_unknown");
  await unknownBarrier;
  bContents.debugger.detach(); // Failure injection into the owned guest only.
  await unknown;
  await rpc("B", "evaluate", { tabId: b, code: "()=>1" }, "busy");
  await rpc("B", "close", { tabId: b });
  await rpc("B", "snapshot", { tabId: b }, "tab_not_found");
  phase("evaluate-recovery");
  const localPath = path.join(out, "local.html");
  fs.writeFileSync(path.join(out, "style.css"), "h1{color:rgb(12,34,56)}");
  fs.writeFileSync(localPath, '<link rel="stylesheet" href="style.css"><h1>Local HTML</h1>');
  const localResult = data(await rpc("A", "navigate", { tabId: a, url: require("node:url").pathToFileURL(localPath).href }));
  assert(registry.tokenForUrl(localResult.url));
  assert.equal(await identity.executeJavaScript("getComputedStyle(document.querySelector('h1')).color"), "rgb(12, 34, 56)");
  await rpc("A", "navigate", { tabId: a, url: `http://127.0.0.1:${pages.address().port}/A` });
  assert.equal(registry.tokenForUrl(localResult.url), null);
  await rpc("A", "close", { tabId: a }); await rpc("A", "snapshot", { tabId: a }, "tab_not_found");
  assert.equal(panel.tabs.length, 0); assert(identity.isDestroyed());
  phase("local-and-close");
  const closingTab = data(await rpc("C", "open", { url: `http://127.0.0.1:${pages.address().port}/B` })).tabId;
  const closingContents = panel.tabs.find(tab => tab.id === closingTab).view.webContents;
  await rootContents.executeJavaScript("void(window.onbeforeunload=()=>false)", true);
  await eventOnce(rootContents, "will-prevent-unload", () => window.close());
  assert(!window.isDestroyed());
  assert(!closingContents.isDestroyed());
  await rootContents.executeJavaScript("window.onbeforeunload=null");
  await eventOnce(window, "closed", () => window.close());
  await windowCloseGuests;
  assert(rootContents.isDestroyed());
  assert(closingContents.isDestroyed()); assert.equal(panel.tabs.length, 0);
  phase("beforeunload-close", { liveGuestDestroyedOnClose: true });
  recovery.dispose();
  await finish(0);
}).catch(error => { phase("failure", { error: error.stack }); void finish(1); });
