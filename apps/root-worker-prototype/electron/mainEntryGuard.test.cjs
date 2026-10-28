const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

const { runMainEntry } = require("./mainEntryGuard.cjs");

test("Electron Main entry syntax failure writes evidence and exits 1", async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "main-entry-"));
  const invalidEntry = path.join(root, "invalid.cjs");
  fs.writeFileSync(invalidEntry, "const duplicate = 1; const duplicate = 2;\n");
  const evidence = [];
  const exits = [];
  try {
    const result = await runMainEntry({
      loadMain: () => require(invalidEntry),
      writeFailureEvidence: async (failure) => evidence.push(failure),
      logError: () => {},
      exit: (code) => exits.push(code),
    });

    assert.deepEqual(result, { ok: false });
    assert.equal(evidence.length, 1);
    assert.match(evidence[0].reason, /already been declared/);
    assert.deepEqual(exits, [1]);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test("Electron Main entry initialization failure exits once even if evidence fails", async () => {
  const exits = [];
  const logs = [];
  const result = await runMainEntry({
    loadMain() {
      throw new Error("initialization failed");
    },
    writeFailureEvidence: async () => {
      throw new Error("evidence unavailable");
    },
    logError: (...args) => logs.push(args),
    exit: (code) => exits.push(code),
  });

  assert.deepEqual(result, { ok: false });
  assert.deepEqual(exits, [1]);
  assert.equal(logs.length, 2);
});

test("Electron Main entry loads the normal Main module exactly once", async () => {
  let loads = 0;
  const exits = [];
  const result = await runMainEntry({
    loadMain: () => {
      loads += 1;
    },
    exit: (code) => exits.push(code),
  });

  assert.deepEqual(result, { ok: true });
  assert.equal(loads, 1);
  assert.deepEqual(exits, []);
});

test("Root Worker build runs the Electron entry syntax gate before Vite", () => {
  const packageJson = JSON.parse(
    fs.readFileSync(path.join(__dirname, "../package.json"), "utf8"),
  );

  assert.equal(packageJson.main, "electron/mainEntry.cjs");
  assert.match(
    packageJson.scripts["check:electron-entry"],
    /node --check electron\/mainEntry\.cjs[\s\S]*node --check electron\/mainEntryGuard\.cjs[\s\S]*node --check electron\/main\.cjs[\s\S]*node --check electron\/preload\.cjs/,
  );
  assert.match(
    packageJson.scripts.build,
    /^pnpm run check:electron-entry && vite build$/,
  );
});
