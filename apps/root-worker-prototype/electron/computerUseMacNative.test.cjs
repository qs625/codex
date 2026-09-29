const assert = require("node:assert/strict");
const { spawn, spawnSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

const nativeSourcePath = path.join(__dirname, "computerUseMacNative.swift");

function findSwiftc() {
  const pathSwiftc = spawnSync("which", ["swiftc"], {
    encoding: "utf8",
  });
  if (pathSwiftc.status === 0) {
    return pathSwiftc.stdout.trim();
  }
  const xcrunSwiftc = spawnSync("xcrun", ["--find", "swiftc"], {
    encoding: "utf8",
  });
  return xcrunSwiftc.status === 0 ? xcrunSwiftc.stdout.trim() : null;
}

function compileNativeHelper(t) {
  if (process.platform !== "darwin") {
    t.skip("Swift native Computer Use helper is macOS-only");
    return null;
  }
  const swiftc = findSwiftc();
  if (!swiftc) {
    t.skip("swiftc is not available");
    return null;
  }
  const root = fs.mkdtempSync(
    path.join(os.tmpdir(), "computer-use-swift-mcp-"),
  );
  t.after(() => fs.rmSync(root, { force: true, recursive: true }));
  const outputPath = path.join(root, "computer-use-helper");
  const result = spawnSync(
    swiftc,
    [
      nativeSourcePath,
      "-O",
      "-framework",
      "AppKit",
      "-framework",
      "ApplicationServices",
      "-framework",
      "ScreenCaptureKit",
      "-o",
      outputPath,
    ],
    { encoding: "utf8" },
  );
  assert.equal(
    result.status,
    0,
    `swiftc failed\nstdout:\n${result.stdout}\nstderr:\n${result.stderr}`,
  );
  return outputPath;
}

function callSwiftMcp(binaryPath, messages) {
  return new Promise((resolve, reject) => {
    const child = spawn(binaryPath, ["mcp-server"], {
      stdio: ["pipe", "pipe", "pipe"],
    });
    let stdout = "";
    let stderr = "";
    child.stdout.setEncoding("utf8");
    child.stderr.setEncoding("utf8");
    child.stdout.on("data", (chunk) => {
      stdout += chunk;
    });
    child.stderr.on("data", (chunk) => {
      stderr += chunk;
    });
    child.on("error", reject);
    child.on("close", (code) => {
      if (code !== 0) {
        reject(
          new Error(`Swift MCP server exited ${code}\nstderr:\n${stderr}`),
        );
        return;
      }
      try {
        resolve(
          stdout
            .trim()
            .split("\n")
            .filter(Boolean)
            .map((line) => JSON.parse(line)),
        );
      } catch (error) {
        reject(
          new Error(`Could not parse Swift MCP output: ${error}\n${stdout}`),
        );
      }
    });
    for (const message of messages) {
      child.stdin.write(`${JSON.stringify(message)}\n`);
    }
    child.stdin.end();
  });
}

test("Swift native Computer Use helper serves MCP tools over stdio", async (t) => {
  const binaryPath = compileNativeHelper(t);
  if (!binaryPath) {
    return;
  }
  const responses = await callSwiftMcp(binaryPath, [
    { jsonrpc: "2.0", id: 1, method: "initialize", params: {} },
    { jsonrpc: "2.0", id: 2, method: "tools/list", params: {} },
    {
      jsonrpc: "2.0",
      id: 3,
      method: "tools/call",
      params: {
        name: "computer.permissions_status",
        arguments: { includeObservation: false },
      },
    },
    {
      jsonrpc: "2.0",
      id: 4,
      method: "tools/call",
      params: {
        name: "computer.stop",
        arguments: { sessionId: "missing-session" },
      },
    },
  ]);

  assert.equal(responses.length, 4);
  assert.deepEqual(responses[0].result.serverInfo, {
    name: "morpheus-computer-use",
    version: "0.1.0",
  });
  assert.equal(responses[0].result.protocolVersion, "2025-06-18");
  assert.deepEqual(
    responses[1].result.tools.map((tool) => tool.name),
    [
      "computer.start_session",
      "computer.observe",
      "computer.find_text",
      "computer.act",
      "computer.stop",
      "computer.permissions_status",
    ],
  );
  assert.equal(
    responses[2].result.structuredContent.diagnostics.contract,
    "helper-as-mcp-server",
  );
  assert.equal(
    responses[2].result.structuredContent.diagnostics.helperMode,
    "swift-native-mcp-server",
  );
  assert.equal(responses[3].result.structuredContent.status, "skipped");
  assert.equal(responses[3].result.structuredContent.state, null);
});
