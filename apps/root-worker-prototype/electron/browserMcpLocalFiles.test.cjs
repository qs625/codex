const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");
const { pathToFileURL } = require("node:url");
const { EventEmitter } = require("node:events");
const vm = require("node:vm");
const { readFileSync } = require("node:fs");
const { createLocalHtmlDocumentRegistry } = require("./localHtmlDocument.cjs");
const { createBrowserMcpLocalFiles } = require("./browserMcpLocalFiles.cjs");
const { supportedUrl, createBrowserMcpTools } = require("./browserMcpTools.cjs");

async function fixture(run) {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), "browser-local-"));
  try {
    const file = path.join(root, "中文 空#%.html");
    await fs.writeFile(file, "<h1>Local</h1>");
    await fs.writeFile(path.join(root, "style.css"), "h1{color:red}");
    const registry = createLocalHtmlDocumentRegistry({ protocolName: "morpheus-file-preview" });
    let reject = false, afterCommit;
    const controller = createBrowserMcpLocalFiles({
      registry,
      navigate: async ({ tab }, url, signal) => {
        if (reject) throw new Error("Navigation failed before commit");
        tab.view.webContents.url = url;
        tab.view.webContents.emit("did-navigate", {}, url);
        afterCommit?.();
        signal.throwIfAborted();
      },
    });
    const tab = () => {
      const contents = new EventEmitter();
      Object.assign(contents, { url: "https://example.test/", getURL() { return this.url; }, isDestroyed: () => false });
      return { view: { webContents: contents } };
    };
    await run({ root, file, registry, controller, tab, fail: () => { reject = true; }, after: fn => { afterCommit = fn; } });
  } finally { await fs.rm(root, { recursive: true, force: true }); }
}

test("local target normalization preserves literal filename characters and rejects non-preview schemes", () => {
  const file = path.resolve("/tmp/中文 空#%.html");
  assert.equal(supportedUrl(file), pathToFileURL(file).href);
  assert.equal(supportedUrl(pathToFileURL(file).href), pathToFileURL(file).href);
  for (const url of ["javascript:1", "data:text/html,hi", "morpheus-file-preview://document/forged/x.html", "file://foreign-host/file.html", "file:///tmp/%ZZ"]) {
    assert.throws(() => supportedUrl(url), { code: "invalid_url" });
  }
});

test("MCP review trust uses the tab's persisted project and keeps temporary resources directory-scoped", async () => fixture(async ({ root, tab }) => {
  const directory = path.join(root, ".morpheus/design/test");
  await fs.mkdir(directory, { recursive: true });
  const review = path.join(directory, "review.html");
  await fs.writeFile(review, "<button data-morpheus-review-image='assets/a.png'>Image</button>");
  const registry = createLocalHtmlDocumentRegistry({ protocolName: "morpheus-file-preview" });
  const callers = [];
  let contextFails = false;
  const controller = createBrowserMcpLocalFiles({
    registry,
    localHtmlContext: async threadId => {
      callers.push(threadId);
      if (contextFails) throw new Error("Unavailable");
      return { projectRoot: threadId === "A" ? root : directory };
    },
    navigate: async ({ tab }, url) => {
      tab.view.webContents.url = url;
      tab.view.webContents.emit("did-navigate", {}, url);
    },
  });
  const a = tab(), b = tab();
  a.state = { threadId: "A" }; b.state = { threadId: "B" };
  const signal = new AbortController().signal;
  await controller.navigate({ tab: a }, supportedUrl(review), signal);
  const token = a.localDocumentToken;
  assert.equal(registry.documentForToken(token).kind, "trusted-local-review");
  assert.equal(registry.documentForToken(token).canonicalRoot, await fs.realpath(directory));
  await controller.navigate({ tab: b }, supportedUrl(review), signal);
  assert.equal(registry.documentForToken(b.localDocumentToken).kind, "local-html");
  assert.deepEqual(callers, ["A", "B"]);
  const other = path.join(directory, "other.html");
  await fs.writeFile(other, "<h1>ordinary</h1>");
  await controller.navigate({ tab: b }, supportedUrl(other), signal);
  assert.deepEqual(callers, ["A", "B"]);
  contextFails = true;
  await assert.rejects(controller.navigate({ tab: b }, supportedUrl(review), signal), { code: "local_context_unavailable" });
  assert.equal(registry.documentForToken(b.localDocumentToken).kind, "local-html");
  a.view.webContents.emit("destroyed");
  assert.equal(registry.documentForToken(token), null);
}));

test("review context lookup cannot register or navigate after cancellation or destruction", async () => fixture(async ({ root, tab }) => {
  const directory = path.join(root, ".morpheus/design/test");
  await fs.mkdir(directory, { recursive: true });
  const file = path.join(directory, "review.html");
  await fs.writeFile(file, "review");
  for (const stop of ["abort", "destroy"]) {
    let entered, resume;
    const started = new Promise(resolve => { entered = resolve; });
    const barrier = new Promise(resolve => { resume = resolve; });
    let registrations = 0;
    const controller = createBrowserMcpLocalFiles({
      registry: { register() { registrations++; assert.fail("Stopped request registered a token"); } },
      localHtmlContext: async () => { entered(); await barrier; return { projectRoot: root }; },
      navigate: async () => assert.fail("Stopped request navigated"),
    });
    const t = tab(); t.state = { threadId: "A" };
    const cancellation = new AbortController();
    const pending = controller.navigate({ tab: t }, supportedUrl(file), cancellation.signal);
    await started;
    if (stop === "abort") cancellation.abort();
    else t.view.webContents.emit("destroyed");
    resume();
    await assert.rejects(pending, stop === "abort" ? { name: "AbortError" } : { code: "tab_closed" });
    assert.equal(registrations, 0);
  }
}));

test("per-tab preview capabilities serve assets and release independently on commit and destruction", async () => fixture(async ({ root, file, registry, controller, tab }) => {
  const a = tab(), b = tab(), signal = new AbortController().signal;
  await controller.navigate({ tab: a }, supportedUrl(file), signal);
  await controller.navigate({ tab: b }, supportedUrl(pathToFileURL(file).href), signal);
  const au = a.view.webContents.getURL(), bu = b.view.webContents.getURL();
  const at = registry.tokenForUrl(au), bt = registry.tokenForUrl(bu);
  assert.notEqual(at, bt);
  assert.equal((await registry.targetForUrl(au)).path, await fs.realpath(file));
  assert.equal((await registry.targetForUrl(new URL("style.css", bu).href)).path, await fs.realpath(path.join(root, "style.css")));
  assert.equal(a.mcpLocalSourceUrl, supportedUrl(file));
  a.view.webContents.emit("destroyed");
  assert.equal(registry.documentForToken(at), null);
  assert.ok(registry.documentForToken(bt));
  assert.equal(a.view.webContents.listenerCount("will-navigate"), 0);
  await controller.navigate({ tab: b }, "https://example.test/", signal);
  assert.equal(registry.documentForToken(bt), null);
  assert.equal(b.mcpLocalSourceUrl, null);
  b.view.webContents.emit("destroyed");
}));

test("failed navigation and cancellation after commit preserve the actual live document capability", async () => fixture(async ({ file, registry, controller, tab, fail, after }) => {
  const a = tab(), cancellation = new AbortController();
  after(() => cancellation.abort());
  await assert.rejects(controller.navigate({ tab: a }, supportedUrl(file), cancellation.signal));
  const token = registry.tokenForUrl(a.view.webContents.url);
  assert.ok(registry.documentForToken(token));
  fail();
  await assert.rejects(controller.navigate({ tab: a }, supportedUrl(file), new AbortController().signal), /Navigation failed/);
  assert.ok(registry.documentForToken(token));
  a.view.webContents.emit("destroyed");
  assert.equal(registry.documentForToken(token), null);
}));

test("query/hash and history changes invalidate source reuse without revoking the live document", async () => fixture(async ({ file, registry, controller, tab }) => {
  const a = tab(), source = supportedUrl(file) + "?mode=1#one";
  await controller.navigate({ tab: a }, source, new AbortController().signal);
  const token = registry.tokenForUrl(a.view.webContents.url);
  const original = a.view.webContents.url;
  assert.equal(a.mcpLocalSourceUrl, source);
  a.view.webContents.emit("did-navigate-in-page", { url: "https://iframe.test/#x", isMainFrame: false });
  assert.equal(a.mcpLocalSourceUrl, source);
  assert.ok(registry.documentForToken(token));
  for (const suffix of ["?mode=2#two", "?mode=1#changed"]) {
    const changed = new URL(original);
    const next = new URL(suffix, changed).href;
    a.view.webContents.url = next;
    a.view.webContents.emit("did-navigate-in-page", { url: next, isMainFrame: true });
    assert.equal(a.mcpLocalSourceUrl, null);
    assert.ok(registry.documentForToken(token));
    a.view.webContents.emit("did-navigate-in-page", {}, original, false);
    assert.equal(a.mcpLocalSourceUrl, null);
    assert.ok(registry.documentForToken(token));
  }
  a.view.webContents.emit("did-navigate-in-page", {}, original, true);
  assert.equal(a.mcpLocalSourceUrl, source);
  a.view.webContents.emit("destroyed");
  assert.equal(a.view.webContents.listenerCount("did-navigate-in-page"), 0);
}));

test("only explicit MCP navigation grants local capabilities; live pages and popups cannot borrow them", async () => fixture(async ({ file, controller, tab }) => {
  const a = tab(), b = tab(), signal = new AbortController().signal;
  await controller.navigate({ tab: a }, supportedUrl(file), signal);
  await controller.navigate({ tab: b }, supportedUrl(file), signal);
  for (const url of [supportedUrl(file), b.view.webContents.url, "morpheus-file-preview://document/unknown/file.html", "data:text/html,hello"]) {
    let prevented = false;
    a.view.webContents.emit("will-navigate", { url, preventDefault() { prevented = true; } });
    assert.equal(prevented, true);
    assert.equal(controller.popupAllowed(a, url), false);
  }
  assert.equal(controller.popupAllowed(a, "https://example.test/"), true);
  const child = tab();
  controller.manage(child);
  let prevented = false;
  child.view.webContents.emit("will-frame-navigate", { url: a.view.webContents.url, preventDefault() { prevented = true; } });
  assert.equal(prevented, true);
  for (const item of [a, b, child]) item.view.webContents.emit("destroyed");
}));

test("missing, directory and unsupported files have typed errors; UI permanent registrations survive temporary release", async () => fixture(async ({ root, file, registry, controller, tab }) => {
  await fs.writeFile(path.join(root, "notes.pdf"), "not a preview");
  const a = tab(), signal = new AbortController().signal;
  for (const [target, code] of [[path.join(root, "missing.html"), "local_file_not_found"], [root, "local_file_not_file"], [path.join(root, "notes.pdf"), "unsupported_local_file"]]) {
    await assert.rejects(controller.navigate({ tab: a }, supportedUrl(target), signal), { code });
  }
  const permanent = registry.register({ canonicalRoot: root, canonicalTarget: file });
  const temporary = registry.register({ canonicalRoot: root, canonicalTarget: file }, { temporary: true });
  const resolving = registry.targetForUrl(temporary.url);
  temporary.release();
  assert.equal(await resolving, null);
  const nested = path.join(root, "nested");
  await fs.mkdir(nested);
  await fs.writeFile(path.join(nested, "index.html"), "<h1>Nested</h1>");
  await fs.symlink(path.join(root, "style.css"), path.join(nested, "escape.css"));
  const contained = registry.register({ canonicalRoot: nested, canonicalTarget: path.join(nested, "index.html") }, { temporary: true });
  assert.equal(await registry.targetForUrl(new URL("escape.css", contained.url).href), null);
  contained.release();
  await controller.navigate({ tab: a }, supportedUrl(file), signal);
  a.view.webContents.emit("destroyed");
  assert.ok(registry.documentForToken(permanent.handle));
}));

test("actual main popup creation inherits the navigation guard without granting MCP ownership", async () => fixture(async ({ controller, registry }) => {
  const source = readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const slice = (start, end) => source.slice(source.indexOf(start), source.indexOf(end, source.indexOf(start)));
  const panel = { tabs: [] };
  const context = vm.createContext({
    path, __dirname, randomUUID: require("node:crypto").randomUUID, browserMcpLocalFiles: controller,
    compositionForWindow: () => ({ observeFocus() {}, syncBrowserViews() {} }),
    DEFAULT_BROWSER_SURFACE_ID: require("./browserPanelSurface.cjs").DEFAULT_BROWSER_SURFACE_ID,
    localHtmlDocumentRegistry: registry,
    errorMessage: require("./errorMessage.cjs").errorMessage,
    ...require("./browserPanelSecurity.cjs"),
    WebContentsView: class {
      constructor() {
        const contents = new EventEmitter();
        Object.assign(contents, { isDestroyed: () => false, setWindowOpenHandler: fn => { contents.popup = fn; } });
        this.webContents = contents;
      }
    },
    browserPanelWebPreferences: () => ({}), emptyBrowserPanelTabState: () => ({}),
    createBrowserPanelTabLifecycle: async (target, _options, hooks) => {
      const tab = hooks.allocateTab();
      hooks.bindTab(target, tab);
      target.tabs.push(tab);
      return tab;
    },
    disposeBrowserPanelTab() {}, selectBrowserPanelTab() {}, browserPanelTrace() {},
    invalidateReviewImageDocument() {}, browserPanelEventTrace() {}, removeDestroyedBrowserPanelTab() {},
    loadBrowserPanelTabUrl: async () => {}, sendBrowserPanelState() {},
  });
  vm.runInContext([
    slice("async function createBrowserPanelTab(", "async function loadBrowserPanelTabUrl("),
    slice("function bindBrowserPanelTab(", "function observeBrowserPanelTargetNavigation("),
  ].join("\n"), context);
  const parent = await context.createBrowserPanelTab(panel, { threadId: "A", restrictLocalNavigation: true });
  assert.equal(controller.isManaged(parent), true);
  parent.view.webContents.popup({ url: "https://example.test/" });
  await new Promise(resolve => setImmediate(resolve));
  const child = panel.tabs[1];
  assert.ok(child);
  assert.equal(controller.isManaged(child), true);
  const ordinary = await context.createBrowserPanelTab(panel, { threadId: "A" });
  assert.equal(controller.isManaged(ordinary), false);
  const tools = createBrowserMcpTools({ entries: () => panel.tabs.map(tab => ({ tab })) });
  assert.deepEqual(await tools.callTool("browser", { action: "list" }, { threadId: "A", signal: new AbortController().signal }), { tabs: [] });
  for (const tab of panel.tabs) tab.view.webContents.emit("destroyed");
}));
