const test = require("node:test");
const assert = require("node:assert/strict");
const { EventEmitter } = require("node:events");
const { evaluateBrowserPage } = require("./browserMcpEvaluate.cjs");
const { createBrowserMcpTools } = require("./browserMcpTools.cjs");

function target({ busy = false, pending = false, terminationFails = false, terminationHangs = false, pauseAt, evaluateResponse, evaluateFailure } = {}) {
  const contents = new EventEmitter();
  const api = new EventEmitter();
  let attached = busy;
  const calls = [];
  let started, resolveRun, rejectRun, releaseStage;
  const running = new Promise(resolve => { started = resolve; });
  Object.assign(api, {
    isAttached: () => attached,
    attach() { attached = true; calls.push("attach"); },
    detach() { attached = false; calls.push("detach"); },
    async sendCommand(method, params) {
      calls.push({ method, params });
      if (method === pauseAt) {
        started();
        await new Promise(resolve => { releaseStage = resolve; });
      }
      if (method === "Page.getFrameTree") return { frameTree: { frame: { id: "main-frame" } } };
      if (method === "Page.createIsolatedWorld") {
        assert.equal(Object.hasOwn(params, "grantUniveralAccess"), false);
        api.emit("message", {}, "Runtime.executionContextCreated", {
          context: { id: 42, uniqueId: "unique-world", name: params.worldName, auxData: { frameId: "main-frame" } },
        }, "");
        return { executionContextId: 42 };
      }
      if (method === "Runtime.evaluate") {
        assert.equal(params.uniqueContextId, "unique-world");
        assert.equal(Object.hasOwn(params, "contextId"), false);
        assert.equal(Object.hasOwn(params, "timeout"), false);
        started();
        if (evaluateFailure) throw evaluateFailure;
        if (evaluateResponse) return evaluateResponse;
        if (pending) return new Promise((resolve, reject) => { resolveRun = resolve; rejectRun = reject; });
        return { result: { value: { resultText: '{"ok":true}', resultType: "json", truncated: false } } };
      }
      if (method === "Runtime.terminateExecution" && terminationFails) throw new Error("No acknowledgment");
      if (method === "Runtime.terminateExecution" && terminationHangs) return new Promise(() => {});
      return {};
    },
  });
  Object.assign(contents, {
    debugger: api, isDestroyed: () => false, isDevToolsOpened: () => false,
  });
  return { contents, calls, running, resolveRun: value => resolveRun(value),
    rejectRun: reason => rejectRun(reason),
    releaseStage: () => releaseStage(),
    takeOver: (reason = "replaced_with_devtools") => { api.emit("detach", {}, reason); attached = true; calls.push("external-session"); } };
}

test("evaluate targets a dedicated unique context without a listener or arbitrary target command", async () => {
  const { contents, calls } = target();
  const result = await evaluateBrowserPage(contents, { code: "() => document.title" },
    { signal: new AbortController().signal, checkReady() {} });
  assert.equal(result.resultText, '{"ok":true}');
  assert.deepEqual(calls.filter(item => typeof item === "string"), ["attach", "detach"]);
  assert.deepEqual(calls.filter(item => item.method).map(item => item.method),
    ["Page.getFrameTree", "Runtime.enable", "Page.createIsolatedWorld", "Runtime.evaluate"]);
  assert.equal(contents.listenerCount("did-start-navigation"), 0);
});

test("existing debugger is never borrowed, terminated or detached", async () => {
  const { contents, calls } = target({ busy: true });
  await assert.rejects(evaluateBrowserPage(contents, { code: "() => 1" },
    { signal: new AbortController().signal, checkReady() {} }), { code: "debugger_busy" });
  assert.deepEqual(calls, []);
});

test("only the owned deadline reports timeout and confirms termination", async () => {
  const { contents, calls } = target({ pending: true });
  await assert.rejects(evaluateBrowserPage(contents, { code: "() => { while(true) {} }" },
    { signal: new AbortController().signal, checkReady() {}, timeoutMs: 10 }), { code: "script_timeout" });
  assert.equal(calls.filter(item => item.method === "Runtime.terminateExecution").length, 1);
  assert.equal(calls.at(-1), "detach");
});

test("exception text cannot impersonate an owned timeout", async () => {
  for (const options of [
    { evaluateFailure: new Error("Execution terminated") },
    { evaluateResponse: { exceptionDetails: { exception: { description: "Execution timed out" } } } },
    { evaluateResponse: { result: { value: { error: { code: "script_error", message: "Execution terminated" } } } } },
  ]) {
    const { contents, calls } = target(options);
    await assert.rejects(evaluateBrowserPage(contents, { code: "() => 1" },
      { signal: new AbortController().signal, checkReady() {} }),
      { code: options.evaluateFailure ? "execution_state_unknown" : "script_error" });
    assert.equal(calls.some(item => item.method === "Runtime.terminateExecution"), false);
    contents.emit("destroyed");
  }
});

test("cancel pending evaluation terminates only our session; failed termination is explicit", async () => {
  for (const terminationFails of [false, true]) {
    const { contents, calls, running } = target({ pending: true, terminationFails });
    const controller = new AbortController();
    const operation = evaluateBrowserPage(contents, { code: "async () => new Promise(() => {})" },
      { signal: controller.signal, checkReady() {} });
    await running;
    controller.abort();
    await assert.rejects(operation, { code: terminationFails ? "execution_state_unknown" : "cancelled" });
    assert.equal(calls.filter(item => item.method === "Runtime.terminateExecution").length, 1);
    if (terminationFails) {
      assert.equal(contents.debugger.isAttached(), true);
      contents.emit("destroyed");
      await new Promise(resolve => setImmediate(resolve));
    }
    assert.equal(calls.at(-1), "detach");
  }
});

test("navigation invalidates a pending context without terminating the new document", async () => {
  const { contents, calls, running } = target({ pending: true });
  const operation = evaluateBrowserPage(contents, { code: "async () => new Promise(() => {})" },
    { signal: new AbortController().signal, checkReady() {} });
  await running;
  contents.emit("did-start-navigation", { isMainFrame: true, isSameDocument: false });
  await assert.rejects(operation, { code: "navigation_changed" });
  assert.equal(calls.some(item => item.method === "Runtime.terminateExecution"), false);
  assert.equal(calls.at(-1), "detach");
});

test("a replaced debugger session is never detached or terminated by evaluation cleanup", async () => {
  for (const reason of ["replaced_with_devtools", "canceled_by_user", "target closed"]) {
    const { contents, calls, running, takeOver } = target({ pending: true });
    const operation = evaluateBrowserPage(contents, { code: "async () => new Promise(() => {})" },
      { signal: new AbortController().signal, checkReady() {} });
    await running;
    takeOver(reason);
    await assert.rejects(operation, { code: "execution_state_unknown" });
    assert.equal(contents.debugger.isAttached(), true);
    assert.equal(calls.at(-1), "external-session");
    assert.equal(calls.some(item => item.method === "Runtime.terminateExecution"), false);
    contents.emit("destroyed");
  }
});

test("session loss before deadline retains the tools lock until destruction", async () => {
  const { contents, running, takeOver, rejectRun, calls } = target({ pending: true });
  Object.assign(contents, {
    getURL: () => "https://fixture/", getTitle: () => "fixture",
    isLoading: () => false, isLoadingMainFrame: () => false,
    executeJavaScriptInIsolatedWorld: async () => ({ elements: [] }),
  });
  const entry = { tab: { id: "owned", state: { threadId: "A" }, view: { webContents: contents } } };
  let finishClose, closeCalls = 0, failClose = true;
  const tools = createBrowserMcpTools({
    entries: () => [entry], open: async () => entry,
    close: async candidate => {
      assert.equal(candidate, entry);
      closeCalls++;
      if (failClose) throw new Error("Close failed");
      contents.emit("destroyed");
      await new Promise(resolve => { finishClose = resolve; });
    },
  });
  const context = { threadId: "A", signal: new AbortController().signal };
  await tools.callTool("browser", { action: "open", url: "https://fixture/" }, context);
  const operation = tools.callTool("browser", { action: "evaluate", tabId: "owned", code: "() => 1" }, context);
  await running;
  takeOver();
  rejectRun(new Error("Debugger detached"));
  await assert.rejects(operation, { code: "execution_state_unknown" });
  await assert.rejects(tools.callTool("browser", { action: "snapshot", tabId: "owned" }, context), { code: "busy" });
  await assert.rejects(tools.callTool("browser", { action: "close", tabId: "owned" }, context), /Close failed/);
  await assert.rejects(tools.callTool("browser", { action: "snapshot", tabId: "owned" }, context), { code: "busy" });
  failClose = false;
  const closing = tools.callTool("browser", { action: "close", tabId: "owned" }, context);
  await new Promise(resolve => setImmediate(resolve));
  await assert.rejects(tools.callTool("browser", { action: "close", tabId: "owned" }, context), { code: "tab_not_found" });
  await assert.rejects(tools.callTool("browser", { action: "open", url: "https://fixture/" }, context), { code: "busy" });
  assert.equal(closeCalls, 2); // one failed attempt, one pending; no duplicate close
  finishClose();
  assert.equal((await closing).closed, true);
  await new Promise(resolve => setImmediate(resolve));
  await assert.rejects(tools.callTool("browser", { action: "snapshot", tabId: "owned" }, context), { code: "tab_not_found" });
  assert.equal(calls.at(-1), "external-session");
});

test("detach during proven tab destruction reports tab_closed rather than unknown", async () => {
  for (const alreadyDestroyed of [false, true]) {
    const { contents, running } = target({ pending: true });
    const operation = evaluateBrowserPage(contents, { code: "() => 1" },
      { signal: new AbortController().signal, checkReady() {} });
    await running;
    contents.isDestroyed = () => alreadyDestroyed;
    contents.debugger.emit("detach", {}, "target closed");
    if (!alreadyDestroyed) {
      contents.isDestroyed = () => true;
      contents.emit("destroyed");
    }
    await assert.rejects(operation, { code: "tab_closed" });
  }
});

test("detach retains the tools lock before abort, deadline or response can race", async () => {
  for (const mode of ["abort", "deadline", "response"]) {
    const { contents, running, takeOver, resolveRun, calls } = target({ pending: true });
    Object.assign(contents, {
      getURL: () => "https://fixture/", getTitle: () => "fixture",
      isLoading: () => false, isLoadingMainFrame: () => false,
      executeJavaScriptInIsolatedWorld: async () => ({ elements: [] }),
    });
    const entry = { tab: { id: "owned", state: { threadId: "A" }, view: { webContents: contents } } };
    const tools = createBrowserMcpTools({
      entries: () => [entry], open: async () => entry,
      evaluateTimeoutMs: mode === "deadline" ? 5 : 1500,
    });
    const controller = new AbortController();
    const context = { threadId: "A", signal: controller.signal };
    await tools.callTool("browser", { action: "open", url: "https://fixture/" }, context);
    const operation = tools.callTool("browser", { action: "evaluate", tabId: "owned", code: "() => 1" }, context);
    await running;
    takeOver("target closed");
    if (mode === "abort") controller.abort();
    if (mode === "response") resolveRun({ result: { value: { resultText: "1", resultType: "json", truncated: false } } });
    await assert.rejects(operation, { code: "execution_state_unknown" });
    const fresh = { threadId: "A", signal: new AbortController().signal };
    await assert.rejects(tools.callTool("browser", { action: "snapshot", tabId: "owned" }, fresh), { code: "busy" });
    contents.emit("destroyed");
    await new Promise(resolve => setImmediate(resolve));
    await assert.rejects(tools.callTool("browser", { action: "snapshot", tabId: "owned" }, fresh), { code: "tab_not_found" });
    assert.equal(calls.at(-1), "external-session");
  }
});

test("abort/navigation during protocol setup prevents execution after the old command settles", async () => {
  for (const pauseAt of ["Page.getFrameTree", "Page.createIsolatedWorld"]) {
    for (const abort of [false, true]) {
      const { contents, calls, running, releaseStage } = target({ pauseAt });
      const controller = new AbortController();
      const operation = evaluateBrowserPage(contents, { code: "() => document.title='BAD'" },
        { signal: controller.signal, checkReady() {} });
      await running;
      if (abort) controller.abort();
      else contents.emit("did-start-navigation", { isMainFrame: true, isSameDocument: false });
      await assert.rejects(operation, { code: abort ? "cancelled" : "navigation_changed" });
      releaseStage();
      await new Promise(resolve => setImmediate(resolve));
      assert.equal(calls.some(item => ["Runtime.evaluate", "Runtime.terminateExecution"].includes(item.method)), false);
    }
  }
});

test("an unacknowledged termination retains busy and session until execution actually settles", async () => {
  const { contents, calls, running, resolveRun } = target({ pending: true, terminationHangs: true });
  const controller = new AbortController();
  let retained, released = false;
  const operation = evaluateBrowserPage(contents, { code: "async () => new Promise(() => {})" },
    { signal: controller.signal, checkReady() {}, retainBusy: settled => {
      retained = settled;
      void settled.then(() => { released = true; });
    } });
  await running;
  const start = Date.now();
  controller.abort();
  await assert.rejects(operation, { code: "execution_state_unknown" });
  assert.ok(Date.now() - start < 1000);
  assert.ok(retained);
  assert.equal(released, false);
  assert.equal(contents.debugger.isAttached(), true);
  resolveRun({ result: { value: {} } });
  await retained;
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(released, true);
  assert.equal(calls.at(-1), "detach");
});

test("unknown execution keeps the owning thread busy until document replacement", async () => {
  const { contents, calls, takeOver, rejectRun } = target({ pending: true, terminationFails: true });
  Object.assign(contents, {
    getURL: () => "https://fixture/", getTitle: () => "fixture",
    isLoading: () => false, isLoadingMainFrame: () => false,
    executeJavaScriptInIsolatedWorld: async () => ({ elements: [] }),
  });
  const entry = { tab: { id: "owned", state: { threadId: "A" }, view: { webContents: contents } } };
  const tools = createBrowserMcpTools({
    entries: () => [entry], open: async () => entry, evaluateTimeoutMs: 10,
  });
  const context = { threadId: "A", signal: new AbortController().signal };
  await tools.callTool("browser", { action: "open", url: "https://fixture/" }, context);
  await assert.rejects(tools.callTool("browser", {
    action: "evaluate", tabId: "owned", code: "() => 1",
  }, context), { code: "execution_state_unknown" });
  await assert.rejects(tools.callTool("browser", {
    action: "snapshot", tabId: "owned",
  }, context), { code: "busy" });
  contents.emit("did-start-navigation", { isMainFrame: true, isSameDocument: false });
  await new Promise(resolve => setImmediate(resolve));
  await assert.rejects(tools.callTool("browser", {
    action: "snapshot", tabId: "owned",
  }, context), { code: "busy" });
  takeOver();
  rejectRun(new Error("Debugger detached"));
  await new Promise(resolve => setImmediate(resolve));
  await assert.rejects(tools.callTool("browser", {
    action: "snapshot", tabId: "owned",
  }, context), { code: "busy" });
  assert.equal(contents.debugger.isAttached(), true);
  contents.emit("did-navigate");
  await new Promise(resolve => setImmediate(resolve));
  await tools.callTool("browser", { action: "snapshot", tabId: "owned" }, context);
  assert.equal(contents.debugger.isAttached(), true);
  assert.equal(calls.at(-1), "external-session");
});

test("evaluate rejects caller identity/targets, excessive code and App/manual/cross-thread tabs before execution", async () => {
  let executions = 0;
  const owned = { id: "owned", state: { threadId: "B" }, view: { webContents: {
    once() {},
    getURL: () => "https://fixture/", getTitle: () => "fixture", isDestroyed: () => false,
    isLoading: () => false, isLoadingMainFrame: () => false,
    executeJavaScriptInIsolatedWorld: async () => ({ elements: [] }),
    debugger: { attach() { executions++; } },
  } } };
  const manual = { id: "app-renderer", state: { threadId: "A" } };
  const tools = createBrowserMcpTools({ entries: () => [{ tab: owned }, { tab: manual }], open: async () => ({ tab: owned }) });
  const context = threadId => ({ threadId, signal: new AbortController().signal });
  await tools.callTool("browser", { action: "open", url: "https://fixture/" }, context("B"));
  for (const tabId of ["owned", "app-renderer", "unknown"]) {
    await assert.rejects(tools.callTool("browser", { action: "evaluate", tabId, code: "() => 1" }, context("A")),
      { code: "tab_not_found" });
  }
  for (const extra of [{ threadId: "B" }, { targetId: "app-renderer" }, { code: "x".repeat(16385) }]) {
    await assert.rejects(tools.callTool("browser", { action: "evaluate", tabId: "owned", code: "() => 1", ...extra }, context("B")),
      { code: "invalid_arguments" });
  }
  await assert.rejects(tools.callTool("browser", { action: "snapshot", tabId: "owned", code: "() => 1" }, context("B")),
    { code: "invalid_arguments" });
  assert.equal(executions, 0);
});
