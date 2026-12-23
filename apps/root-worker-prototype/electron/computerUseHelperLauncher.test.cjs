"use strict";

const assert = require("node:assert/strict");
const path = require("node:path");
const test = require("node:test");
const { pathToFileURL } = require("node:url");

const repoRoot = path.resolve(__dirname, "../../..");
const developmentHelperPath = path.join(
  repoRoot,
  ".morpheus",
  "bin",
  "root-worker-computer-use",
);
const developmentHelperLauncherPath = path.join(
  repoRoot,
  "scripts",
  "computer-use-helper.mjs",
);

test("development helper build honors the platform gate", async () => {
  const { buildComputerUseHelper } = await import(
    pathToFileURL(developmentHelperLauncherPath).href
  );
  for (const platform of ["linux", "win32"]) {
    const calls = [];
    assert.deepEqual(
      buildComputerUseHelper({
        platform,
        spawnSyncImpl: (...args) => {
          calls.push(args);
          return { status: 0 };
        },
      }),
      { status: "skipped", reason: "macOS-only" },
    );
    assert.deepEqual(calls, []);
  }

  const calls = [];
  const result = buildComputerUseHelper({
    platform: "darwin",
    spawnSyncImpl: (...args) => {
      calls.push(args);
      return { status: 0 };
    },
  });
  assert.deepEqual(result, {
    status: "built",
    executablePath: developmentHelperPath,
  });
  assert.deepEqual(calls, [
    [
      path.join(repoRoot, "scripts", "build-computer-use-helper.sh"),
      [],
      { stdio: "inherit" },
    ],
  ]);
});

test("development helper build surfaces spawn errors", async () => {
  const { buildComputerUseHelper } = await import(
    pathToFileURL(developmentHelperLauncherPath).href
  );
  const spawnError = new Error("spawn failed");
  assert.throws(
    () =>
      buildComputerUseHelper({
        platform: "darwin",
        spawnSyncImpl: () => ({ error: spawnError, status: null }),
      }),
    (error) => error === spawnError,
  );
});

test("development helper build rejects non-zero exits", async () => {
  const { buildComputerUseHelper } = await import(
    pathToFileURL(developmentHelperLauncherPath).href
  );
  assert.throws(
    () =>
      buildComputerUseHelper({
        platform: "darwin",
        spawnSyncImpl: () => ({ status: 2 }),
      }),
    /Computer Use helper build exited with 2/,
  );
});
