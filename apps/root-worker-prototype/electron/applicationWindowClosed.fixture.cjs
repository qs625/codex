// Exact production main "closed" seam with real native lifetime semantics.
// No installed app, user profile, debugging endpoint or visible window.
const { app, BaseWindow, WebContentsView } = require("electron");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const assert = require("node:assert/strict");
const { createApplicationWindow } = require("./applicationWindow.cjs");
const out = process.env.R326_OUTPUT;
if (!out) throw new Error("R326_OUTPUT required");
app.setPath("userData", path.join(out, "profile"));
app.on("window-all-closed", () => {});
const facts = { versions: process.versions, argv: process.argv, phases: [] };
let composition, finishing = false;
const record = (phase, data = {}) => {
  facts.phases.push({ phase, ...data });
  fs.writeFileSync(path.join(out, "facts.next.json"), JSON.stringify(facts, null, 2));
  fs.renameSync(path.join(out, "facts.next.json"), path.join(out, "facts.json"));
};
function eventOnce(target, event, action) {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => { target.removeListener(event, done); reject(new Error(`${event} deadline`)); }, 2000);
    function done() { clearTimeout(timer); resolve(); }
    target.once(event, done);
    try { action(); } catch (error) { clearTimeout(timer); target.removeListener(event, done); reject(error); }
  });
}
async function finish(code) {
  if (finishing) return;
  finishing = true; clearTimeout(deadline);
  try {
    if (composition) {
      const { window, rootContents } = composition;
      if (!rootContents.isDestroyed()) await eventOnce(rootContents, "destroyed", () => rootContents.destroy());
      if (!window.isDestroyed()) window.destroy();
      record("cleanup", { rootDestroyed: rootContents.isDestroyed(), windowDestroyed: window.isDestroyed() });
    }
  } catch (error) { record("cleanup-error", { message: error.message }); code = 2; }
  app.exit(code);
}
const deadline = setTimeout(() => { record("deadline"); void finish(2); }, 10000);
process.on("uncaughtException", error => {
  record("uncaught", { name: error.name, message: error.message, stack: error.stack });
  void finish(1);
});
record("script-start");
app.whenReady().then(async () => {
  record("app-ready");
  // Public JS descriptor lookup; do not call a private Electron ownership API.
  const native = new BaseWindow({ show: false });
  let owner = native, nativeDescriptor;
  while (owner && !nativeDescriptor) {
    nativeDescriptor = Object.getOwnPropertyDescriptor(owner, "id");
    owner = Object.getPrototypeOf(owner);
  }
  assert(nativeDescriptor);
  record("native-id-descriptor", {
    getter: typeof nativeDescriptor.get === "function", configurable: nativeDescriptor.configurable,
  });
  await eventOnce(native, "closed", () => native.destroy());
  assert.throws(() => native.id, /Object has been destroyed/);
  composition = createApplicationWindow({ BaseWindow, WebContentsView,
    options: { show: false, width: 640, height: 480, backgroundColor: "#202f40" },
    webPreferences: { sandbox: true, contextIsolation: true, nodeIntegration: false },
    getPanel: () => null });
  const { window, rootContents } = composition;
  await rootContents.loadURL("data:text/html,<title>R326 exact main closed seam</title>");
  const id = window.id, rendererId = rootContents.id;
  const descriptor = Object.getOwnPropertyDescriptor(window, "id");
  assert.deepEqual(descriptor, { value: id, writable: false, enumerable: false, configurable: false });
  const otherId = id + 1000, otherWindow = {};
  const counters = { recovery: 0, devtools: 0, terminal: 0 };
  const panel = { window, visible: false, visibleSurfaceIds: new Set(), tabs: [],
    devToolsController: { closeAll() { counters.devtools++; } } };
  const browserPanelsByWindowId = new Map([[id, panel], [otherId, {}]]);
  const terminalPanelsByWindowId = new Map([[id, {
    fallbackRefreshScheduler: { dispose() { counters.terminal++; } },
  }], [otherId, {}]]);
  const rendererRecoveryByWindowId = new Map([[id, {}], [otherId, {}]]);
  const rendererThreadContextByWindowId = new Map([[id, "test-thread"], [otherId, "other"]]);
  const windows = new Set([window, otherWindow]);
  const watchOwners = new Set([rendererId, otherId]);
  const context = vm.createContext({
    window, rendererRecovery: { dispose() { counters.recovery++; } }, rendererWebContentsId: rendererId,
    browserPanelsByWindowId, terminalPanelsByWindowId, rendererRecoveryByWindowId,
    rendererThreadContextByWindowId, windows, console,
    stopLocalDirectoryWatch: value => watchOwners.delete(value),
  });
  const mainPath = path.join(__dirname, "main.cjs"), source = fs.readFileSync(mainPath, "utf8");
  const evaluateSlice = (start, end) => {
    const at = source.indexOf(start), until = source.indexOf(end, at);
    assert(at >= 0 && until > at, "production seam missing");
    vm.runInContext(source.slice(at, until), context,
      { filename: mainPath, lineOffset: source.slice(0, at).split("\n").length - 1 });
  };
  evaluateSlice("function detachBrowserPanel(", "function destroyBrowserPanel(");
  evaluateSlice("function destroyBrowserPanel(window)", "function setBrowserPanelBounds(");
  // Capture and register the exact callback without substituting its body.
  // This also permits explicit re-entry after the native closed event.
  const at = source.indexOf('  window.on("closed", () => {');
  const until = source.indexOf('  rootContents.on("render-process-gone"', at);
  assert(at >= 0 && until > at);
  let mainClosed;
  context.registerClosed = callback => { mainClosed = callback; window.on("closed", callback); };
  vm.runInContext(source.slice(at, until).replace('window.on("closed", ', "registerClosed("), context,
    { filename: mainPath, lineOffset: source.slice(0, at).split("\n").length - 1 });
  await rootContents.executeJavaScript("void(window.onbeforeunload=()=>false)", true);
  await eventOnce(rootContents, "will-prevent-unload", () => window.close());
  assert(!window.isDestroyed()); assert.equal(window.id, id);
  assert.equal(counters.recovery, 0); assert.equal(counters.devtools, 0); assert.equal(counters.terminal, 0);
  for (const map of [browserPanelsByWindowId, terminalPanelsByWindowId,
    rendererRecoveryByWindowId, rendererThreadContextByWindowId]) assert(map.has(id));
  assert(windows.has(window)); assert(watchOwners.has(rendererId));
  record("prevented-close-keeps-ownership", { id });
  await rootContents.executeJavaScript("void(window.onbeforeunload=null)");
  await eventOnce(window, "closed", () => window.close());
  assert.equal(window.id, id); assert(rootContents.isDestroyed());
  for (const map of [browserPanelsByWindowId, terminalPanelsByWindowId,
    rendererRecoveryByWindowId, rendererThreadContextByWindowId]) {
    assert(!map.has(id)); assert(map.has(otherId)); assert.equal(map.size, 1);
  }
  assert(!windows.has(window)); assert(windows.has(otherWindow));
  assert(!watchOwners.has(rendererId)); assert(watchOwners.has(otherId));
  assert.deepEqual(counters, { recovery: 1, devtools: 1, terminal: 1 });
  // Teardown can be re-entered; native destroyed getters must not be consulted.
  mainClosed();
  assert.deepEqual(counters, { recovery: 2, devtools: 1, terminal: 1 });
  assert.equal(window.id, id);
  if (!window.isDestroyed()) window.close();
  if (!window.isDestroyed()) window.destroy();
  record("main-closed-cleaned-and-reentered", {
    id, descriptor, counters, mapsPreserveOtherWindow: true, rootDestroyed: rootContents.isDestroyed(),
  });
  await finish(0);
}).catch(error => {
  record("failure", { name: error.name, message: error.message, stack: error.stack });
  void finish(1);
});
