const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const test = require("node:test");
const {
  createWorkspaceConfigTransport,
  decodeRemoteResource,
  REMOTE_NOT_CONNECTED_MESSAGE,
} = require("./workspaceConfigTransport.cjs");
const {
  workspaceConfigRoute,
  REMOTE_UNSUPPORTED_MESSAGE,
} = require("./workspaceConfigTransport.cjs").__test;

function harness({ connected = true, known = true, remoteError = null } = {}) {
  const calls = [];
  const localClient = {
    request: async (method, params) => {
      calls.push({ kind: "local", method, params });
      return { kind: "local", method };
    },
  };
  const threadTransport = {
    isRemoteThread: (threadId) => connected && threadId === "cloud-1",
    isKnownRemoteThread: (threadId) => known && threadId === "cloud-1",
    request: async (threadId, method, params) => {
      calls.push({ kind: "remote", threadId, method, params });
      if (remoteError) throw remoteError;
      if (method === "fs/readFile") return { dataBase64: Buffer.from("# Skill").toString("base64") };
      return { kind: "remote", method };
    },
  };
  const previewResource = async (payload, { discover, read }) => {
    const before = await discover(payload.request);
    // A cloud thread's previews discover through its remote app-server; every
    // other request stays on the local app-server.
    assert.equal(before.kind, payload.request?.threadId === "cloud-1" ? "remote" : "local");
    const content = await read(payload.path, 256 * 1024);
    return { path: payload.path, content };
  };
  const transport = createWorkspaceConfigTransport({
    localClient,
    threadTransport,
    readLocalFile: async (path) => `local:${path}`,
    previewResource,
  });
  return { calls, transport };
}

test("a cloud thread's User layer (providers, model defaults) reads and writes through its remote app-server", async () => {
  const { calls, transport } = harness();
  assert.equal(workspaceConfigRoute("user", "cloud-1", { isRemoteThread: () => true, isKnownRemoteThread: () => true }), "remote");
  const payload = { scope: "user", threadId: "cloud-1" };
  await transport.read(payload);
  await transport.write({ ...payload, context: { threadId: "cloud-1" } });
  assert.deepEqual(calls.map((call) => [call.kind, call.threadId, call.method]), [
    ["remote", "cloud-1", "config/workspace/read"],
    ["remote", "cloud-1", "config/workspace/write"],
  ]);
});

test("a cloud thread's User-layer resource preview discovers and reads on the sandbox", async () => {
  const { calls, transport } = harness();
  const result = await transport.readResource({
    request: { scope: "user", threadId: "cloud-1" },
    context: { threadId: "cloud-1", filesystem: "local" },
    section: "skills",
    path: "/root/.morpheus/skills/one/SKILL.md",
  });
  assert.deepEqual(result, { path: "/root/.morpheus/skills/one/SKILL.md", content: "# Skill" });
  assert.deepEqual(calls.map((call) => [call.kind, call.method]), [
    ["remote", "config/workspace/read"],
    ["remote", "fs/readFile"],
  ]);
});

test("the local settings entry (no thread) and local threads keep the local app-server", async () => {
  const { calls, transport } = harness();
  await transport.read({ scope: "user", threadId: null });
  await transport.write({ scope: "user", threadId: null, context: { threadId: null } });
  await transport.read({ scope: "user", threadId: "local-1" });
  await transport.write({ scope: "user", context: { threadId: "local-1" } });
  const preview = await transport.readResource({
    request: { scope: "user", threadId: null },
    context: { threadId: null },
    section: "skills",
    path: "/home/skills/one/SKILL.md",
  });
  assert.deepEqual(preview, { path: "/home/skills/one/SKILL.md", content: "local:/home/skills/one/SKILL.md" });
  assert.deepEqual(calls.map((call) => [call.kind, call.method]), [
    ["local", "config/workspace/read"],
    ["local", "config/workspace/write"],
    ["local", "config/workspace/read"],
    ["local", "config/workspace/write"],
    ["local", "config/workspace/read"],
  ]);
  const cloudOnly = { isRemoteThread: (id) => id === "cloud-1", isKnownRemoteThread: (id) => id === "cloud-1" };
  assert.equal(workspaceConfigRoute("user", null, cloudOnly), "local");
  assert.equal(workspaceConfigRoute("user", "local-1", cloudOnly), "local");
  assert.equal(workspaceConfigRoute("thread", "local-1", cloudOnly), "local");
});

test("a connected cloud thread reads and writes through its remote app-server", async () => {
  const { calls, transport } = harness();
  await transport.read({ scope: "thread", threadId: "cloud-1" });
  await transport.write({ scope: "thread", context: { threadId: "cloud-1" } });
  assert.deepEqual(calls.map((call) => [call.kind, call.threadId, call.method]), [
    ["remote", "cloud-1", "config/workspace/read"],
    ["remote", "cloud-1", "config/workspace/write"],
  ]);
});

test("a known cloud thread with a closed connection fails instead of reading local config", async () => {
  const { calls, transport } = harness({ connected: false });
  await assert.rejects(transport.read({ scope: "thread", threadId: "cloud-1" }), (error) => {
    assert.equal(error.message, REMOTE_NOT_CONNECTED_MESSAGE);
    return true;
  });
  await assert.rejects(transport.write({ scope: "thread", context: { threadId: "cloud-1" } }), (error) => {
    assert.equal(error.message, REMOTE_NOT_CONNECTED_MESSAGE);
    assert.equal(error.workspaceRemote, true);
    return true;
  });
  await assert.rejects(transport.read({ scope: "user", threadId: "cloud-1" }), (error) => {
    assert.equal(error.message, REMOTE_NOT_CONNECTED_MESSAGE);
    return true;
  });
  await assert.rejects(transport.write({ scope: "user", context: { threadId: "cloud-1" } }), (error) => {
    assert.equal(error.message, REMOTE_NOT_CONNECTED_MESSAGE);
    assert.equal(error.workspaceRemote, true);
    return true;
  });
  await assert.rejects(transport.readResource({ request: { scope: "thread", threadId: "cloud-1" } }), /Cloud thread connection is not open/);
  await assert.rejects(transport.readResource({ request: { scope: "user", threadId: "cloud-1" } }), /Cloud thread connection is not open/);
  assert.deepEqual(calls, []);
});

test("a local thread keeps the local app-server for its project layer", async () => {
  const { calls, transport } = harness();
  await transport.read({ scope: "thread", threadId: "local-1" });
  assert.deepEqual(calls.map((call) => [call.kind, call.method]), [["local", "config/workspace/read"]]);
});

test("a sandbox app-server without config/workspace support yields a readable error", async () => {
  const error = new Error("remote app-server request failed (-32601): Method not found");
  error.rpcCode = -32601;
  error.rpcMessage = "Method not found";
  const { transport } = harness({ remoteError: error });
  await assert.rejects(transport.read({ scope: "thread", threadId: "cloud-1" }), (failure) => {
    assert.equal(failure.message, REMOTE_UNSUPPORTED_MESSAGE);
    assert.equal(failure.workspaceUnsupported, true);
    assert.equal(failure.workspaceRemote, true);
    return true;
  });
});

test("remote resource preview reads through the sandbox fs/readFile and bounds the bytes", async () => {
  const { calls, transport } = harness();
  const result = await transport.readResource({
    request: { scope: "thread", threadId: "cloud-1" },
    context: { threadId: "cloud-1", filesystem: "local" },
    section: "skills",
    path: "/skills/one/SKILL.md",
  });
  assert.deepEqual(result, { path: "/skills/one/SKILL.md", content: "# Skill" });
  assert.deepEqual(calls.map((call) => call.method), ["config/workspace/read", "fs/readFile"]);
  assert.equal(decodeRemoteResource(Buffer.from("ok").toString("base64"), 2), "ok");
  assert.throws(() => decodeRemoteResource(Buffer.from("long").toString("base64"), 2), /unavailable/);
  assert.throws(() => decodeRemoteResource(Buffer.from([65, 0, 66]).toString("base64"), 10), /unavailable/);
});

test("main.cjs routes the workspace config IPC channels through the transport", () => {
  const main = readFileSync(join(__dirname, "main.cjs"), "utf8");
  assert.match(main, /const workspaceConfigTransport = createWorkspaceConfigTransport\(/);
  assert.match(main, /ipcMain\.handle\("codex:readWorkspaceConfig", \(_event, payload\) =>\s*workspaceConfigTransport\.read\(payload\),/);
  assert.match(main, /ipcMain\.handle\("codex:readWorkspaceResource", \(_event, payload\) =>\s*workspaceConfigTransport\.readResource\(payload\),/);
  assert.match(main, /ipcMain\.handle\("codex:writeWorkspaceConfig", async \(_event, payload\) => \{\s*try \{\s*return \{ ok: true, response: await workspaceConfigTransport\.write\(payload\) \};/);
  assert.doesNotMatch(main, /appServerClient\.request\("config\/workspace\/read", payload\)/);
  assert.match(main, /error\?\.workspaceRemote/);
  assert.doesNotMatch(main, /error\?\.rpcCode !== undefined/);
});
