// Isolated native guest-preload -> production image router -> root renderer.
const { app, BaseWindow, WebContentsView, ipcMain, protocol, net } = require("electron");
const fs = require("node:fs/promises");
const path = require("node:path");
const vm = require("node:vm");
const assert = require("node:assert/strict");
const { pathToFileURL } = require("node:url");
const { createApplicationWindow, rootContentsForWindow } = require("./applicationWindow.cjs");
const { createBrowserMcpLocalFiles } = require("./browserMcpLocalFiles.cjs");
const { createLocalHtmlDocumentRegistry, sameLocalHtmlDocumentTarget } = require("./localHtmlDocument.cjs");
const { browserPanelTabOwnerSurfaceIds } = require("./browserPanelSurface.cjs");
const review = require("./reviewImagePreview.cjs");
const output = process.env.R327_OUTPUT;
if (!output) throw new Error("R327_OUTPUT required");
app.setPath("userData", path.join(output, "profile"));
protocol.registerSchemesAsPrivileged([{ scheme: "morpheus-file-preview",
  privileges: { standard: true, secure: true, supportFetchAPI: true } }]);
app.on("window-all-closed", () => {});
let composition;
const views = [];
const facts = [];
const panel = { tabs: [], activeTabId: null, visibleSurfaceIds: new Set(),
  attachedTabIdBySurfaceId: new Map(), boundsBySurfaceId: new Map(),
  bounds: { x: 0, y: 0, width: 800, height: 600 } };
const registry = createLocalHtmlDocumentRegistry({ protocolName: "morpheus-file-preview" });
const assets = review.createReviewImageAssetRegistry();
function frame(contents) {
  return contents.executeJavaScript("new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))");
}
app.whenReady().then(async () => {
  const project = path.join(output, "project");
  const directory = path.join(project, ".morpheus/design/test");
  await fs.mkdir(path.join(directory, "assets"), { recursive: true });
  await fs.writeFile(path.join(directory, "assets/state.png"),
    Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+/a9sAAAAASUVORK5CYII=", "base64"));
  const html = `<button style="width:200px;height:100px" data-morpheus-review-image="assets/state.png">Image</button>
    <script>window.fallback=0;document.querySelector('button').onclick=()=>window.fallback++</script>`;
  const target = path.join(directory, "review.html");
  await fs.writeFile(target, html);
  await fs.writeFile(path.join(directory, "ordinary.html"), html);
  protocol.handle("morpheus-file-preview", async request => {
    const resource = await registry.targetForUrl(request.url);
    return resource ? net.fetch(resource.url) : new Response("", { status: 404 });
  });
  composition = createApplicationWindow({ BaseWindow, WebContentsView, getPanel: () => panel,
    options: { show: false, width: 800, height: 600, backgroundColor: "#202f40" },
    webPreferences: { contextIsolation: true, sandbox: false, preload: path.join(__dirname, "preload.cjs") } });
  panel.window = composition.window;
  const root = composition.rootContents;
  await root.loadURL("data:text/html,<h1>Root host</h1>");
  await root.executeJavaScript("window.events=[];window.codexDesktop.subscribeReviewImagePreview(event=>window.events.push(event));undefined");
  const source = await fs.readFile(path.join(__dirname, "main.cjs"), "utf8");
  const start = source.indexOf("function trustedReviewImageBinding(");
  const end = source.indexOf("function invalidateReviewImageDocument(", start);
  const routeStart = source.indexOf("ipcMain.on(REVIEW_IMAGE_GUEST_EVENT_CHANNEL");
  const routeEnd = source.indexOf('ipcMain.handle("codex:terminal:getState"', routeStart);
  const context = vm.createContext({ ...review, ipcMain, rootContentsForWindow,
    localHtmlDocumentRegistry: registry, sameLocalHtmlDocumentTarget, reviewImageAssetRegistry: assets,
    browserPanelTabOwnerSurfaceIds,
    browserPanelTabOwnerForWebContents: sender => {
      const tab = panel.tabs.find(tab => tab.view.webContents === sender);
      return tab ? { panel, tab } : null;
    } });
  vm.runInContext(source.slice(start, end) + source.slice(routeStart, routeEnd), context);
  const controller = createBrowserMcpLocalFiles({ registry,
    localHtmlContext: async threadId => ({ projectRoot: threadId === "A" ? project : output }),
    navigate: async ({ tab }, url) => {
      await tab.view.webContents.loadURL(url);
      context.tab = tab;
      vm.runInContext("sendReviewImageCapability(tab)", context);
      await frame(tab.view.webContents);
    } });
  async function open(threadId, file) {
    const view = new WebContentsView({ webPreferences: {
      contextIsolation: true, sandbox: true, preload: path.join(__dirname, "browserPagePreload.bundle.cjs") } });
    views.push(view);
    const tab = { id: `tab-${views.length}`, view, state: { threadId }, reviewImageGeneration: 1 };
    panel.tabs.push(tab);
    panel.activeTabId = tab.id;
    panel.visibleSurfaceIds.add("test");
    panel.attachedTabIdBySurfaceId.set("test", tab.id);
    composition.syncBrowserViews();
    await controller.navigate({ tab }, pathToFileURL(file).href, new AbortController().signal);
    return tab;
  }
  composition.window.showInactive();
  await frame(root);
  const tab = await open("A", target);
  const guest = tab.view.webContents;
  // Actual native input creates an isTrusted event; DOM .click() cannot.
  // Observe receipt through the existing root subscription, without exposing a
  // guest bridge or accepting a caller-selected IPC target.
  await root.executeJavaScript(`window.observed=new Promise((resolve,reject)=>{
    const timer=setTimeout(()=>reject(new Error('root event deadline')),3000);
    window.codexDesktop.subscribeReviewImagePreview(event=>{clearTimeout(timer);resolve(event)})
  });undefined`);
  guest.sendInputEvent({ type: "mouseDown", x: 50, y: 40, button: "left", clickCount: 1 });
  guest.sendInputEvent({ type: "mouseUp", x: 50, y: 40, button: "left", clickCount: 1 });
  const event = await root.executeJavaScript("window.observed");
  assert.equal(event.type, "open"); assert.equal(event.tabId, tab.id);
  assert.equal(await guest.executeJavaScript("window.fallback"), 0);
  context.tab = tab;
  const binding = vm.runInContext("trustedReviewImageBinding(tab)", context);
  assert.equal(assets.read(event.assetHandle, binding).mimeType, "image/png");
  facts.push({ trustedRootEvent: event, fallback: 0 });
  assets.revoke(event.assetHandle, binding);
  const token = tab.localDocumentToken;
  await new Promise(resolve => {
    guest.once("destroyed", resolve);
    guest.close({ waitForBeforeUnload: false });
  });
  panel.tabs.splice(panel.tabs.indexOf(tab), 1);
  assert.equal(registry.documentForToken(token), null);
  facts.push({ closedTokenReleased: true });
  for (const [threadId, file] of [["B", target], ["A", path.join(directory, "ordinary.html")]]) {
    const rejected = await open(threadId, file);
    context.tab = rejected;
    assert.equal(vm.runInContext("trustedReviewImageBinding(tab)", context), null);
    facts.push({ threadId, file: path.basename(file), capability: false });
  }
  await fs.writeFile(path.join(output, "facts.json"), JSON.stringify(facts, null, 2));
  console.log("R327 native review image chain PASS");
}).then(() => app.exit(0)).catch(error => { console.error(error); app.exit(1); });
