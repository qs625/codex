const assert = require("node:assert/strict");
const test = require("node:test");
const { EventEmitter } = require("node:events");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const vm = require("node:vm");

// Evaluate the real preload so the renderer-facing method name and channel are
// pinned together; a mismatch here would leave "Open file…" silently dead.
function loadExposedApi() {
  const preloadSource = readFileSync(join(__dirname, "preload.cjs"), "utf8");
  const ipcRenderer = new EventEmitter();
  const invocations = [];
  ipcRenderer.invoke = async (channel, ...args) => {
    invocations.push({ channel, args });
    return { path: "/tmp/picked.md" };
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
  return { exposed, invocations };
}

test("preload exposes selectLocalFile on its own IPC channel", async () => {
  const { exposed, invocations } = loadExposedApi();
  assert.equal(typeof exposed.selectLocalFile, "function");

  const result = await exposed.selectLocalFile("/Users/me/project");
  assert.deepEqual(result, { path: "/tmp/picked.md" });
  assert.deepEqual(invocations, [
    { channel: "codex:selectLocalFile", args: ["/Users/me/project"] },
  ]);
});

test("selectLocalFile is separate from the project-directory picker", async () => {
  const { exposed, invocations } = loadExposedApi();
  await exposed.selectLocalFile();
  assert.deepEqual(
    invocations.map((call) => call.channel),
    ["codex:selectLocalFile"],
  );
  assert.notEqual(
    invocations[0].channel,
    "codex:selectProjectDirectory",
  );
});
