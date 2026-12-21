const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");

const {
  REMOTE_NOT_CONNECTED_MESSAGE,
  createTerminalTransportRouter,
  notificationSourceThreadId,
  terminalNotificationBelongsToPanel,
  terminalTransportKind,
} = require("./terminalTransport.cjs");

function fakeRouter({ remoteThreads = [], known = [], failRemote = false } = {}) {
  const calls = [];
  const remote = new Set(remoteThreads);
  const knownSet = new Set(known);
  const localClient = {
    async request(method, params) {
      calls.push({ kind: "local", method, params });
      return { kind: "local", method };
    },
  };
  const threadTransport = {
    isRemoteThread: (threadId) => remote.has(threadId),
    isKnownRemoteThread: (threadId) => knownSet.has(threadId),
    async request(threadId, method, params) {
      calls.push({ kind: "remote", threadId, method, params });
      if (failRemote) {
        throw new Error("remote app-server connection is not open");
      }
      return { kind: "remote", method };
    },
  };
  const router = createTerminalTransportRouter({
    localClient,
    threadTransport,
  });
  return { calls, router, remote, knownSet };
}

test("terminalTransportKind picks remote only for a cloud thread id", () => {
  assert.equal(terminalTransportKind("cloud-1", true), "remote");
  assert.equal(terminalTransportKind("local-1", false), "local");
  assert.equal(terminalTransportKind(null, true), "local");
  assert.equal(terminalTransportKind(undefined, true), "local");
  assert.equal(terminalTransportKind("", true), "local");
  assert.equal(terminalTransportKind("cloud-1", false), "local");
});

test("local threads and a panel with no thread keep the local stdio client", async () => {
  const { calls, router } = fakeRouter({ remoteThreads: ["cloud-1"] });
  assert.equal(router.kindFor("local-1"), "local");
  assert.equal(router.kindFor(null), "local");
  await router.request("local-1", "terminal/session/list", { threadId: "local-1" });
  await router.request(null, "command/exec", { command: ["/bin/zsh"] });
  assert.deepEqual(
    calls.map((call) => call.kind),
    ["local", "local"],
  );
});

test("cloud threads route every terminal RPC to their remote app-server", async () => {
  const { calls, router } = fakeRouter({ remoteThreads: ["cloud-1"] });
  assert.equal(router.kindFor("cloud-1"), "remote");
  for (const method of [
    "terminal/session/list",
    "terminal/session/write",
    "terminal/session/resize",
    "terminal/preferredSize/update",
    "command/exec",
  ]) {
    await router.request("cloud-1", method, { threadId: "cloud-1" });
  }
  assert.deepEqual(
    calls.map((call) => [call.kind, call.threadId, call.method]),
    [
      ["remote", "cloud-1", "terminal/session/list"],
      ["remote", "cloud-1", "terminal/session/write"],
      ["remote", "cloud-1", "terminal/session/resize"],
      ["remote", "cloud-1", "terminal/preferredSize/update"],
      ["remote", "cloud-1", "command/exec"],
    ],
  );
});

test("terminalTransportForThread exposes a transport bound to the thread", async () => {
  const { calls, router } = fakeRouter({ remoteThreads: ["cloud-1"] });
  const remote = router.transportFor("cloud-1");
  assert.equal(remote.kind, "remote");
  assert.equal(remote.threadId, "cloud-1");
  await remote.request("terminal/session/list", { threadId: "cloud-1" });
  const local = router.transportFor("local-1");
  assert.equal(local.kind, "local");
  assert.equal(local.threadId, null);
  await local.request("terminal/session/list", { threadId: "local-1" });
  assert.deepEqual(
    calls.map((call) => [call.kind, call.method]),
    [
      ["remote", "terminal/session/list"],
      ["local", "terminal/session/list"],
    ],
  );
});

test("a cloud thread whose connection is not open fails instead of using the local client", async () => {
  // Seen as cloud earlier, connection since dropped: must not silently reach
  // the local app-server.
  const { calls, router } = fakeRouter({ known: ["cloud-1"] });
  assert.equal(router.kindFor("cloud-1"), "remote");
  await assert.rejects(
    router.request("cloud-1", "terminal/session/list", { threadId: "cloud-1" }),
    (error) => error.message === REMOTE_NOT_CONNECTED_MESSAGE,
  );
  assert.deepEqual(calls, []);
});

test("terminalTransport reads known remote threads from the thread transport", async () => {
  // The thread transport owns the known-remote set; a thread remembered there
  // stays remote for the terminal panel even with no open connection.
  const { calls, router } = fakeRouter({ remoteThreads: [], known: ["cloud-2"] });
  assert.equal(router.kindFor("cloud-2"), "remote");
  await assert.rejects(
    router.request("cloud-2", "terminal/session/list", { threadId: "cloud-2" }),
    (error) => error.message === REMOTE_NOT_CONNECTED_MESSAGE,
  );
  assert.deepEqual(calls, []);
});

test("a thread transport without isKnownRemoteThread degrades to connected-only remote detection", async () => {
  const localClient = {
    async request(method) {
      return { kind: "local", method };
    },
  };
  const router = createTerminalTransportRouter({
    localClient,
    threadTransport: {
      isRemoteThread: () => false,
      async request() {
        return { kind: "remote" };
      },
    },
  });
  assert.equal(router.kindFor("cloud-1"), "local");
  assert.equal(router.kindFor(null), "local");
});

test("a remote request error propagates to the caller", async () => {
  const { router } = fakeRouter({ remoteThreads: ["cloud-1"], failRemote: true });
  await assert.rejects(
    router.request("cloud-1", "command/exec", { command: ["/bin/zsh"] }),
    /not open/,
  );
});

test("remote terminal notifications only belong to the panel showing their thread", () => {
  const remoteStarted = {
    method: "command/exec/started",
    params: { processId: "p1", generation: "g1", resumeToken: "r1" },
    threadId: "cloud-1",
    remote: true,
  };
  assert.equal(terminalNotificationBelongsToPanel("cloud-1", remoteStarted), true);
  assert.equal(terminalNotificationBelongsToPanel("local-1", remoteStarted), false);
  assert.equal(terminalNotificationBelongsToPanel("cloud-2", remoteStarted), false);
  assert.equal(terminalNotificationBelongsToPanel(null, remoteStarted), false);
  // A remote envelope without any thread attribution is never applied.
  assert.equal(
    terminalNotificationBelongsToPanel("cloud-1", {
      method: "command/exec/exited",
      params: { processId: "p1", generation: "g1" },
      remote: true,
    }),
    false,
  );
  // Local notifications keep the historical all-panel delivery.
  assert.equal(
    terminalNotificationBelongsToPanel("local-1", {
      method: "command/exec/exited",
      params: { processId: "p1", generation: "g1" },
    }),
    true,
  );
  assert.equal(terminalNotificationBelongsToPanel(null, { method: "x" }), true);
});

test("notification source thread id prefers the envelope and falls back to params", () => {
  assert.equal(
    notificationSourceThreadId({ method: "m", threadId: "cloud-1", params: {} }),
    "cloud-1",
  );
  assert.equal(
    notificationSourceThreadId({
      method: "item/commandExecution/outputDelta",
      params: { threadId: "cloud-2" },
    }),
    "cloud-2",
  );
  assert.equal(notificationSourceThreadId({ method: "m", params: {} }), null);
  assert.equal(notificationSourceThreadId(null), null);
});

test("main.cjs routes terminal RPCs by thread and never falls back for a cloud thread", () => {
  const main = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  assert.match(main, /createTerminalTransportRouter\(\{/);
  assert.match(main, /function terminalRequest\(threadId, method, params\)/);
  assert.match(main, /function terminalTransportForThread\(threadId\)/);
  // No terminal RPC may go straight to the local client any more.
  for (const method of [
    "terminal/session/list",
    "terminal/session/write",
    "terminal/session/resize",
    "terminal/preferredSize/update",
    "command/exec",
  ]) {
    assert.doesNotMatch(
      main,
      new RegExp(`appServerClient\\.request\\(\\s*\"${method.replace(/\//g, "\\/")}\"`),
      `${method} must route through terminalRequest`,
    );
  }
  assert.match(main, /terminalRequest\(panel\.threadId, "command\/exec"/);
  assert.match(main, /terminalRequest\(\s*terminalControlThreadId\(panel, tab\),\s*"terminal\/session\/write"/);
  assert.match(main, /terminalRequest\(\s*terminalControlThreadId\(panel, tab\),\s*"terminal\/session\/resize"/);
  assert.match(main, /terminalRequest\(threadId, "terminal\/preferredSize\/update"/);
  assert.match(main, /terminalRequest\(threadId, "terminal\/session\/list"/);
  // Remote notifications reach the terminal router, attributed to their thread.
  assert.match(main, /if \(isTerminalRelevantNotification\(envelope\)\) \{\s*routeTerminalNotification\(envelope\);/);
  assert.match(main, /terminalNotificationBelongsToPanel\(panel\.threadId, notification\)/);
  // A dropped cloud connection marks that thread's tabs lost and refreshes on reconnect.
  assert.match(main, /handleRemoteTerminalConnectionChange\(threadId, Boolean\(status\?\.connected\)\)/);
  assert.match(main, /handleRemoteTerminalConnectionChange\(threadId, false\)/);
  assert.match(main, /markTerminalTabsLostForThread\(panel\.state, threadId\)/);
  // The known-remote set lives on the thread transport, not in main.cjs.
  assert.doesNotMatch(main, /knownRemoteThreadIds/);
  assert.match(main, /threadTransport\.rememberRemoteThread\(/);
  assert.doesNotMatch(
    main,
    /createTerminalTransportRouter\(\{[\s\S]*?isKnownRemoteThread/,
  );
});
