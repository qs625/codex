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
  await controller.close({ force: true });
  assert.equal(children[0].signalCode, "SIGTERM");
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
  await controller.close({ force: true });
});

test("scope controller close preserves a nonterminal quit takeover until it terminalizes", async (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "scope-close-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const events = [];
  let quitAttempts = 0;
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
          : ++quitAttempts === 1
            ? { flushed: true, terminal: false, state: "reconciliation" }
            : { flushed: true, terminal: true, state: "stopped" };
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
  const pending = await controller.close();
  assert.deepEqual(pending, {
    closed: false,
    terminal: false,
    preparation: {
      flushed: true,
      terminal: false,
      state: "reconciliation",
    },
  });
  assert.deepEqual(events, ["handshake", "prepareQuit"]);

  const closed = await controller.close();
  assert.deepEqual(closed, { closed: true, terminal: true });
  assert.deepEqual(events, [
    "handshake",
    "prepareQuit",
    "prepareQuit",
    "kill:SIGTERM",
  ]);
});

test("scope controller close does not treat an unexpected child exit as safely closed", async (t) => {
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

  assert.deepEqual(await controller.close(), {
    closed: false,
    terminal: false,
  });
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
  await controller.close({ force: true });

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
