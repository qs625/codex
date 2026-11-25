"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const { EventEmitter } = require("node:events");
const fs = require("node:fs");
const path = require("node:path");
const { createBrowserMcpTools } = require("./browserMcpTools.cjs");

const APP_UI_TAB_ID = "app-ui";

// A stub App main-window renderer: enough surface for every Browser action.
function appUiContents(overrides = {}) {
  const contents = new EventEmitter();
  const executed = [];
  let url = "file:///app/dist/index.html";
  Object.assign(contents, {
    isDestroyed: () => false,
    getURL: () => url,
    getTitle: () => "Morpheus",
    isLoading: () => false,
    isLoadingMainFrame: () => false,
    isDevToolsOpened: () => false,
    executeJavaScriptInIsolatedWorld: async (_world, sources) => {
      executed.push(sources[0].code);
      return { snapshotId: "snap", text: "Projects", elements: [], performed: true };
    },
    capturePage: async () => ({ isEmpty: () => false, toPNG: () => Buffer.from("png") }),
    debugger: {
      isAttached: () => false,
      attach() {},
      detach() {},
      on() {},
      off() {},
      sendCommand: async () => ({}),
    },
  });
  Object.assign(contents, overrides);
  return { contents, executed, setUrl: (next) => { url = next; } };
}

function makeTools({ threadAgentPaths = {}, appUi = appUiContents().contents, entries = () => [] } = {}) {
  const closes = [];
  const navigations = [];
  const tools = createBrowserMcpTools({
    entries,
    appUiWebContents: () => appUi,
    threadAgentPath: (threadId) => threadAgentPaths[threadId] ?? null,
    open: async () => { throw Object.assign(new Error("open must not be reached"), { code: "unexpected_open" }); },
    navigate: async (entry, url) => { navigations.push(url); },
    close: async (entry) => { closes.push(entry.tab.id); },
  });
  const owner = (threadId) => ({ threadId, signal: new AbortController().signal });
  return { tools, owner, closes, navigations };
}

test("app-ui is listed only for /self subtree threads, with a distinguishing type", async () => {
  const { tools, owner } = makeTools({
    threadAgentPaths: {
      self: "/self",
      child: "/self/owner_dev",
      reviewer: "/self/owner_dev/reviewer",
      psm: "/psm_analysis/x",
    },
  });
  for (const threadId of ["self", "child", "reviewer"]) {
    const { tabs } = await tools.callTool("browser", { action: "list" }, owner(threadId));
    assert.equal(tabs.length, 1, `${threadId} must see app-ui`);
    assert.equal(tabs[0].tabId, APP_UI_TAB_ID);
    assert.equal(tabs[0].type, "app_ui");
    assert.equal(tabs[0].title, "Morpheus");
    assert.equal(tabs[0].url, "file:///app/dist/index.html");
  }
  const { tabs } = await tools.callTool("browser", { action: "list" }, owner("psm"));
  assert.deepEqual(tabs, []);
});

test("a non-/self thread cannot reach app-ui by tab id", async () => {
  const { tools, owner } = makeTools({ threadAgentPaths: { psm: "/psm_analysis/x" } });
  for (const [action, args] of [
    ["snapshot", {}],
    ["evaluate", { code: "() => 1" }],
  ]) {
    await assert.rejects(
      tools.callTool("browser", { action, tabId: APP_UI_TAB_ID, ...args }, owner("psm")),
      { code: "tab_not_found" },
    );
  }
});

test("app-ui cannot be closed or navigated, and the App contents stay intact", async () => {
  const appUi = appUiContents();
  const { tools, owner, closes, navigations } = makeTools({
    threadAgentPaths: { self: "/self" },
    appUi: appUi.contents,
  });
  await assert.rejects(
    tools.callTool("browser", { action: "close", tabId: APP_UI_TAB_ID }, owner("self")),
    { code: "app_ui_not_closable" },
  );
  await assert.rejects(
    tools.callTool("browser", { action: "navigate", tabId: APP_UI_TAB_ID, url: "https://example.com" }, owner("self")),
    { code: "app_ui_not_navigable" },
  );
  assert.deepEqual(closes, []);
  assert.deepEqual(navigations, []);
  assert.equal(appUi.contents.isDestroyed(), false);
  assert.equal(appUi.contents.getURL(), "file:///app/dist/index.html");
});

test("open never reuses or overwrites app-ui", async () => {
  const appUi = appUiContents();
  const { tools, owner } = makeTools({
    threadAgentPaths: { self: "/self" },
    appUi: appUi.contents,
  });
  // With no matching owned tab, open must ask the adapter for a real tab
  // instead of returning app-ui.
  await assert.rejects(
    tools.callTool("browser", { action: "open", url: "https://example.com" }, owner("self")),
    { code: "unexpected_open" },
  );
  assert.equal(appUi.contents.getURL(), "file:///app/dist/index.html");
});

test("app-ui drives snapshot/evaluate/click/fill/press/scroll/screenshot on the App renderer", async () => {
  const appUi = appUiContents();
  const { tools, owner } = makeTools({
    threadAgentPaths: { self: "/self" },
    appUi: appUi.contents,
  });
  const ctx = owner("self");

  const snapshot = await tools.callTool("browser", { action: "snapshot", tabId: APP_UI_TAB_ID }, ctx);
  assert.equal(snapshot.type, "app_ui");
  assert.equal(snapshot.text, "Projects");
  assert.equal(snapshot.snapshotId, "snap");

  for (const [action, args] of [
    ["click", { snapshotId: "snap", ref: "e1" }],
    ["fill", { snapshotId: "snap", ref: "e1", text: "x" }],
    ["scroll", { direction: "down", pixels: 200 }],
  ]) {
    const result = await tools.callTool("browser", { action, tabId: APP_UI_TAB_ID, ...args }, ctx);
    assert.equal(result.type, "app_ui");
  }

  const pressed = await tools.callTool("browser", {
    action: "press", tabId: APP_UI_TAB_ID, snapshotId: "snap", ref: "e1", key: "Enter",
  }, ctx);
  assert.equal(pressed.type, "app_ui");

  const shot = await tools.callTool("browser", { action: "screenshot", tabId: APP_UI_TAB_ID }, ctx);
  assert.equal(shot.type, "app_ui");
  assert.equal(shot.screenshot.mimeType, "image/png");
  assert.ok(appUi.executed.length >= 4, "actions must run in the App renderer");
});

test("app-ui evaluate runs in the App renderer and returns its value", async () => {
  const appUi = appUiContents();
  const api = new EventEmitter();
  Object.assign(appUi.contents, { debugger: api });
  let attached = false;
  Object.assign(api, {
    isAttached: () => attached,
    attach() { attached = true; },
    detach() { attached = false; },
    async sendCommand(method, params) {
      if (method === "Page.getFrameTree") return { frameTree: { frame: { id: "app-frame" } } };
      if (method === "Page.createIsolatedWorld") {
        api.emit("message", {}, "Runtime.executionContextCreated", {
          context: { id: 7, uniqueId: "app-world", name: params.worldName, auxData: { frameId: "app-frame" } },
        }, "");
        return { executionContextId: 7 };
      }
      if (method === "Runtime.evaluate") {
        assert.equal(params.uniqueContextId, "app-world");
        return { result: { value: { resultText: '"Morpheus"', resultType: "json", truncated: false } } };
      }
      return {};
    },
  });
  const { tools, owner } = makeTools({
    threadAgentPaths: { self: "/self" },
    appUi: appUi.contents,
  });
  const result = await tools.callTool("browser", {
    action: "evaluate", tabId: APP_UI_TAB_ID, code: "() => document.title",
  }, owner("self"));
  assert.equal(result.type, "app_ui");
  assert.equal(result.resultText, '"Morpheus"');
  assert.equal(result.resultType, "json");
});

test("app-ui close releases a stuck evaluation lock without destroying the App", async () => {
  const appUi = appUiContents();
  const api = new EventEmitter();
  Object.assign(appUi.contents, { debugger: api });
  let attached = false;
  let releaseEvaluate;
  Object.assign(api, {
    isAttached: () => attached,
    attach() { attached = true; },
    detach() { attached = false; },
    async sendCommand(method, params) {
      if (method === "Page.getFrameTree") return { frameTree: { frame: { id: "app-frame" } } };
      if (method === "Page.createIsolatedWorld") {
        api.emit("message", {}, "Runtime.executionContextCreated", {
          context: { id: 9, uniqueId: "app-world", name: params.worldName, auxData: { frameId: "app-frame" } },
        }, "");
        return { executionContextId: 9 };
      }
      if (method === "Runtime.evaluate") {
        // The first evaluation never resolves (stuck); later ones succeed so
        // the post-recovery evaluate can be asserted.
        if (!releaseEvaluate) return new Promise((resolve) => { releaseEvaluate = resolve; });
        return { result: { value: { resultText: "1", resultType: "json", truncated: false } } };
      }
      return {};
    },
  });
  const { tools, owner } = makeTools({
    threadAgentPaths: { self: "/self" },
    appUi: appUi.contents,
  });
  const ctx = owner("self");
  const pending = tools.callTool("browser", {
    action: "evaluate", tabId: APP_UI_TAB_ID, code: "async () => 1",
  }, ctx).catch((error) => error);
  // Let the evaluation attach and start, then simulate an unconfirmed
  // termination so the lock is retained.
  await new Promise((resolve) => setTimeout(resolve, 10));
  api.emit("detach", {}, "target closed");
  const failed = await pending;
  assert.equal(failed.code, "execution_state_unknown");
  assert.match(failed.message, /Reload the Morpheus App window/);
  // Any further action is busy until the caller explicitly releases app-ui.
  await assert.rejects(
    tools.callTool("browser", { action: "snapshot", tabId: APP_UI_TAB_ID }, ctx),
    { code: "busy" },
  );
  const released = await tools.callTool("browser", { action: "close", tabId: APP_UI_TAB_ID }, ctx);
  assert.equal(released.closed, false);
  assert.equal(released.recovered, true);
  assert.equal(appUi.contents.isDestroyed(), false, "the App window must survive");
  assert.equal(api.isAttached(), false, "the retained debugger session must be released");
  // The lock is gone: normal actions work again.
  const after = await tools.callTool("browser", { action: "snapshot", tabId: APP_UI_TAB_ID }, ctx);
  assert.equal(after.type, "app_ui");
  // And evaluate works again, proving the debugger session is usable, not just
  // the tool-level lock.
  const again = await tools.callTool("browser", {
    action: "evaluate", tabId: APP_UI_TAB_ID, code: "() => 1",
  }, ctx);
  assert.equal(again.type, "app_ui");
  releaseEvaluate?.({ result: { value: { resultText: "1", resultType: "json", truncated: false } } });
});

test("every harness running the production adapter slice injects threadAgentPathById", () => {
  // The slice's `threadAgentPath` closure reads this binding, and app-ui
  // visibility is now resolved on the `list` path, so a harness that omits it
  // throws ReferenceError instead of returning tabs.
  const dir = __dirname;
  const harnesses = fs
    .readdirSync(dir)
    .filter((name) => name.endsWith(".cjs") && name !== "main.cjs" &&
      name !== "browserMcpAppUi.test.cjs")
    .filter((name) => {
      const source = fs.readFileSync(path.join(dir, name), "utf8");
      return source.includes("const browserMcpTools = createBrowserMcpTools(");
    });
  assert.ok(harnesses.length >= 2, `expected adapter harnesses, found ${harnesses}`);
  for (const name of harnesses) {
    const source = fs.readFileSync(path.join(dir, name), "utf8");
    assert.match(
      source,
      /threadAgentPathById\s*:/,
      `${name} runs the production adapter slice but does not inject threadAgentPathById`,
    );
  }
});

test("app-ui is never registered as an owned Browser tab", async () => {
  const appUi = appUiContents();
  const { tools, owner } = makeTools({
    threadAgentPaths: { self: "/self" },
    appUi: appUi.contents,
  });
  await tools.callTool("browser", { action: "snapshot", tabId: APP_UI_TAB_ID }, owner("self"));
  // isOwned takes a real panel tab; app-ui never produces one, so nothing is
  // tracked and no destroy listener was installed on the App contents.
  assert.equal(appUi.contents.listenerCount("destroyed"), 0);
});
