const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const mainSource = readFileSync(join(__dirname, "main.cjs"), "utf8");
const preloadSource = readFileSync(join(__dirname, "preload.cjs"), "utf8");

function listModelsHandlerSource() {
  const start = mainSource.indexOf('ipcMain.handle("codex:listModels"');
  assert.ok(start >= 0, "main.cjs must register codex:listModels");
  const end = mainSource.indexOf("\n});", start);
  assert.ok(end > start);
  return mainSource.slice(start, end + "\n});".length);
}

test("codex:listModels routes a connected cloud thread to its remote app-server and keeps local behavior otherwise", async () => {
  const handlerSource = listModelsHandlerSource();
  // The channel must not be wired through the local-only helper array anymore.
  assert.doesNotMatch(mainSource, /\["codex:listModels",\s*"model\/list"/);

  const calls = [];
  let handler = null;
  const ipcMain = {
    handle(channel, fn) {
      if (channel === "codex:listModels") {
        handler = fn;
      }
    },
  };
  const threadTransport = {
    isRemoteThread: (threadId) => threadId === "cloud-1",
    isKnownRemoteThread: (threadId) => threadId === "cloud-1" || threadId === "cloud-closed",
    request: async (threadId, method, params) => {
      calls.push({ kind: "remote", threadId, method, params });
      return { data: [{ id: "remote-model" }] };
    },
  };
  const appServerClient = {
    request: async (method, params) => {
      calls.push({ kind: "local", method, params });
      return { data: [{ id: "local-model" }] };
    },
  };
  let ensured = 0;
  const ensureDefaultWorkspace = async () => {
    ensured += 1;
  };
  vm.runInNewContext(handlerSource, {
    ipcMain,
    threadTransport,
    appServerClient,
    ensureDefaultWorkspace,
  });
  assert.equal(typeof handler, "function");

  const remote = await handler({}, "cloud-1");
  assert.deepEqual(JSON.parse(JSON.stringify(remote)), { data: [{ id: "remote-model" }] });
  // `calls` holds objects created inside the vm realm; compare plain JSON.
  assert.deepEqual(JSON.parse(JSON.stringify(calls)), [
    {
      kind: "remote",
      threadId: "cloud-1",
      method: "model/list",
      params: { includeHidden: false },
    },
  ]);
  assert.equal(ensured, 0, "a remote catalog read must not wait for the local workspace");

  const local = await handler({}, null);
  assert.deepEqual(JSON.parse(JSON.stringify(local)), { data: [{ id: "local-model" }] });
  assert.equal(ensured, 1);
  assert.deepEqual(JSON.parse(JSON.stringify(calls[1])), {
    kind: "local",
    method: "model/list",
    params: { includeHidden: false },
  });

  // A local thread id (not registered as remote) also keeps the local path.
  await handler({}, "local-thread-1");
  assert.equal(ensured, 2);
  assert.equal(calls[2].kind, "local");

  // A known cloud thread whose socket is closed must not borrow the local
  // catalog: the caller gets a typed failure and can retry the connection.
  await assert.rejects(
    () => handler({}, "cloud-closed"),
    (error) => error.code === "remote_not_connected",
  );
  assert.equal(ensured, 2, "a closed cloud thread never touches the local app-server");
  assert.equal(calls.length, 3, "a closed cloud thread never issues a request");
});

test("codex:listModels routes an ACP thread to its ACP service instead of the local app-server", async () => {
  const handlerSource = listModelsHandlerSource();
  const calls = [];
  let handler = null;
  const ipcMain = {
    handle(channel, fn) {
      if (channel === "codex:listModels") handler = fn;
    },
  };
  const threadTransport = {
    isAcpThread: (threadId) => threadId === "acp-1",
    isRemoteThread: () => false,
    isKnownRemoteThread: () => false,
    request: async (threadId, method, params) => {
      calls.push({ kind: "acp", threadId, method, params });
      return { data: [{ id: "codex-acp:gpt-6.3-astra", model: "gpt-6.3-astra" }] };
    },
  };
  const appServerClient = {
    request: async (method, params) => {
      calls.push({ kind: "local", method, params });
      return { data: [] };
    },
  };
  let ensured = 0;
  vm.runInNewContext(handlerSource, {
    ipcMain,
    threadTransport,
    appServerClient,
    ensureDefaultWorkspace: async () => {
      ensured += 1;
    },
  });
  const result = await handler({}, "acp-1");
  assert.deepEqual(JSON.parse(JSON.stringify(result)), {
    data: [{ id: "codex-acp:gpt-6.3-astra", model: "gpt-6.3-astra" }],
  });
  assert.deepEqual(JSON.parse(JSON.stringify(calls)), [
    {
      kind: "acp",
      threadId: "acp-1",
      method: "model/list",
      params: { threadId: "acp-1" },
    },
  ]);
  assert.equal(ensured, 0, "an ACP model read must not wait for the local workspace");
});

test("preload listModels forwards the thread id (null when absent) to codex:listModels", async () => {
  const invocations = [];
  let exposedApi = null;
  const ipcRenderer = {
    on() {},
    removeListener() {},
    invoke: async (channel, ...args) => {
      invocations.push({ channel, args });
      return { data: [] };
    },
  };
  vm.runInNewContext(preloadSource, {
    require(specifier) {
      assert.equal(specifier, "electron");
      return {
        contextBridge: {
          exposeInMainWorld(name, api) {
            assert.equal(name, "codexDesktop");
            exposedApi = api;
          },
        },
        ipcRenderer,
      };
    },
  });
  await exposedApi.listModels("cloud-1");
  await exposedApi.listModels();
  await exposedApi.listModels(null);
  assert.deepEqual(invocations, [
    { channel: "codex:listModels", args: ["cloud-1"] },
    { channel: "codex:listModels", args: [null] },
    { channel: "codex:listModels", args: [null] },
  ]);
});
