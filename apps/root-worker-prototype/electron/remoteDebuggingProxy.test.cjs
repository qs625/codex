const test = require("node:test");
const assert = require("node:assert/strict");
const http = require("node:http");
const net = require("node:net");

const {
  startRemoteDebuggingProxy,
  __test: {
    buildJsonNewTargetInfo,
    createCreateTargetLifecycleCoordinator,
    encodeWebSocketFrame,
    filterBrowserBackendMessage,
    normalizeTargetAutoAttachMessage,
    parseWebSocketFrame,
    rewriteDevToolsWebSocketUrls,
    targetUrlFromJsonNewRequest,
  },
} = require("./remoteDebuggingProxy.cjs");

test("rewriteDevToolsWebSocketUrls keeps CDP clients on the proxy port", () => {
  assert.deepEqual(
    rewriteDevToolsWebSocketUrls(
      {
        webSocketDebuggerUrl: "ws://127.0.0.1:9223/devtools/browser/abc",
        nested: [
          {
            id: "blank-page",
            type: "page",
            title: "",
            url: "",
            webSocketDebuggerUrl: "ws://127.0.0.1:9223/devtools/page/blank",
          },
          {
            webSocketDebuggerUrl: "ws://127.0.0.1:9223/devtools/page/one",
          },
        ],
      },
      { address: "127.0.0.1", port: "9222", backendPort: "9223" },
    ),
    {
      webSocketDebuggerUrl: "ws://127.0.0.1:9222/devtools/browser/abc",
      nested: [
        {
          webSocketDebuggerUrl: "ws://127.0.0.1:9222/devtools/page/one",
        },
      ],
    },
  );
});

test("rewriteDevToolsWebSocketUrls matches backend host and port instead of literal address", () => {
  const rewritten = rewriteDevToolsWebSocketUrls(
    {
      webSocketDebuggerUrl: "ws://localhost:9223/devtools/browser/abc",
      nested: [
        { webSocketDebuggerUrl: "ws://127.0.0.1:9223/devtools/page/one" },
        { webSocketDebuggerUrl: "ws://[::1]:9223/devtools/page/six" },
        { webSocketDebuggerUrl: "ws://localhost:9222/devtools/page/proxy-already" },
        { webSocketDebuggerUrl: "ws://example.test:9223/devtools/page/other" },
        { webSocketDebuggerUrl: "ws://127.0.0.1:9223/devtools/page/two" },
      ],
    },
    { address: "127.0.0.1", port: "9222", backendPort: "9223" },
  );
  assert.equal(
    rewritten.webSocketDebuggerUrl,
    "ws://127.0.0.1:9222/devtools/browser/abc",
  );
  assert.deepEqual(
    rewritten.nested.map((item) => item.webSocketDebuggerUrl),
    [
      "ws://127.0.0.1:9222/devtools/page/one",
      "ws://127.0.0.1:9222/devtools/page/six",
      "ws://localhost:9222/devtools/page/proxy-already",
      "ws://example.test:9223/devtools/page/other",
      "ws://127.0.0.1:9222/devtools/page/two",
    ],
  );
});

test("remote debugging proxy filters empty Electron page targets", () => {
  assert.equal(
    filterBrowserBackendMessage(
      Buffer.from(
        JSON.stringify({
          method: "Target.attachedToTarget",
          params: {
            sessionId: "blank-session",
            targetInfo: {
              targetId: "blank-page",
              type: "page",
              title: "",
              url: "",
            },
          },
        }),
      ),
    ),
    null,
  );

  const filtered = JSON.parse(
    filterBrowserBackendMessage(
      Buffer.from(
        JSON.stringify({
          id: 7,
          result: {
            targetInfos: [
              {
                targetId: "blank-page",
                type: "page",
                title: "",
                url: "",
              },
              {
                targetId: "root-worker",
                type: "page",
                title: "Root Worker Prototype",
                url: "file:///app.asar/dist/index.html",
              },
            ],
          },
        }),
      ),
    ).toString("utf8"),
  );

  assert.deepEqual(filtered, {
    id: 7,
    result: {
      targetInfos: [
        {
          targetId: "root-worker",
          type: "page",
          title: "Root Worker Prototype",
          url: "file:///app.asar/dist/index.html",
        },
      ],
    },
  });
});

test("backend filtering preserves unchanged payload identity, including malformed and primitive JSON", () => {
  for (const text of ["{malformed", "null", "false", "0", '""', "[]", ' { "id": 2, "result": {} } ']) {
    const payload = Buffer.from(text);
    assert.equal(filterBrowserBackendMessage(payload), payload);
  }
});

test("coordinator preserves raw bytes and filters browser responses and target events", () => {
  const writes = [];
  const coordinator = createCreateTargetLifecycleCoordinator({
    clientSocket: {
      destroyed: false,
      write(buffer) {
        const parsed = parseWebSocketFrame(buffer);
        assert.ok(parsed);
        writes.push(parsed.frame.payload.toString("utf8"));
        return true;
      },
    },
    logger: quietLogger(),
  });
  try {
    const unchanged = ["{malformed", "null", "false", "0", '""', "[]", ' { "id": 2, "result": {} } '];
    for (const text of unchanged) {
      coordinator.handleBackendFrame({ opcode: 0x1, payload: Buffer.from(text) });
    }
    assert.deepEqual(writes, unchanged);

    const visible = {
      targetId: "visible",
      type: "page",
      title: "Visible",
      url: "about:blank",
    };
    const hidden = { ...visible, targetId: "hidden", title: "", url: "" };
    const response = {
      id: 3,
      result: { targetInfos: [hidden, visible], other: "retained" },
    };
    coordinator.handleBackendFrame({
      opcode: 0x1,
      payload: Buffer.from(JSON.stringify(response)),
    });
    assert.equal(writes.at(-1), JSON.stringify({
      ...response, result: { ...response.result, targetInfos: [visible] },
    }));

    for (const method of ["Target.targetCreated", "Target.targetInfoChanged", "Target.attachedToTarget"]) {
      const count = writes.length;
      coordinator.handleBackendFrame({
        opcode: 0x1,
        payload: Buffer.from(JSON.stringify({ method, params: { targetInfo: hidden } })),
      });
      assert.equal(writes.length, count);
      const text = JSON.stringify({ method, params: { targetInfo: visible } }, null, 2);
      coordinator.handleBackendFrame({ opcode: 0x1, payload: Buffer.from(text) });
      assert.equal(writes.at(-1), text);
    }
  } finally {
    coordinator.dispose();
  }
});

test("remote debugging proxy does not pause filtered auto-attached targets", () => {
  assert.deepEqual(
    normalizeTargetAutoAttachMessage({
      id: 9,
      method: "Target.setAutoAttach",
      params: {
        autoAttach: true,
        flatten: true,
        waitForDebuggerOnStart: true,
      },
    }),
    {
      id: 9,
      method: "Target.setAutoAttach",
      params: {
        autoAttach: true,
        flatten: true,
        waitForDebuggerOnStart: false,
      },
    },
  );
});

test("createTarget lifecycle waits for exact attached after nonempty target discovery", () => {
  const harness = createLifecycleHarness();
  const token = harness.coordinator.registerCreate(1);

  harness.backend({
    method: "Target.targetCreated",
    params: {
      targetInfo: {
        targetId: "target-a",
        type: "page",
        title: "Ready",
        url: "about:blank",
      },
    },
  });
  harness.coordinator.resolveCreate(token, "target-a");
  assert.deepEqual(harness.messages(), [
    {
      method: "Target.targetCreated",
      params: {
        targetInfo: {
          targetId: "target-a",
          type: "page",
          title: "Ready",
          url: "about:blank",
        },
      },
    },
  ]);

  harness.backend(emptyAttached("target-a", "session-a"));
  assert.deepEqual(harness.messages().slice(-2), [
    emptyAttached("target-a", "session-a"),
    { id: 1, result: { targetId: "target-a" } },
  ]);
});

test("createTarget lifecycle associates concurrent requests by exact target id", () => {
  const harness = createLifecycleHarness();
  const first = harness.coordinator.registerCreate(1);
  const second = harness.coordinator.registerCreate(2);
  harness.backend(emptyAttached("target-b", "session-b"));
  harness.backend(emptyAttached("target-a", "session-a"));

  harness.coordinator.resolveCreate(first, "target-a");
  harness.coordinator.resolveCreate(second, "target-b");

  assert.deepEqual(harness.messages(), [
    emptyAttached("target-a", "session-a"),
    { id: 1, result: { targetId: "target-a" } },
    emptyAttached("target-b", "session-b"),
    { id: 2, result: { targetId: "target-b" } },
  ]);
});

test("createTarget lifecycle times out unknown targets once", () => {
  const timers = createManualTimers();
  const harness = createLifecycleHarness({ timers });
  const token = harness.coordinator.registerCreate(1);

  timers.fireAll();
  harness.coordinator.resolveCreate(token, "target-late");
  harness.coordinator.rejectCreate(token, "late failure");

  assert.deepEqual(harness.messages(), [
    {
      id: 1,
      error: { code: -32000, message: "Target creation timed out" },
    },
  ]);
});

test("createTarget lifecycle errors known targets that never attach", () => {
  const timers = createManualTimers();
  const harness = createLifecycleHarness({ timers });
  const token = harness.coordinator.registerCreate(1);
  harness.coordinator.resolveCreate(token, "target-a");

  timers.fireAll();
  harness.backend(emptyAttached("target-a", "session-a"));

  assert.deepEqual(harness.messages(), [
    {
      id: 1,
      error: {
        code: -32000,
        message: "Target attachment was not observed in time",
      },
    },
  ]);
});

test("createTarget lifecycle does not trust a previously hidden attachment", () => {
  const harness = createLifecycleHarness();
  harness.backend(emptyAttached("target-a", "stale-session"));

  const token = harness.coordinator.registerCreate(1);
  harness.coordinator.resolveCreate(token, "target-a");

  assert.deepEqual(harness.messages(), []);

  harness.backend(emptyAttached("target-a", "session-a"));

  assert.deepEqual(harness.messages(), [
    emptyAttached("target-a", "session-a"),
    { id: 1, result: { targetId: "target-a" } },
  ]);
});

test("createTarget lifecycle preserves terminal evidence until an exact response", () => {
  const harness = createLifecycleHarness();
  const token = harness.coordinator.registerCreate(1);
  harness.backend({
    method: "Target.targetDestroyed",
    params: { targetId: "target-a" },
  });

  harness.coordinator.resolveCreate(token, "target-a");

  assert.deepEqual(harness.messages(), [
    {
      method: "Target.targetDestroyed",
      params: { targetId: "target-a" },
    },
    {
      id: 1,
      error: {
        code: -32000,
        message: "Target target-a closed before attachment",
      },
    },
  ]);
});

test("createTarget lifecycle enforces pending capacity before target creation", () => {
  const harness = createLifecycleHarness({
    limits: {
      maxPending: 1,
      maxCandidates: 2,
      maxFramesPerTarget: 3,
      maxObservations: 2,
      maxTombstones: 2,
    },
  });
  assert.ok(harness.coordinator.registerCreate(1));
  assert.equal(harness.coordinator.registerCreate(2), null);
  assert.deepEqual(harness.messages(), [
    {
      id: 2,
      error: {
        code: -32000,
        message: "Too many pending Target.createTarget requests",
      },
    },
  ]);
});

test("createTarget lifecycle keeps unrelated empty targets hidden without pending creates", () => {
  const harness = createLifecycleHarness();
  harness.backend(emptyCreated("ordinary"));
  harness.backend(emptyAttached("ordinary", "ordinary-session"));
  harness.backend({
    method: "Target.targetInfoChanged",
    params: {
      targetInfo: {
        targetId: "ordinary",
        type: "page",
        title: "Ordinary",
        url: "about:blank",
      },
    },
  });

  assert.deepEqual(harness.messages(), [
    {
      method: "Target.targetInfoChanged",
      params: {
        targetInfo: {
          targetId: "ordinary",
          type: "page",
          title: "Ordinary",
          url: "about:blank",
        },
      },
    },
  ]);
});

test("createTarget lifecycle releases an unmatched ordinary target after exact association", () => {
  const harness = createLifecycleHarness();
  const token = harness.coordinator.registerCreate(1);
  harness.backend(emptyCreated("ordinary"));
  harness.backend({
    method: "Target.targetInfoChanged",
    params: {
      targetInfo: {
        targetId: "ordinary",
        type: "page",
        title: "Ordinary",
        url: "about:blank",
      },
    },
  });
  harness.backend(emptyAttached("target-a", "session-a"));

  harness.coordinator.resolveCreate(token, "target-a");

  assert.deepEqual(harness.messages(), [
    emptyAttached("target-a", "session-a"),
    {
      method: "Target.targetInfoChanged",
      params: {
        targetInfo: {
          targetId: "ordinary",
          type: "page",
          title: "Ordinary",
          url: "about:blank",
        },
      },
    },
    { id: 1, result: { targetId: "target-a" } },
  ]);
});

test("createTarget lifecycle recovers tombstone capacity without stale tokens", () => {
  const limits = {
    maxPending: 2,
    maxCandidates: 2,
    maxFramesPerTarget: 3,
    maxObservations: 2,
    maxTombstones: 1,
  };
  const harness = createLifecycleHarness({ limits });
  harness.coordinator.registerCreate(1);
  harness.coordinator.registerCreate(2);
  harness.backend({
    method: "Target.targetDestroyed",
    params: { targetId: "target-a" },
  });
  harness.backend({
    method: "Target.targetDestroyed",
    params: { targetId: "target-b" },
  });

  const next = harness.coordinator.registerCreate(3);
  harness.backend({
    method: "Target.targetDestroyed",
    params: { targetId: "target-c" },
  });
  harness.coordinator.resolveCreate(next, "target-c");

  assert.deepEqual(
    harness.messages().filter((message) => message.id === 3),
    [
      {
        id: 3,
        error: {
          code: -32000,
          message: "Target target-c closed before attachment",
        },
      },
    ],
  );
});

test("createTarget lifecycle does not create an orphan candidate after capacity failure", () => {
  const harness = createLifecycleHarness({
    limits: {
      maxPending: 1,
      maxCandidates: 1,
      maxFramesPerTarget: 3,
      maxObservations: 3,
      maxTombstones: 1,
    },
  });
  harness.coordinator.registerCreate(1);
  harness.backend(emptyCreated("target-a"));
  harness.backend(emptyCreated("target-b"));
  harness.backend({
    method: "Target.targetInfoChanged",
    params: {
      targetInfo: {
        targetId: "target-b",
        type: "page",
        title: "Visible",
        url: "about:blank",
      },
    },
  });

  assert.deepEqual(harness.messages(), [
    {
      id: 1,
      error: {
        code: -32000,
        message: "Target lifecycle buffer capacity exceeded",
      },
    },
    {
      method: "Target.targetInfoChanged",
      params: {
        targetInfo: {
          targetId: "target-b",
          type: "page",
          title: "Visible",
          url: "about:blank",
        },
      },
    },
  ]);
});

test("createTarget lifecycle errors an associated target on terminal", () => {
  const harness = createLifecycleHarness();
  const token = harness.coordinator.registerCreate(1);
  harness.coordinator.resolveCreate(token, "target-a");
  harness.backend({
    method: "Target.targetDestroyed",
    params: { targetId: "target-a" },
  });

  assert.deepEqual(harness.messages(), [
    {
      id: 1,
      error: {
        code: -32000,
        message: "Target target-a closed before attachment",
      },
    },
    {
      method: "Target.targetDestroyed",
      params: { targetId: "target-a" },
    },
  ]);
});

test("createTarget lifecycle removes destroyed target session mappings", () => {
  const harness = createLifecycleHarness();
  const first = harness.coordinator.registerCreate(1);
  harness.backend(emptyAttached("target-a", "reused-session"));
  harness.backend({
    method: "Target.targetDestroyed",
    params: { targetId: "target-a" },
  });
  harness.coordinator.resolveCreate(first, "target-a");

  const second = harness.coordinator.registerCreate(2);
  harness.coordinator.resolveCreate(second, "target-a");
  harness.backend({
    method: "Target.detachedFromTarget",
    params: { sessionId: "reused-session" },
  });

  assert.equal(
    harness.messages().some((message) => message.id === 2),
    false,
  );
  assert.deepEqual(harness.messages().at(-1), {
    method: "Target.detachedFromTarget",
    params: { sessionId: "reused-session" },
  });
});

test("createTarget lifecycle treats detached sessions as terminal before response", () => {
  const harness = createLifecycleHarness();
  const token = harness.coordinator.registerCreate(1);
  harness.backend(emptyAttached("target-a", "session-a"));
  harness.backend({
    method: "Target.detachedFromTarget",
    params: { sessionId: "session-a" },
  });
  harness.coordinator.resolveCreate(token, "target-a");

  assert.deepEqual(harness.messages(), [
    {
      method: "Target.detachedFromTarget",
      params: { sessionId: "session-a" },
    },
    {
      id: 1,
      error: {
        code: -32000,
        message: "Target target-a closed before attachment",
      },
    },
  ]);
});

test("createTarget lifecycle dispose cancels timers and late completions", () => {
  const timers = createManualTimers();
  const harness = createLifecycleHarness({ timers });
  const token = harness.coordinator.registerCreate(1);
  assert.equal(timers.size(), 1);

  harness.coordinator.dispose();
  timers.fireAll();
  harness.coordinator.resolveCreate(token, "target-a");
  harness.coordinator.rejectCreate(token, "late failure");

  assert.equal(timers.size(), 0);
  assert.deepEqual(harness.messages(), []);
});

test("createTarget lifecycle keeps only the latest infoChanged at its arrival position", () => {
  const harness = createLifecycleHarness();
  const token = harness.coordinator.registerCreate(1);
  harness.backend(emptyCreated("target-a"));
  harness.backend(emptyInfoChanged("target-a", ""));
  harness.backend(emptyCreated("target-a"));
  harness.backend(emptyInfoChanged("target-a", "about:blank"));
  harness.backend(emptyAttached("target-a", "session-a"));
  harness.coordinator.resolveCreate(token, "target-a");

  assert.deepEqual(harness.messages(), [
    emptyCreated("target-a"),
    emptyCreated("target-a"),
    emptyInfoChanged("target-a", "about:blank"),
    emptyAttached("target-a", "session-a"),
    { id: 1, result: { targetId: "target-a" } },
  ]);
});

test("remote debugging proxy rewrites /json/version WebSocket URLs", async (t) => {
  let backendPort = null;
  const backend = await startFakeBackend({
    requestHandler(_request, response) {
      response.writeHead(200, { "content-type": "application/json" });
      response.end(
        JSON.stringify({
          Browser: "Root Worker Runtime",
          webSocketDebuggerUrl:
            `ws://127.0.0.1:${backendPort}/devtools/browser/backend`,
        }),
      );
    },
  });
  backendPort = backend.port;
  t.after(() => backend.close());

  const proxyPort = await getFreePort();
  const proxy = startRemoteDebuggingProxy({
    address: "127.0.0.1",
    port: String(proxyPort),
    backendPort: String(backend.port),
    createTarget: async () => ({ targetId: "unused" }),
    logger: quietLogger(),
  });
  t.after(() => proxy.close());
  await waitForListening(proxy.server);

  const response = await fetchJson(`http://127.0.0.1:${proxyPort}/json/version`);

  assert.equal(
    response.webSocketDebuggerUrl,
    `ws://127.0.0.1:${proxyPort}/devtools/browser/backend`,
  );
});

test("remote debugging proxy maps /json/new to Browser panel creation", async (t) => {
  const backendRequests = [];
  const backend = await startFakeBackend({
    requestHandler(request, response) {
      backendRequests.push(request.url);
      response.writeHead(500, { "content-type": "text/plain" });
      response.end("backend should not create pages");
    },
  });
  t.after(() => backend.close());

  const proxyPort = await getFreePort();
  const createdTargets = [];
  const proxy = startRemoteDebuggingProxy({
    address: "127.0.0.1",
    port: String(proxyPort),
    backendPort: String(backend.port),
    createTarget: async (url) => {
      createdTargets.push(url);
      return {
        targetId: "browser-panel-target-1",
        url: "https://example.org/",
      };
    },
    logger: quietLogger(),
  });
  t.after(() => proxy.close());
  await waitForListening(proxy.server);

  const response = await fetchJson(
    `http://127.0.0.1:${proxyPort}/json/new?https%3A%2F%2Fexample.org%2F`,
    { method: "PUT" },
  );

  assert.deepEqual(createdTargets, ["https://example.org/"]);
  assert.deepEqual(backendRequests, []);
  assert.deepEqual(response, {
    description: "",
    devtoolsFrontendUrl:
      `/devtools/inspector.html?ws=127.0.0.1:${proxyPort}/devtools/page/browser-panel-target-1`,
    id: "browser-panel-target-1",
    title: "",
    type: "page",
    url: "https://example.org/",
    webSocketDebuggerUrl:
      `ws://127.0.0.1:${proxyPort}/devtools/page/browser-panel-target-1`,
  });
});

test("remote debugging proxy returns /json/new failures without falling through", async (t) => {
  const backendRequests = [];
  const backend = await startFakeBackend({
    requestHandler(request, response) {
      backendRequests.push(request.url);
      response.writeHead(200, { "content-type": "text/plain" });
      response.end("backend response");
    },
  });
  t.after(() => backend.close());

  const proxyPort = await getFreePort();
  const proxy = startRemoteDebuggingProxy({
    address: "127.0.0.1",
    port: String(proxyPort),
    backendPort: String(backend.port),
    createTarget: async () => {
      throw new Error("Only http and https URLs can open here.");
    },
    logger: quietLogger(),
  });
  t.after(() => proxy.close());
  await waitForListening(proxy.server);

  const response = await fetchText(
    `http://127.0.0.1:${proxyPort}/json/new?javascript%3Aalert(1)`,
    { method: "PUT" },
  );

  assert.equal(response.statusCode, 500);
  assert.match(response.body, /Only http and https/);
  assert.deepEqual(backendRequests, []);
});

test("remote debugging proxy parses and builds /json/new targets", () => {
  assert.equal(
    targetUrlFromJsonNewRequest("/json/new?https%3A%2F%2Fexample.org%2F"),
    "https://example.org/",
  );
  assert.equal(
    targetUrlFromJsonNewRequest("/json/new?url=https%3A%2F%2Fexample.org%2F"),
    "https://example.org/",
  );
  assert.equal(targetUrlFromJsonNewRequest("/json/new?url="), "about:blank");
  assert.equal(
    targetUrlFromJsonNewRequest("/json/new?url=about%3Ablank&x=1"),
    "about:blank",
  );
  assert.equal(targetUrlFromJsonNewRequest("/json/new"), "about:blank");
  assert.deepEqual(
    buildJsonNewTargetInfo({
      address: "127.0.0.1",
      port: "9222",
      targetId: "target-1",
      url: "about:blank",
    }),
    {
      description: "",
      devtoolsFrontendUrl:
        "/devtools/inspector.html?ws=127.0.0.1:9222/devtools/page/target-1",
      id: "target-1",
      title: "",
      type: "page",
      url: "about:blank",
      webSocketDebuggerUrl: "ws://127.0.0.1:9222/devtools/page/target-1",
    },
  );
});

test("remote debugging proxy exposes real lifecycle and attaches before createTarget success", async (t) => {
  const backendMessages = [];
  let backendSocket = null;
  const backend = await startFakeBackend({
    upgradeHandler(_request, socket) {
      backendSocket = socket;
      socket.write(
        "HTTP/1.1 101 Switching Protocols\r\n" +
          "Upgrade: websocket\r\n" +
          "Connection: Upgrade\r\n" +
          "\r\n",
      );
      let buffer = Buffer.alloc(0);
      socket.on("data", (chunk) => {
        buffer = Buffer.concat([buffer, chunk]);
        const parsed = parseWebSocketFrame(buffer);
        if (!parsed) {
          return;
        }
        buffer = buffer.subarray(parsed.frameLength);
        backendMessages.push(JSON.parse(parsed.frame.payload.toString("utf8")));
      });
    },
  });
  t.after(() => backend.close());

  const proxyPort = await getFreePort();
  const createdTargets = [];
  const proxy = startRemoteDebuggingProxy({
    address: "127.0.0.1",
    port: String(proxyPort),
    backendPort: String(backend.port),
    createTarget: async (url) => {
      createdTargets.push(url);
      const lifecycleFrames = [
        {
          method: "Target.targetCreated",
          params: {
            targetInfo: {
              targetId: "browser-panel-target-1",
              type: "page",
              title: "",
              url: "",
            },
          },
        },
        {
          method: "Target.attachedToTarget",
          params: {
            sessionId: "session-1",
            targetInfo: {
              targetId: "browser-panel-target-1",
              type: "page",
              title: "",
              url: "",
            },
          },
        },
        {
          method: "Target.targetInfoChanged",
          params: {
            targetInfo: {
              targetId: "browser-panel-target-1",
              type: "page",
              title: "",
              url: "about:blank",
            },
          },
        },
      ].map((message) =>
        encodeWebSocketFrame(
          Buffer.from(JSON.stringify(message)),
          0x1,
          false,
        ),
      );
      backendSocket.write(Buffer.concat(lifecycleFrames));
      return { targetId: "browser-panel-target-1" };
    },
    logger: quietLogger(),
  });
  t.after(() => proxy.close());
  await waitForListening(proxy.server);

  const socket = await connectWebSocket(proxyPort, "/devtools/browser/root");
  t.after(() => socket.destroy());

  const messages = readWebSocketMessages(socket, 4);
  socket.write(
    encodeWebSocketFrame(
      Buffer.from(
        JSON.stringify({
          id: 1,
          method: "Target.createTarget",
          params: { url: "about:blank" },
        }),
      ),
      0x1,
      true,
    ),
  );

  const [firstMessage, secondMessage, thirdMessage, fourthMessage] =
    await messages;
  assert.deepEqual(JSON.parse(firstMessage), {
    method: "Target.targetCreated",
    params: {
      targetInfo: {
        targetId: "browser-panel-target-1",
        type: "page",
        title: "",
        url: "",
      },
    },
  });
  assert.deepEqual(JSON.parse(secondMessage), {
    method: "Target.attachedToTarget",
    params: {
      sessionId: "session-1",
      targetInfo: {
        targetId: "browser-panel-target-1",
        type: "page",
        title: "",
        url: "",
      },
    },
  });
  const third = JSON.parse(thirdMessage);
  const fourth = JSON.parse(fourthMessage);
  const infoChanged = [third, fourth].find(
    (message) => message.method === "Target.targetInfoChanged",
  );
  const success = [third, fourth].find((message) => message.id === 1);
  assert.deepEqual(infoChanged, {
    method: "Target.targetInfoChanged",
    params: {
      targetInfo: {
        targetId: "browser-panel-target-1",
        type: "page",
        title: "",
        url: "about:blank",
      },
    },
  });
  assert.deepEqual(success, {
    id: 1,
    result: { targetId: "browser-panel-target-1" },
  });
  assert.deepEqual(createdTargets, ["about:blank"]);
  assert.deepEqual(backendMessages, []);
});

test("remote debugging proxy waits for a late exact attachment before createTarget success", async (t) => {
  let backendSocket = null;
  const backend = await startFakeBackend({
    upgradeHandler(_request, socket) {
      backendSocket = socket;
      socket.write(
        "HTTP/1.1 101 Switching Protocols\r\n" +
          "Upgrade: websocket\r\n" +
          "Connection: Upgrade\r\n" +
          "\r\n",
      );
    },
  });
  t.after(() => backend.close());

  const proxyPort = await getFreePort();
  const proxy = startRemoteDebuggingProxy({
    address: "127.0.0.1",
    port: String(proxyPort),
    backendPort: String(backend.port),
    createTarget: async () => ({ targetId: "browser-panel-target-1" }),
    logger: quietLogger(),
  });
  t.after(() => proxy.close());
  await waitForListening(proxy.server);

  const socket = await connectWebSocket(proxyPort, "/devtools/browser/root");
  t.after(() => socket.destroy());

  const responseMessages = readWebSocketMessages(socket, 2);
  socket.write(
    encodeWebSocketFrame(
      Buffer.from(
        JSON.stringify({
          id: 1,
          method: "Target.createTarget",
          params: { url: "about:blank" },
        }),
      ),
      0x1,
      true,
    ),
  );

  await new Promise((resolve) => setImmediate(resolve));
  backendSocket.write(
    encodeWebSocketFrame(
      Buffer.from(
        JSON.stringify({
          method: "Target.attachedToTarget",
          params: {
            sessionId: "session-late",
            targetInfo: {
              targetId: "browser-panel-target-1",
              type: "page",
              title: "",
              url: "",
            },
          },
        }),
      ),
      0x1,
      false,
    ),
  );

  const [attachedMessage, successMessage] = await responseMessages;
  assert.equal(
    JSON.parse(attachedMessage).method,
    "Target.attachedToTarget",
  );
  assert.deepEqual(JSON.parse(successMessage), {
    id: 1,
    result: { targetId: "browser-panel-target-1" },
  });
});

test("remote debugging proxy forwards page initialization messages after createTarget", async (t) => {
  let backendSocket = null;
  const backendMessages = [];
  const backend = await startFakeBackend({
    upgradeHandler(_request, socket) {
      backendSocket = socket;
      socket.write(
        "HTTP/1.1 101 Switching Protocols\r\n" +
          "Upgrade: websocket\r\n" +
          "Connection: Upgrade\r\n" +
          "\r\n",
      );
      let buffer = Buffer.alloc(0);
      socket.on("data", (chunk) => {
        buffer = Buffer.concat([buffer, chunk]);
        while (true) {
          const parsed = parseWebSocketFrame(buffer);
          if (!parsed) {
            return;
          }
          buffer = buffer.subarray(parsed.frameLength);
          const message = JSON.parse(parsed.frame.payload.toString("utf8"));
          backendMessages.push(message);
          if (message.method === "Page.enable") {
            socket.write(
              encodeWebSocketFrame(
                Buffer.from(JSON.stringify({ id: message.id, result: {}, sessionId: message.sessionId })),
                0x1,
                false,
              ),
            );
          } else if (message.method === "Page.getFrameTree") {
            socket.write(
              encodeWebSocketFrame(
                Buffer.from(
                  JSON.stringify({
                    id: message.id,
                    result: {
                      frameTree: {
                        frame: {
                          id: "frame-1",
                          loaderId: "loader-1",
                          url: "about:blank",
                          mimeType: "text/html",
                          securityOrigin: "://",
                        },
                      },
                    },
                    sessionId: message.sessionId,
                  }),
                ),
                0x1,
                false,
              ),
            );
          }
        }
      });
    },
  });
  t.after(() => backend.close());

  const proxyPort = await getFreePort();
  const proxy = startRemoteDebuggingProxy({
    address: "127.0.0.1",
    port: String(proxyPort),
    backendPort: String(backend.port),
    createTarget: async () => {
      setImmediate(() => {
        backendSocket.write(
          encodeWebSocketFrame(
            Buffer.from(
              JSON.stringify({
                method: "Target.attachedToTarget",
                params: {
                  sessionId: "session-1",
                  targetInfo: {
                    targetId: "browser-panel-target-1",
                    type: "page",
                    url: "about:blank",
                  },
                },
              }),
            ),
            0x1,
            false,
          ),
        );
      });
      return { targetId: "browser-panel-target-1" };
    },
    logger: quietLogger(),
  });
  t.after(() => proxy.close());
  await waitForListening(proxy.server);

  const socket = await connectWebSocket(proxyPort, "/devtools/browser/root");
  t.after(() => socket.destroy());

  const createMessages = readWebSocketMessages(socket, 2);
  socket.write(
    encodeWebSocketFrame(
      Buffer.from(
        JSON.stringify({
          id: 1,
          method: "Target.createTarget",
          params: { url: "about:blank" },
        }),
      ),
      0x1,
      true,
    ),
  );
  await createMessages;

  const pageEnable = readWebSocketMessage(socket);
  socket.write(
    encodeWebSocketFrame(
      Buffer.from(
        JSON.stringify({
          id: 2,
          method: "Page.enable",
          params: {},
          sessionId: "session-1",
        }),
      ),
      0x1,
      true,
    ),
  );
  assert.deepEqual(JSON.parse(await pageEnable), {
    id: 2,
    result: {},
    sessionId: "session-1",
  });

  const frameTree = readWebSocketMessage(socket);
  socket.write(
    encodeWebSocketFrame(
      Buffer.from(
        JSON.stringify({
          id: 3,
          method: "Page.getFrameTree",
          params: {},
          sessionId: "session-1",
        }),
      ),
      0x1,
      true,
    ),
  );
  assert.deepEqual(JSON.parse(await frameTree), {
    id: 3,
    result: {
      frameTree: {
        frame: {
          id: "frame-1",
          loaderId: "loader-1",
          url: "about:blank",
          mimeType: "text/html",
          securityOrigin: "://",
        },
      },
    },
    sessionId: "session-1",
  });
  assert.deepEqual(
    backendMessages.map((message) => [message.method, message.sessionId]),
    [
      ["Page.enable", "session-1"],
      ["Page.getFrameTree", "session-1"],
    ],
  );
});

test("remote debugging proxy strips unsupported websocket extensions", async (t) => {
  let backendUpgradeHeaders = null;
  const backend = await startFakeBackend({
    upgradeHandler(request, socket) {
      backendUpgradeHeaders = request.headers;
      socket.write(
        "HTTP/1.1 101 Switching Protocols\r\n" +
          "Upgrade: websocket\r\n" +
          "Connection: Upgrade\r\n" +
          "Sec-WebSocket-Extensions: permessage-deflate\r\n" +
          "\r\n",
      );
    },
  });
  t.after(() => backend.close());

  const proxyPort = await getFreePort();
  const proxy = startRemoteDebuggingProxy({
    address: "127.0.0.1",
    port: String(proxyPort),
    backendPort: String(backend.port),
    createTarget: async () => ({ targetId: "unused" }),
    logger: quietLogger(),
  });
  t.after(() => proxy.close());
  await waitForListening(proxy.server);

  const { socket, handshake } = await connectWebSocket(
    proxyPort,
    "/devtools/page/page-target",
    {
      extensions: "permessage-deflate; client_max_window_bits",
      includeHandshake: true,
    },
  );
  t.after(() => socket.destroy());

  assert.equal(backendUpgradeHeaders["sec-websocket-extensions"], undefined);
  assert.doesNotMatch(handshake, /Sec-WebSocket-Extensions/i);
});

test("remote debugging proxy transparently forwards page target websocket messages", async (t) => {
  const backend = await startFakeBackend({
    upgradeHandler(_request, socket) {
      socket.write(
        "HTTP/1.1 101 Switching Protocols\r\n" +
          "Upgrade: websocket\r\n" +
          "Connection: Upgrade\r\n" +
          "\r\n",
      );
      let buffer = Buffer.alloc(0);
      socket.on("data", (chunk) => {
        buffer = Buffer.concat([buffer, chunk]);
        const parsed = parseWebSocketFrame(buffer);
        if (!parsed) {
          return;
        }
        buffer = buffer.subarray(parsed.frameLength);
        const message = JSON.parse(parsed.frame.payload.toString("utf8"));
        socket.write(
          encodeWebSocketFrame(
            Buffer.from(
              JSON.stringify({
                id: message.id,
                result: { echoedMethod: message.method },
              }),
            ),
            0x1,
            false,
          ),
        );
      });
    },
  });
  t.after(() => backend.close());

  const proxyPort = await getFreePort();
  const proxy = startRemoteDebuggingProxy({
    address: "127.0.0.1",
    port: String(proxyPort),
    backendPort: String(backend.port),
    createTarget: async () => {
      throw new Error("page websocket must not create Browser panel tabs");
    },
    logger: quietLogger(),
  });
  t.after(() => proxy.close());
  await waitForListening(proxy.server);

  const socket = await connectWebSocket(proxyPort, "/devtools/page/page-target");
  t.after(() => socket.destroy());

  const responseMessage = readWebSocketMessage(socket);
  socket.write(
    encodeWebSocketFrame(
      Buffer.from(
        JSON.stringify({
          id: 41,
          method: "Runtime.evaluate",
          params: { expression: "document.title" },
        }),
      ),
      0x1,
      true,
    ),
  );

  assert.deepEqual(JSON.parse(await responseMessage), {
    id: 41,
    result: { echoedMethod: "Runtime.evaluate" },
  });
});

test("remote debugging proxy rejects unsafe Target.createTarget URLs", async (t) => {
  const backend = await startFakeBackend({
    upgradeHandler(_request, socket) {
      socket.write(
        "HTTP/1.1 101 Switching Protocols\r\n" +
          "Upgrade: websocket\r\n" +
          "Connection: Upgrade\r\n" +
          "\r\n",
      );
    },
  });
  t.after(() => backend.close());

  const proxyPort = await getFreePort();
  const proxy = startRemoteDebuggingProxy({
    address: "127.0.0.1",
    port: String(proxyPort),
    backendPort: String(backend.port),
    createTarget: async () => {
      throw new Error("Only http and https URLs can open here.");
    },
    logger: quietLogger(),
  });
  t.after(() => proxy.close());
  await waitForListening(proxy.server);

  const socket = await connectWebSocket(proxyPort, "/devtools/browser/root");
  t.after(() => socket.destroy());

  const errorMessage = readWebSocketMessage(socket);
  socket.write(
    encodeWebSocketFrame(
      Buffer.from(
        JSON.stringify({
          id: 7,
          method: "Target.createTarget",
          params: { url: "javascript:alert(1)" },
        }),
      ),
      0x1,
      true,
    ),
  );

  const response = JSON.parse(await errorMessage);
  assert.equal(response.id, 7);
  assert.equal(response.error.code, -32000);
  assert.match(response.error.message, /Only http and https/);
});

test("remote debugging proxy closes the connection on an oversized 64-bit WebSocket frame without crashing", async (t) => {
  const uncaught = [];
  const onUncaught = (error) => uncaught.push(error);
  process.on("uncaughtException", onUncaught);
  t.after(() => process.removeListener("uncaughtException", onUncaught));

  const backend = await startFakeBackend({
    upgradeHandler(_request, socket) {
      socket.write(
        "HTTP/1.1 101 Switching Protocols\r\n" +
          "Upgrade: websocket\r\n" +
          "Connection: Upgrade\r\n" +
          "\r\n",
      );
    },
  });
  t.after(() => backend.close());

  const proxyPort = await getFreePort();
  const proxy = startRemoteDebuggingProxy({
    address: "127.0.0.1",
    port: String(proxyPort),
    backendPort: String(backend.port),
    createTarget: async () => ({ targetId: "unused" }),
    logger: quietLogger(),
  });
  t.after(() => proxy.close());
  await waitForListening(proxy.server);

  const socket = await connectWebSocket(proxyPort, "/devtools/page/page-target");
  const closed = new Promise((resolve) => socket.once("close", resolve));
  socket.on("error", () => {});
  // FIN + text opcode, masked, 64-bit length with high word 0xffffffff.
  socket.write(Buffer.from([
    0x81, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
  ]));
  await closed;
  assert.deepEqual(uncaught, []);
  socket.destroy();

  // The proxy must still accept new connections after rejecting the frame.
  const next = await connectWebSocket(proxyPort, "/devtools/page/page-target");
  t.after(() => next.destroy());
  assert.equal(next.destroyed, false);
});

test("remote debugging proxy preserves FIN on fragmented WebSocket frames", async (t) => {
  const backendFrames = [];
  const backend = await startFakeBackend({
    upgradeHandler(_request, socket) {
      socket.write(
        "HTTP/1.1 101 Switching Protocols\r\n" +
          "Upgrade: websocket\r\n" +
          "Connection: Upgrade\r\n" +
          "\r\n",
      );
      let buffer = Buffer.alloc(0);
      socket.on("data", (chunk) => {
        buffer = Buffer.concat([buffer, chunk]);
        for (;;) {
          const parsed = parseWebSocketFrame(buffer);
          if (!parsed) {
            return;
          }
          buffer = buffer.subarray(parsed.frameLength);
          backendFrames.push(parsed.frame);
        }
      });
    },
  });
  t.after(() => backend.close());

  const proxyPort = await getFreePort();
  const proxy = startRemoteDebuggingProxy({
    address: "127.0.0.1",
    port: String(proxyPort),
    backendPort: String(backend.port),
    createTarget: async () => ({ targetId: "unused" }),
    logger: quietLogger(),
  });
  t.after(() => proxy.close());
  await waitForListening(proxy.server);

  const socket = await connectWebSocket(proxyPort, "/devtools/page/page-target");
  t.after(() => socket.destroy());
  socket.write(encodeWebSocketFrame(Buffer.from("he"), 0x1, true, false));
  socket.write(encodeWebSocketFrame(Buffer.from("llo"), 0x0, true, true));

  const deadline = Date.now() + 2000;
  while (backendFrames.length < 2 && Date.now() < deadline) {
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
  assert.equal(backendFrames.length, 2);
  assert.equal(backendFrames[0].fin, false);
  assert.equal(backendFrames[0].opcode, 0x1);
  assert.equal(backendFrames[1].fin, true);
  assert.equal(backendFrames[1].opcode, 0x0);
  assert.equal(
    backendFrames[0].payload.toString("utf8") +
      backendFrames[1].payload.toString("utf8"),
    "hello",
  );
});

test("remote debugging proxy ends the client response when the backend aborts mid-body", async (t) => {
  const backend = await startFakeBackend({
    requestHandler(_request, response) {
      response.writeHead(200, { "content-type": "application/json" });
      response.write('{"a":');
      setTimeout(() => response.destroy(new Error("backend boom")), 20);
    },
  });
  t.after(() => backend.close());

  const proxyPort = await getFreePort();
  const proxy = startRemoteDebuggingProxy({
    address: "127.0.0.1",
    port: String(proxyPort),
    backendPort: String(backend.port),
    createTarget: async () => ({ targetId: "unused" }),
    logger: quietLogger(),
  });
  t.after(() => proxy.close());
  await waitForListening(proxy.server);

  const result = await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("client hung on aborted backend")), 2000);
    const request = http.request(
      `http://127.0.0.1:${proxyPort}/json/list`,
      (response) => {
        response.resume();
        response.on("end", () => {
          clearTimeout(timer);
          resolve({ statusCode: response.statusCode });
        });
        response.on("error", () => {
          clearTimeout(timer);
          resolve({ statusCode: response.statusCode });
        });
      },
    );
    request.on("error", (error) => {
      clearTimeout(timer);
      resolve({ error: error.message });
    });
    request.end();
  });
  assert.ok(
    result.statusCode === 502 || typeof result.error === "string",
    `expected 502 or client error, got ${JSON.stringify(result)}`,
  );
});

test("remote debugging proxy drops oversized backend WebSocket handshakes and handshake timeouts", async (t) => {
  let connections = 0;
  const backend = await startFakeBackend({
    upgradeHandler(_request, socket) {
      connections++;
      if (connections === 1) {
        // Never complete the handshake; exceed the 64KB cap with junk.
        socket.write(Buffer.alloc(70 * 1024, 0x41));
        return;
      }
      if (connections === 2) {
        // Never complete the handshake and never send data: rely on timeout.
        return;
      }
      socket.write(
        "HTTP/1.1 101 Switching Protocols\r\n" +
          "Upgrade: websocket\r\n" +
          "Connection: Upgrade\r\n" +
          "\r\n",
      );
    },
  });
  t.after(() => backend.close());

  const proxyPort = await getFreePort();
  const proxy = startRemoteDebuggingProxy({
    address: "127.0.0.1",
    port: String(proxyPort),
    backendPort: String(backend.port),
    createTarget: async () => ({ targetId: "unused" }),
    logger: quietLogger(),
    handshakeTimeoutMs: 100,
  });
  t.after(() => proxy.close());
  await waitForListening(proxy.server);

  const oversized = await connectRawSocket(proxyPort, "/devtools/page/page-target");
  await waitForClose(oversized, 2000);
  oversized.destroy();

  const stalled = await connectRawSocket(proxyPort, "/devtools/page/page-target");
  await waitForClose(stalled, 2000);
  stalled.destroy();

  // A healthy backend still works after the rejected upgrades.
  const healthy = await connectWebSocket(proxyPort, "/devtools/page/page-target");
  t.after(() => healthy.destroy());
  assert.equal(healthy.destroyed, false);
});

test("remote debugging proxy skips the /json/new response when the client disconnects first", async (t) => {
  const backend = await startFakeBackend({});
  t.after(() => backend.close());
  let releaseCreate;
  let createCalls = 0;
  const warnings = [];
  const proxyPort = await getFreePort();
  const proxy = startRemoteDebuggingProxy({
    address: "127.0.0.1",
    port: String(proxyPort),
    backendPort: String(backend.port),
    createTarget: () => {
      createCalls++;
      if (createCalls > 1) {
        return Promise.resolve({ targetId: "fresh-target", url: "about:blank" });
      }
      return new Promise((resolve) => {
        releaseCreate = () => resolve({ targetId: "late-target", url: "about:blank" });
      });
    },
    logger: {
      error() {},
      warn: (...args) => warnings.push(args.map(String).join(" ")),
    },
  });
  t.after(() => proxy.close());
  await waitForListening(proxy.server);

  const request = http.request(
    `http://127.0.0.1:${proxyPort}/json/new?about:blank`,
    { method: "PUT" },
  );
  request.on("error", () => {});
  request.end();
  // The request must reach the proxy handler before the client disconnects;
  // a fixed sleep loses that race under CI load.
  await waitFor(() => createCalls === 1, 2000, "/json/new never reached createTarget");
  const clientClosed = new Promise((resolve) => request.once("close", resolve));
  request.destroy();
  // Wait until the proxy's server has observed the disconnect (the connection
  // is gone) before the target resolves; otherwise the proxy may still write a
  // response to a half-closed socket and the skip branch is never exercised.
  await clientClosed;
  await waitForNoConnections(proxy.server, 2000);
  assert.equal(createCalls, 1);
  releaseCreate();
  // The late target resolves after the disconnect: the proxy must take the
  // skip-response branch instead of writing to the dead client.
  await waitFor(
    () => warnings.some((line) => line.includes("client disconnected before target response")),
    2000,
    "proxy did not log the skipped /json/new response",
  );
  // Proxy remains healthy and can still serve a fresh /json/new.
  const fresh = await fetchJson(
    `http://127.0.0.1:${proxyPort}/json/new?about:blank`,
    { method: "PUT" },
  );
  assert.equal(fresh.id, "fresh-target");
});

test("remote debugging proxy propagates client disconnect to the backend HTTP request", async (t) => {
  let backendClosed;
  const backendClosedPromise = new Promise((resolve) => {
    backendClosed = resolve;
  });
  let backendHits = 0;
  const backend = await startFakeBackend({
    requestHandler(_request, response) {
      backendHits++;
      // Never answer; rely on the client's disconnect to reach the backend.
      response.on("close", () => backendClosed());
    },
  });
  t.after(() => backend.close());

  const proxyPort = await getFreePort();
  const proxy = startRemoteDebuggingProxy({
    address: "127.0.0.1",
    port: String(proxyPort),
    backendPort: String(backend.port),
    createTarget: async () => ({ targetId: "unused" }),
    logger: quietLogger(),
    backendTimeoutMs: 5000,
  });
  t.after(() => proxy.close());
  await waitForListening(proxy.server);

  const request = http.request(`http://127.0.0.1:${proxyPort}/json/list`);
  request.on("error", () => {});
  request.end();
  // Wait until the backend actually received the proxied request before
  // disconnecting; a fixed sleep races the proxy handler under CI load.
  await waitFor(() => backendHits === 1, 2000, "backend never received the proxied request");
  request.destroy();

  const raced = await Promise.race([
    backendClosedPromise.then(() => true),
    new Promise((resolve) => setTimeout(() => resolve(false), 2000)),
  ]);
  assert.equal(backendHits, 1);
  assert.equal(raced, true);
});

test("remote debugging proxy logs a successful listen at info level, not error", async (t) => {
  const backend = await startFakeBackend({});
  t.after(() => backend.close());
  const errors = [];
  const infos = [];
  const proxyPort = await getFreePort();
  const proxy = startRemoteDebuggingProxy({
    address: "127.0.0.1",
    port: String(proxyPort),
    backendPort: String(backend.port),
    createTarget: async () => ({ targetId: "unused" }),
    logger: {
      error: (...args) => errors.push(args),
      warn() {},
      info: (...args) => infos.push(args),
    },
  });
  t.after(() => proxy.close());
  await waitForListening(proxy.server);
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(errors.length, 0);
  assert.equal(infos.length, 1);
  assert.match(String(infos[0][0]), /remote debugging proxy enabled/);
});

test("remote debugging proxy exposes listen readiness and surfaces a port conflict", async (t) => {
  const backend = await startFakeBackend({});
  t.after(() => backend.close());
  const proxyPort = await getFreePort();
  const proxy = startRemoteDebuggingProxy({
    address: "127.0.0.1",
    port: String(proxyPort),
    backendPort: String(backend.port),
    createTarget: async () => ({ targetId: "unused" }),
    logger: quietLogger(),
  });
  t.after(() => proxy.close());
  const ready = await proxy.ready;
  assert.deepEqual(ready, {
    ok: true,
    cdpUrl: `http://127.0.0.1:${proxyPort}`,
    backendCdpUrl: `http://127.0.0.1:${backend.port}`,
  });
  assert.equal(proxy.error, null);

  // Occupied port: the second proxy reports a typed failure instead of
  // failing silently, and stays safe to close.
  const blocker = net.createServer();
  await new Promise((resolve) => blocker.listen(0, "127.0.0.1", resolve));
  t.after(() => new Promise((resolve) => blocker.close(resolve)));
  const occupiedPort = blocker.address().port;
  const errors = [];
  const conflicting = startRemoteDebuggingProxy({
    address: "127.0.0.1",
    port: String(occupiedPort),
    backendPort: String(backend.port),
    createTarget: async () => ({ targetId: "unused" }),
    logger: {
      error: (...args) => errors.push(args),
      warn() {},
      info() {},
    },
  });
  t.after(() => conflicting.close());
  const conflictReady = await conflicting.ready;
  assert.equal(conflictReady.ok, false);
  assert.match(conflictReady.error, /EADDRINUSE/);
  assert.ok(conflicting.error);
  assert.equal(errors.length, 1);
});

function connectRawSocket(port, path) {
  return new Promise((resolve, reject) => {
    const socket = net.connect(port, "127.0.0.1");
    socket.on("connect", () => {
      socket.write(
        `GET ${path} HTTP/1.1\r\n` +
          `Host: 127.0.0.1:${port}\r\n` +
          "Upgrade: websocket\r\n" +
          "Connection: Upgrade\r\n" +
          "Sec-WebSocket-Key: test-key\r\n" +
          "Sec-WebSocket-Version: 13\r\n" +
          "\r\n",
      );
      resolve(socket);
    });
    socket.on("error", reject);
  });
}

function waitForClose(socket, timeoutMs) {
  return new Promise((resolve, reject) => {
    if (socket.destroyed) {
      resolve();
      return;
    }
    // Raw sockets stay paused without a data listener; drain so the peer's
    // close frame/FIN is processed and the close event fires.
    socket.resume();
    const timer = setTimeout(
      () => reject(new Error("socket did not close in time")),
      timeoutMs,
    );
    socket.once("close", () => {
      clearTimeout(timer);
      resolve();
    });
  });
}

function startFakeBackend({ requestHandler, upgradeHandler }) {
  const sockets = new Set();
  const server = http.createServer(
    requestHandler ??
      ((_request, response) => {
        response.writeHead(404);
        response.end();
      }),
  );
  if (upgradeHandler) {
    server.on("upgrade", upgradeHandler);
  }
  server.on("connection", (socket) => {
    sockets.add(socket);
    socket.on("close", () => sockets.delete(socket));
  });
  return new Promise((resolve) => {
    server.listen(0, "127.0.0.1", () => {
      resolve({
        close: () => {
          for (const socket of sockets) {
            socket.destroy();
          }
          return new Promise((done) => server.close(done));
        },
        port: server.address().port,
      });
    });
  });
}

function getFreePort() {
  return new Promise((resolve) => {
    const server = net.createServer();
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      server.close(() => resolve(port));
    });
  });
}

function waitForListening(server) {
  return new Promise((resolve) => {
    if (server.listening) {
      resolve();
      return;
    }
    server.on("listening", resolve);
  });
}

async function waitFor(predicate, timeoutMs, label) {
  const deadline = Date.now() + timeoutMs;
  while (!predicate()) {
    if (Date.now() >= deadline) {
      throw new Error(`timed out waiting for: ${label}`);
    }
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
}

/// Waits until the proxy server has no live client connections, proving the
/// proxy's handler has observed the client disconnect before the test proceeds.
async function waitForNoConnections(server, timeoutMs) {
  const deadline = Date.now() + timeoutMs;
  while (true) {
    const count = await new Promise((resolve, reject) => {
      server.getConnections((error, value) => (error ? reject(error) : resolve(value)));
    });
    if (count === 0) return;
    if (Date.now() >= deadline) {
      throw new Error(`timed out waiting for the proxy connection to close (${count} left)`);
    }
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
}

function fetchJson(url, options = {}) {
  return fetchText(url, options).then((response) =>
    JSON.parse(response.body),
  );
}

function fetchText(url, options = {}) {
  return new Promise((resolve, reject) => {
    const request = http.request(
      url,
      { method: options.method ?? "GET" },
      (response) => {
        const chunks = [];
        response.on("data", (chunk) => chunks.push(chunk));
        response.on("end", () => {
          resolve({
            body: Buffer.concat(chunks).toString("utf8"),
            statusCode: response.statusCode ?? 0,
          });
        });
      },
    );
    request.on("error", reject);
    request.end();
  });
}

function connectWebSocket(port, path, options = {}) {
  return new Promise((resolve, reject) => {
    const socket = net.connect(port, "127.0.0.1");
    let buffer = Buffer.alloc(0);
    socket.on("connect", () => {
      const extensionHeader = options.extensions
        ? `Sec-WebSocket-Extensions: ${options.extensions}\r\n`
        : "";
      socket.write(
        `GET ${path} HTTP/1.1\r\n` +
          `Host: 127.0.0.1:${port}\r\n` +
          "Upgrade: websocket\r\n" +
          "Connection: Upgrade\r\n" +
          "Sec-WebSocket-Key: test-key\r\n" +
          "Sec-WebSocket-Version: 13\r\n" +
          extensionHeader +
          "\r\n",
      );
    });
    socket.on("data", function onData(chunk) {
      buffer = Buffer.concat([buffer, chunk]);
      const headerEnd = buffer.indexOf("\r\n\r\n");
      if (headerEnd === -1) {
        return;
      }
      socket.removeListener("data", onData);
      const handshake = buffer.subarray(0, headerEnd + 4).toString("latin1");
      resolve(options.includeHandshake ? { socket, handshake } : socket);
    });
    socket.on("error", reject);
  });
}

function readWebSocketMessage(socket) {
  return new Promise((resolve) => {
    let buffer = Buffer.alloc(0);
    socket.on("data", function onData(chunk) {
      buffer = Buffer.concat([buffer, chunk]);
      const parsed = parseWebSocketFrame(buffer);
      if (!parsed) {
        return;
      }
      socket.removeListener("data", onData);
      resolve(parsed.frame.payload.toString("utf8"));
    });
  });
}

function readWebSocketMessages(socket, count) {
  return new Promise((resolve) => {
    let buffer = Buffer.alloc(0);
    const messages = [];
    socket.on("data", function onData(chunk) {
      buffer = Buffer.concat([buffer, chunk]);
      while (messages.length < count) {
        const parsed = parseWebSocketFrame(buffer);
        if (!parsed) {
          return;
        }
        buffer = buffer.subarray(parsed.frameLength);
        messages.push(parsed.frame.payload.toString("utf8"));
      }
      socket.removeListener("data", onData);
      resolve(messages);
    });
  });
}

function createLifecycleHarness({ timers = createManualTimers(), limits } = {}) {
  const writes = [];
  const clientSocket = {
    destroyed: false,
    write(buffer) {
      const parsed = parseWebSocketFrame(buffer);
      assert.ok(parsed);
      writes.push(JSON.parse(parsed.frame.payload.toString("utf8")));
      return true;
    },
  };
  const coordinator = createCreateTargetLifecycleCoordinator({
    clientSocket,
    logger: quietLogger(),
    ttlMs: 100,
    limits,
    setTimer: timers.setTimer,
    clearTimer: timers.clearTimer,
  });
  return {
    backend(message) {
      coordinator.handleBackendFrame({
        opcode: 0x1,
        payload: Buffer.from(JSON.stringify(message), "utf8"),
      });
    },
    coordinator,
    messages: () => writes,
    timers,
  };
}

function createManualTimers() {
  const callbacks = new Map();
  let nextId = 1;
  return {
    clearTimer(id) {
      callbacks.delete(id);
    },
    fireAll() {
      const pending = [...callbacks.values()];
      callbacks.clear();
      for (const callback of pending) {
        callback();
      }
    },
    size() {
      return callbacks.size;
    },
    setTimer(callback) {
      const id = nextId++;
      callbacks.set(id, callback);
      return id;
    },
  };
}

function emptyAttached(targetId, sessionId) {
  return {
    method: "Target.attachedToTarget",
    params: {
      sessionId,
      targetInfo: {
        targetId,
        type: "page",
        title: "",
        url: "",
      },
    },
  };
}

function emptyCreated(targetId) {
  return {
    method: "Target.targetCreated",
    params: {
      targetInfo: {
        targetId,
        type: "page",
        title: "",
        url: "",
      },
    },
  };
}

function emptyInfoChanged(targetId, url) {
  return {
    method: "Target.targetInfoChanged",
    params: {
      targetInfo: {
        targetId,
        type: "page",
        title: "",
        url,
      },
    },
  };
}

function quietLogger() {
  return {
    error() {},
    warn() {},
  };
}
