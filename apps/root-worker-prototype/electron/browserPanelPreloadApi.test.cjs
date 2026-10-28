const assert = require("node:assert/strict");
const test = require("node:test");

const {
  createBrowserPanelPreloadApi,
} = require("./browserPanelPreloadApi.cjs");

test("create waits for the pending visible-surface handshake", async () => {
  const calls = [];
  let acknowledgeShow;
  const showAcknowledged = new Promise((resolve) => {
    acknowledgeShow = resolve;
  });
  const api = createBrowserPanelPreloadApi({
    invoke(channel, payload) {
      calls.push({ channel, payload });
      return channel === "codex:browser:show"
        ? showAcknowledged
        : Promise.resolve({ activeTabId: "created" });
    },
  });

  const show = api.showBrowserView({
    surfaceId: "browser-surface-1",
    width: 400,
    height: 900,
  });
  const create = api.createBrowserTab({
    target: "http://127.0.0.1:18765/spec.html",
    activate: true,
  });

  await Promise.resolve();
  assert.deepEqual(
    calls.map((call) => call.channel),
    ["codex:browser:show"],
  );

  acknowledgeShow({ activeTabId: "existing" });
  await show;
  await create;
  assert.deepEqual(
    calls.map((call) => call.channel),
    ["codex:browser:show", "codex:browser:newTab"],
  );
});

test("create remains available when no show handshake is pending", async () => {
  const calls = [];
  const api = createBrowserPanelPreloadApi({
    invoke(channel, payload) {
      calls.push({ channel, payload });
      return Promise.resolve({ activeTabId: "created" });
    },
  });

  await api.createBrowserTab({ activate: false });

  assert.deepEqual(
    calls.map((call) => call.channel),
    ["codex:browser:newTab"],
  );
});

test("a rejected show does not poison later tab creation", async () => {
  const calls = [];
  const showError = new Error("show failed");
  const api = createBrowserPanelPreloadApi({
    invoke(channel, payload) {
      calls.push({ channel, payload });
      return channel === "codex:browser:show"
        ? Promise.reject(showError)
        : Promise.resolve({ activeTabId: "created" });
    },
  });

  await assert.rejects(
    api.showBrowserView({ surfaceId: "browser-surface-1" }),
    showError,
  );
  await api.createBrowserTab({ activate: false });

  assert.deepEqual(
    calls.map((call) => call.channel),
    ["codex:browser:show", "codex:browser:newTab"],
  );
});
