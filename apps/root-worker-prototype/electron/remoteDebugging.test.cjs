const test = require("node:test");
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const {
  REMOTE_DEBUGGING_ADDRESS,
  REMOTE_DEBUGGING_BACKEND_PORT_ENV,
  REMOTE_DEBUGGING_DISABLE_ENV,
  REMOTE_DEBUGGING_PORT_ENV,
  applyRemoteDebuggingConfig,
  parseRemoteDebuggingConfig,
} = require("./remoteDebugging.cjs");

test("missing or blank debug port never enables CDP, including backend-only and DevTools env", () => {
  for (const env of [
    {}, { [REMOTE_DEBUGGING_PORT_ENV]: "" }, { [REMOTE_DEBUGGING_PORT_ENV]: "  \t" },
    { [REMOTE_DEBUGGING_BACKEND_PORT_ENV]: "9223" },
    { [REMOTE_DEBUGGING_BACKEND_PORT_ENV]: "invalid" },
    { ROOT_WORKER_OPEN_DEVTOOLS: "1" },
  ]) assert.deepEqual(parseRemoteDebuggingConfig(env), { enabled: false });
});

test("parseRemoteDebuggingConfig disables CDP with explicit disable env", () => {
  for (const value of ["1", "true", "yes", "on", " TRUE "]) {
    assert.deepEqual(
      parseRemoteDebuggingConfig({
        [REMOTE_DEBUGGING_DISABLE_ENV]: value,
        [REMOTE_DEBUGGING_PORT_ENV]: "41235",
      }),
      { enabled: false },
    );
  }
});

test("parseRemoteDebuggingConfig enables loopback CDP for explicit valid port", () => {
  assert.deepEqual(parseRemoteDebuggingConfig({ [REMOTE_DEBUGGING_PORT_ENV]: " 41235 " }), {
    enabled: true,
    port: "41235",
    backendPort: "41236",
    address: REMOTE_DEBUGGING_ADDRESS,
    cdpUrl: "http://127.0.0.1:41235",
    backendCdpUrl: "http://127.0.0.1:41236",
    proxy: {
      enabled: true,
      port: "41235",
      backendPort: "41236",
      address: REMOTE_DEBUGGING_ADDRESS,
    },
  });
});

test("parseRemoteDebuggingConfig accepts explicit backend port for the proxy", () => {
  assert.deepEqual(
    parseRemoteDebuggingConfig({
      [REMOTE_DEBUGGING_PORT_ENV]: "41235",
      [REMOTE_DEBUGGING_BACKEND_PORT_ENV]: "42123",
    }),
    {
      enabled: true,
      port: "41235",
      backendPort: "42123",
      address: REMOTE_DEBUGGING_ADDRESS,
      cdpUrl: "http://127.0.0.1:41235",
      backendCdpUrl: "http://127.0.0.1:42123",
      proxy: {
        enabled: true,
        port: "41235",
        backendPort: "42123",
        address: REMOTE_DEBUGGING_ADDRESS,
      },
    },
  );
});

test("parseRemoteDebuggingConfig rejects invalid backend ports", () => {
  for (const backendPort of ["nope", "9222", "09222", "0", "-1", "65536", "1.5", "Infinity"]) {
    const config = parseRemoteDebuggingConfig({
      [REMOTE_DEBUGGING_PORT_ENV]: "9222",
      [REMOTE_DEBUGGING_BACKEND_PORT_ENV]: backendPort,
    });
    assert.equal(config.enabled, false);
    assert.match(config.warning, /ROOT_WORKER_REMOTE_DEBUGGING_BACKEND_PORT/);
  }
});

test("parseRemoteDebuggingConfig rejects invalid ports without enabling CDP", () => {
  for (const value of ["0", "-1", "65536", "abc", "123abc", "1.5", "Infinity", "9".repeat(40)]) {
    const config = parseRemoteDebuggingConfig({ [REMOTE_DEBUGGING_PORT_ENV]: value });
    assert.equal(config.enabled, false);
    assert.match(config.warning, /expected 1\.\.65535/);
  }
});

test("applyRemoteDebuggingConfig leaves Chromium switches unset by default", () => {
  const app = fakeApp();
  const logger = fakeLogger();

  const config = applyRemoteDebuggingConfig(
    app,
    { ROOT_WORKER_OPEN_DEVTOOLS: "0" },
    logger,
  );

  assert.deepEqual(config, { enabled: false });
  assert.deepEqual(app.switches, []);
  assert.equal(logger.warns.length, 0);
  assert.equal(logger.errors.length, 0);
});

test("explicit boundary ports keep backend valid, distinct and loopback-only", () => {
  for (const [port, backendPort] of [["1", "2"], ["65535", "65534"], ["0001", "2"]]) {
    const config = parseRemoteDebuggingConfig({ [REMOTE_DEBUGGING_PORT_ENV]: port });
    assert.equal(config.enabled, true);
    assert.equal(config.backendPort, backendPort);
    assert.notEqual(config.port, backendPort);
    assert.equal(config.address, "127.0.0.1");
  }
});

test("actual main enabled gate never starts the proxy without explicit debug opt-in", () => {
  const source = readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const start = source.indexOf("function startRemoteDebuggingCompatibilityProxy()");
  const end = source.indexOf("async function createBrowserPanelDebugTarget", start);
  assert.ok(start >= 0 && end > start);
  for (const env of [{}, { [REMOTE_DEBUGGING_BACKEND_PORT_ENV]: "9223" },
    { [REMOTE_DEBUGGING_PORT_ENV]: "" }, { [REMOTE_DEBUGGING_PORT_ENV]: "0" },
    { [REMOTE_DEBUGGING_PORT_ENV]: "41235", [REMOTE_DEBUGGING_DISABLE_ENV]: "1" },
    { [REMOTE_DEBUGGING_PORT_ENV]: "41235" }]) {
    const config = parseRemoteDebuggingConfig(env);
    let starts = 0;
    vm.runInNewContext(`let remoteDebuggingProxy = null;\n${source.slice(start, end)}\nstartRemoteDebuggingCompatibilityProxy();`, {
      remoteDebuggingConfig: config,
      startRemoteDebuggingProxy: () => { starts++; return {}; },
      createBrowserPanelDebugTarget: () => { throw new Error("Must never create targets during startup"); },
      console: fakeLogger(),
    });
    assert.equal(starts, config.enabled ? 1 : 0);
  }
});

test("applyRemoteDebuggingConfig appends override port and loopback address", () => {
  const app = fakeApp();
  const logger = fakeLogger();

  const config = applyRemoteDebuggingConfig(
    app,
    { [REMOTE_DEBUGGING_PORT_ENV]: "41235", ROOT_WORKER_OPEN_DEVTOOLS: "0" },
    logger,
  );

  assert.equal(config.enabled, true);
  assert.deepEqual(app.switches, [
    ["remote-debugging-port", "41236"],
    ["remote-debugging-address", "127.0.0.1"],
  ]);
  assert.equal(logger.warns.length, 0);
  assert.equal(logger.errors.length, 1);
});

test("applyRemoteDebuggingConfig disables CDP without appending switches", () => {
  const app = fakeApp();
  const logger = fakeLogger();

  const config = applyRemoteDebuggingConfig(
    app,
    { [REMOTE_DEBUGGING_DISABLE_ENV]: "1", ROOT_WORKER_OPEN_DEVTOOLS: "1" },
    logger,
  );

  assert.equal(config.enabled, false);
  assert.deepEqual(app.switches, []);
  assert.equal(logger.warns.length, 0);
  assert.equal(logger.errors.length, 0);
});

test("applyRemoteDebuggingConfig rejects invalid env and does not append switches", () => {
  const app = fakeApp();
  const logger = fakeLogger();

  const config = applyRemoteDebuggingConfig(
    app,
    { [REMOTE_DEBUGGING_PORT_ENV]: "0", ROOT_WORKER_OPEN_DEVTOOLS: "1" },
    logger,
  );

  assert.equal(config.enabled, false);
  assert.deepEqual(app.switches, []);
  assert.equal(logger.warns.length, 1);
  assert.equal(logger.errors.length, 0);
});

test("actual main will-quit closes the remote debugging proxy handle", async () => {
  const { EventEmitter } = require("node:events");
  const source = readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const start = source.indexOf("app.on(\"will-quit\", () => {\n  void remoteDebuggingProxy");
  const end = source.indexOf("\n});", start);
  assert.ok(start >= 0 && end > start, "will-quit proxy close block must exist");
  const app = new EventEmitter();
  let closes = 0;
  const context = vm.createContext({
    app,
    remoteDebuggingProxy: {
      close() {
        closes++;
        return Promise.resolve();
      },
    },
    appServerSupervisor: { dispose() {} },
    bootstrapRuntimeRecovery: { dispose() {} },
  });
  vm.runInContext(source.slice(start, end + 4), context);
  app.emit("will-quit", { preventDefault() {} });
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(closes, 1);
  assert.equal(context.remoteDebuggingProxy, null);
});

function fakeApp() {
  const switches = [];
  return {
    switches,
    commandLine: {
      appendSwitch(name, value) {
        switches.push([name, value]);
      },
    },
  };
}

function fakeLogger() {
  return {
    errors: [],
    warns: [],
    error(...args) {
      this.errors.push(args);
    },
    warn(...args) {
      this.warns.push(args);
    },
  };
}
