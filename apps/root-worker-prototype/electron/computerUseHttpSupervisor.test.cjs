"use strict";

const assert = require("node:assert/strict");
const { EventEmitter } = require("node:events");
const { PassThrough } = require("node:stream");
const test = require("node:test");

const {
  COMPUTER_USE_HTTP_TOKEN_ENV,
  COMPUTER_USE_HTTP_URL_ENV,
  createComputerUseHttpSupervisor,
  __test: { COMPUTER_USE_HTTP_PORT_ENV },
} = require("./computerUseHttpSupervisor.cjs");

function fakeChild(pid) {
  const child = new EventEmitter();
  child.pid = pid;
  child.exitCode = null;
  child.signalCode = null;
  child.stdout = new PassThrough();
  child.stderr = new PassThrough();
  child.stdin = new PassThrough();
  child.kill = (signal) => {
    queueMicrotask(() => {
      child.signalCode = signal;
      child.emit("exit", null, signal);
    });
    return true;
  };
  return child;
}

function writeReady(child, instanceId) {
  child.stdout.write(
    `${JSON.stringify({ ready: true, pid: child.pid, instanceId })}\n`,
  );
}

test("starts one HTTP helper and admits only matching READY and health identity", async () => {
  const spawned = [];
  const child = fakeChild(4101);
  const supervisor = createComputerUseHttpSupervisor({
    executablePath: "/helper",
    reservePort: async () => 43123,
    randomToken: () => "t".repeat(32),
    spawnProcess(command, args, options) {
      spawned.push({ command, args, options });
      queueMicrotask(() => writeReady(child, "instance-a"));
      return child;
    },
    requestHealth: async () => ({ pid: 4101, instanceId: "instance-a" }),
  });

  const [first, second] = await Promise.all([
    supervisor.start(),
    supervisor.start(),
  ]);

  assert.equal(spawned.length, 1);
  assert.deepEqual(spawned[0].args, ["http-server"]);
  assert.deepEqual(spawned[0].options.stdio, ["pipe", "pipe", "pipe"]);
  assert.equal(spawned[0].options.env[COMPUTER_USE_HTTP_PORT_ENV], "43123");
  assert.equal(
    spawned[0].options.env[COMPUTER_USE_HTTP_TOKEN_ENV],
    "t".repeat(32),
  );
  assert.deepEqual(first, second);
  assert.equal(
    first[COMPUTER_USE_HTTP_URL_ENV],
    "http://127.0.0.1:43123/mcp",
  );
  assert.equal(first[COMPUTER_USE_HTTP_TOKEN_ENV], "t".repeat(32));
});

test("reaps a mismatched helper before retrying admission", async () => {
  const events = [];
  const children = [fakeChild(4102), fakeChild(4103)];
  const supervisor = createComputerUseHttpSupervisor({
    executablePath: "/helper",
    reservePort: async () => 43124,
    randomToken: () => "t".repeat(32),
    spawnProcess() {
      const child = children.shift();
      events.push(`spawn:${child.pid}`);
      child.once("exit", () => events.push(`exit:${child.pid}`));
      queueMicrotask(() => writeReady(child, `instance-${child.pid}`));
      return child;
    },
    requestHealth: async () =>
      events.includes("spawn:4103")
        ? { pid: 4103, instanceId: "instance-4103" }
        : { pid: 4102, instanceId: "mismatch" },
    healthPollIntervalMs: 1,
  });

  await supervisor.start();
  assert.ok(events.indexOf("exit:4102") < events.indexOf("spawn:4103"));
  assert.equal(supervisor.pid, 4103);
});

test("restart proves the old PID exited before spawning its replacement", async () => {
  const events = [];
  const children = [fakeChild(4103), fakeChild(4104)];
  const supervisor = createComputerUseHttpSupervisor({
    executablePath: "/helper",
    reservePort: async () => 43125,
    randomToken: () => "t".repeat(32),
    spawnProcess() {
      const child = children.shift();
      events.push(`spawn:${child.pid}`);
      child.kill = (signal) => {
        events.push(`kill:${child.pid}:${signal}`);
        queueMicrotask(() => {
          child.signalCode = signal;
          events.push(`exit:${child.pid}`);
          child.emit("exit", null, signal);
        });
        return true;
      };
      queueMicrotask(() => writeReady(child, `instance-${child.pid}`));
      return child;
    },
    requestHealth: async ({ healthUrl }) => {
      const pid = events.includes("spawn:4104") ? 4104 : 4103;
      return { pid, instanceId: `instance-${pid}`, healthUrl };
    },
  });

  await supervisor.start();
  await supervisor.restart();

  assert.ok(events.indexOf("exit:4103") < events.indexOf("spawn:4104"));
  assert.equal(supervisor.pid, 4104);
});

test("failed stop retains the exact child handle and can be retried", async () => {
  const child = fakeChild(4105);
  child.kill = () => true;
  const supervisor = createComputerUseHttpSupervisor({
    executablePath: "/helper",
    reservePort: async () => 43126,
    randomToken: () => "t".repeat(32),
    spawnProcess() {
      queueMicrotask(() => writeReady(child, "instance-4105"));
      return child;
    },
    requestHealth: async () => ({
      pid: 4105,
      instanceId: "instance-4105",
    }),
    closeTimeoutMs: 1,
  });
  await supervisor.start();

  await assert.rejects(
    supervisor.stop(),
    /did not exit/,
  );
  assert.equal(supervisor.pid, 4105);
  assert.deepEqual(supervisor.appServerEnvironment(), {
    [COMPUTER_USE_HTTP_URL_ENV]: "http://127.0.0.1:43126/mcp",
    [COMPUTER_USE_HTTP_TOKEN_ENV]: "t".repeat(32),
  });

  child.kill = (signal) => {
    queueMicrotask(() => {
      child.signalCode = signal;
      child.emit("exit", null, signal);
    });
    return true;
  };
  await supervisor.stop();
  assert.equal(supervisor.pid, null);
});

test("a proven stop releases the loopback port so the next start reserves a new one", async () => {
  const ports = [43128, 43129];
  const children = [fakeChild(4110), fakeChild(4111)];
  const supervisor = createComputerUseHttpSupervisor({
    executablePath: "/helper",
    reservePort: async () => ports.shift(),
    randomToken: () => "t".repeat(32),
    spawnProcess() {
      const child = children.shift();
      queueMicrotask(() => writeReady(child, `instance-${child.pid}`));
      return child;
    },
    requestHealth: async ({ healthUrl }) => {
      const pid = healthUrl.includes(":43128") ? 4110 : 4111;
      return { pid, instanceId: `instance-${pid}` };
    },
  });

  const first = await supervisor.start();
  assert.equal(first[COMPUTER_USE_HTTP_URL_ENV], "http://127.0.0.1:43128/mcp");
  await supervisor.stop();
  const second = await supervisor.start();
  assert.equal(second[COMPUTER_USE_HTTP_URL_ENV], "http://127.0.0.1:43129/mcp");
  await supervisor.stop();
});

test("start during stop waits for exact old exit and late old exit cannot clear replacement", async () => {
  const events = [];
  const first = fakeChild(4106);
  const second = fakeChild(4107);
  let releaseFirstExit;
  first.kill = (signal) => {
    events.push(`kill:${first.pid}:${signal}`);
    releaseFirstExit = () => {
      first.signalCode = signal;
      events.push(`exit:${first.pid}`);
      first.emit("exit", null, signal);
    };
    return true;
  };
  const children = [first, second];
  const supervisor = createComputerUseHttpSupervisor({
    executablePath: "/helper",
    reservePort: async () => 43127,
    randomToken: () => "t".repeat(32),
    spawnProcess() {
      const child = children.shift();
      events.push(`spawn:${child.pid}`);
      queueMicrotask(() => writeReady(child, `instance-${child.pid}`));
      return child;
    },
    requestHealth: async () => {
      const pid = events.includes("spawn:4107") ? 4107 : 4106;
      return { pid, instanceId: `instance-${pid}` };
    },
  });
  await supervisor.start();

  const stopping = supervisor.stop();
  const starting = supervisor.start();
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(events.filter((event) => event.startsWith("spawn:")), [
    "spawn:4106",
  ]);
  releaseFirstExit();
  await stopping;
  await starting;
  assert.equal(supervisor.pid, 4107);
  first.emit("exit", null, "SIGTERM");
  assert.equal(supervisor.pid, 4107);
});

test("spawn error rejects readiness immediately instead of waiting for the timeout", async () => {
  let spawns = 0;
  const failing = fakeChild(4201);
  failing.kill = () => {
    queueMicrotask(() => failing.emit("exit", null, "SIGTERM"));
    return true;
  };
  const healthy = fakeChild(4202);
  const supervisor = createComputerUseHttpSupervisor({
    executablePath: "/helper",
    reservePort: async () => 43126,
    randomToken: () => "t".repeat(32),
    readyTimeoutMs: 10_000,
    healthPollIntervalMs: 1,
    spawnProcess() {
      spawns += 1;
      if (spawns === 1) {
        queueMicrotask(() => {
          const error = new Error("spawn /helper ENOENT");
          error.code = "ENOENT";
          failing.emit("error", error);
        });
        return failing;
      }
      queueMicrotask(() => {
        writeReady(healthy, "instance-healthy");
      });
      return healthy;
    },
    requestHealth: async () => ({ pid: 4202, instanceId: "instance-healthy" }),
  });
  const started = Date.now();
  const env = await supervisor.start();
  assert.ok(env[COMPUTER_USE_HTTP_URL_ENV]);
  assert.equal(spawns, 2);
  assert.ok(
    Date.now() - started < 1000,
    `spawn failure took ${Date.now() - started}ms instead of failing fast`,
  );
  await supervisor.stop();
});
