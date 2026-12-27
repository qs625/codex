"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const http = require("node:http");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const {
  COMPUTER_USE_HTTP_TOKEN_ENV,
  COMPUTER_USE_HTTP_URL_ENV,
} = require("./computerUseHttpSupervisor.cjs");
const {
  DEFAULT_IDLE_TIMEOUT_MS,
  createComputerUseHttpProxy,
  idleTimeoutMsFromEnvironment,
  isComputerUseDisabled,
} = require("./computerUseHttpProxy.cjs");

const PROXY_TOKEN = "p".repeat(32);

// A fake helper that records the requests it receives and answers JSON.
async function startFakeHelper({ delayMs = 0 } = {}) {
  const received = [];
  const helperToken = "h".repeat(32);
  const server = http.createServer((request, response) => {
    const chunks = [];
    request.on("data", (chunk) => chunks.push(chunk));
    request.on("end", () => {
      const body = Buffer.concat(chunks).toString("utf8");
      received.push({
        authorization: request.headers.authorization,
        body,
      });
      setTimeout(() => {
        response.writeHead(200, { "Content-Type": "application/json" });
        response.end(JSON.stringify({ ok: true, echo: JSON.parse(body) }));
      }, delayMs);
    });
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address();
  return {
    received,
    helperToken,
    url: `http://127.0.0.1:${port}/mcp`,
    close: () => new Promise((resolve) => server.close(resolve)),
  };
}

function fakeSupervisor({ delayMs = 0 } = {}) {
  let helper = null;
  let starting = null;
  // Mirrors the real supervisor: concurrent `start()` callers share one
  // admission and one spawn.
  const state = { starts: 0, spawns: 0, stops: 0, running: false };
  return {
    state,
    start() {
      state.starts += 1;
      starting ??= (async () => {
        if (delayMs > 0) {
          await new Promise((resolve) => setTimeout(resolve, delayMs));
        }
        if (!helper) {
          helper = await startFakeHelper();
          state.spawns += 1;
        }
        state.running = true;
        return {
          [COMPUTER_USE_HTTP_URL_ENV]: helper.url,
          [COMPUTER_USE_HTTP_TOKEN_ENV]: helper.helperToken,
        };
      })().finally(() => {
        starting = null;
      });
      return starting;
    },
    async stop() {
      state.stops += 1;
      state.running = false;
      const stoppedHelper = helper;
      helper = null;
      if (stoppedHelper) {
        await stoppedHelper.close();
      }
      return { stopped: true, pid: stoppedHelper ? 1 : null };
    },
    get helper() {
      return helper;
    },
  };
}

// A fake helper with a custom request handler, for failure-injection tests.
async function startCustomHelper(handler) {
  const helperToken = "h".repeat(32);
  const server = http.createServer(handler);
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address();
  return {
    helperToken,
    url: `http://127.0.0.1:${port}/mcp`,
    close: () => new Promise((resolve) => server.close(resolve)),
  };
}

function supervisorForHelper(helper) {
  const state = { stops: 0 };
  return {
    state,
    start: async () => ({
      [COMPUTER_USE_HTTP_URL_ENV]: helper.url,
      [COMPUTER_USE_HTTP_TOKEN_ENV]: helper.helperToken,
    }),
    stop: async () => {
      state.stops += 1;
      return { stopped: true, pid: 1 };
    },
  };
}

function postMcp(url, { token = PROXY_TOKEN, body = { jsonrpc: "2.0", id: 1 } } = {}) {
  return new Promise((resolve, reject) => {
    const payload = Buffer.from(JSON.stringify(body));
    const request = http.request(
      url,
      {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          "Content-Length": String(payload.length),
          Authorization: `Bearer ${token}`,
        },
      },
      (response) => {
        const chunks = [];
        response.on("data", (chunk) => chunks.push(chunk));
        response.on("end", () =>
          resolve({
            status: response.statusCode,
            body: Buffer.concat(chunks).toString("utf8"),
          }),
        );
      },
    );
    request.on("error", reject);
    request.end(payload);
  });
}

const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

test("starts the helper on the first forwarded request and forwards bearer", async () => {
  const supervisor = fakeSupervisor();
  const proxy = createComputerUseHttpProxy({
    supervisor,
    idleTimeoutMs: 60_000,
    randomToken: () => PROXY_TOKEN,
  });
  const endpoint = await proxy.start();
  assert.equal(supervisor.state.starts, 0, "starting the proxy does not start the helper");
  assert.equal(endpoint.url.endsWith("/mcp"), true);

  const response = await postMcp(endpoint.url);
  assert.equal(response.status, 200);
  assert.equal(supervisor.state.starts, 1);
  assert.equal(supervisor.helper.received.length, 1);
  assert.equal(
    supervisor.helper.received[0].authorization,
    `Bearer ${"h".repeat(32)}`,
  );
  assert.deepEqual(JSON.parse(response.body), {
    ok: true,
    echo: { jsonrpc: "2.0", id: 1 },
  });
  await proxy.stop();
  await supervisor.helper?.close();
});

test("rejects requests without the proxy bearer token", async () => {
  const supervisor = fakeSupervisor();
  const proxy = createComputerUseHttpProxy({
    supervisor,
    idleTimeoutMs: 60_000,
    randomToken: () => PROXY_TOKEN,
  });
  const endpoint = await proxy.start();
  const response = await postMcp(endpoint.url, { token: "wrong".repeat(8) });
  assert.equal(response.status, 401);
  assert.equal(supervisor.state.starts, 0);
  await proxy.stop();
});

test("concurrent requests share one helper admission", async () => {
  const supervisor = fakeSupervisor({ delayMs: 25 });
  const proxy = createComputerUseHttpProxy({
    supervisor,
    idleTimeoutMs: 60_000,
    randomToken: () => PROXY_TOKEN,
  });
  const endpoint = await proxy.start();
  const responses = await Promise.all([
    postMcp(endpoint.url, { body: { id: 1 } }),
    postMcp(endpoint.url, { body: { id: 2 } }),
    postMcp(endpoint.url, { body: { id: 3 } }),
  ]);
  assert.deepEqual(
    responses.map((response) => response.status),
    [200, 200, 200],
  );
  assert.equal(supervisor.state.spawns, 1, "one helper spawn for the burst");
  assert.equal(supervisor.helper.received.length, 3);
  await proxy.stop();
  await supervisor.helper?.close();
});

test("stops the helper after the idle window and restarts on the next request", async () => {
  const supervisor = fakeSupervisor();
  const proxy = createComputerUseHttpProxy({
    supervisor,
    idleTimeoutMs: 30,
    randomToken: () => PROXY_TOKEN,
  });
  const endpoint = await proxy.start();
  assert.equal((await postMcp(endpoint.url)).status, 200);
  assert.equal(supervisor.state.stops, 0);
  await wait(80);
  assert.equal(supervisor.state.stops, 1, "idle timer stops the helper");
  assert.equal(supervisor.state.running, false);

  assert.equal((await postMcp(endpoint.url)).status, 200);
  assert.equal(supervisor.state.spawns, 2, "a later request starts it again");
  await proxy.stop();
  await supervisor.helper?.close();
});

test("does not release the helper while a request is in flight", async () => {
  const supervisor = fakeSupervisor({ delayMs: 60 });
  const proxy = createComputerUseHttpProxy({
    supervisor,
    idleTimeoutMs: 20,
    randomToken: () => PROXY_TOKEN,
  });
  const endpoint = await proxy.start();
  const pending = postMcp(endpoint.url);
  await wait(50);
  assert.equal(supervisor.state.stops, 0, "in-flight request defers idle release");
  assert.equal((await pending).status, 200);
  await wait(60);
  assert.equal(supervisor.state.stops, 1);
  await proxy.stop();
  await supervisor.helper?.close();
});

test("stop closes the proxy listener and idle timer", async () => {
  const supervisor = fakeSupervisor();
  const timers = [];
  const proxy = createComputerUseHttpProxy({
    supervisor,
    idleTimeoutMs: 20,
    randomToken: () => PROXY_TOKEN,
    setTimeoutFn(callback, delay) {
      const timer = { callback, delay, cleared: false };
      timers.push(timer);
      return timer;
    },
    clearTimeoutFn(timer) {
      timer.cleared = true;
    },
  });
  const endpoint = await proxy.start();
  assert.equal((await postMcp(endpoint.url)).status, 200);
  assert.equal(timers.length, 1, "the completed request arms the idle timer");
  await proxy.stop();
  assert.equal(timers[0].cleared, true, "stop clears the armed idle timer");
  timers[0].callback();
  await Promise.resolve();
  assert.equal(supervisor.state.stops, 0, "stopping the proxy owns no idle stop");
  await assert.rejects(postMcp(endpoint.url));
  await supervisor.helper?.close();
});

test("stop resolves even when server.close never calls back (bounded drain)", async () => {
  const { EventEmitter } = require("node:events");
  const supervisor = fakeSupervisor();
  const proxy = createComputerUseHttpProxy({
    supervisor,
    idleTimeoutMs: 60_000,
    stopCloseTimeoutMs: 20,
    randomToken: () => PROXY_TOKEN,
    createServer: () => {
      const server = new EventEmitter();
      server.listen = () => {
        process.nextTick(() => server.emit("listening"));
      };
      server.address = () => ({ port: 43210 });
      server.close = () => {};
      server.closeAllConnections = () => {};
      return server;
    },
  });
  await proxy.start();
  const started = Date.now();
  const result = await proxy.stop();
  assert.equal(result.stopped, true);
  assert.ok(Date.now() - started < 1_000, "stop must not wait forever on close");
});

test("requests arriving after stop are rejected with 503", async () => {
  const { EventEmitter } = require("node:events");
  const supervisor = fakeSupervisor();
  let handler = null;
  const proxy = createComputerUseHttpProxy({
    supervisor,
    idleTimeoutMs: 60_000,
    randomToken: () => PROXY_TOKEN,
    createServer: (serverHandler) => {
      handler = serverHandler;
      const server = new EventEmitter();
      server.listen = () => process.nextTick(() => server.emit("listening"));
      server.address = () => ({ port: 43211 });
      server.close = (cb) => cb?.();
      server.closeAllConnections = () => {};
      return server;
    },
  });
  await proxy.start();
  await proxy.stop();
  let status = null;
  const response = {
    headersSent: false,
    destroyed: false,
    writeHead(code) {
      status = code;
      this.headersSent = true;
    },
    end() {},
  };
  handler(
    {
      method: "POST",
      url: "/mcp",
      headers: { authorization: `Bearer ${PROXY_TOKEN}` },
    },
    response,
  );
  assert.equal(status, 503);
});

test("idle timeout defaults to ten minutes and honors the override", () => {
  assert.equal(idleTimeoutMsFromEnvironment({}), DEFAULT_IDLE_TIMEOUT_MS);
  assert.equal(DEFAULT_IDLE_TIMEOUT_MS, 10 * 60 * 1_000);
  assert.equal(
    idleTimeoutMsFromEnvironment({ MORPHEUS_COMPUTER_USE_IDLE_TIMEOUT_SEC: "90" }),
    90_000,
  );
  assert.equal(
    idleTimeoutMsFromEnvironment({ MORPHEUS_COMPUTER_USE_IDLE_TIMEOUT_SEC: "bogus" }),
    DEFAULT_IDLE_TIMEOUT_MS,
  );
});

test("the disabled switch turns off helper supervision", () => {
  assert.equal(isComputerUseDisabled({ MORPHEUS_COMPUTER_USE_DISABLED: "1" }), true);
  assert.equal(isComputerUseDisabled({ MORPHEUS_COMPUTER_USE_DISABLED: "0" }), false);
  assert.equal(isComputerUseDisabled({}), false);
});

// The startup block is the seam that decides what app-server is told. It must
// hand over the stable proxy endpoint (never a helper endpoint), and must not
// start the helper eagerly.
async function runMainStartupBlock({ computerUseHttpProxy }) {
  const source = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const start = source.indexOf("if (payloadLaunchClaim.ok) {");
  const end = source.indexOf("const lspManager = new LspManager();", start);
  assert(start >= 0 && end > start);
  let helperStarts = 0;
  const context = vm.createContext({
    payloadLaunchClaim: { ok: true },
    computerUseHttpProxy,
    // Present only to prove the startup block does not reach for it.
    computerUseHttpSupervisor: {
      async start() {
        helperStarts += 1;
        return {};
      },
    },
    browserMcpServer: {
      start: async () => "http://127.0.0.1:5555/mcp",
      getAdminEnvironment: () => ({
        MORPHEUS_BROWSER_MCP_INTERNAL_URL: "http://127.0.0.1:5555/internal/mcp-thread-token",
        MORPHEUS_BROWSER_MCP_ADMIN_TOKEN: "b".repeat(64),
      }),
    },
    appServerClient: {
      privateEnvironment: {},
      start: async () => {},
      readyReject() {},
    },
    console,
  });
  vm.runInContext(source.slice(start, end), context);
  await new Promise((resolve) => setTimeout(resolve, 10));
  return { env: context.appServerClient.privateEnvironment, helperStarts };
}

test("main startup injects the stable proxy endpoint without starting the helper", async () => {
  const { env, helperStarts } = await runMainStartupBlock({
    computerUseHttpProxy: {
      start: async () => ({
        url: "http://127.0.0.1:4444/mcp",
        token: PROXY_TOKEN,
        port: 4444,
      }),
    },
  });
  assert.equal(helperStarts, 0, "the helper is not started at client startup");
  assert.equal(env[COMPUTER_USE_HTTP_URL_ENV], "http://127.0.0.1:4444/mcp");
  assert.equal(env[COMPUTER_USE_HTTP_TOKEN_ENV], PROXY_TOKEN);
  assert.equal(env.MORPHEUS_BROWSER_MCP_URL, "http://127.0.0.1:5555/mcp");
  assert.equal(env.MORPHEUS_BROWSER_MCP_INTERNAL_URL, "http://127.0.0.1:5555/internal/mcp-thread-token");
  assert.equal(env.MORPHEUS_BROWSER_MCP_ADMIN_TOKEN, "b".repeat(64));
});

test("main startup keeps the disabled marker when no proxy exists", async () => {
  const { env } = await runMainStartupBlock({ computerUseHttpProxy: null });
  assert.equal(env.MORPHEUS_COMPUTER_USE_DISABLED, "1");
  assert.equal(env[COMPUTER_USE_HTTP_URL_ENV], undefined);
  assert.equal(env[COMPUTER_USE_HTTP_TOKEN_ENV], undefined);
});

test("an upstream error answers 502 and still releases the idle clock", async () => {
  const supervisor = fakeSupervisor();
  // Point the supervisor at a closed port so the upstream connection fails.
  supervisor.start = async () => ({
    [COMPUTER_USE_HTTP_URL_ENV]: "http://127.0.0.1:1/mcp",
    [COMPUTER_USE_HTTP_TOKEN_ENV]: "h".repeat(32),
  });
  const proxy = createComputerUseHttpProxy({
    supervisor,
    idleTimeoutMs: 20,
    randomToken: () => PROXY_TOKEN,
  });
  const endpoint = await proxy.start();
  const response = await postMcp(endpoint.url);
  assert.equal(response.status, 502);
  await wait(60);
  assert.equal(supervisor.state.stops, 1, "idle release still runs after a 502");
  await proxy.stop();
});

test("an upstream response destroyed mid-body ends the client response", async () => {
  const helper = await startCustomHelper((request, response) => {
    request.resume();
    request.on("end", () => {
      response.writeHead(200, { "Content-Type": "application/json" });
      response.write('{"partial":');
      setTimeout(() => response.destroy(), 30);
    });
  });
  const supervisor = supervisorForHelper(helper);
  const proxy = createComputerUseHttpProxy({
    supervisor,
    idleTimeoutMs: 60_000,
    randomToken: () => PROXY_TOKEN,
  });
  const endpoint = await proxy.start();
  const startedAt = Date.now();
  const outcome = await new Promise((resolve) => {
    const payload = Buffer.from("{}");
    const request = http.request(
      endpoint.url,
      {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          "Content-Length": String(payload.length),
          Authorization: `Bearer ${PROXY_TOKEN}`,
        },
      },
      (response) => {
        response.resume();
        response.on("end", () => resolve("end"));
        response.on("aborted", () => resolve("aborted"));
        response.on("error", () => resolve("error"));
        response.on("close", () => resolve("close"));
      },
    );
    request.on("error", () => resolve("request-error"));
    request.end(payload);
    setTimeout(() => resolve("timeout"), 1500).unref?.();
  });
  assert.notEqual(outcome, "timeout", "client response must not hang after helper dies");
  assert.ok(Date.now() - startedAt < 1_000, `settled too late: ${outcome}`);
  await proxy.stop();
  await helper.close();
});

test("client disconnect destroys the upstream response and releases the idle clock", async () => {
  let helperResponseClosed = false;
  let helperResponse = null;
  const helper = await startCustomHelper((request, response) => {
    request.resume();
    request.on("end", () => {
      helperResponse = response;
      response.writeHead(200, { "Content-Type": "application/json" });
      response.write('{"partial":');
      response.on("close", () => {
        helperResponseClosed = true;
      });
    });
  });
  const supervisor = supervisorForHelper(helper);
  const proxy = createComputerUseHttpProxy({
    supervisor,
    idleTimeoutMs: 60,
    randomToken: () => PROXY_TOKEN,
  });
  const endpoint = await proxy.start();
  const payload = Buffer.from("{}");
  const request = http.request(endpoint.url, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      "Content-Length": String(payload.length),
      Authorization: `Bearer ${PROXY_TOKEN}`,
    },
  });
  request.on("error", () => {});
  request.end(payload);
  // Wait until the helper has started streaming its response.
  const deadline = Date.now() + 1_000;
  while (!helperResponse && Date.now() < deadline) {
    await wait(5);
  }
  assert.ok(helperResponse, "helper did not start responding");
  request.destroy();
  await wait(300);
  assert.equal(helperResponseClosed, true, "upstream response is destroyed on client disconnect");
  assert.equal(supervisor.state.stops, 1, "idle clock is released after the client disconnects");
  await proxy.stop();
  if (helperResponse && !helperResponse.destroyed) helperResponse.destroy();
  await helper.close();
});

test("a stalled request body times out and does not hold the idle clock", async () => {
  const supervisor = fakeSupervisor();
  const proxy = createComputerUseHttpProxy({
    supervisor,
    idleTimeoutMs: 30,
    requestTimeoutMs: 80,
    randomToken: () => PROXY_TOKEN,
  });
  const endpoint = await proxy.start();
  const outcome = await new Promise((resolve) => {
    const request = http.request(endpoint.url, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        "Content-Length": "100",
        Authorization: `Bearer ${PROXY_TOKEN}`,
      },
    });
    request.on("error", (error) => resolve(`request-error:${error.code}`));
    request.write("{");
    request.on("response", (response) => {
      response.resume();
      resolve(`status:${response.statusCode}`);
    });
    setTimeout(() => resolve("timeout"), 1_000).unref?.();
  });
  assert.ok(
    outcome === "timeout" ? false : outcome.startsWith("status:") || outcome.startsWith("request-error"),
    `unexpected outcome: ${outcome}`,
  );
  assert.notEqual(outcome, "timeout", "the stalled body must not hang");
  assert.equal(supervisor.state.starts, 0, "no helper is started for a timed-out body");
  await proxy.stop();
});
