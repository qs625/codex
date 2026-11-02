"use strict";

const assert = require("node:assert/strict");
const crypto = require("node:crypto");
const fs = require("node:fs");
const net = require("node:net");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");
const {
  createComputerUseActivationBridgeClient,
  createComputerUseActivationBridgeServer,
} = require("./computerUseActivationBridge.cjs");

const secret = "a".repeat(64);
const source = windowFact(101, "com.example.source", 1001);
const target = windowFact(202, "com.example.target", 2002);

function windowFact(processIdentifier, bundleIdentifier, windowId) {
  return {
    processIdentifier,
    bundleIdentifier,
    windowId,
    geometry: { x: 10, y: 20, width: 800, height: 600 },
  };
}

async function fixture(t, options = {}) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "activation-bridge-"));
  const socketPath = path.join(root, "bridge.sock");
  const calls = [];
  const server = createComputerUseActivationBridgeServer({
    socketPath,
    secret,
    sourceWindowFact: () => source,
    activationAuthority: {
      cooperativeActivateExistingTarget(request) {
        calls.push(["activate", request]);
        return { ok: true, source: request.source, target: request.target };
      },
      restoreSourceApplication(request) {
        calls.push(["restore", request]);
        return { ok: true, source: request.source, target: request.target };
      },
    },
    ...options,
  });
  await server.start();
  t.after(async () => {
    await server.close();
    fs.rmSync(root, { recursive: true, force: true });
  });
  return { calls, server, socketPath };
}

test("activation bridge issues a one-use restore lease", async (t) => {
  const { calls, socketPath } = await fixture(t);
  const client = createComputerUseActivationBridgeClient({
    socketPath,
    secret,
  });
  const activated = await client.activate(target);
  assert.equal(activated.ok, true);
  assert.match(activated.leaseId, /^[0-9a-f-]{36}$/i);
  const terminal = await client.query(target, activated.actionId);
  assert.equal(terminal.ok, true);
  assert.equal(terminal.leaseId, activated.leaseId);
  const restored = await client.restore(target, activated.leaseId);
  assert.equal(restored.ok, true);
  assert.deepEqual(
    calls.map(([kind]) => kind),
    ["activate", "restore"],
  );
  const replay = await client.restore(target, activated.leaseId);
  assert.equal(replay.ok, true);
  assert.equal(replay.status, "restored");
  assert.equal(calls.length, 2);
});

test("activation bridge rejects a tampered request MAC", async (t) => {
  const { calls, socketPath } = await fixture(t);
  const response = await rawRequest(socketPath, {
    id: crypto.randomUUID(),
    version: 1,
    actionId: crypto.randomUUID(),
    issuedAtMs: Date.now(),
    mode: "activate",
    target,
    mac: "00".repeat(32),
  });
  assert.equal(response.ok, false);
  assert.equal(response.code, "activation-request-unauthorized");
  assert.equal(calls.length, 0);
});

test("activation bridge rejects expired and unknown-field requests", async (t) => {
  const now = Date.now();
  const { socketPath } = await fixture(t, { clock: () => now });
  const body = {
    version: 1,
    actionId: crypto.randomUUID(),
    issuedAtMs: now - 5_000,
    mode: "activate",
    target,
  };
  const expired = await rawRequest(socketPath, {
    id: crypto.randomUUID(),
    ...body,
    mac: mac(body),
  });
  assert.equal(expired.code, "activation-request-expired");
  const unknownBody = {
    ...body,
    actionId: crypto.randomUUID(),
    issuedAtMs: now,
  };
  const unknown = await rawRequest(socketPath, {
    id: crypto.randomUUID(),
    ...unknownBody,
    unexpected: true,
    mac: mac(unknownBody),
  });
  assert.equal(unknown.code, "activation-request-unknown-field");
});

test("closing the bridge destroys an idle client connection", async (t) => {
  const { server, socketPath } = await fixture(t);
  const socket = net.createConnection(socketPath);
  await new Promise((resolve, reject) => {
    socket.once("connect", resolve);
    socket.once("error", reject);
  });
  const clientClosed = new Promise((resolve) => socket.once("close", resolve));
  await Promise.race([
    server.close(),
    new Promise((_, reject) =>
      setTimeout(() => reject(new Error("bridge close timed out")), 250),
    ),
  ]);
  await clientClosed;
  assert.equal(socket.destroyed, true);
});

function mac(body) {
  return crypto
    .createHmac("sha256", secret)
    .update(JSON.stringify(body))
    .digest("hex");
}

async function rawRequest(socketPath, message) {
  return await new Promise((resolve, reject) => {
    const socket = net.createConnection(socketPath);
    let buffer = "";
    socket.setEncoding("utf8");
    socket.once("connect", () => {
      socket.write(`${JSON.stringify(message)}\n`);
    });
    socket.on("data", (chunk) => {
      buffer += chunk;
      const newline = buffer.indexOf("\n");
      if (newline >= 0) {
        socket.destroy();
        resolve(JSON.parse(buffer.slice(0, newline)));
      }
    });
    socket.once("error", reject);
  });
}
