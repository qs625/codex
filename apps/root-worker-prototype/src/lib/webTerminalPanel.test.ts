import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

import {
  createWebTerminalPanel,
  type WebTerminalEvent,
} from "./webTerminalPanel";

type RpcCall = { threadId: string; method: string; params: any };

type FakeRpc = {
  calls: RpcCall[];
  request: (threadId: string, method: string, params?: unknown) => Promise<unknown>;
  respond: (method: string, result: unknown) => void;
  failNext: (error: Error) => void;
};

function createFakeRpc(): FakeRpc {
  const calls: RpcCall[] = [];
  const pending = new Map<string, { resolve: (v: unknown) => void; reject: (e: Error) => void }>();
  let nextFailure: Error | null = null;
  return {
    calls,
    request(threadId, method, params) {
      const call = { threadId, method, params };
      calls.push(call);
      if (nextFailure) {
        const error = nextFailure;
        nextFailure = null;
        return Promise.reject(error);
      }
      return new Promise((resolve, reject) => {
        pending.set(method, { resolve, reject });
      });
    },
    respond(method, result) {
      const entry = pending.get(method);
      if (!entry) throw new Error(`no pending ${method}`);
      pending.delete(method);
      entry.resolve(result);
    },
    failNext(error) {
      nextFailure = error;
    },
  };
}

function userDescriptor(overrides: Record<string, unknown> = {}) {
  return {
    sessionId: "user:p1",
    generation: "g1",
    origin: "user" as const,
    threadId: null,
    commandItemId: null,
    processId: "p1",
    title: "",
    cwd: "/qs_bot",
    replayBase64: null,
    replayTruncated: false,
    replayThroughSequence: 0,
    size: { rows: 24, cols: 80 },
    canResize: true,
    canWrite: true,
    canTerminate: true,
    ...overrides,
  };
}

function modelDescriptor(overrides: Record<string, unknown> = {}) {
  return {
    sessionId: "model:t1:call1:p2",
    generation: "call1",
    origin: "model" as const,
    threadId: "t1",
    commandItemId: "call1",
    processId: "p2",
    title: "npm test",
    cwd: "/qs_bot",
    replayBase64: null,
    replayTruncated: false,
    replayThroughSequence: 0,
    size: null,
    canResize: false,
    canWrite: false,
    canTerminate: false,
    ...overrides,
  };
}

test("getState refreshes terminal/session/list on the thread socket", async () => {
  const rpc = createFakeRpc();
  const panel = createWebTerminalPanel({ threadClient: rpc });
  const promise = panel.getState("t1");
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(rpc.calls[0].method, "terminal/session/list");
  assert.deepEqual(rpc.calls[0].params, { threadId: "t1", userResumeTokens: [] });
  rpc.respond("terminal/session/list", { data: [userDescriptor()] });
  const state = await promise;
  assert.equal(state.tabs.length, 1);
  assert.equal(state.tabs[0].status, "running");
  assert.equal(state.error, null);
});

test("create starts a tty command/exec and streams command/exec notifications", async () => {
  const rpc = createFakeRpc();
  const events: WebTerminalEvent[] = [];
  const panel = createWebTerminalPanel({
    threadClient: rpc,
    shell: "/bin/bash",
    defaultCwd: "/qs_bot",
    onEvent: (event) => events.push(event),
  });
  const state = await panel.create({ threadId: "t1", size: { rows: 30, cols: 100 } });
  assert.equal(state.tabs.length, 1);
  const tab = state.tabs[0];
  assert.equal(tab.status, "starting");
  assert.equal(tab.cwd, "/qs_bot");
  const exec = rpc.calls.find((call) => call.method === "command/exec");
  assert.ok(exec);
  assert.deepEqual(exec!.params.command, ["/bin/bash"]);
  assert.equal(exec!.params.tty, true);
  assert.equal(exec!.params.disableTimeout, true);
  assert.equal(exec!.params.disableOutputCap, true);
  assert.deepEqual(exec!.params.size, { rows: 30, cols: 100 });
  assert.equal(exec!.params.processId, tab.processId);

  panel.handleNotification({
    threadId: "t1",
    notification: {
      method: "command/exec/started",
      params: { processId: tab.processId, generation: "gen-2", resumeToken: "tok" },
    },
  });
  let snapshot = events.at(-1) as any;
  assert.equal(snapshot.type, "snapshot");
  assert.equal(snapshot.state.tabs[0].status, "running");
  assert.equal(snapshot.state.tabs[0].generation, "gen-2");

  panel.handleNotification({
    threadId: "t1",
    notification: {
      method: "command/exec/outputDelta",
      params: {
        processId: tab.processId,
        generation: "gen-2",
        sequence: 1,
        deltaBase64: Buffer.from("hello").toString("base64"),
      },
    },
  });
  const delta = events.at(-1) as any;
  assert.equal(delta.type, "delta");
  assert.equal(delta.tabId, tab.id);
  assert.equal(delta.threadId, "t1");
  assert.equal(delta.tab.lastSequence, 1);
  assert.equal(delta.tab.backgroundActivity, false);

  panel.handleNotification({
    threadId: "t1",
    notification: {
      method: "command/exec/exited",
      params: { processId: tab.processId, generation: "gen-2", exitCode: 7 },
    },
  });
  snapshot = events.at(-1) as any;
  assert.equal(snapshot.state.tabs[0].status, "exited");
  assert.equal(snapshot.state.tabs[0].exitCode, 7);
});

test("write, resize and preferred size send the terminal RPCs with the tab target", async () => {
  const rpc = createFakeRpc();
  rpc.request = (threadId, method, params) => {
    rpc.calls.push({ threadId, method, params });
    return Promise.resolve(method === "terminal/session/list" ? { data: [] } : {});
  };
  const panel = createWebTerminalPanel({ threadClient: rpc });
  const state = await panel.create({ threadId: "t1", cwd: "/qs_bot" });
  const tab = state.tabs[0];
  panel.handleNotification({
    threadId: "t1",
    notification: {
      method: "command/exec/started",
      params: { processId: tab.processId, generation: "gen-2", resumeToken: "tok" },
    },
  });

  await panel.write({
    tabId: tab.id,
    deltaBase64: Buffer.from("ls\n").toString("base64"),
    threadId: "t1",
  });
  const write = rpc.calls.find((call) => call.method === "terminal/session/write");
  assert.ok(write);
  assert.equal(write!.threadId, "t1");
  assert.equal(write!.params.sessionId, tab.sessionId);
  assert.equal(write!.params.generation, "gen-2");
  assert.equal(write!.params.origin, "user");
  assert.equal(write!.params.resumeToken, "tok");
  assert.equal(write!.params.deltaBase64, Buffer.from("ls\n").toString("base64"));

  await panel.resize({ tabId: tab.id, size: { rows: 40, cols: 120 }, threadId: "t1" });
  const resize = rpc.calls.find((call) => call.method === "terminal/session/resize");
  assert.ok(resize);
  assert.deepEqual(resize!.params.size, { rows: 40, cols: 120 });

  await panel.updatePreferredSize({ threadId: "t1", size: { rows: 40, cols: 120 } });
  const preferred = rpc.calls.find((call) => call.method === "terminal/preferredSize/update");
  assert.deepEqual(preferred!.params, { threadId: "t1", size: { rows: 40, cols: 120 } });
});

test("closed and exited user tabs stop contributing resume tokens to session listings", async () => {
  const rpc = createFakeRpc();
  let listedSessions: unknown[] = [];
  rpc.request = (threadId, method, params) => {
    rpc.calls.push({ threadId, method, params });
    return Promise.resolve(
      method === "terminal/session/list" ? { data: listedSessions } : {},
    );
  };
  const panel = createWebTerminalPanel({ threadClient: rpc });
  const first = await panel.create({ threadId: "t1" });
  const firstTab = first.tabs[0];
  panel.handleNotification({
    threadId: "t1",
    notification: {
      method: "command/exec/started",
      params: { processId: firstTab.processId, generation: "g1", resumeToken: "tok-1" },
    },
  });
  const second = await panel.create({ threadId: "t1" });
  const secondTab = second.tabs.find((tab) => tab.id !== firstTab.id)!;
  panel.handleNotification({
    threadId: "t1",
    notification: {
      method: "command/exec/started",
      params: { processId: secondTab.processId, generation: "g2", resumeToken: "tok-2" },
    },
  });
  listedSessions = [
    userDescriptor({
      sessionId: firstTab.sessionId,
      generation: "g1",
      processId: firstTab.processId,
    }),
    userDescriptor({
      sessionId: secondTab.sessionId,
      generation: "g2",
      processId: secondTab.processId,
    }),
  ];

  await panel.getState("t1");
  const beforeClose = rpc.calls.filter((call) => call.method === "terminal/session/list").at(-1);
  assert.deepEqual(beforeClose!.params.userResumeTokens, ["tok-1", "tok-2"]);

  listedSessions = [
    userDescriptor({
      sessionId: secondTab.sessionId,
      generation: "g2",
      processId: secondTab.processId,
    }),
  ];
  await panel.close(firstTab.id, "t1");
  await panel.getState("t1");
  const afterClose = rpc.calls.filter((call) => call.method === "terminal/session/list").at(-1);
  assert.deepEqual(afterClose!.params.userResumeTokens, ["tok-2"]);

  panel.handleNotification({
    threadId: "t1",
    notification: {
      method: "command/exec/exited",
      params: { processId: secondTab.processId, generation: "g2", exitCode: 0 },
    },
  });
  listedSessions = [];
  await panel.getState("t1");
  const afterExit = rpc.calls.filter((call) => call.method === "terminal/session/list").at(-1);
  assert.deepEqual(afterExit!.params.userResumeTokens, []);
});

test("a sequence gap requests a session refresh and replays queued notifications", async () => {
  const rpc = createFakeRpc();
  const events: WebTerminalEvent[] = [];
  const panel = createWebTerminalPanel({
    threadClient: rpc,
    onEvent: (event) => events.push(event),
  });
  const state = await panel.create({ threadId: "t1" });
  const tab = state.tabs[0];
  panel.handleNotification({
    threadId: "t1",
    notification: {
      method: "command/exec/started",
      params: { processId: tab.processId, generation: "gen-2", resumeToken: "tok" },
    },
  });
  panel.handleNotification({
    threadId: "t1",
    notification: {
      method: "command/exec/outputDelta",
      params: {
        processId: tab.processId,
        generation: "gen-2",
        sequence: 1,
        deltaBase64: Buffer.from("a").toString("base64"),
      },
    },
  });
  // Sequence jumps from 1 to 3: the panel refreshes the session list.
  panel.handleNotification({
    threadId: "t1",
    notification: {
      method: "command/exec/outputDelta",
      params: {
        processId: tab.processId,
        generation: "gen-2",
        sequence: 3,
        deltaBase64: Buffer.from("c").toString("base64"),
      },
    },
  });
  await new Promise((resolve) => setTimeout(resolve, 0));
  const listCalls = rpc.calls.filter((call) => call.method === "terminal/session/list");
  assert.equal(listCalls.length, 1);
  // A notification that lands while the refresh is in flight is queued.
  panel.handleNotification({
    threadId: "t1",
    notification: {
      method: "command/exec/outputDelta",
      params: {
        processId: tab.processId,
        generation: "gen-2",
        sequence: 4,
        deltaBase64: Buffer.from("d").toString("base64"),
      },
    },
  });
  rpc.respond("terminal/session/list", {
    data: [userDescriptor({ processId: tab.processId, generation: "gen-2", replayBase64: Buffer.from("abc").toString("base64"), replayThroughSequence: 3 })],
  });
  await new Promise((resolve) => setTimeout(resolve, 0));
  const snapshot = events.at(-1) as any;
  assert.equal(snapshot.type, "snapshot");
  assert.equal(snapshot.state.tabs[0].lastSequence, 4);
  assert.equal(snapshot.state.tabs[0].hasSequenceGap, false);
});

test("model command terminals follow item/commandExecution/outputDelta and item/completed", async () => {
  const rpc = createFakeRpc();
  rpc.request = (threadId, method, params) => {
    rpc.calls.push({ threadId, method, params });
    if (method === "terminal/session/list") {
      return Promise.resolve({ data: [modelDescriptor()] });
    }
    return Promise.resolve({});
  };
  const events: WebTerminalEvent[] = [];
  const panel = createWebTerminalPanel({
    threadClient: rpc,
    onEvent: (event) => events.push(event),
  });
  await panel.getState("t1");
  assert.equal(rpc.calls[0].method, "terminal/session/list");

  panel.handleNotification({
    threadId: "t1",
    notification: {
      method: "item/commandExecution/outputDelta",
      params: {
        threadId: "t1",
        itemId: "call1",
        processId: "p2",
        sequence: 1,
        deltaBase64: Buffer.from("ok").toString("base64"),
      },
    },
  });
  const delta = events.at(-1) as any;
  assert.equal(delta.type, "delta");
  assert.equal(delta.tabId, "model:t1:call1:p2");
  assert.equal(delta.tab.lastSequence, 1);

  panel.handleNotification({
    threadId: "t1",
    notification: {
      method: "item/completed",
      params: { threadId: "t1", item: { type: "commandExecution", id: "call1", exitCode: 0 } },
    },
  });
  const snapshot = events.at(-1) as any;
  assert.equal(snapshot.state.tabs[0].status, "exited");
  assert.equal(snapshot.state.tabs[0].exitCode, 0);
});

test("focusCommand uses the live session and output cache, and unknown tabs fail", async () => {
  const rpc = createFakeRpc();
  rpc.request = (threadId, method, params) => {
    rpc.calls.push({ threadId, method, params });
    if (method === "terminal/session/list") {
      return Promise.resolve({ data: [modelDescriptor()] });
    }
    return Promise.resolve({});
  };
  const panel = createWebTerminalPanel({ threadClient: rpc });
  // Output that arrived before the user opened the live command.
  panel.handleNotification({
    threadId: "t1",
    notification: {
      method: "item/commandExecution/outputDelta",
      params: {
        threadId: "t1",
        itemId: "call1",
        processId: "p2",
        sequence: 1,
        deltaBase64: Buffer.from("cached\n").toString("base64"),
      },
    },
  });
  const focused = await panel.focusCommand({
    threadId: "t1",
    commandItemId: "call1",
    processId: "p2",
    command: "npm test",
    cwd: "/qs_bot",
    status: "running",
  });
  assert.equal(focused.tabId, "model:t1:call1:p2");
  assert.equal(focused.state.activeTabId, "model:t1:call1:p2");
  assert.ok(
    Buffer.from(focused.state.tabs[0].replayBase64, "base64").toString().includes("cached"),
  );
  await assert.rejects(
    () => panel.close("missing", "t1"),
    /Terminal tab not found/,
  );
  await assert.rejects(
    () =>
      panel.focusCommand({
        threadId: "t1",
        commandItemId: "unknown-call",
        command: "npm test",
        cwd: "/qs_bot",
        status: "completed",
      }),
    /Live command is no longer available/,
  );
});

test("a closed connection marks live tabs lost and a reconnect refreshes them", async () => {
  const rpc = createFakeRpc();
  rpc.request = (threadId, method, params) => {
    rpc.calls.push({ threadId, method, params });
    return Promise.resolve(method === "terminal/session/list" ? { data: [] } : {});
  };
  const events: WebTerminalEvent[] = [];
  const panel = createWebTerminalPanel({
    threadClient: rpc,
    onEvent: (event) => events.push(event),
  });
  const state = await panel.create({ threadId: "t1" });
  panel.handleNotification({
    threadId: "t1",
    notification: {
      method: "command/exec/started",
      params: { processId: state.tabs[0].processId, generation: "g", resumeToken: "tok" },
    },
  });
  panel.connectionChange("t1", false);
  const lost = events.at(-1) as any;
  assert.equal(lost.state.tabs[0].status, "lost");
  assert.match(lost.state.error, /connection closed/);
  panel.connectionChange("t1", true);
  await new Promise((resolve) => setTimeout(resolve, 0));
  const lists = rpc.calls.filter((call) => call.method === "terminal/session/list");
  assert.equal(lists.length, 1);
  await new Promise((resolve) => setTimeout(resolve, 0));
  const refreshed = events.at(-1) as any;
  assert.equal(refreshed.state.error, null);
});

test("dispose clears terminal state retained by every thread bucket", async () => {
  const rpc = createFakeRpc();
  rpc.request = (threadId, method, params) => {
    rpc.calls.push({ threadId, method, params });
    return Promise.resolve(method === "terminal/session/list" ? { data: [] } : {});
  };
  const panel = createWebTerminalPanel({ threadClient: rpc });
  const state = await panel.create({ threadId: "t1" });
  const closedTab = state.tabs[0];
  const created = await panel.create({ threadId: "t1" });
  const activeTab = created.tabs.find((tab) => tab.id !== closedTab.id)!;
  panel.handleNotification({
    threadId: "t1",
    notification: {
      method: "command/exec/started",
      params: { processId: activeTab.processId, generation: "g", resumeToken: "tok" },
    },
  });
  await panel.close(closedTab.id, "t1");
  const bucket = panel.panelForThread("t1") as any;
  assert.equal(bucket.userTerminalResumeTokens.size, 1);
  assert.ok(bucket.state.detachedSessionKeys.size > 0);

  panel.dispose();

  assert.equal(bucket.userTerminalResumeTokens.size, 0);
  assert.equal(bucket.state.detachedSessionKeys.size, 0);
});

test("an RPC failure surfaces on the panel error instead of falling back", async () => {
  const rpc = createFakeRpc();
  rpc.failNext(new Error("Cloud thread connection is not open; reconnect and retry."));
  const panel = createWebTerminalPanel({ threadClient: rpc });
  const state = await panel.getState("t1");
  assert.match(state.error ?? "", /not open/);
  assert.equal(rpc.calls[0].threadId, "t1");
});

test("web terminal shell uses the shared Electron terminal shell constants and helpers", () => {
  const source = readFileSync(
    new URL("./webTerminalPanel.ts", import.meta.url),
    "utf8",
  );
  assert.match(
    source,
    /from "\.\.\/\.\.\/electron\/terminalShellShared\.cjs"/,
    "webTerminalPanel must import the shared shell module",
  );
  for (const name of [
    "MAX_PENDING_TERMINAL_NOTIFICATIONS",
    "CLOSED_CONNECTION_ERROR",
    "REMOTE_NOT_CONNECTED_MESSAGE",
    "normalizeTerminalSize",
    "candidateProcessIdIsPlaceholder",
    "terminalControlThreadId",
    "terminalControlTarget",
    "cacheTerminalNotification",
    "terminalNotificationNeedsFallbackRefresh",
  ]) {
    assert.match(
      source,
      new RegExp(`\\b${name}\\b`),
      `${name} must come from the shared shell module`,
    );
  }
  // No local redefinition may drift from the shared module.
  assert.doesNotMatch(source, /const MAX_PENDING_TERMINAL_NOTIFICATIONS =/);
  assert.doesNotMatch(source, /const CLOSED_CONNECTION_ERROR =/);
  assert.doesNotMatch(source, /const REMOTE_NOT_CONNECTED_MESSAGE =/);
  assert.doesNotMatch(source, /function normalizeSize\(/);
  assert.doesNotMatch(source, /function candidateProcessIdIsPlaceholder\(/);
  assert.doesNotMatch(source, /function controlThreadId\(/);
  assert.doesNotMatch(source, /function controlTarget\(/);
  assert.doesNotMatch(source, /function cacheNotification\(/);
  assert.doesNotMatch(source, /function notificationNeedsFallbackRefresh\(/);
});
