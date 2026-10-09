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

function compileNativeProbe(t) {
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
    path.join(os.tmpdir(), "computer-use-swift-probe-"),
  );
  t.after(() => fs.rmSync(root, { force: true, recursive: true }));
  const librarySourcePath = path.join(
    root,
    "computerUseMacNativeLibrary.swift",
  );
  const probePath = path.join(root, "Probe.swift");
  const outputPath = path.join(root, "computer-use-probe");
  const nativeSource = fs.readFileSync(nativeSourcePath, "utf8");
  const entrypointMarker = "\n#if !COMPUTER_USE_LIBRARY\n";
  const entrypointOffset = nativeSource.lastIndexOf(entrypointMarker);
  assert.notEqual(
    entrypointOffset,
    -1,
    "Swift helper library entrypoint marker is missing",
  );
  fs.writeFileSync(
    librarySourcePath,
    `${nativeSource.slice(0, entrypointOffset)}\n`,
    "utf8",
  );
  fs.writeFileSync(
    probePath,
    `
import Foundation
import AppKit

@main
struct Probe {
  static func main() throws {
    let windows: [[String: Any]] = [
      [
        "windowId": 11,
        "title": "Primary",
        "role": "AXWindow",
        "subrole": "AXStandardWindow",
        "size": ["width": 1400.0, "height": 900.0],
        "minimized": false,
      ],
      [
        "windowId": 22,
        "title": "WindowSharingSessionButton",
        "role": "AXWindow",
        "subrole": "AXDialog",
        "size": ["width": 66.0, "height": 20.0],
        "minimized": false,
      ],
    ]
    let ranked = preferredWindowCandidateIndex(
      summaries: windows,
      focusedIndex: 1,
      mainIndex: 0,
      explicitWindowId: nil
    )
    let explicit = preferredWindowCandidateIndex(
      summaries: windows,
      focusedIndex: 1,
      mainIndex: 0,
      explicitWindowId: 22
    )
    let missing = preferredWindowCandidateIndex(
      summaries: windows,
      focusedIndex: 1,
      mainIndex: 0,
      explicitWindowId: 999
    )
    let oversized = mcpScreenshotOutput(
      data: Data(count: maxMcpScreenshotBytes + 1),
      mimeType: "image/png",
      includeScreenshotData: true
    )
    let atLimit = mcpScreenshotOutput(
      data: Data(count: maxMcpScreenshotBytes),
      mimeType: "image/png",
      includeScreenshotData: true
    )
    let missingCrop = mcpCropBounds(from: [
      "targetWindowId": 999,
      "targetVisibility": "frontmost",
      "targetApp": [
        "windowSelection": [
          "source": "explicit-window-id",
          "status": "not-found",
        ],
      ],
      "frontmostApp": [
        "window": [
          "position": ["x": 0.0, "y": 0.0],
          "size": ["width": 800.0, "height": 600.0],
        ],
      ],
    ])
    let result: [String: Any] = [
      "ok": true,
      "status": "completed",
      "state": [
        "observation": [
          "screenshot": [
            "mimeType": "image/png",
            "byteSize": 1,
            "dataUrl": "data:image/png;base64,AA==",
          ],
        ],
      ],
    ]
    let withoutImages = formatMcpToolResult(result, includeImageContent: false)
    let withImages = formatMcpToolResult(result, includeImageContent: true)
    let session = McpComputerUseSession(id: "audit", args: [:])
    let before: [String: Any] = [
      "sequence": 1,
      "targetVisibility": "frontmost",
      "accessibilityTrusted": true,
      "frontmostApp": ["bundleIdentifier": "before.app"],
    ]
    session.observation = [
      "sequence": 2,
      "targetVisibility": "frontmost",
      "accessibilityTrusted": true,
      "frontmostApp": ["bundleIdentifier": "after.app"],
    ]
    appendMcpTrace(
      session,
      action: ["type": "key"],
      policy: ["allowed": true],
      evidence: ["ok": true],
      status: "completed",
      error: nil,
      beforeObservation: before
    )
    let policySession = McpComputerUseSession(
      id: "policy",
      args: ["windowId": 123]
    )
    policySession.observation = [
      "ok": true,
      "accessibilityTrusted": true,
      "targetVisibility": "frontmost",
      "targetApp": [
        "window": ["windowId": 123],
      ],
      "frontmostEvidence": [
        "accessibilityFocusedWindow": ["windowId": 456],
      ],
    ]
    let keyboardPolicy = mcpPolicyForAction(
      ["type": "key", "key": "tab"],
      session: policySession
    )
    policySession.observation = [
      "ok": true,
      "accessibilityTrusted": true,
      "targetVisibility": "frontmost",
      "targetApp": [
        "window": ["windowId": 123],
      ],
      "frontmostEvidence": [:],
    ]
    let missingFocusedWindowPolicy = mcpPolicyForAction(
      ["type": "key", "key": "tab"],
      session: policySession
    )
    policySession.observation = [
      "ok": true,
      "accessibilityTrusted": true,
      "targetVisibility": "frontmost",
      "targetApp": [
        "windowSelection": ["status": "not-found"],
      ],
    ]
    let waitPolicy = mcpPolicyForAction(
      ["type": "wait", "ms": 0],
      session: policySession
    )
    let movePolicy = mcpPolicyForAction(
      ["type": "move", "x": 1, "y": 2],
      session: policySession
    )
    let foregroundSession = McpComputerUseSession(
      id: "foreground",
      args: ["app": "target.app"]
    )
    foregroundSession.observation = [
      "ok": true,
      "accessibilityTrusted": true,
      "targetVisibility": "background",
      "frontmostApp": ["bundleIdentifier": "other.app"],
      "targetApp": ["bundleIdentifier": "target.app"],
    ]
    let foregroundKeyAction: [String: Any] = ["type": "key", "key": "tab"]
    let foregroundClickAction: [String: Any] = ["type": "click", "x": 1, "y": 2]
    let backgroundSetTextAction: [String: Any] = [
      "type": "setText",
      "query": "Search",
      "text": "value",
    ]
    let foregroundKeyPolicy = mcpPolicyForAction(
      foregroundKeyAction,
      session: foregroundSession
    )
    let foregroundClickPolicy = mcpPolicyForAction(
      foregroundClickAction,
      session: foregroundSession
    )
    let backgroundSetTextPolicy = mcpPolicyForAction(
      backgroundSetTextAction,
      session: foregroundSession
    )
    let planOnlySession = McpComputerUseSession(
      id: "plan-only",
      args: ["app": "target.app", "planOnly": true]
    )
    planOnlySession.observation = foregroundSession.observation
    let explicitMissingSession = McpComputerUseSession(
      id: "explicit-missing",
      args: ["app": "target.app", "windowId": 999]
    )
    explicitMissingSession.observation = foregroundSession.observation
    let failedObservationSession = McpComputerUseSession(
      id: "failed-observation",
      args: ["app": "target.app"]
    )
    failedObservationSession.observation = [
      "ok": false,
      "targetVisibility": "unknown",
    ]
    failedObservationSession.error = [
      "phase": "observe",
      "message": "observe failed",
    ]
    let unknownPermissionSession = McpComputerUseSession(
      id: "unknown-permission",
      args: ["app": "target.app"]
    )
    unknownPermissionSession.observation = [
      "ok": true,
      "targetVisibility": "background",
    ]
    let dispatchEvidence = mcpActionEvidence(
      ["ok": true],
      action: foregroundKeyAction,
      targetApp: "target.app",
      before: [
        "frontmostApp": ["bundleIdentifier": "target.app"],
        "frontmostEvidence": [
          "source": "accessibility-focused-application",
        ],
        "targetVisibility": "frontmost",
      ],
      after: [
        "frontmostApp": ["bundleIdentifier": "target.app"],
        "targetVisibility": "frontmost",
      ]
    )
    let output: [String: Any] = [
      "rankedIndex": ranked?.index as Any,
      "explicitIndex": explicit?.index as Any,
      "missing": missing == nil,
      "missingCrop": missingCrop == nil,
      "oversized": oversized,
      "atLimitHasDataUrl": atLimit["dataUrl"] != nil,
      "currentAppJsonValid": JSONSerialization.isValidJSONObject(
        mcpJsonValue(compactRunningApp(NSRunningApplication.current))
      ),
      "optionalJsonValid": JSONSerialization.isValidJSONObject(
        mcpJsonValue(["value": Optional<Int>.none as Any])
      ),
      "withoutImages": withoutImages,
      "withImages": withImages,
      "trace": session.trace,
      "keyboardPolicy": keyboardPolicy,
      "missingFocusedWindowPolicy": missingFocusedWindowPolicy,
      "waitPolicy": waitPolicy,
      "movePolicy": movePolicy,
      "shouldActivateForegroundKey": mcpShouldActivateTarget(
        foregroundKeyAction,
        session: foregroundSession
      ),
      "foregroundKeyPolicy": foregroundKeyPolicy,
      "foregroundClickPolicy": foregroundClickPolicy,
      "backgroundSetTextPolicy": backgroundSetTextPolicy,
      "shouldActivatePlanOnlyKey": mcpShouldActivateTarget(
        foregroundKeyAction,
        session: planOnlySession
      ),
      "shouldActivateMissingExplicitWindow": mcpShouldActivateTarget(
        foregroundKeyAction,
        session: explicitMissingSession
      ),
      "shouldActivateFailedObservation": mcpShouldActivateTarget(
        foregroundKeyAction,
        session: failedObservationSession
      ),
      "failedObservationPolicy": mcpPolicyForAction(
        foregroundKeyAction,
        session: failedObservationSession
      ),
      "shouldActivateUnknownPermission": mcpShouldActivateTarget(
        foregroundKeyAction,
        session: unknownPermissionSession
      ),
      "unknownPermissionPolicy": mcpPolicyForAction(
        foregroundKeyAction,
        session: unknownPermissionSession
      ),
      "dispatchEvidence": dispatchEvidence,
    ]
    let data = try JSONSerialization.data(withJSONObject: mcpJsonValue(output))
    FileHandle.standardOutput.write(data)
  }
}
`,
    "utf8",
  );
  const result = spawnSync(
    swiftc,
    [
      librarySourcePath,
      probePath,
      "-parse-as-library",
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
    `swiftc probe failed\nstdout:\n${result.stdout}\nstderr:\n${result.stderr}`,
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
  const observePayload = Buffer.from(
    JSON.stringify({ includePerception: false }),
  ).toString("base64");
  const directObserve = spawnSync(
    binaryPath,
    ["observe", observePayload],
    { encoding: "utf8" },
  );
  assert.equal(directObserve.status, 0, directObserve.stderr);
  assert.equal(JSON.parse(directObserve.stdout).ok, true);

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
  const startTool = responses[1].result.tools.find(
    (tool) => tool.name === "computer.start_session",
  );
  assert.equal(startTool.inputSchema.properties.windowId.type, "integer");
  assert.match(
    startTool.inputSchema.properties.includeScreenshotData.description,
    /native MCP image content blocks/,
  );
  assert.equal(
    responses[2].result.structuredContent.diagnostics.contract,
    "helper-as-mcp-server",
  );
  assert.equal(
    responses[2].result.structuredContent.diagnostics.helperMode,
    "swift-native-mcp-server",
  );
  assert.equal(
    responses[2].result.structuredContent.diagnostics.runtimeSubject
      .ownsAccessibility,
    false,
  );
  assert.equal(
    responses[2].result.structuredContent.diagnostics.runtimeSubject
      .ownsScreenRecording,
    false,
  );
  assert.equal(responses[3].result.structuredContent.status, "skipped");
  assert.equal(responses[3].result.structuredContent.state, null);
});

test("Swift native Computer Use helper ranks windows and bounds MCP images", (t) => {
  const binaryPath = compileNativeProbe(t);
  if (!binaryPath) {
    return;
  }
  const result = spawnSync(binaryPath, [], { encoding: "utf8" });
  assert.equal(result.status, 0, result.stderr);
  const output = JSON.parse(result.stdout);

  assert.equal(output.rankedIndex, 0);
  assert.equal(output.explicitIndex, 1);
  assert.equal(output.missing, true);
  assert.equal(output.missingCrop, true);
  assert.equal(output.oversized.dataUrl, undefined);
  assert.equal(output.oversized.dataUrlOmitted, true);
  assert.equal(
    output.oversized.imageContentOmitted.code,
    "screenshot-too-large",
  );
  assert.equal(output.atLimitHasDataUrl, true);
  assert.equal(output.currentAppJsonValid, true);
  assert.equal(output.optionalJsonValid, true);
  assert.equal(output.withoutImages.content.length, 1);
  assert.equal(
    output.withoutImages.structuredContent.state.observation.screenshot.dataUrl,
    undefined,
  );
  assert.equal(output.withImages.content[1].type, "image");
  assert.equal(output.withImages.content[1].data, "AA==");
  assert.equal(
    output.withImages.structuredContent.state.observation.screenshot.dataUrl,
    undefined,
  );
  assert.equal(output.trace[0].observationSequence, 1);
  assert.equal(output.trace[0].postObservationSequence, 2);
  assert.equal(
    output.trace[0].audit.before.frontmostApp.bundleIdentifier,
    "before.app",
  );
  assert.equal(
    output.trace[0].audit.after.frontmostApp.bundleIdentifier,
    "after.app",
  );
  assert.equal(
    output.keyboardPolicy.kind,
    "input-recipient-window-mismatch",
  );
  assert.equal(output.keyboardPolicy.allowed, false);
  assert.equal(
    output.missingFocusedWindowPolicy.kind,
    "input-recipient-window-mismatch",
  );
  assert.equal(output.missingFocusedWindowPolicy.allowed, false);
  assert.equal(output.waitPolicy.allowed, true);
  assert.equal(output.movePolicy.allowed, true);
  assert.equal(output.shouldActivateForegroundKey, true);
  assert.equal(output.foregroundKeyPolicy.kind, "target-mismatch");
  assert.equal(output.foregroundKeyPolicy.allowed, false);
  assert.equal(output.foregroundClickPolicy.kind, "target-mismatch");
  assert.equal(output.foregroundClickPolicy.allowed, false);
  assert.equal(output.backgroundSetTextPolicy.allowed, true);
  assert.equal(output.shouldActivatePlanOnlyKey, false);
  assert.equal(output.shouldActivateMissingExplicitWindow, false);
  assert.equal(output.shouldActivateFailedObservation, false);
  assert.equal(output.failedObservationPolicy.kind, "observation-unavailable");
  assert.equal(output.shouldActivateUnknownPermission, false);
  assert.equal(output.unknownPermissionPolicy.kind, "needs-permission");
  assert.equal(
    output.dispatchEvidence.inputRecipient.resolvedBeforeDispatch
      .bundleIdentifier,
    "target.app",
  );
  assert.equal(output.dispatchEvidence.inputRecipient.matchesTarget, true);
});
