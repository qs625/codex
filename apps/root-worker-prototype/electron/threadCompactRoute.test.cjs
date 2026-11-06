const test = require("node:test");
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");

const mainSource = readFileSync(join(__dirname, "main.cjs"), "utf8");
const preloadSource = readFileSync(join(__dirname, "preload.cjs"), "utf8");

test("desktop compact route invokes thread/compact/start exactly once", () => {
  const route = mainSource.match(
    /ipcMain\.handle\("codex:compactThread",[\s\S]*?\n\}\);/,
  )?.[0];

  assert.ok(route);
  assert.match(route, /appServerClient\.request\("thread\/compact\/start", \{/);
  assert.match(route, /threadId,/);
  assert.equal(
    route.match(/appServerClient\.request\("thread\/compact\/start"/g)?.length,
    1,
  );
});

test("preload exposes compactThread through its matching IPC channel", () => {
  assert.match(preloadSource, /\bunsubscribeThread compactThread getThreadGoal\b/);
});
