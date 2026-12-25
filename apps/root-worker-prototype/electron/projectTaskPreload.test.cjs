const assert = require("node:assert/strict");
const test = require("node:test");
const { EventEmitter } = require("node:events");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const vm = require("node:vm");

// Evaluate the real preload and return the object it exposes on
// `window.codexDesktop`. This pins the renderer-facing contract, which a
// mismatch previously left the whole board stuck on "Loading".
function loadExposedApi() {
  const preloadSource = readFileSync(join(__dirname, "preload.cjs"), "utf8");
  const ipcRenderer = new EventEmitter();
  const invocations = [];
  ipcRenderer.invoke = async (channel, ...args) => {
    invocations.push({ channel, args });
    return { ok: true };
  };
  let exposed = null;
  vm.runInNewContext(preloadSource, {
    require(specifier) {
      assert.equal(specifier, "electron");
      return {
        contextBridge: {
          exposeInMainWorld(name, api) {
            assert.equal(name, "codexDesktop");
            exposed = api;
          },
        },
        ipcRenderer,
      };
    },
  });
  return { exposed, invocations, ipcRenderer };
}

test("preload exposes the task board snapshot/create methods the panel calls", async () => {
  const { exposed, invocations } = loadExposedApi();
  // The panel reads exactly these two names.
  assert.equal(typeof exposed.snapshot, "function");
  assert.equal(typeof exposed.create, "function");

  await exposed.snapshot({ cwd: "/p" });
  await exposed.create({
    cwd: "/p",
    title: "t",
    description: "",
    idempotencyKey: "k",
  });
  assert.deepEqual(
    invocations.map((call) => call.channel),
    ["codex:projectTasks:snapshot", "codex:projectTasks:create"],
  );
});

test("preload subscribes to task board changes on its own channel", () => {
  const { exposed, ipcRenderer } = loadExposedApi();
  assert.equal(typeof exposed.subscribeProjectTasksChanged, "function");
  const events = [];
  const unsubscribe = exposed.subscribeProjectTasksChanged((event) =>
    events.push(event),
  );
  ipcRenderer.emit("codex:projectTasks:changed", {}, { projectPath: "/p", version: 3 });
  assert.deepEqual(events, [{ projectPath: "/p", version: 3 }]);
  unsubscribe();
  assert.equal(ipcRenderer.listenerCount("codex:projectTasks:changed"), 0);
});

test("preload exposes the cloud project task methods on the cloudAgent channel group", async () => {
  const { exposed, invocations } = loadExposedApi();
  assert.equal(typeof exposed.projectTasksSnapshot, "function");
  assert.equal(typeof exposed.projectTasksCreate, "function");
  await exposed.projectTasksSnapshot("thread-1");
  await exposed.projectTasksCreate("thread-1", { title: "t", description: "", idempotencyKey: "k" });
  assert.deepEqual(
    invocations.map((call) => call.channel),
    ["codex:cloudAgent:projectTasksSnapshot", "codex:cloudAgent:projectTasksCreate"],
  );
});
