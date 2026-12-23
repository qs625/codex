const test = require("node:test");
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");

const mainSource = readFileSync(join(__dirname, "main.cjs"), "utf8");
const preloadSource = readFileSync(join(__dirname, "preload.cjs"), "utf8");

test("desktop compact route delegates to threadTransport exactly once", () => {
  const route = mainSource.match(
    /ipcMain\.handle\("codex:compactThread",[\s\S]*?\n\}\);/,
  )?.[0];

  assert.ok(route);
  assert.match(
    route,
    /threadTransport\.request\(threadId, "thread\/compact\/start", \{/,
  );
  assert.match(route, /threadId,/);
  assert.equal(route.match(/threadTransport\.request\(/g)?.length, 1);
  assert.doesNotMatch(route, /isRemoteThread/);
  assert.doesNotMatch(route, /appServerClient\.request/);
});

test("preload exposes compactThread through its matching IPC channel", () => {
  assert.match(preloadSource, /\bunsubscribeThread compactThread getThreadGoal\b/);
});
