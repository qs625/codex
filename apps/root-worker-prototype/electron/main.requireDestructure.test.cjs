// Static guard against a class of desktop crash we already hit once:
// `codex:terminal:create` threw `ReferenceError: terminalSessionKey is not
// defined` because `main.cjs` used an export of `terminalPanel.cjs` that the
// destructuring require forgot to import (T66-172 bucket refactor). These
// tests read the sources and verify every referenced export of a locally
// required module is actually destructured into scope.
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const test = require("node:test");

const MAIN_PATH = join(__dirname, "main.cjs");

function readMain() {
  return readFileSync(MAIN_PATH, "utf8");
}

function parseDestructuredRequires(source) {
  const re = /const\s*\{([^{}]*)\}\s*=\s*require\(\s*["'](\.\/[^"']+)["']\s*\)/g;
  const byModule = new Map();
  const spans = [];
  let match;
  while ((match = re.exec(source))) {
    const names = match[1]
      .split(",")
      .map((entry) => entry.trim().split(":")[0].trim())
      .filter(Boolean);
    if (!byModule.has(match[2])) {
      byModule.set(match[2], new Set());
    }
    for (const name of names) {
      byModule.get(match[2]).add(name);
    }
    spans.push([match.index, match.index + match[0].length]);
  }
  return { byModule, spans };
}

function exportsOf(moduleSpecifier) {
  const source = readFileSync(join(__dirname, moduleSpecifier.slice(2)), "utf8");
  const match = source.match(/module\.exports\s*=\s*\{([\s\S]*?)\};/);
  assert.ok(match, `${moduleSpecifier} must expose an object literal module.exports`);
  return match[1]
    .split(",")
    .map((entry) => entry.trim().split(":")[0].trim())
    .filter(Boolean);
}

function bodyWithoutRequires(source, spans) {
  let body = source;
  for (const [start, end] of [...spans].sort((a, b) => b[0] - a[0])) {
    body = body.slice(0, start) + body.slice(end);
  }
  return body;
}

function referencedNames(source, names) {
  const found = [];
  for (const name of names) {
    const re = new RegExp(`(?<![\\w$.])${name}\\b`, "g");
    if (re.test(source)) {
      found.push(name);
    }
  }
  return found;
}

test("main.cjs destructures every terminalPanel.cjs export it references", () => {
  const source = readMain();
  const { byModule, spans } = parseDestructuredRequires(source);
  const destructured = byModule.get("./terminalPanel.cjs") ?? new Set();
  const body = bodyWithoutRequires(source, spans);
  const exports = exportsOf("./terminalPanel.cjs");
  const missing = referencedNames(body, exports).filter(
    (name) => !destructured.has(name),
  );
  assert.deepEqual(
    missing,
    [],
    `main.cjs references terminalPanel.cjs exports without importing them: ${missing.join(", ")}`,
  );
});

test("main.cjs terminal:create and bucket wiring use imported names", () => {
  const source = readMain();
  const { byModule } = parseDestructuredRequires(source);
  const destructured = byModule.get("./terminalPanel.cjs") ?? new Set();
  // The two names that were missed by T66-172 must stay imported.
  assert.ok(destructured.has("addUserTerminal"), "addUserTerminal must be imported");
  assert.ok(destructured.has("terminalSessionKey"), "terminalSessionKey must be imported");

  const createStart = source.indexOf('ipcMain.handle("codex:terminal:create"');
  assert.ok(createStart > 0, "terminal:create handler must exist");
  const createEnd = source.indexOf('ipcMain.handle("codex:terminal:select"', createStart);
  assert.ok(createEnd > createStart, "terminal:select handler must follow terminal:create");
  const createSource = source.slice(createStart, createEnd);
  assert.match(createSource, /addUserTerminal\(panel\.state, descriptor\)/);

  const bucketsStart = source.indexOf("function terminalPanelBucketsForWindow(");
  const bucketsEnd = source.indexOf("function terminalPanelForThread(", bucketsStart);
  assert.ok(bucketsStart > 0 && bucketsEnd > bucketsStart, "bucket wiring must exist");
  assert.match(
    source.slice(bucketsStart, bucketsEnd),
    /sessionKey:\s*terminalSessionKey/,
  );
});

test("main.cjs destructures every export it references from local modules", () => {
  const source = readMain();
  const { byModule, spans } = parseDestructuredRequires(source);
  const body = bodyWithoutRequires(source, spans);
  const issues = [];
  for (const [moduleSpecifier, destructured] of byModule) {
    for (const name of exportsOf(moduleSpecifier)) {
      if (destructured.has(name)) {
        continue;
      }
      if (referencedNames(body, [name]).length > 0) {
        issues.push(`${moduleSpecifier}: ${name}`);
      }
    }
  }
  assert.deepEqual(
    issues,
    [],
    `main.cjs references local module exports without importing them: ${issues.join(", ")}`,
  );
});
