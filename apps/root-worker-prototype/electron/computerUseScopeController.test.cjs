"use strict";

const assert = require("node:assert/strict");
const { EventEmitter } = require("node:events");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { PassThrough } = require("node:stream");
const test = require("node:test");
const {
  MAX_SCOPE_CONTROLLER_MESSAGE_BYTES,
  createComputerUseQuitCoordinator,
  createComputerUseScopeController,
  validateScopeRequest,
} = require("./computerUseScopeController.cjs");

function fakeControllerChild(onRequest) {
  const child = new EventEmitter();
  child.stdin = new PassThrough();
  child.stdout = new PassThrough();
  child.stderr = new PassThrough();
  child.exitCode = null;
  child.signalCode = null;
  child.kill = (signal) => {
    child.signalCode = signal;
    process.nextTick(() => child.emit("exit", null, signal));
  };
  let buffer = "";
  child.stdin.setEncoding("utf8");
  child.stdin.on("data", (chunk) => {
    buffer += chunk;
    while (buffer.includes("\n")) {
      const index = buffer.indexOf("\n");
      const line = buffer.slice(0, index);
      buffer = buffer.slice(index + 1);
      if (!line) {
        continue;
      }
      const request = JSON.parse(line);
      const result = onRequest(request);
      if (result?.protocolError) {
        child.stdout.write(
          `${JSON.stringify({
            id: request.id,
            ok: false,
            code: result.code,
            error: result.protocolError,
          })}\n`,
        );
        continue;
      }
      child.stdout.write(
        `${JSON.stringify({ id: request.id, ok: true, result })}\n`,
      );
    }
  });
  return child;
}

test("scope controller waits for handshake and reports recovery admission", async (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "scope-controller-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const requests = [];
  const children = [];
  const controller = createComputerUseScopeController({
    executablePath: "/signed/helper",
    leasePath: path.join(root, "scope.json"),
    overlaySocketPath: path.join(root, "overlay.sock"),
    spawnProcess(command, args, options) {
      requests.push({ command, args, options });
      const child = fakeControllerChild((request) => {
        assert.equal(request.operation, "handshake");
        return {
          admissionMode: "recovery-blocked",
          controllerGeneration: "generation-a",
          recovery: { status: "reconciliation" },
        };
      });
      children.push(child);
      return child;
    },
  });

  const admission = await controller.start();
  assert.equal(admission.mode, "recovery-blocked");
  assert.equal(admission.recovery.status, "reconciliation");
  assert.deepEqual(requests[0].args, [
    "scope-controller",
    "--lease-path",
    path.join(root, "scope.json"),
  ]);
  assert.equal(
    requests[0].options.env.MORPHEUS_COMPUTER_USE_OVERLAY_SOCKET_PATH,
    path.join(root, "overlay.sock"),
  );
  await controller.forceClose();
  assert.equal(children[0].signalCode, "SIGTERM");
});

test("scope controller preserves authoritative success facts", async (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "scope-controller-ok-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const controller = createComputerUseScopeController({
    executablePath: "/signed/helper",
    leasePath: path.join(root, "scope.json"),
    overlaySocketPath: path.join(root, "overlay.sock"),
    spawnProcess() {
      return fakeControllerChild((request) => {
        if (request.operation === "handshake") {
          return {
            admissionMode: "ready",
            controllerGeneration: "generation-ok",
            watcherEstablished: true,
          };
        }
        return {
          ok: true,
          tool: `computer.${request.operation}`,
          status: "completed",
          state: "ready",
        };
      });
    },
  });
  t.after(() => controller.forceClose());

  await controller.start();
  assert.deepEqual(await controller.request("observe", {
    scopeRef: "cua-scope-ok",
  }), {
    ok: true,
    tool: "computer.observe",
    status: "completed",
    state: "ready",
  });
});

test("scope controller performs only one controlled restart after a crash", async (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "scope-restart-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const children = [];
  const controller = createComputerUseScopeController({
    executablePath: "/signed/helper",
    leasePath: path.join(root, "scope.json"),
    overlaySocketPath: path.join(root, "overlay.sock"),
    spawnProcess() {
      const child = fakeControllerChild(() => ({
        admissionMode: "ready",
        controllerGeneration: `generation-${children.length}`,
        watcherEstablished: true,
      }));
      children.push(child);
      return child;
    },
  });
  controller.onCrash(() => {
    void controller.restartAfterCrash();
  });
  await controller.start();
  children[0].emit("exit", 1, null);
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(children.length, 2);
  children[1].emit("exit", 1, null);
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(children.length, 2);
});

test("scope controller blocks startup until the recovery watcher is established", async (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "scope-watcher-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const controller = createComputerUseScopeController({
    executablePath: "/signed/helper",
    leasePath: path.join(root, "scope.json"),
    overlaySocketPath: path.join(root, "overlay.sock"),
    spawnProcess() {
      return fakeControllerChild(() => ({
        admissionMode: "ready",
        controllerGeneration: "generation-a",
        watcherEstablished: false,
      }));
    },
  });

  const admission = await controller.start();
  assert.equal(admission.mode, "recovery-blocked");
  await controller.forceClose();
});

test("scope controller preserves unresolved cleanup after caller-terminal quit takeover", async (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "scope-close-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const events = [];
  const controller = createComputerUseScopeController({
    executablePath: "/signed/helper",
    leasePath: path.join(root, "scope.json"),
    overlaySocketPath: path.join(root, "overlay.sock"),
    spawnProcess() {
      const child = fakeControllerChild((request) => {
        events.push(request.operation);
        return request.operation === "handshake"
          ? {
              admissionMode: "ready",
              controllerGeneration: "generation-a",
              watcherEstablished: true,
            }
          : {
              flushed: true,
              takeoverAcknowledged: true,
              takeoverDurable: true,
              terminal: true,
              recoveryRequired: true,
              state: "stopped",
            };
      });
      const originalKill = child.kill;
      child.kill = (signal) => {
        events.push(`kill:${signal}`);
        originalKill(signal);
      };
      return child;
    },
  });

  await controller.start();
  const takeover = await controller.prepareQuitTakeover();
  assert.deepEqual(takeover, {
    acknowledged: true,
    controllerProcessGeneration: 1,
    terminal: true,
    recoveryRequired: true,
    disposition: "durable-quit-takeover",
    preparation: {
      flushed: true,
      takeoverAcknowledged: true,
      takeoverDurable: true,
      terminal: true,
      recoveryRequired: true,
      state: "stopped",
    },
  });
  assert.deepEqual(events, ["handshake", "prepareQuitTakeover"]);

  const closed = await controller.closeAfterTakeover(takeover);
  assert.deepEqual(closed, {
    closed: true,
    disposition: "durable-quit-takeover",
  });
  assert.deepEqual(events, [
    "handshake",
    "prepareQuitTakeover",
    "kill:SIGTERM",
  ]);
});

test("scope controller blocks close when durable quit takeover fails", async (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "scope-close-failed-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const signals = [];
  const controller = createComputerUseScopeController({
    executablePath: "/signed/helper",
    leasePath: path.join(root, "scope.json"),
    overlaySocketPath: path.join(root, "overlay.sock"),
    logger: { error() {}, warn() {} },
    spawnProcess() {
      const child = fakeControllerChild((request) =>
        request.operation === "handshake"
          ? {
              admissionMode: "ready",
              controllerGeneration: "generation-a",
              watcherEstablished: true,
            }
          : {
              protocolError: "Injected parent directory fsync failure",
              code: -32020,
            },
      );
      child.kill = (signal) => {
        signals.push(signal);
      };
      return child;
    },
  });

  await controller.start();
  const takeover = await controller.prepareQuitTakeover();
  assert.equal(takeover.acknowledged, false);
  assert.equal(takeover.error.code, -32020);
  assert.deepEqual(await controller.closeAfterTakeover(takeover), {
    closed: false,
    disposition: null,
    blocked: true,
  });
  assert.deepEqual(signals, []);
});

test("scope controller does not treat an unexpected child exit as handed off", async (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "scope-close-crash-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  let child;
  const controller = createComputerUseScopeController({
    executablePath: "/signed/helper",
    leasePath: path.join(root, "scope.json"),
    overlaySocketPath: path.join(root, "overlay.sock"),
    spawnProcess() {
      child = fakeControllerChild(() => ({
        admissionMode: "ready",
        controllerGeneration: "generation-a",
        watcherEstablished: true,
      }));
      return child;
    },
  });

  await controller.start();
  child.emit("exit", 1, null);
  await new Promise((resolve) => setImmediate(resolve));

  const takeover = await controller.prepareQuitTakeover();
  assert.equal(takeover.acknowledged, false);
  assert.equal(takeover.disposition, null);
  assert.deepEqual(await controller.closeAfterTakeover(takeover), {
    closed: false,
    disposition: null,
    blocked: true,
  });
});

test("quit coordinator coalesces repeated before-quit events and quits once after takeover", async () => {
  const events = [];
  let resolveTakeover;
  const takeoverPromise = new Promise((resolve) => {
    resolveTakeover = resolve;
  });
  const coordinator = createComputerUseQuitCoordinator({
    async prepareQuitTakeover() {
      events.push("prepare");
      return takeoverPromise;
    },
    async closeAfterTakeover(takeover) {
      events.push(`close:${takeover.disposition}`);
      return {
        closed: true,
        disposition: takeover.disposition,
      };
    },
    async closeOverlayBridge() {
      events.push("overlay-close");
    },
    async stopAppServer() {
      events.push("app-server-stop");
    },
    quitApp() {
      events.push("app-quit");
    },
    logger: { error() {} },
  });
  const firstEvent = { prevented: 0, preventDefault() { this.prevented += 1; } };
  const secondEvent = { prevented: 0, preventDefault() { this.prevented += 1; } };

  const first = coordinator.handleBeforeQuit(firstEvent);
  const second = coordinator.handleBeforeQuit(secondEvent);
  assert.equal(first, second);
  assert.equal(firstEvent.prevented, 1);
  assert.equal(secondEvent.prevented, 1);
  assert.deepEqual(events, ["prepare"]);

  resolveTakeover({
    acknowledged: true,
    terminal: false,
    disposition: "durable-quit-takeover",
  });
  const result = await first;
  assert.equal(result.allowed, true);
  assert.equal(coordinator.readyToExit, true);
  assert.deepEqual(events, [
    "prepare",
    "close:durable-quit-takeover",
    "overlay-close",
    "app-server-stop",
    "app-quit",
  ]);
  const finalEvent = { prevented: 0, preventDefault() { this.prevented += 1; } };
  const final = await coordinator.handleBeforeQuit(finalEvent);
  assert.equal(final.allowed, true);
  assert.equal(finalEvent.prevented, 0);
  assert.equal(events.filter((event) => event === "app-quit").length, 1);
});

test("durable takeover still permits one quit when the acknowledged child exits before close", async (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "scope-takeover-exit-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const events = [];
  let child;
  let crashNotifications = 0;
  const controller = createComputerUseScopeController({
    executablePath: "/signed/helper",
    leasePath: path.join(root, "scope.json"),
    overlaySocketPath: path.join(root, "overlay.sock"),
    spawnProcess() {
      child = fakeControllerChild((request) =>
        request.operation === "handshake"
          ? {
              admissionMode: "ready",
              controllerGeneration: "generation-a",
              watcherEstablished: true,
            }
          : {
              flushed: true,
              takeoverAcknowledged: true,
              takeoverDurable: true,
              terminal: false,
              state: "stopping",
            },
      );
      return child;
    },
  });
  controller.onCrash(() => {
    crashNotifications += 1;
  });
  await controller.start();
  const coordinator = createComputerUseQuitCoordinator({
    async prepareQuitTakeover() {
      const takeover = await controller.prepareQuitTakeover();
      child.emit("exit", 1, null);
      await new Promise((resolve) => setImmediate(resolve));
      return takeover;
    },
    closeAfterTakeover: (takeover) =>
      controller.closeAfterTakeover(takeover),
    async closeOverlayBridge() {
      events.push("overlay-close");
    },
    async stopAppServer() {
      events.push("app-server-stop");
    },
    quitApp() {
      events.push("app-quit");
    },
    logger: { error() {} },
  });
  const event = { prevented: 0, preventDefault() { this.prevented += 1; } };

  const result = await coordinator.handleBeforeQuit(event);

  assert.equal(result.allowed, true);
  assert.equal(event.prevented, 1);
  assert.equal(result.closed.disposition, "durable-quit-takeover");
  assert.equal(crashNotifications, 0);
  assert.deepEqual(events, [
    "overlay-close",
    "app-server-stop",
    "app-quit",
  ]);
});

test("quit coordinator remains blocked and keeps the controller alive when takeover durability fails", async () => {
  let closeCalls = 0;
  let quitCalls = 0;
  const errors = [];
  const coordinator = createComputerUseQuitCoordinator({
    async prepareQuitTakeover() {
      return {
        acknowledged: false,
        terminal: false,
        disposition: null,
        error: Object.assign(new Error("fsync failed"), { code: -32020 }),
      };
    },
    async closeAfterTakeover() {
      closeCalls += 1;
    },
    async closeOverlayBridge() {},
    async stopAppServer() {},
    quitApp() {
      quitCalls += 1;
    },
    logger: {
      error(...args) {
        errors.push(args);
      },
    },
  });
  const event = { prevented: 0, preventDefault() { this.prevented += 1; } };

  const result = await coordinator.handleBeforeQuit(event);

  assert.equal(result.blocked, true);
  assert.equal(event.prevented, 1);
  assert.equal(closeCalls, 0);
  assert.equal(quitCalls, 0);
  assert.equal(coordinator.readyToExit, false);
  assert.equal(coordinator.inProgress, false);
  assert.equal(errors.length, 1);
});

test("scope controller close is bounded when a child ignores TERM and KILL", async (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "scope-stubborn-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const signals = [];
  const errors = [];
  const controller = createComputerUseScopeController({
    executablePath: "/signed/helper",
    leasePath: path.join(root, "scope.json"),
    overlaySocketPath: path.join(root, "overlay.sock"),
    closeTimeoutMs: 5,
    logger: {
      error(message) {
        errors.push(message);
      },
      warn() {},
    },
    spawnProcess() {
      const child = fakeControllerChild(() => ({
        admissionMode: "ready",
        controllerGeneration: "generation-a",
        watcherEstablished: true,
      }));
      child.kill = (signal) => {
        signals.push(signal);
      };
      return child;
    },
  });

  await controller.start();
  await controller.forceClose();

  assert.deepEqual(signals, ["SIGTERM", "SIGKILL"]);
  assert.equal(controller.admission.mode, "recovery-blocked");
  assert.match(controller.admission.recovery.reason, /did-not-exit/);
  assert.equal(errors.length, 1);
});

test("scope request validation rejects arbitrary child commands and non-object payloads", () => {
  assert.throws(
    () => validateScopeRequest("exec", {}),
    /Unsupported Computer Use scope operation/,
  );
  assert.throws(
    () => validateScopeRequest("observe", []),
    /arguments must be an object/,
  );
  assert.doesNotThrow(() =>
    validateScopeRequest("observe", { scopeRef: "opaque" }),
  );
});

test("scope controller terminates child stdout that exceeds the bound without a newline", async (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "scope-oversize-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  let child;
  const controller = createComputerUseScopeController({
    executablePath: "/signed/helper",
    leasePath: path.join(root, "scope.json"),
    overlaySocketPath: path.join(root, "overlay.sock"),
    spawnProcess() {
      child = fakeControllerChild(() => undefined);
      child.stdin.removeAllListeners("data");
      return child;
    },
  });
  const started = controller.start();
  child.stdout.write(
    Buffer.alloc(MAX_SCOPE_CONTROLLER_MESSAGE_BYTES + 1, "x"),
  );
  await assert.rejects(started, /exited|closed|timed out/i);
  assert.equal(child.signalCode, "SIGTERM");
});

test("spawn error clears stale child and permits the single recovery attempt", async (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "scope-spawn-error-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  let attempts = 0;
  const controller = createComputerUseScopeController({
    executablePath: "/signed/helper",
    leasePath: path.join(root, "scope.json"),
    overlaySocketPath: path.join(root, "overlay.sock"),
    spawnProcess() {
      attempts += 1;
      const child =
        attempts === 1
          ? fakeControllerChild(() => ({}))
          : fakeControllerChild(() => ({
              admissionMode: "ready",
              controllerGeneration: "recovered",
              watcherEstablished: true,
            }));
      if (attempts === 1) {
        child.stdin.removeAllListeners("data");
        process.nextTick(() => child.emit("error", new Error("spawn failed")));
      }
      return child;
    },
  });
  await assert.rejects(controller.start(), /spawn failed/);
  const admission = await controller.restartAfterCrash();
  assert.equal(admission.mode, "ready");
  assert.equal(attempts, 2);
});
