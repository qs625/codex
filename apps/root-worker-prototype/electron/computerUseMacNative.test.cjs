const assert = require("node:assert/strict");
const { spawn, spawnSync } = require("node:child_process");
const fs = require("node:fs");
const http = require("node:http");
const net = require("node:net");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");
const { pathToFileURL } = require("node:url");

const nativeSourcePath = path.join(__dirname, "computerUseMacNative.swift");
// Validate examples against the small provider-supported schema subset actually
// emitted here; no actions or native input are executed.
function matchesActionSchema(schema, value) {
  if (schema.anyOf && !schema.anyOf.some((branch) => matchesActionSchema(branch, value))) return false;
  if (schema.enum && !schema.enum.includes(value)) return false;
  if (schema.type === "object") {
    if (!value || typeof value !== "object" || Array.isArray(value)) return false;
    if ((schema.required || []).some((key) => !(key in value))) return false;
    const properties = schema.properties || {};
    if (schema.additionalProperties === false && Object.keys(value).some((key) => !(key in properties))) return false;
    return Object.entries(value).every(([key, item]) => !properties[key] || matchesActionSchema(properties[key], item));
  }
  if (schema.type === "array") {
    return Array.isArray(value) && value.length >= (schema.minItems || 0) &&
      value.length <= (schema.maxItems ?? Infinity) &&
      value.every((item) => matchesActionSchema(schema.items, item));
  }
  if (schema.type === "integer") return Number.isInteger(value);
  if (schema.type === "number") return typeof value === "number" && Number.isFinite(value);
  if (schema.type === "string") return typeof value === "string";
  if (schema.type === "boolean") return typeof value === "boolean";
  return true;
}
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

test("Swift native scope, overlay, and HTTP authority are memory-only", () => {
  const source = fs.readFileSync(nativeSourcePath, "utf8");
  assert.match(
    source,
    /final class McpComputerUseRuntimeState[\s\S]*let scopes = InMemoryScopeRuntime\(\)/,
  );
  assert.match(
    source,
    /final class InMemoryScopeRuntime[\s\S]*private let lock = NSLock\(\)[\s\S]*private var active: ActiveScope\?/,
  );
  assert.match(
    source,
    /NSPanel[\s\S]*ignoresMouseEvents = true[\s\S]*"hostProcessIdentifier": Int\(getpid\(\)\)/,
  );
  assert.doesNotMatch(
    source,
    /scope-controller|leasePath|cleanupGuard|terminalTombstone|computerUseOverlayBridge/,
  );
});

test("Swift helper exposes only the direct loopback HTTP server entrypoint", () => {
  const source = fs.readFileSync(nativeSourcePath, "utf8");
  assert.doesNotMatch(
    source,
    /CommandLine\.arguments\.count == 2 && CommandLine\.arguments\[1\] == "mcp-server"/,
  );
  assert.match(
    source,
    /CommandLine\.arguments\.count == 2 && CommandLine\.arguments\[1\] == "http-server"/,
  );
  assert.match(
    source,
    /NWParameters\.tcp[\s\S]*requiredLocalEndpoint = \.hostPort\([\s\S]*NWEndpoint\.Host\("127\.0\.0\.1"\)/,
  );
  assert.match(
    source,
    /MORPHEUS_COMPUTER_USE_HTTP_PORT[\s\S]*MORPHEUS_COMPUTER_USE_HTTP_BEARER_TOKEN/,
  );
  assert.match(
    source,
    /constantTimeAuthorized[\s\S]*"Bearer "[\s\S]*difference \|= left \^ right/,
  );
  assert.match(
    source,
    /maxHeaderBytes = 32 \* 1024[\s\S]*maxBodyBytes = 1024 \* 1024[\s\S]*status: 413/,
  );
  assert.match(
    source,
    /lines\.count <= 65[\s\S]*headers\[name\] == nil[\s\S]*headers\["transfer-encoding"\] == nil[\s\S]*length <= maxBodyBytes/,
  );
  assert.match(
    source,
    /request\.method == "GET", request\.path == "\/health"[\s\S]*request\.method == "POST", request\.path == "\/mcp"[\s\S]*hasPrefix\("application\/json"\)/,
  );
  assert.match(
    source,
    /message\["id"\] == nil[\s\S]*status: 202/,
  );
  // The HTTP server is stateless and must not advertise an MCP session id: a
  // spec-compliant client would DELETE it on every transport exit, but this
  // server has no DELETE handling and would answer every DELETE with HTTP 400.
  // Anchor to the actual header emission so the assertion locks behavior
  // without coupling to the wording of the explanatory comment above.
  assert.doesNotMatch(source, /headers \+= "Mcp-Session-Id:/);
  assert.match(
    source,
    /FileHandle\.standardInput\.readabilityHandler[\s\S]*availableData\.isEmpty[\s\S]*Darwin\._exit\(0\)/,
  );
  assert.doesNotMatch(source, /signal\(SIGTERM, SIG_IGN\)/);
  assert.doesNotMatch(source, /activeConnections|shuttingDown|shutdownGeneration/);
  assert.doesNotMatch(source, /scope-controller|--lease-path/);
  assert.doesNotMatch(source, /func dispatch\(_ command|runService\(|ipcRequest\(/);
  assert.doesNotMatch(source, /func runNativeHelperCommand\(/);
  assert.doesNotMatch(
    source,
    /process\.executableURL\s*=\s*executableURL\(\)|process\.arguments\s*=\s*\[command,\s*data\.base64EncodedString\(\)\]/,
  );
  assert.match(
    source,
    /func runNativeCommandInProcess\([\s\S]*case "observe":[\s\S]*observe\(payload\)[\s\S]*case "click":[\s\S]*coordinateClick\(payload\)/,
  );
});

test("installed runtime keeps protected desktop APIs inside the Swift helper", () => {
  const protectedApiPattern =
    /\b(?:AXIsProcessTrusted(?:WithOptions)?|AXUIElement(?:Create|Copy|Set|Perform)|SCShareableContent|SCStream|CGWindowListCopyWindowInfo|CGDisplayStream|CGEventPost|CGEventTapCreate|CGPreflightScreenCaptureAccess|CGRequestScreenCaptureAccess)\b/;
  const runtimeSources = [
    "main.cjs",
    "appServerClient.cjs",
  ];
  for (const relativePath of runtimeSources) {
    const sourcePath = path.resolve(__dirname, relativePath);
    const source = fs.readFileSync(sourcePath, "utf8");
    assert.doesNotMatch(
      source,
      protectedApiPattern,
      `${relativePath} must not directly call macOS desktop-control TCC APIs`,
    );
  }
  const mainSource = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  assert.doesNotMatch(mainSource, /restoreActivationPolicy: !app\.isPackaged/);
  assert.doesNotMatch(
    mainSource,
    /computerUseScopeController|computerUseOverlayBridge|createComputerUseOverlayController|desktopCapturer/,
  );
  const helperSource = fs.readFileSync(nativeSourcePath, "utf8");
  assert.match(helperSource, /AXIsProcessTrusted/);
  assert.match(helperSource, /SCShareableContent/);
  assert.match(helperSource, /CGEvent\(/);
  assert.match(
    helperSource,
    /NSPanel[\s\S]*ignoresMouseEvents = true[\s\S]*created\.level = \.normal[\s\S]*panel\?\.order\(\.above, relativeTo: windowId\)/,
  );
  assert.doesNotMatch(
    helperSource,
    /computerUseOverlayBridge|MORPHEUS_COMPUTER_USE_OVERLAY_SOCKET_PATH/,
  );
  assert.match(
    helperSource,
    /func mcpEssentialCompactFacts\([\s\S]*"verifiedBy": Array\([\s\S]*if let recipient = result\["recipient"\][\s\S]*for stage in \["initial", "before", "after"\][\s\S]*"topmostCoveringWindowId"/,
  );
  assert.match(
    helperSource,
    /func mcpCompactVerificationMask\([\s\S]*"topmost-point-coverage": 16[\s\S]*"post-dispatch-recipient-stability": 32/,
  );
  assert.match(
    helperSource,
    /func mcpMinimalSafetyEvidence\([\s\S]*for stage in \["initial", "before", "after"\][\s\S]*"proofMask"[\s\S]*"topmostCoveringWindowId"/,
  );
  assert.match(
    helperSource,
    /let safetyEvidence = mcpMinimalSafetyEvidence\(result\)[\s\S]*safetyMinimal\["safetyEvidence"\] = safetyEvidence/,
  );
  assert.match(
    helperSource,
    /func mcpDecodeTargetRef\([\s\S]*Set\(payload\.keys\) == Set\([\s\S]*subtractingReportingOverflow\(issuedAtMs\)[\s\S]*!ttlOverflow, ttlMs == mcpTargetCapabilityTtlMs/,
  );
});

test("Swift helper requires verifiable signing continuity", () => {
  const helperSource = fs.readFileSync(nativeSourcePath, "utf8");
  assert.match(
    helperSource,
    /stablePermissionSubject": usesStable &&\s+signingAvailable &&\s+identityMatchesBundle &&\s+hasDesignatedRequirement/,
  );
  assert.match(
    helperSource,
    /authorizationContinuity = !signingAvailable \|\| !identityMatchesBundle \|\| !hasDesignatedRequirement\s+\? "unknown"/,
  );
});

test("Swift target-bound AX success payloads explicitly report dispatch", () => {
  const helperSource = fs.readFileSync(nativeSourcePath, "utf8");
  for (const [functionName, nextFunctionName] of [
    ["coordinateClick", "setText"],
    ["setText", "pressText"],
    ["pressText", "confirmText"],
    ["confirmText", "rectFromPayload"],
  ]) {
    const start = helperSource.indexOf(`func ${functionName}(`);
    const end = helperSource.indexOf(`func ${nextFunctionName}(`, start);
    assert.ok(start >= 0, `${functionName} source is missing`);
    assert.ok(end > start, `${functionName} source boundary is missing`);
    assert.match(
      helperSource.slice(start, end),
      /"ok": true,[\s\S]*"dispatched": true/,
      `${functionName} success must report dispatched:true`,
    );
  }
});

test("Swift MCP action post visual captures only exact post-dispatch target windows", () => {
  const helperSource = fs.readFileSync(nativeSourcePath, "utf8");
  const actionStart = helperSource.indexOf("func mcpRunAction(");
  const visualStart = helperSource.indexOf(
    "func mcpPostActionVisualFeedback(",
    actionStart,
  );
  const visualEnd = helperSource.indexOf(
    "func mcpEvidenceWithVisualProof(",
    visualStart,
  );
  const actionSource = helperSource.slice(actionStart, visualStart);
  const visualSource = helperSource.slice(visualStart, visualEnd);

  assert.ok(actionStart >= 0);
  assert.ok(visualStart > actionStart);
  assert.ok(visualEnd > visualStart);
  assert.match(
    actionSource,
    /let postObservationSucceeded = observeMcpSession\([\s\S]*"post-action-target-settle"[\s\S]*mcpPostActionVisualFeedback\(/,
  );
  assert.doesNotMatch(
    helperSource.slice(
      helperSource.indexOf('reason: "pre-action"', actionStart),
      helperSource.indexOf(
        "let postObservationSucceeded = observeMcpSession(",
        actionStart,
      ),
    ),
    /mcpPostActionVisualFeedback|mcpCaptureScreenshot/,
  );
  assert.match(
    visualSource,
    /let executed = evidenceObject\?\["dispatched"\] as\? Bool == true/,
  );
  assert.match(
    visualSource,
    /mode == "auto" && mcpHasSemanticAccessibility\(observation\)/,
  );
  assert.match(
    visualSource,
    /mcpBindingIdentityMatches\(identity, bindingIdentity\)/,
  );
  assert.match(
    visualSource,
    /number\(identity\["windowId"\]\)\.map\(Int\.init\) == expectedWindowId/,
  );
  assert.match(
    visualSource,
    /mcpCaptureScreenshot\(bounds: \["windowId": \$0\], includeScreenshotData: true\)/,
  );
  assert.match(visualSource, /"capturePhase": "post-action"/);
  assert.match(visualSource, /"stability": "immediate"/);
  assert.match(visualSource, /"settled": false/);
  assert.match(
    visualSource,
    /"screen-recording-permission-required"/,
  );
  assert.match(visualSource, /"post-action-capture-failed"/);
  assert.match(visualSource, /feedback\["source"\] = "exact-target-window"/);
});

test("public scoped Computer Use always publishes bounded exact-window images", () => {
  const source = fs.readFileSync(nativeSourcePath, "utf8");
  const boundSession = source.slice(
    source.indexOf("func mcpBoundSession("),
    source.indexOf("func mcpObserveCapability("),
  );
  assert.match(boundSession, /"includeScreenshotData": true/);
  assert.doesNotMatch(boundSession, /AXIsProcessTrusted/);
  for (const operation of ["start", "observe", "act"]) {
    assert.match(
      source,
      new RegExp(
        `state\\.scopes\\.handle\\(operation: "${operation}", arguments: args\\),\\s*includeImageContent: true`,
      ),
    );
  }
  const capture = source.slice(
    source.indexOf("func mcpAttachScreenshots("),
    source.indexOf("func mcpCaptureScreenshot("),
  );
  assert.match(capture, /let cropBounds: \[String: Any\] = \["windowId": windowId\]/);
  assert.doesNotMatch(capture, /bounds: nil|mcpCropBounds|captureDesktop/);
  const nativeCapture = source.slice(
    source.indexOf("func captureImage(bounds:"),
    source.indexOf("func captureScreenshot("),
  );
  assert.match(nativeCapture, /SCContentFilter\(desktopIndependentWindow: window\)/);
});

test("Swift coordinate click prefers AX and narrowly gates exact-window coordinate fallback", () => {
  const helperSource = fs.readFileSync(nativeSourcePath, "utf8");
  const hitStart = helperSource.indexOf("func hitTestExactWindowTarget(");
  const fallbackStart = helperSource.indexOf("func verifiedCoordinateFallback(", hitStart);
  const clickStart = helperSource.indexOf("func coordinateClick(", hitStart);
  const clickEnd = helperSource.indexOf("func setText(", clickStart);
  const hitSource = helperSource.slice(hitStart, fallbackStart);
  const fallbackSource = helperSource.slice(fallbackStart, clickStart);
  const clickSource = helperSource.slice(clickStart, clickEnd);

  assert.match(clickSource, /number\(object\["targetWindowId"\]\)\.map\(Int\.init\)/);
  assert.match(
    clickSource,
    /preferredWindow\([\s\S]*explicitWindowId: windowId/,
  );
  assert.match(clickSource, /hitTestExactWindowTarget\(/);
  assert.match(hitSource, /AXUIElementCopyElementAtPosition\(/);
  assert.match(
    helperSource,
    /func coordinateHitWindowIdentity\([\s\S]*hitPid == trustedOverlayPid[\s\S]*hitWindowId == trustedOverlayWindowId[\s\S]*return \.trustedOverlayCover/,
  );
  assert.match(
    helperSource,
    /func coordinateDiagnosticRole\([\s\S]*"unavailable"[\s\S]*role == kAXWindowRole \? "window" : "non-window"/,
  );
  assert.match(
    helperSource,
    /func trustedOverlayWindowIdentity\([\s\S]*"trusted-identity-missing"[\s\S]*"trusted-pid-mismatch"[\s\S]*"trusted-window-missing"[\s\S]*"trusted-owner-pid-mismatch"[\s\S]*"geometry-mismatch"[\s\S]*"title-mismatch"[\s\S]*"indistinguishable-window"[\s\S]*"matched"/,
  );
  assert.match(
    helperSource,
    /func containingWindowIdentityResult\([\s\S]*kAXWindowAttribute[\s\S]*"window-element-unavailable"[\s\S]*"window-pid-unavailable"[\s\S]*"window-pid-mismatch"[\s\S]*"resolved-trusted-overlay"[\s\S]*"window-id-unresolved"[\s\S]*"resolved-generic"/,
  );
  assert.match(
    helperSource,
    /func coordinateWindowBoundaryMatches\([\s\S]*elementPid == targetPid[\s\S]*role == kAXWindowRole[\s\S]*elementWindowId == targetWindowId/,
  );
  assert.match(
    hitSource,
    /containingWindowIdentityResult\([\s\S]*element: hit,[\s\S]*pid: hitPid,[\s\S]*trustedOverlayPid: trustedOverlayPid,[\s\S]*trustedOverlayWindowId: trustedOverlayWindowId/,
  );
  assert.match(hitSource, /while let element = current, depth < 32/);
  assert.match(
    hitSource,
    /sameAxElement\(window, element\)[\s\S]*coordinateWindowBoundaryMatches\([\s\S]*targetWindowId: targetWindowId/,
  );
  assert.match(hitSource, /elementPid == pid/);
  assert.match(hitSource, /return \.noActionableContent/);
  for (const reason of [
    "element-lookup-failed",
    "hit-pid-unavailable",
    "foreign-window",
    "element-pid-unavailable",
    "element-pid-mismatch",
    "conflicting-role",
    "parent-exhausted",
    "depth-limit",
    "unexpected-classification",
  ]) {
    assert.match(hitSource, new RegExp(`reason: "${reason}"`));
  }
  assert.match(
    clickSource,
    /case let \.rejected\(diagnostics\)[\s\S]*"coordinateHitTest": diagnostics/,
  );
  assert.match(
    helperSource,
    /func coordinateActionKind\([\s\S]*textInputs[\s\S]*return "focus"[\s\S]*actions[\s\S]*return "press"/,
  );
  assert.match(
    helperSource,
    /func coordinateTraversalClassification\([\s\S]*depth > 0[\s\S]*matchesTargetWindowBounds[\s\S]*fullWindowContainerRoles[\s\S]*\.continueTraversal[\s\S]*\.unsupportedActionable/,
  );
  assert.match(
    helperSource,
    /func coordinateTraversalUpdate\([\s\S]*case \.unsupportedActionable:[\s\S]*conflictingRole: true,[\s\S]*acceptsSupportedAction: false/,
  );
  assert.match(
    hitSource,
    /coordinateTraversalUpdate\([\s\S]*conflictingRole = update\.conflictingRole/,
  );
  assert.match(clickSource, /AXUIElementPerformAction\([\s\S]*kAXPressAction/);
  assert.match(
    clickSource,
    /AXUIElementSetAttributeValue\([\s\S]*kAXFocusedAttribute/,
  );
  assert.match(
    clickSource,
    /unsupportedDispatch\(/,
  );
  assert.match(
    clickSource,
    /case \.noActionableContent, \.trustedOverlayCover:[\s\S]*verifiedCoordinateFallback\(/,
  );
  assert.match(fallbackSource, /CGPreflightScreenCaptureAccess\(\)/);
  assert.match(
    fallbackSource,
    /let initialRecipient = exactForegroundCoordinateRecipient\([\s\S]*guard initialRecipient\.ok/,
  );
  assert.match(
    fallbackSource,
    /let dispatchRecipient = exactForegroundCoordinateRecipient\([\s\S]*guard dispatchRecipient\.ok[\s\S]*down\.postToPid\(pid\)[\s\S]*up\.postToPid\(pid\)[\s\S]*let recipientAfter = exactForegroundCoordinateRecipient/,
  );
  assert.match(
    helperSource,
    /CGWindowListCopyWindowInfo\([\s\S]*\.optionOnScreenOnly[\s\S]*candidateWindowId == trustedOverlayWindowId[\s\S]*coveringWindowId == windowId[\s\S]*coveringPid == Int\(targetPid\)/,
  );
  assert.match(clickSource, /trustedOverlayWindowId/);
  assert.match(
    helperSource,
    /let hostPid = number\(response\["hostProcessIdentifier"\]\)\.map\(Int\.init\)[\s\S]*let hostWindowId = number\(response\["hostWindowId"\]\)\.map\(Int\.init\)[\s\S]*publishedOverlay\["hostProcessIdentifier"\] = hostPid[\s\S]*publishedOverlay\["hostWindowId"\] = hostWindowId[\s\S]*session\.overlay = publishedOverlay/,
  );
  assert.match(
    helperSource,
    /number\(session\.overlay\["hostProcessIdentifier"\]\)[\s\S]*number\(session\.overlay\["hostWindowId"\]\)[\s\S]*dispatchGuard\["trustedOverlayPid"\] = overlayPid[\s\S]*dispatchGuard\["trustedOverlayWindowId"\] = overlayWindowId/,
  );
  assert.match(fallbackSource, /"strength": "recipient-stable"/);
  assert.match(fallbackSource, /"consumptionAcknowledged": false/);
  assert.doesNotMatch(
    fallbackSource,
    /CGEventPost|CGWarpMouseCursorPosition|\.post\(tap:|activate\(|kAXRaiseAction/,
  );
});

test("Swift semantic AX helpers require an exact non-minimized window", () => {
  const helperSource = fs.readFileSync(nativeSourcePath, "utf8");
  for (const [functionName, nextFunctionName] of [
    ["setText", "pressText"],
    ["pressText", "confirmText"],
    ["confirmText", "rectFromPayload"],
  ]) {
    const start = helperSource.indexOf(`func ${functionName}(`);
    const end = helperSource.indexOf(`func ${nextFunctionName}(`, start);
    const functionSource = helperSource.slice(start, end);
    assert.match(
      functionSource,
      /guard let targetWindowId = number\(object\["targetWindowId"\]\)\.map\(Int\.init\)/,
    );
    assert.match(
      functionSource,
      /preferredWindow\([\s\S]*explicitWindowId: targetWindowId[\s\S]*selection\.summary\["minimized"\] as\? Bool != true/,
    );
    assert.match(functionSource, /targetBoundActionError\(/);
  }
});

test("Swift setText reuses the observed writable AX candidate selector", () => {
  const helperSource = fs.readFileSync(nativeSourcePath, "utf8");
  assert.match(helperSource, /func normalizedAccessibilityText\(/);
  assert.match(helperSource, /func accessibilityCandidateSelector\(/);
  assert.match(helperSource, /func accessibilityCandidateMatchesSelector\(/);
  assert.match(helperSource, /func isValidAccessibilityCandidateSelector\(/);
  const start = helperSource.indexOf('case "setText":');
  const end = helperSource.indexOf('case "pressText":', start);
  const setTextDispatchSource = helperSource.slice(start, end);
  assert.match(setTextDispatchSource, /requireWritable: true/);
  assert.match(
    setTextDispatchSource,
    /"selector": accessibilityCandidateSelector\(candidate, query: query\)/,
  );
  assert.match(
    setTextDispatchSource,
    /guard match\["matchStatus"\] as\? String == "unique"/,
  );
  const nativeSetTextStart = helperSource.indexOf("func setText(");
  const nativeSetTextEnd = helperSource.indexOf("func pressText(", nativeSetTextStart);
  assert.match(
    helperSource.slice(nativeSetTextStart, nativeSetTextEnd),
    /guard let selector = object\["selector"\] as\? \[String: Any\],[\s\S]*isValidAccessibilityCandidateSelector\(selector\)/,
  );
  assert.match(
    helperSource.slice(nativeSetTextStart, nativeSetTextEnd),
    /guard axHasStringValue\(element, kAXValueAttribute\)[\s\S]*"code": "ax-string-value-required"/,
  );
  assert.doesNotMatch(
    setTextDispatchSource,
    /org\.mozilla|Firefox|Google|输入网址/,
  );
});

test("Swift target-bound MCP actions publish the persistent cursor without visibility-gating dispatch", () => {
  const helperSource = fs.readFileSync(nativeSourcePath, "utf8");
  const executeStart = helperSource.indexOf("func executeMcpAction(");
  const executeEnd = helperSource.indexOf(
    "func mcpMoveSemanticCursorBeforeDispatch(",
    executeStart,
  );
  const executeSource = helperSource.slice(executeStart, executeEnd);

  assert.match(executeSource, /case "pressText":[\s\S]*requirePressable: true/);
  assert.match(executeSource, /case "confirmText":[\s\S]*requireWritable: true/);
  assert.match(
    executeSource,
    /case "click":[\s\S]*mcpMoveSemanticCursorBeforeDispatch[\s\S]*runNativeCommandInProcess\("click"/,
  );
  assert.match(
    executeSource,
    /guard match\["matchStatus"\] as\? String == "unique"[\s\S]*mcpMoveSemanticCursorBeforeDispatch[\s\S]*runNativeCommandInProcess/,
  );
  assert.match(
    helperSource,
    /func mcpMoveSemanticCursorBeforeDispatch\([\s\S]*mcpPublishOverlay\(/,
  );
  const moveStart = helperSource.indexOf(
    "func mcpMoveSemanticCursorBeforeDispatch(",
  );
  const moveEnd = helperSource.indexOf(
    "func runNativeCommandInProcess(",
    moveStart,
  );
  const moveSource = helperSource.slice(moveStart, moveEnd);
  assert.doesNotMatch(moveSource, /targetVisibility|return false/);
  assert.doesNotMatch(moveSource, /usleep/);
  assert.doesNotMatch(executeSource, /overlayPublicationFailed/);
  assert.doesNotMatch(helperSource, /CGWarpMouseCursorPosition/);
});

test("Swift observe returns current facts without retaining a capability session", () => {
  const helperSource = fs.readFileSync(nativeSourcePath, "utf8");

  assert.match(
    helperSource,
    /var cursorEstablished = false[\s\S]*var cursorEstablishedByAction = false[\s\S]*var cursorSource: String\?/,
  );
  assert.match(
    helperSource,
    /func mcpObserveCapability\([\s\S]*mcpRequireTargetCapability\(targetRef\)[\s\S]*mcpBoundSession\([\s\S]*reason: "target-observe"[\s\S]*defer \{ mcpDestroyOverlay\(session\) \}/,
  );
  assert.match(
    helperSource,
    /func mcpInitializeSessionCursor\([\s\S]*window\["minimized"\] as\? Bool != true[\s\S]*width \/ 2[\s\S]*cursorSource = "session-start"[\s\S]*cursorNeedsInitialization = false/,
  );
  const observeStart = helperSource.indexOf("func mcpObserveCapability(");
  const observeEnd = helperSource.indexOf(
    "func mcpActions(",
    observeStart,
  );
  assert.doesNotMatch(
    helperSource.slice(observeStart, observeEnd),
    /mcpPublishOverlay\(/,
  );
  assert.match(
    helperSource,
    /func mcpReconcileOverlayAfterObservation\([\s\S]*guard session\.cursorEstablished[\s\S]*method: session\.cursorSource == "session-start"[\s\S]*recordMovement: false/,
  );
  assert.match(
    helperSource,
    /if recordMovement \{[\s\S]*cursorEstablishedByAction = true[\s\S]*cursorSource = "action"[\s\S]*\} else if session\.cursorSource == nil/,
  );
});

test("Swift P1 facade shares resolution facts and bounds full AX detail", () => {
  const helperSource = fs.readFileSync(nativeSourcePath, "utf8");

  assert.match(
    helperSource,
    /func matchingApplications\([\s\S]*func applicationInventory\([\s\S]*matchingApplications\(app: appFilter, bundle: bundleFilter\)/,
  );
  assert.match(
    helperSource,
    /func observe\([\s\S]*let targetPid = number\(object\["targetPid"\]\)[\s\S]*let targetMatches = liveRunningApplications\(\)\.filter[\s\S]*requestedMatches = targetMatches/,
  );
  assert.match(
    helperSource,
    /let perceptionLimit = axDetail == "full"[\s\S]*\? 400[\s\S]*"hardCap": axDetail == "full" \? 400 : 80/,
  );
  assert.match(
    helperSource,
    /func selectText\([\s\S]*kAXSelectedTextRangeAttribute[\s\S]*ax-selected-text-range-unsupported[\s\S]*dispatched": false/,
  );
  assert.match(
    helperSource,
    /case "setText":[\s\S]*setText text must be a string AXValue/,
  );
});

test("Swift verified keyboard fallback publishes one cursor action fact without delaying native dispatch for animation", () => {
  const helperSource = fs.readFileSync(nativeSourcePath, "utf8");
  const executeStart = helperSource.indexOf("func executeMcpAction(");
  const executeEnd = helperSource.indexOf(
    "func mcpMoveSemanticCursorBeforeDispatch(",
    executeStart,
  );
  const executeSource = helperSource.slice(executeStart, executeEnd);
  const publishStart = helperSource.indexOf(
    "func mcpMoveSemanticCursorBeforeDispatch(",
  );
  const publishEnd = helperSource.indexOf(
    "func runNativeCommandInProcess(",
    publishStart,
  );
  const publishSource = helperSource.slice(publishStart, publishEnd);

  assert.match(
    executeSource,
    /case "type", "typeText", "key", "pressKey", "hotkey", "paste":[\s\S]*let actionFact = mcpPublishDispatchedAction\([\s\S]*actionState: "press"[\s\S]*method: "keyboard-pid-fallback"[\s\S]*runNativeCommandInProcess\(type, nativeAction\)[\s\S]*result\["actionFact"\] = actionFact/,
  );
  assert.match(
    publishSource,
    /let point = mcpVisualPoint\(action: action, evidence: \[:\]\) \?\? session\.agentCursor/,
  );
  assert.match(
    publishSource,
    /recordMovement: false[\s\S]*"dispatchState": "pending"[\s\S]*"systemCursorMoved": false/,
  );
  assert.doesNotMatch(publishSource, /usleep|CGWarpMouseCursorPosition/);
  assert.match(
    helperSource,
    /func mcpVisualPoint\([\s\S]*evidence\["actionFact"\] as\? \[String: Any\][\s\S]*mcpPoint\(actionFact\["point"\]\)/,
  );
});

test("Swift transient observation failure retains the owned host and logical cursor", () => {
  const helperSource = fs.readFileSync(nativeSourcePath, "utf8");
  const observeStart = helperSource.indexOf("func observeMcpSession(");
  const observeEnd = helperSource.indexOf(
    "func mcpReconcileOverlayAfterObservation(",
    observeStart,
  );
  const observeSource = helperSource.slice(observeStart, observeEnd);
  const failureStart = observeSource.indexOf(
    'if (result["ok"] as? Bool) == false',
  );
  const successAssignment = observeSource.indexOf(
    "session.observation = result",
  );

  assert.ok(failureStart >= 0);
  assert.ok(successAssignment > failureStart);
  assert.doesNotMatch(
    observeSource.slice(failureStart, successAssignment),
    /mcpClaimHiddenOverlay\(session\)|mcpDestroyOverlay\(session\)|session\.overlay\s*=/,
  );
  assert.doesNotMatch(
    observeSource.slice(failureStart, successAssignment),
    /agentCursor = nil|cursorEstablishedByAction = false|cursorWindowOffset = nil/,
  );
  assert.match(
    helperSource,
    /let observationSucceeded = observeMcpSession\(session, reason: "pre-action", captureVisual: false\)[\s\S]*if !observationSucceeded[\s\S]*"dispatchAttempted": false[\s\S]*"dispatched": false/,
  );
  assert.match(
    observeSource,
    /if session\.targetWindowId == nil,[\s\S]*window\["minimized"\] as\? Bool != true[\s\S]*session\.targetWindowId = number\(window\["windowId"\] \?\? window\["id"\]\)\.map\(Int\.init\)/,
  );
  assert.match(
    helperSource,
    /preserveSessionError: !postObservationSucceeded[\s\S]*"postActionObservationError": postObservationError as Any/,
  );
  assert.match(
    helperSource,
    /func mcpObserveCapability\([\s\S]*reason: "target-observe"[\s\S]*if let query = args\["query"\] as\? String[\s\S]*mcpFindText/,
  );
  assert.match(
    helperSource,
    /preActionObservationError: preActionObservationError[\s\S]*postObservationError: postObservationError/,
  );
});

test("Swift unsupported AXConfirm reports dispatch-near target visibility", () => {
  const helperSource = fs.readFileSync(nativeSourcePath, "utf8");
  const start = helperSource.indexOf("func confirmText(");
  const end = helperSource.indexOf("func rectFromPayload(", start);
  const confirmSource = helperSource.slice(start, end);
  const visibilityIndex = confirmSource.indexOf(
    "let targetVisibility = frontmost?.processIdentifier == target.processIdentifier",
  );
  const capabilityIndex = confirmSource.indexOf(
    "guard axSupportsAction(element, kAXConfirmAction as String)",
  );
  assert.ok(visibilityIndex >= 0);
  assert.ok(capabilityIndex > visibilityIndex);
  assert.match(
    confirmSource.slice(capabilityIndex),
    /"ok": false,[\s\S]*"targetVisibility": targetVisibility,[\s\S]*"dispatched": false/,
  );
});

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

test("Swift application role query enables lazy windows and preserves failure fallback", (t) => {
  const swiftc = findSwiftc();
  if (!swiftc) return t.skip("swiftc is not available");
  const source = fs.readFileSync(nativeSourcePath, "utf8");
  const start = source.indexOf("func windowElements(pid:");
  const end = source.indexOf("\nfunc sameAxElement(", start);
  assert.ok(start >= 0 && end > start);
  const body = source.slice(start, end);
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "computer-use-root-role-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const fixture = `
import Foundation
typealias AXUIElement = Int
typealias CFTypeRef = Any
typealias CFString = String
let kAXRoleAttribute = "AXRole"
let kAXWindowsAttribute = "AXWindows"
enum AXError { case success, failure }
var calls: [String] = []
var roleFails = false
var windowsFail = false
var enabled = false
func AXUIElementCreateApplication(_ pid: pid_t) -> AXUIElement { Int(pid) }
func axString(_ element: AXUIElement, _ attribute: String) -> String? {
  calls.append(attribute)
  if roleFails { return nil }
  enabled = true
  return "AXApplication"
}
func AXUIElementCopyAttributeValue(_ app: AXUIElement, _ attribute: CFString, _ value: inout CFTypeRef?) -> AXError {
  calls.append(attribute)
  if windowsFail { return .failure }
  value = enabled ? [11, 12] : [11]
  return .success
}
${body}
precondition(windowElements(pid: 42) == [11, 12])
precondition(calls == ["AXRole", "AXWindows"])
calls = []; enabled = false; roleFails = true
precondition(windowElements(pid: 42) == [11])
precondition(calls == ["AXRole", "AXWindows"])
calls = []; windowsFail = true
precondition(windowElements(pid: 42).isEmpty)
precondition(calls == ["AXRole", "AXWindows"])
`;
  const input = path.join(root, "fixture.swift");
  const output = path.join(root, "fixture");
  fs.writeFileSync(input, fixture);
  const compiled = spawnSync(swiftc, [input, "-o", output], { encoding: "utf8", timeout: 60_000 });
  assert.equal(compiled.status, 0, compiled.stderr);
  const result = spawnSync(output, [], { encoding: "utf8", timeout: 5_000 });
  assert.equal(result.status, 0, result.stderr);
});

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
      "-framework",
      "Security",
      "-framework",
      "Network",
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

test("Swift AX bounded traversal reports deep, child, read and output coverage", (t) => {
  const swiftc = findSwiftc();
  if (!swiftc) return t.skip("swiftc is not available");
  const source = fs.readFileSync(nativeSourcePath, "utf8");
  const start = source.indexOf("func accessibilityElements(window:");
  const end = source.indexOf("\nfunc boundedAxChildren(", start);
  const candidateStart = source.indexOf("func axElementCandidate(");
  const candidateEnd = source.indexOf("\nfunc accessibilityCandidateMatchingTextKeys(", candidateStart);
  const textStart = source.indexOf("func boundedText(");
  assert.ok(start >= 0 && end > start);
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "computer-use-ax-walk-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const input = path.join(root, "fixture.swift");
  const output = path.join(root, "fixture");
  fs.writeFileSync(input, `
import Foundation
typealias AXUIElement = Int
${["Role", "Subrole", "Title", "Value", "Description", "Enabled", "Focused", "Selected"].map((key) => `let kAX${key}Attribute = "${key}"`).join("\n")}
let kAXSecureTextFieldSubrole = "AXSecureTextField"
var secureFixture = true
var secretReads = 0
func axString(_ element: Int, _ attribute: String) -> String? {
  switch attribute {
  case "Role": return "AXTextField"
  case "Subrole": return secureFixture ? "AXSecureTextField" : nil
  case "Title": return String(repeating: "界", count: 10_000)
  case "Value": secretReads += 1; return "private-password"
  default: return nil
  }
}
func axBool(_ element: Int, _ attribute: String) -> Bool? { true }
func axRect(_ element: Int) -> [String: Double]? { ["x": 1, "y": 2, "width": 3, "height": 4] }
func axPressable(_ element: Int) -> Bool { false }
func axWritable(_ element: Int, role: String?) -> Bool { true }
func normalizedAccessibilityText(_ value: String?) -> String? { value }
${source.slice(textStart, candidateStart)}
${source.slice(candidateStart, candidateEnd).replace("func axElementCandidate(", "func realAXCandidate(")}
let secureCandidate = realAXCandidate(0)!
precondition(secretReads == 0)
precondition(secureCandidate["value"] == nil)
precondition(secureCandidate["valueRedacted"] as? Bool == true)
precondition((secureCandidate["title"] as? String)?.count == 160)
secureFixture = false
let ordinaryCandidate = realAXCandidate(0)!
precondition(secretReads == 1 && ordinaryCandidate["value"] as? String == "private-password")
var shape = "deep"
var maximumRequested = 0
func axElementCandidate(_ node: Int) -> [String: Any]? {
  if shape == "deep" { return node == 14 ? ["title": "Target"] : nil }
  if shape == "output" { return ["title": "Target"] }
  return nil
}
func accessibilityCandidateMatchingTextKeys(_ candidate: [String: Any], normalizedQuery: String) -> [String] {
  return candidate["title"] as? String == normalizedQuery ? ["title"] : []
}
func boundedAxChildren(_ node: Int, limit: Int) -> (elements: [Int], limitations: [[String: String]]) {
  precondition(limit >= 0 && limit <= 80)
  maximumRequested = max(maximumRequested, limit)
  if shape == "error" { return ([], [["code": "accessibility-children-read-error", "message": "-25204"]]) }
  let children: [Int]
  switch shape {
  case "wide": children = node == 0 ? Array(1...1000) : []
  case "visit": children = node < 10_000 ? (1...5).map { node * 5 + $0 } : []
  default: children = node < (shape == "depth" ? 30 : 14) ? [node + 1] : []
  }
  return (Array(children.prefix(limit)), children.count > limit
    ? [["code": "accessibility-children-truncated", "message": "budget"]] : [])
}
${source.slice(start, end)}
let deep = accessibilityElements(window: 0, limit: 80, query: "Target")
precondition(deep.elements.count == 1)
precondition(deep.elements[0]["depth"] as? Int == 14)
precondition(deep.limitations.isEmpty)
for scenario in ["depth", "wide", "visit", "error", "output"] {
  shape = scenario
  let extracted = accessibilityElements(window: 0, limit: scenario == "output" ? 2 : 80)
  let codes = extracted.limitations.compactMap { $0["code"] }
  let expected = scenario == "depth" ? "accessibility-depth-truncated" :
    scenario == "error" ? "accessibility-children-read-error" :
    scenario == "output" ? "accessibility-elements-truncated" : "accessibility-children-truncated"
  precondition(codes.contains(expected))
}
precondition(maximumRequested <= 80)
`);
  const compiled = spawnSync(swiftc, [input, "-o", output], { encoding: "utf8", timeout: 60_000 });
  assert.equal(compiled.status, 0, compiled.stderr);
  const result = spawnSync(output, [], { encoding: "utf8", timeout: 5_000 });
  assert.equal(result.status, 0, result.stderr);
});

async function launchControlledWindowFixture(
  t,
  fixtureName = "TargetFixture",
  { hasWindow = true, reopenDelaySeconds = 7 } = {},
) {
  const swiftc = findSwiftc();
  assert.ok(swiftc, "swiftc is required for the controlled window fixture");
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "computer-use-window-"));
  let processIdentifier = null;
  const bundleIdentifier = `com.morpheus.tests.${fixtureName.toLowerCase()}.${path
    .basename(root)
    .replace(/[^A-Za-z0-9.-]/g, "-")
    .toLowerCase()}`;
  const bundlePath = path.join(root, `${fixtureName}.app`);
  const contentsPath = path.join(bundlePath, "Contents");
  const executableDirectory = path.join(contentsPath, "MacOS");
  const executablePath = path.join(executableDirectory, fixtureName);
  const sourcePath = path.join(root, `${fixtureName}.swift`);
  const terminate = async () => {
    if (processIdentifier !== null) {
      try {
        process.kill(processIdentifier, "SIGTERM");
      } catch {}
      const exitDeadline = Date.now() + 5_000;
      while (Date.now() < exitDeadline) {
        try {
          process.kill(processIdentifier, 0);
        } catch {
          break;
        }
        await new Promise((resolve) => setTimeout(resolve, 25));
      }
      processIdentifier = null;
    }
  };
  t.after(async () => {
    await terminate();
    fs.rmSync(root, { force: true, recursive: true });
  });
  fs.mkdirSync(executableDirectory, { recursive: true });
  fs.writeFileSync(
    path.join(contentsPath, "Info.plist"),
    `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>${fixtureName}</string>
<key>CFBundleIdentifier</key><string>${bundleIdentifier}</string>
<key>CFBundleName</key><string>${fixtureName}</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>1.0</string>
<key>CFBundleVersion</key><string>1</string>
</dict></plist>`,
  );
  fs.writeFileSync(
    sourcePath,
    `import AppKit
import Foundation

final class DelayedReopenDelegate: NSObject, NSApplicationDelegate {
  let window: NSWindow?

  init(window: NSWindow?) {
    self.window = window
  }

  func applicationShouldHandleReopen(
    _ sender: NSApplication,
    hasVisibleWindows flag: Bool
  ) -> Bool {
    self.window?.orderOut(nil)
    DispatchQueue.main.asyncAfter(
      deadline: .now() + .seconds(${reopenDelaySeconds})
    ) {
      self.window?.makeKeyAndOrderFront(nil)
      sender.activate(ignoringOtherApps: true)
    }
    return false
  }
}

@main
struct ${fixtureName} {
  static func main() {
    let app = NSApplication.shared
    app.setActivationPolicy(.regular)
${hasWindow ? `    let window: NSWindow? = NSWindow(
      contentRect: NSRect(x: 120, y: 120, width: 480, height: 320),
      styleMask: [.titled, .closable, .resizable],
      backing: .buffered,
      defer: false
    )
    window?.title = "Morpheus Computer Use ${fixtureName}"
    let field = NSTextField(frame: NSRect(x: 40, y: 180, width: 300, height: 28))
    field.stringValue = "before"
    field.setAccessibilityLabel("Harmless Field")
    window?.contentView?.addSubview(field)
    let button = NSButton(frame: NSRect(x: 40, y: 120, width: 180, height: 32))
    button.title = "Harmless Button"
    button.setAccessibilityLabel("Harmless Button")
    window?.contentView?.addSubview(button)
    window?.makeKeyAndOrderFront(nil)
` : "    let window: NSWindow? = nil"}
    let delegate = DelayedReopenDelegate(window: window)
    app.delegate = delegate
    app.activate(ignoringOtherApps: true)
    FileHandle.standardOutput.write(Data("READY\\n".utf8))
    app.run()
    _ = delegate
  }
}
`,
  );
  const compiled = spawnSync(
    swiftc,
    [
      sourcePath,
      "-parse-as-library",
      "-framework",
      "AppKit",
      "-o",
      executablePath,
    ],
    { encoding: "utf8" },
  );
  assert.equal(
    compiled.status,
    0,
    `fixture swiftc failed\nstdout:\n${compiled.stdout}\nstderr:\n${compiled.stderr}`,
  );
  const launched = spawnSync("open", [bundlePath], { encoding: "utf8" });
  assert.equal(
    launched.status,
    0,
    `could not launch fixture app\nstdout:\n${launched.stdout}\nstderr:\n${launched.stderr}`,
  );
  const deadline = Date.now() + 10_000;
  const canonicalExecutablePath = fs.realpathSync(executablePath);
  while (processIdentifier === null && Date.now() < deadline) {
    const processes = spawnSync("ps", ["-axo", "pid=,command="], {
      encoding: "utf8",
    });
    const match = processes.stdout
      .split("\n")
      .map((line) => line.trim().match(/^(\d+)\s+(.+)$/))
      .find((entry) => entry?.[2]?.startsWith(canonicalExecutablePath));
    processIdentifier = match ? Number(match[1]) : null;
  }
  assert.ok(processIdentifier, "controlled window fixture process did not launch");
  return {
    bundleIdentifier,
    fixtureName,
    processIdentifier,
    terminate,
  };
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
import Darwin

@main
struct Probe {
  static func main() throws {
    if CommandLine.arguments.count == 3, CommandLine.arguments[1] == "geometry-scope" {
      let targetRef = CommandLine.arguments[2]
      let target = try mcpRequireTargetCapability(targetRef)
      let app = liveRunningApplications().first { $0.processIdentifier == target.processIdentifier }!
      let forcedWindowServerSummary = appSummary(
        app, trusted: false, frontmost: false, explicitWindowId: target.windowId
      )
      let runtime = InMemoryScopeRuntime()
      let started = try runtime.handle(operation: "start", arguments: [
        "targetRef": targetRef, "prepareForeground": false,
      ])
      let stopped = try runtime.handle(operation: "stop", arguments: [
        "scopeRef": started["scopeRef"]!,
      ])
      let output: [String: Any] = [
        "forcedSummary": forcedWindowServerSummary,
        "observation": started["observation"]!,
        "stopped": stopped,
      ]
      FileHandle.standardOutput.write(
        try JSONSerialization.data(withJSONObject: mcpJsonValue(output))
      )
      return
    }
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
    let activationCandidates = [
      ActivationCandidateFact(
        processIdentifier: 42,
        processStartedAtMs: 100,
        bundleIdentifier: "com.example.target",
        regular: true
      ),
    ]
    let activationEligibility: [String: Bool] = [
      "unique": activationCandidateIsUnique(
        activationCandidates,
        processIdentifier: 42,
        processStartedAtMs: 100,
        bundleIdentifier: "com.example.target"
      ),
      "multiple": activationCandidateIsUnique(
        activationCandidates + [
          ActivationCandidateFact(
            processIdentifier: 43,
            processStartedAtMs: 101,
            bundleIdentifier: "com.example.target",
            regular: true
          ),
        ],
        processIdentifier: 42,
        processStartedAtMs: 100,
        bundleIdentifier: "com.example.target"
      ),
      "replaced": activationCandidateIsUnique(
        activationCandidates,
        processIdentifier: 42,
        processStartedAtMs: 999,
        bundleIdentifier: "com.example.target"
      ),
    ]
    let foregroundCases: [String: ForegroundTransitionResolution] = [
      "axSourceWorkspaceTarget": resolveForegroundTransition(
        systemFocusedPid: 7,
        workspaceFrontmostPid: 42,
        targetPid: 42,
        sourcePid: 7
      ),
      "axTargetWorkspaceSource": resolveForegroundTransition(
        systemFocusedPid: 42,
        workspaceFrontmostPid: 7,
        targetPid: 42,
        sourcePid: 7
      ),
      "bothTarget": resolveForegroundTransition(
        systemFocusedPid: 42,
        workspaceFrontmostPid: 42,
        targetPid: 42,
        sourcePid: 7
      ),
      "bothThirdParty": resolveForegroundTransition(
        systemFocusedPid: 99,
        workspaceFrontmostPid: 99,
        targetPid: 42,
        sourcePid: 7
      ),
      "axThirdWorkspaceTarget": resolveForegroundTransition(
        systemFocusedPid: 99,
        workspaceFrontmostPid: 42,
        targetPid: 42,
        sourcePid: 7
      ),
      "sourceThirdTransition": resolveForegroundTransition(
        systemFocusedPid: 7,
        workspaceFrontmostPid: 99,
        targetPid: 42,
        sourcePid: 7
      ),
      "bothSource": resolveForegroundTransition(
        systemFocusedPid: 7,
        workspaceFrontmostPid: 7,
        targetPid: 42,
        sourcePid: 7
      ),
      "bothUnknown": resolveForegroundTransition(
        systemFocusedPid: nil,
        workspaceFrontmostPid: nil,
        targetPid: 42,
        sourcePid: 7
      ),
      "differentThirdParties": resolveForegroundTransition(
        systemFocusedPid: 98,
        workspaceFrontmostPid: 99,
        targetPid: 42,
        sourcePid: 7
      ),
      "nilSourceSingleThird": resolveForegroundTransition(
        systemFocusedPid: 99,
        workspaceFrontmostPid: nil,
        targetPid: 42,
        sourcePid: nil
      ),
    ]
    let foregroundResolutions = foregroundCases.mapValues {
      [
        "resolution": $0.resolution,
        "disagreement": $0.disagreement,
      ] as [String: Any]
    }
    let transitionThenConverged = [
      foregroundCases["axSourceWorkspaceTarget"]!.resolution,
      foregroundCases["bothTarget"]!.resolution,
    ]
    let exactRecipientChecks: [String: Bool] = [
      "exact": exactForegroundRecipientIsVerified(
        foregroundResolution:
          foregroundCases["axSourceWorkspaceTarget"]!.resolution,
        focusedWindowId: 22,
        targetWindowId: 22
      ),
      "windowMismatch": exactForegroundRecipientIsVerified(
        foregroundResolution:
          foregroundCases["axSourceWorkspaceTarget"]!.resolution,
        focusedWindowId: 23,
        targetWindowId: 22
      ),
    ]
    let coldActivationProofDeadlineMs = singleActivationProofDeadlineMs(
      requestEndMs: 900
    )
    let activationTimingChecks: [String: Any] = [
      "coldDeadlineMs": coldActivationProofDeadlineMs,
      "targetAt1500Accepted": activationProofSampleIsInBounds(
        sampleMs: 1_500,
        proofDeadlineMs: coldActivationProofDeadlineMs
      ),
      "targetAt1899Accepted": activationProofSampleIsInBounds(
        sampleMs: 1_899,
        proofDeadlineMs: coldActivationProofDeadlineMs
      ),
      "targetAtDeadlineRejected": activationProofSampleIsInBounds(
        sampleMs: 1_900,
        proofDeadlineMs: coldActivationProofDeadlineMs
      ),
      "targetAfterCapRejected": activationProofSampleIsInBounds(
        sampleMs: 2_201,
        proofDeadlineMs: singleActivationProofDeadlineMs(
          requestEndMs: 1_400
        )
      ),
    ]
    let activationFailureDispositions: [String: String] = [
      "neverForeground": activationFailureDisposition(
        targetStillMatches: true,
        targetEverOwnedForeground: false,
        unexpectedForegroundObserved: false
      ),
      "targetEverButProofFailed": activationFailureDisposition(
        targetStillMatches: true,
        targetEverOwnedForeground: true,
        unexpectedForegroundObserved: false
      ),
      "thirdParty": activationFailureDisposition(
        targetStillMatches: true,
        targetEverOwnedForeground: false,
        unexpectedForegroundObserved: true
      ),
      "targetReplaced": activationFailureDisposition(
        targetStillMatches: false,
        targetEverOwnedForeground: false,
        unexpectedForegroundObserved: false
      ),
    ]
    let fakePermission = runBoundedOpenActivationProcess(
      executablePath: "/bin/sh",
      arguments: ["-c", "echo 'not authorized (-1743) automation' >&2; exit 1"],
      deadline: Date().addingTimeInterval(1)
    )
    let fakeTimeoutStartedAt = Date()
    let fakeTimeout = runBoundedOpenActivationProcess(
      executablePath: "/bin/sh",
      arguments: [
        "-c",
        "trap '' TERM; while :; do printf 'stderr-fill-0123456789' >&2; done",
      ],
      deadline: Date().addingTimeInterval(0.2)
    )
    let fakeTimeoutElapsedMs = Int(
      Date().timeIntervalSince(fakeTimeoutStartedAt) * 1_000
    )
    let coordinateKinds: [String: Any] = [
      "firefoxComboBox": coordinateActionKind(
        role: "AXComboBox",
        pressable: true,
        writable: true
      ) as Any,
      "button": coordinateActionKind(
        role: "AXButton",
        pressable: true,
        writable: false
      ) as Any,
      "unknownBoth": coordinateActionKind(
        role: "AXUnknown",
        pressable: true,
        writable: true
      ) as Any,
    ]
    func coordinateTraversalLabel(
      _ classification: CoordinateTraversalClassification
    ) -> String {
      switch classification {
      case .supportedAction:
        return "supported-action"
      case .unsupportedActionable:
        return "unsupported-actionable"
      case .continueTraversal:
        return "continue-traversal"
      }
    }
    let coordinateTraversalClassifications = [
      "directUnsupportedActionable": coordinateTraversalLabel(
        coordinateTraversalClassification(
          role: "AXUnknown",
          pressable: true,
          writable: false,
          depth: 0,
          matchesTargetWindowBounds: false
        )
      ),
      "directFullWindowGroup": coordinateTraversalLabel(
        coordinateTraversalClassification(
          role: "AXGroup",
          pressable: true,
          writable: false,
          depth: 0,
          matchesTargetWindowBounds: true
        )
      ),
      "nearestRow": coordinateTraversalLabel(
        coordinateTraversalClassification(
          role: "AXRow",
          pressable: true,
          writable: false,
          depth: 1,
          matchesTargetWindowBounds: false
        )
      ),
      "nonFullWindowGroup": coordinateTraversalLabel(
        coordinateTraversalClassification(
          role: "AXGroup",
          pressable: false,
          writable: true,
          depth: 2,
          matchesTargetWindowBounds: false
        )
      ),
      "fullWindowContainerAncestor": coordinateTraversalLabel(
        coordinateTraversalClassification(
          role: "AXWebArea",
          pressable: false,
          writable: true,
          depth: 8,
          matchesTargetWindowBounds: true
        )
      ),
      "supportedButton": coordinateTraversalLabel(
        coordinateTraversalClassification(
          role: "AXButton",
          pressable: true,
          writable: false,
          depth: 3,
          matchesTargetWindowBounds: false
        )
      ),
      "supportedWritable": coordinateTraversalLabel(
        coordinateTraversalClassification(
          role: "AXTextField",
          pressable: false,
          writable: true,
          depth: 2,
          matchesTargetWindowBounds: false
        )
      ),
      "noActionFlags": coordinateTraversalLabel(
        coordinateTraversalClassification(
          role: "AXUnknown",
          pressable: false,
          writable: false,
          depth: 1,
          matchesTargetWindowBounds: false
        )
      ),
    ]
    let coordinateRectClassifications = [
      "matching": coordinateRectsMatch(
        ["x": 10, "y": 20, "width": 800, "height": 600],
        ["x": 11, "y": 19, "width": 801, "height": 599]
      ),
      "different": coordinateRectsMatch(
        ["x": 10, "y": 20, "width": 400, "height": 300],
        ["x": 10, "y": 20, "width": 800, "height": 600]
      ),
      "outsideTolerance": coordinateRectsMatch(
        ["x": 12.01, "y": 20, "width": 800, "height": 600],
        ["x": 10, "y": 20, "width": 800, "height": 600]
      ),
      "missing": coordinateRectsMatch(
        nil,
        ["x": 10, "y": 20, "width": 800, "height": 600]
      ),
    ]
    let initialConflict = coordinateTraversalUpdate(
      conflictingRole: false,
      hasTarget: false,
      classification: .unsupportedActionable
    )
    let supportedAfterConflict = coordinateTraversalUpdate(
      conflictingRole: initialConflict.conflictingRole,
      hasTarget: false,
      classification: .supportedAction("press")
    )
    let firstSupported = coordinateTraversalUpdate(
      conflictingRole: false,
      hasTarget: false,
      classification: .supportedAction("press")
    )
    let duplicateSupported = coordinateTraversalUpdate(
      conflictingRole: false,
      hasTarget: true,
      classification: .supportedAction("press")
    )
    let coordinateTraversalUpdates = [
      "unsupportedSetsConflict": initialConflict.conflictingRole,
      "supportedAfterConflictPreservesConflict":
        supportedAfterConflict.conflictingRole,
      "supportedAfterConflictRejected":
        !supportedAfterConflict.acceptsSupportedAction,
      "firstSupportedAccepted": firstSupported.acceptsSupportedAction,
      "duplicateSupportedRejected": !duplicateSupported.acceptsSupportedAction,
    ]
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
    func coordinateHitIdentityLabel(
      _ outcome: CoordinateHitTestOutcome?
    ) -> String {
      guard let outcome = outcome else {
        return "target-or-unknown"
      }
      switch outcome {
      case .trustedOverlayCover:
        return "trusted-overlay"
      case .rejected:
        return "rejected"
      case .actionable:
        return "actionable"
      case .noActionableContent:
        return "no-actionable-content"
      }
    }
    let coordinateHitIdentityClassifications = [
      "samePidExactOverlay": coordinateHitIdentityLabel(
        coordinateHitWindowIdentity(
          hitPid: 42,
          hitWindowId: 9002,
          targetPid: 42,
          trustedOverlayPid: 42,
          trustedOverlayWindowId: 9002
        )
      ),
      "foreignExactOverlay": coordinateHitIdentityLabel(
        coordinateHitWindowIdentity(
          hitPid: 9001,
          hitWindowId: 9002,
          targetPid: 42,
          trustedOverlayPid: 9001,
          trustedOverlayWindowId: 9002
        )
      ),
      "trustedPidWrongWindow": coordinateHitIdentityLabel(
        coordinateHitWindowIdentity(
          hitPid: 9001,
          hitWindowId: 9003,
          targetPid: 42,
          trustedOverlayPid: 9001,
          trustedOverlayWindowId: 9002
        )
      ),
      "foreignOverlay": coordinateHitIdentityLabel(
        coordinateHitWindowIdentity(
          hitPid: 8001,
          hitWindowId: 8002,
          targetPid: 42,
          trustedOverlayPid: 9001,
          trustedOverlayWindowId: 9002
        )
      ),
      "missingOverlayIdentity": coordinateHitIdentityLabel(
        coordinateHitWindowIdentity(
          hitPid: 9001,
          hitWindowId: 9002,
          targetPid: 42,
          trustedOverlayPid: nil,
          trustedOverlayWindowId: nil
        )
      ),
    ]
    let coordinateWindowBoundaryClassifications = [
      "exactTargetWindow": coordinateWindowBoundaryMatches(
        elementPid: 42,
        role: "AXWindow",
        elementWindowId: 123,
        targetPid: 42,
        targetWindowId: 123
      ),
      "wrongWindow": coordinateWindowBoundaryMatches(
        elementPid: 42,
        role: "AXWindow",
        elementWindowId: 124,
        targetPid: 42,
        targetWindowId: 123
      ),
      "missingWindow": coordinateWindowBoundaryMatches(
        elementPid: 42,
        role: "AXWindow",
        elementWindowId: nil,
        targetPid: 42,
        targetWindowId: 123
      ),
      "crossPid": coordinateWindowBoundaryMatches(
        elementPid: 9001,
        role: "AXWindow",
        elementWindowId: 123,
        targetPid: 42,
        targetWindowId: 123
      ),
      "nonWindow": coordinateWindowBoundaryMatches(
        elementPid: 42,
        role: "AXButton",
        elementWindowId: 123,
        targetPid: 42,
        targetWindowId: 123
      ),
    ]
    func windowFact(
      id: Int,
      pid: Int,
      x: Double,
      y: Double,
      width: Double,
      height: Double,
      alpha: Double = 1,
      ownerName: String? = nil,
      windowName: String? = nil,
      layer: Int? = nil,
      isOnscreen: Bool? = nil,
      sharingState: Int? = nil,
      storeType: Int? = nil
    ) -> [String: Any] {
      var fact: [String: Any] = [
        kCGWindowNumber as String: id,
        kCGWindowOwnerPID as String: pid,
        kCGWindowAlpha as String: alpha,
        kCGWindowBounds as String: [
          "X": x,
          "Y": y,
          "Width": width,
          "Height": height,
        ],
      ]
      if let ownerName { fact[kCGWindowOwnerName as String] = ownerName }
      if let windowName { fact[kCGWindowName as String] = windowName }
      if let layer { fact[kCGWindowLayer as String] = layer }
      if let isOnscreen { fact[kCGWindowIsOnscreen as String] = isOnscreen }
      if let sharingState {
        fact[kCGWindowSharingState as String] = sharingState
      }
      if let storeType { fact[kCGWindowStoreType as String] = storeType }
      return fact
    }
    let keyboardTargetBounds = [
      "x": 10.0, "y": 20.0, "width": 640.0, "height": 480.0,
    ]
    let keyboardTargetWindow = windowFact(
      id: 123, pid: 42, x: 10, y: 20, width: 640, height: 480
    )
    func keyboardVisibility(
      windows: [[String: Any]],
      trustedOverlayPid: pid_t? = nil,
      trustedOverlayWindowId: Int? = nil,
      screenFrames: [CGRect] = [CGRect(x: 0, y: 0, width: 1000, height: 800)]
    ) -> Bool {
      exactWindowVisibilityProof(
        targetPid: 42,
        windowId: 123,
        bounds: keyboardTargetBounds,
        trustedOverlayPid: trustedOverlayPid,
        trustedOverlayWindowId: trustedOverlayWindowId,
        windows: windows,
        screenFrames: screenFrames
      ).ok
    }
    let keyboardVisibilityClassifications = [
      "unobscured": keyboardVisibility(windows: [keyboardTargetWindow]),
      "unsampledStripBlocked": keyboardVisibility(windows: [
        windowFact(id: 500, pid: 77, x: 10, y: 140, width: 640, height: 20),
        keyboardTargetWindow,
      ]),
      "trustedOverlayIgnored": keyboardVisibility(
        windows: [
          windowFact(id: 900, pid: 88, x: 10, y: 20, width: 640, height: 480),
          keyboardTargetWindow,
        ],
        trustedOverlayPid: 88,
        trustedOverlayWindowId: 900
      ),
      "transparentCoverIgnored": keyboardVisibility(windows: [
        windowFact(
          id: 501, pid: 77, x: 10, y: 20, width: 640, height: 480,
          alpha: 0
        ),
        keyboardTargetWindow,
      ]),
      "tinyPositiveAlphaBlocked": keyboardVisibility(windows: [
        windowFact(
          id: 502, pid: 77, x: 10, y: 20, width: 640, height: 480,
          alpha: 0.001
        ),
        keyboardTargetWindow,
      ]),
      "systemCursorSurfaceIgnored": keyboardVisibility(windows: [
        windowFact(
          id: 4, pid: 607, x: 437, y: 400, width: 28, height: 40,
          ownerName: "Window Server", windowName: "Cursor",
          layer: Int(CGWindowLevelForKey(.cursorWindow)), isOnscreen: true,
          sharingState: Int(CGWindowSharingType.readOnly.rawValue),
          storeType: Int(CGWindowBackingType.backingStoreBuffered.rawValue)
        ),
        keyboardTargetWindow,
      ]),
      "appCursorLookalikeBlocked": keyboardVisibility(windows: [
        windowFact(
          id: 503, pid: 77, x: 437, y: 400, width: 28, height: 40,
          ownerName: "Other App", windowName: "Cursor",
          layer: Int(CGWindowLevelForKey(.cursorWindow)), isOnscreen: true,
          sharingState: Int(CGWindowSharingType.readOnly.rawValue),
          storeType: Int(CGWindowBackingType.backingStoreBuffered.rawValue)
        ),
        keyboardTargetWindow,
      ]),
      "windowServerCursorWrongLayerBlocked": keyboardVisibility(windows: [
        windowFact(
          id: 504, pid: 607, x: 437, y: 400, width: 28, height: 40,
          ownerName: "Window Server", windowName: "Cursor", layer: 0,
          isOnscreen: true,
          sharingState: Int(CGWindowSharingType.readOnly.rawValue),
          storeType: Int(CGWindowBackingType.backingStoreBuffered.rawValue)
        ),
        keyboardTargetWindow,
      ]),
      "windowServerNonCursorSurfaceBlocked": keyboardVisibility(windows: [
        windowFact(
          id: 505, pid: 607, x: 437, y: 400, width: 28, height: 40,
          ownerName: "Window Server", windowName: "Visible Surface",
          layer: Int(CGWindowLevelForKey(.cursorWindow)), isOnscreen: true,
          sharingState: Int(CGWindowSharingType.readOnly.rawValue),
          storeType: Int(CGWindowBackingType.backingStoreBuffered.rawValue)
        ),
        keyboardTargetWindow,
      ]),
      "oversizedCursorSurfaceBlocked": keyboardVisibility(windows: [
        windowFact(
          id: 506, pid: 607, x: 10, y: 20, width: 640, height: 480,
          ownerName: "Window Server", windowName: "Cursor",
          layer: Int(CGWindowLevelForKey(.cursorWindow)), isOnscreen: true,
          sharingState: Int(CGWindowSharingType.readOnly.rawValue),
          storeType: Int(CGWindowBackingType.backingStoreBuffered.rawValue)
        ),
        keyboardTargetWindow,
      ]),
      "targetMissing": keyboardVisibility(windows: []),
      "crossDisplayRejected": keyboardVisibility(
        windows: [keyboardTargetWindow],
        screenFrames: [CGRect(x: 0, y: 0, width: 400, height: 800)]
      ),
      "upperDisplayAccepted": exactWindowVisibilityProof(
        targetPid: 42,
        windowId: 123,
        bounds: ["x": 10, "y": -700, "width": 300, "height": 200],
        trustedOverlayPid: nil,
        trustedOverlayWindowId: nil,
        windows: [
          windowFact(id: 123, pid: 42, x: 10, y: -700, width: 300, height: 200)
        ],
        screenFrames: [CGRect(x: 0, y: -900, width: 1000, height: 900)]
      ).ok,
      "lowerDisplayAccepted": exactWindowVisibilityProof(
        targetPid: 42,
        windowId: 123,
        bounds: ["x": 10, "y": 900, "width": 300, "height": 200],
        trustedOverlayPid: nil,
        trustedOverlayWindowId: nil,
        windows: [
          windowFact(id: 123, pid: 42, x: 10, y: 900, width: 300, height: 200)
        ],
        screenFrames: [CGRect(x: 0, y: 800, width: 1000, height: 900)]
      ).ok,
      "verticalSpanRejected": exactWindowVisibilityProof(
        targetPid: 42,
        windowId: 123,
        bounds: ["x": 10, "y": 750, "width": 300, "height": 100],
        trustedOverlayPid: nil,
        trustedOverlayWindowId: nil,
        windows: [
          windowFact(id: 123, pid: 42, x: 10, y: 750, width: 300, height: 100)
        ],
        screenFrames: [
          CGRect(x: 0, y: 0, width: 1000, height: 800),
          CGRect(x: 0, y: 800, width: 1000, height: 800),
        ]
      ).ok,
    ]
    let coordinatePoint = CGPoint(x: 100, y: 40)
    func coordinateVisibility(
      windows: [[String: Any]]
    ) -> (ok: Bool, evidence: [String: Any]) {
      exactWindowActionRegionVisibilityProof(
        targetPid: 42,
        windowId: 123,
        bounds: keyboardTargetBounds,
        point: coordinatePoint,
        trustedOverlayPid: nil,
        trustedOverlayWindowId: nil,
        windows: windows,
        screenFrames: [CGRect(x: 0, y: 0, width: 1000, height: 800)]
      )
    }
    func pointVisibility(
      windows: [[String: Any]]
    ) -> (ok: Bool, evidence: [String: Any]) {
      exactWindowPointVisibilityProof(
        targetPid: 42,
        windowId: 123,
        point: coordinatePoint,
        trustedOverlayPid: nil,
        trustedOverlayWindowId: nil,
        windows: windows
      )
    }
    let strictSystemCursorAtActionPoint = windowFact(
      id: 4, pid: 607, x: 99, y: 39, width: 4, height: 4,
      ownerName: "Window Server", windowName: "Cursor",
      layer: Int(CGWindowLevelForKey(.cursorWindow)), isOnscreen: true,
      sharingState: Int(CGWindowSharingType.readOnly.rawValue),
      storeType: Int(CGWindowBackingType.backingStoreBuffered.rawValue)
    )
    let cursorLookalikeAtActionPoint = windowFact(
      id: 5, pid: 607, x: 99, y: 39, width: 4, height: 4,
      ownerName: "Window Server", windowName: "Cursor", layer: 0,
      isOnscreen: true,
      sharingState: Int(CGWindowSharingType.readOnly.rawValue),
      storeType: Int(CGWindowBackingType.backingStoreBuffered.rawValue)
    )
    func blockingPointSurface(
      id: Int,
      pid: Int,
      ownerName: String,
      windowName: String
    ) -> [String: Any] {
      windowFact(
        id: id, pid: pid, x: 99, y: 39, width: 4, height: 4,
        ownerName: ownerName, windowName: windowName
      )
    }
    let pointVisibilityClassifications: [String: Any] = [
      "strictSystemCursorAllowed": pointVisibility(windows: [
        strictSystemCursorAtActionPoint,
        keyboardTargetWindow,
      ]).ok,
      "cursorLookalikeBlocked": !pointVisibility(windows: [
        cursorLookalikeAtActionPoint,
        keyboardTargetWindow,
      ]).ok,
      "dockBlocked": !pointVisibility(windows: [
        blockingPointSurface(
          id: 16, pid: 3583, ownerName: "Dock", windowName: ""
        ),
        keyboardTargetWindow,
      ]).ok,
      "launchpadBlocked": !pointVisibility(windows: [
        blockingPointSurface(
          id: 17, pid: 3583, ownerName: "Dock", windowName: "Launchpad"
        ),
        keyboardTargetWindow,
      ]).ok,
      "menuBlocked": !pointVisibility(windows: [
        blockingPointSurface(
          id: 18, pid: 607, ownerName: "Window Server", windowName: "Menubar"
        ),
        keyboardTargetWindow,
      ]).ok,
      "otherAppBlocked": !pointVisibility(windows: [
        blockingPointSurface(
          id: 19, pid: 77, ownerName: "Other App", windowName: "Panel"
        ),
        keyboardTargetWindow,
      ]).ok,
      "regionAndPointAgree": coordinateVisibility(windows: [
        strictSystemCursorAtActionPoint,
        keyboardTargetWindow,
      ]).ok,
      "ignoredSystemCursorSurfaceCount":
        pointVisibility(windows: [
          strictSystemCursorAtActionPoint,
          keyboardTargetWindow,
        ]).evidence["ignoredSystemCursorSurfaceCount"] as Any,
    ]
    let dockOutsideActionRegion = coordinateVisibility(windows: [
      windowFact(
        id: 16, pid: 3583, x: 10, y: 450, width: 640, height: 50,
        ownerName: "Dock"
      ),
      keyboardTargetWindow,
    ])
    let dockCoveringActionRegion = coordinateVisibility(windows: [
      windowFact(
        id: 16, pid: 3583, x: 99, y: 39, width: 4, height: 4,
        ownerName: "Dock"
      ),
      keyboardTargetWindow,
    ])
    let otherAppCoveringActionRegion = coordinateVisibility(windows: [
      windowFact(
        id: 600, pid: 77, x: 99, y: 39, width: 4, height: 4,
        ownerName: "Other App"
      ),
      keyboardTargetWindow,
    ])
    let transparentActionRegionCover = coordinateVisibility(windows: [
      windowFact(
        id: 601, pid: 77, x: 99, y: 39, width: 4, height: 4,
        alpha: 0, ownerName: "Other App"
      ),
      keyboardTargetWindow,
    ])
    let edgeActionRegion = exactWindowActionRegionVisibilityProof(
      targetPid: 42,
      windowId: 123,
      bounds: keyboardTargetBounds,
      point: CGPoint(x: 10, y: 20),
      trustedOverlayPid: nil,
      trustedOverlayWindowId: nil,
      windows: [keyboardTargetWindow],
      screenFrames: [CGRect(x: 0, y: 0, width: 1000, height: 800)]
    )
    let coordinateVisibilityClassifications: [String: Any] = [
      "dockOutsideActionRegionAllowed": dockOutsideActionRegion.ok,
      "dockCoveringActionRegionBlocked": !dockCoveringActionRegion.ok,
      "otherAppCoveringActionRegionBlocked": !otherAppCoveringActionRegion.ok,
      "transparentActionRegionCoverIgnored": transparentActionRegionCover.ok,
      "targetMissingBlocked": !coordinateVisibility(windows: []).ok,
      "proofKind": dockOutsideActionRegion.evidence["proofKind"] as Any,
      "nonOverlappingSurfaceCount":
        dockOutsideActionRegion.evidence["nonOverlappingSurfaceCount"] as Any,
      "dockBlockerOwner":
        ((dockCoveringActionRegion.evidence["blockers"] as? [[String: Any]])?
          .first?["ownerName"]) as Any,
      "dockBlockerBounds":
        ((dockCoveringActionRegion.evidence["blockers"] as? [[String: Any]])?
          .first?["bounds"]) as Any,
      "edgeActionRegion": edgeActionRegion.evidence["actionRegion"] as Any,
    ]
    let overlaySummary: [String: Any] = [
      "title": "",
      "position": ["x": 10.0, "y": 20.0],
      "size": ["width": 800.0, "height": 600.0],
    ]
    let samePidSameBoundsWindows: [[String: Any]] = [
      [
        kCGWindowNumber as String: 123,
        kCGWindowOwnerPID as String: 42,
        kCGWindowName as String: "Root Worker",
        kCGWindowBounds as String: [
          "X": 10.0,
          "Y": 20.0,
          "Width": 800.0,
          "Height": 600.0,
        ],
      ],
      [
        kCGWindowNumber as String: 9002,
        kCGWindowOwnerPID as String: 42,
        kCGWindowName as String: "",
        kCGWindowBounds as String: [
          "X": 10.0,
          "Y": 20.0,
          "Width": 800.0,
          "Height": 600.0,
        ],
      ],
    ]
    let trustedOverlayIdentifiers: [String: Any] = [
      "samePidSameBounds": trustedOverlayWindowIdentifier(
        pid: 42,
        summary: overlaySummary,
        trustedOverlayPid: 42,
        trustedOverlayWindowId: 9002,
        windowInfo: samePidSameBoundsWindows
      ) as Any,
      "wrongWindowRejected": trustedOverlayWindowIdentifier(
        pid: 42,
        summary: overlaySummary,
        trustedOverlayPid: 42,
        trustedOverlayWindowId: 9999,
        windowInfo: samePidSameBoundsWindows
      ) == nil,
      "wrongPidRejected": trustedOverlayWindowIdentifier(
        pid: 42,
        summary: overlaySummary,
        trustedOverlayPid: 41,
        trustedOverlayWindowId: 9002,
        windowInfo: samePidSameBoundsWindows
      ) == nil,
      "titleMismatchRejected": trustedOverlayWindowIdentifier(
        pid: 42,
        summary: overlaySummary.merging(["title": "Root Worker"]) { _, new in new },
        trustedOverlayPid: 42,
        trustedOverlayWindowId: 9002,
        windowInfo: samePidSameBoundsWindows
      ) == nil,
      "boundsMismatchRejected": trustedOverlayWindowIdentifier(
        pid: 42,
        summary: overlaySummary.merging([
          "position": ["x": 12.0, "y": 20.0]
        ]) { _, new in new },
        trustedOverlayPid: 42,
        trustedOverlayWindowId: 9002,
        windowInfo: samePidSameBoundsWindows
      ) == nil,
      "missingIdentityRejected": trustedOverlayWindowIdentifier(
        pid: 42,
        summary: overlaySummary,
        trustedOverlayPid: nil,
        trustedOverlayWindowId: nil,
        windowInfo: samePidSameBoundsWindows
      ) == nil,
      "indistinguishableWindowRejected": trustedOverlayWindowIdentifier(
        pid: 42,
        summary: overlaySummary,
        trustedOverlayPid: 42,
        trustedOverlayWindowId: 9002,
        windowInfo: samePidSameBoundsWindows + [[
          kCGWindowNumber as String: 9003,
          kCGWindowOwnerPID as String: 42,
          kCGWindowName as String: "",
          kCGWindowBounds as String: [
            "X": 10.0,
            "Y": 20.0,
            "Width": 800.0,
            "Height": 600.0,
          ],
        ]]
      ) == nil,
    ]
    let trustedOverlayStatuses = [
      "matched": trustedOverlayWindowIdentity(
        pid: 42,
        summary: overlaySummary,
        trustedOverlayPid: 42,
        trustedOverlayWindowId: 9002,
        windowInfo: samePidSameBoundsWindows
      ).status,
      "wrongWindow": trustedOverlayWindowIdentity(
        pid: 42,
        summary: overlaySummary,
        trustedOverlayPid: 42,
        trustedOverlayWindowId: 9999,
        windowInfo: samePidSameBoundsWindows
      ).status,
      "wrongPid": trustedOverlayWindowIdentity(
        pid: 42,
        summary: overlaySummary,
        trustedOverlayPid: 41,
        trustedOverlayWindowId: 9002,
        windowInfo: samePidSameBoundsWindows
      ).status,
      "titleMismatch": trustedOverlayWindowIdentity(
        pid: 42,
        summary: overlaySummary.merging(["title": "Root Worker"]) { _, new in new },
        trustedOverlayPid: 42,
        trustedOverlayWindowId: 9002,
        windowInfo: samePidSameBoundsWindows
      ).status,
      "boundsMismatch": trustedOverlayWindowIdentity(
        pid: 42,
        summary: overlaySummary.merging([
          "position": ["x": 12.0, "y": 20.0]
        ]) { _, new in new },
        trustedOverlayPid: 42,
        trustedOverlayWindowId: 9002,
        windowInfo: samePidSameBoundsWindows
      ).status,
      "missingIdentity": trustedOverlayWindowIdentity(
        pid: 42,
        summary: overlaySummary,
        trustedOverlayPid: nil,
        trustedOverlayWindowId: nil,
        windowInfo: samePidSameBoundsWindows
      ).status,
      "indistinguishable": trustedOverlayWindowIdentity(
        pid: 42,
        summary: overlaySummary,
        trustedOverlayPid: 42,
        trustedOverlayWindowId: 9002,
        windowInfo: samePidSameBoundsWindows + [[
          kCGWindowNumber as String: 9003,
          kCGWindowOwnerPID as String: 42,
          kCGWindowName as String: "",
          kCGWindowBounds as String: [
            "X": 10.0,
            "Y": 20.0,
            "Width": 800.0,
            "Height": 600.0,
          ],
        ]]
      ).status,
    ]
    let diagnosticActionResult: [String: Any] = [
      "ok": true,
      "tool": "computer.act",
      "status": "blocked",
      "policy": [
        "kind": "target-bound-action-unsupported",
        "allowed": false,
        "reason": "Exact-window AX hierarchy rejected.",
      ],
      "evidence": [
        "ok": false,
        "dispatchMode": "unsupported",
        "dispatched": false,
        "limitation": [
          "code": "target-bound-action-unsupported",
          "message": "Exact-window AX hierarchy rejected.",
        ],
        "coordinateHitTest": [
          "version": "coordinate-hit-test-v1",
          "stage": "parent-traversal",
          "reason": "parent-exhausted",
          "trustedOverlayStatus": "indistinguishable-window",
        ],
      ],
    ]
    let compactDiagnosticAction = formatMcpToolResult(diagnosticActionResult)
    let fullDiagnosticAction = formatMcpToolResult(
      diagnosticActionResult,
      includeDiagnostics: true
    )
    let compactDiagnosticStructured =
      compactDiagnosticAction["structuredContent"] as? [String: Any]
    let fullDiagnosticStructured =
      fullDiagnosticAction["structuredContent"] as? [String: Any]
    let fullDiagnosticResult =
      (fullDiagnosticStructured?["debug"] as? [String: Any])?["fullResult"]
        as? [String: Any]
    let fullDiagnosticEvidence =
      fullDiagnosticResult?["evidence"] as? [String: Any]
    let fullCoordinateDiagnostic =
      fullDiagnosticEvidence?["coordinateHitTest"] as? [String: Any]
    let coordinateDiagnosticVisibility: [String: Any] = [
      "compactOmitsDebug": compactDiagnosticStructured?["debug"] == nil,
      "compactOmitsCoordinateDiagnostic":
        ((compactDiagnosticStructured?["result"] as? [String: Any])?[
          "coordinateHitTest"
        ] == nil),
      "fullReason": fullCoordinateDiagnostic?["reason"] as Any,
      "fullOverlayStatus":
        fullCoordinateDiagnostic?["trustedOverlayStatus"] as Any,
    ]
    let result: [String: Any] = [
      "ok": true,
      "tool": "computer.observe",
      "sessionId": "compact",
      "status": "completed",
      "permissions": [
        "accessibilityTrusted": true,
        "screenRecording": "granted",
      ],
      "state": [
        "target": [
          "app": "target.app",
          "windowId": 123,
          "window": [
            "windowId": 123,
            "role": "AXWindow",
            "subrole": "AXStandardWindow",
            "position": ["x": 0.0, "y": 0.0],
            "size": ["width": 800.0, "height": 600.0],
          ],
        ],
        "observation": [
          "sequence": 7,
          "targetVisibility": "frontmost",
          "targetApp": [
            "name": "Target",
            "bundleIdentifier": "target.app",
            "window": [
              "windowId": 123,
              "role": "AXWindow",
              "subrole": "AXStandardWindow",
              "position": ["x": 0.0, "y": 0.0],
              "size": ["width": 800.0, "height": 600.0],
            ],
          ],
          "frontmostApp": [
            "name": "Target",
            "bundleIdentifier": "target.app",
          ],
          "recipientProof": [
            "kind": "keyboard-recipient",
            "verified": true,
            "source": "workspace-frontmost-direct-focused-window",
            "application": [
              "name": "Target",
              "identifier": "target.app",
            ],
            "window": [
              "id": 123,
              "category": "standard",
              "bounds": ["x": 0.0, "y": 0.0, "width": 800.0, "height": 600.0],
            ],
            "verifiedBy": [
              "workspace-frontmost-application",
              "direct-application-focused-window",
            ],
            "limitations": [[
              "code": "system-focused-application-unavailable",
              "message": "system lookup unavailable",
            ]],
          ],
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
    let withDiagnostics = formatMcpToolResult(
      result,
      includeImageContent: false,
      includeDiagnostics: true
    )
    var visualRows: [[String: Any]] = []
    for trusted in [false, true] {
      for tool in ["computer.start", "computer.observe", "computer.act"] {
        for captureStatus in ["success", "denied", "failed", "oversized", "stale"] {
          var observation: [String: Any] = [
            "ok": true,
            "sequence": 17,
            "accessibilityTrusted": trusted,
            "screenRecordingGranted": captureStatus != "denied",
            "targetWindowId": 123,
            "targetVisibility": "background",
            "targetApp": [
              "processIdentifier": 456,
              "bundleIdentifier": "fixture.target",
              "window": [
                "windowId": captureStatus == "stale" ? 999 : 123,
                "position": ["x": 10.0, "y": 20.0],
                "size": ["width": 800.0, "height": 600.0],
              ],
            ],
            "perception": ["accessibilityElements": trusted ? Array(
              repeating: ["role": "AXButton", "title": String(repeating: "control", count: 80)],
              count: 8
            ) : []],
          ]
          var captures: [[String: Any]] = []
          mcpAttachScreenshots(
            to: &observation,
            includeScreenshotData: true,
            capture: { bounds, includeData in
              captures.append(bounds ?? [:])
              precondition(includeData)
              if captureStatus == "failed" {
                return ["ok": false, "error": "fixture capture failed"]
              }
              return [
                "ok": true,
                "screenshot": mcpScreenshotOutput(
                  data: captureStatus == "oversized"
                    ? Data(count: maxMcpScreenshotBytes + 1) : Data([0, 1, 2]),
                  mimeType: "image/png",
                  includeScreenshotData: includeData
                ),
              ]
            }
          )
          var postVisual: [String: Any] = [:]
          if tool == "computer.act" {
            let session = McpComputerUseSession(
              id: "fixture-post-action",
              args: ["windowId": 123, "includeScreenshotData": true]
            )
            session.observation = observation
            postVisual = mcpPostActionVisualFeedback(
              mode: "auto",
              status: captureStatus == "failed" ? "failed" : "completed",
              evidence: ["dispatched": true, "dispatchMode": "fixture"],
              session: session,
              postObservationSucceeded: true,
              capture: { windowId in
                captures.append(["windowId": windowId])
                return ["ok": false, "error": "unexpected duplicate capture"]
              }
            )
            observation = session.observation!
          }
          let formatted = formatMcpToolResult([
            "ok": true,
            "tool": tool,
            "status": "completed",
            "state": "ready",
            "scopeRef": "fixture-scope",
            "observation": observation,
          ], includeImageContent: true)
          visualRows.append([
            "trusted": trusted,
            "tool": tool,
            "captureStatus": captureStatus,
            "captures": captures,
            "postVisual": postVisual,
            "result": formatted,
          ])
        }
      }
    }
    let auditSteps: [[String: Any]] = [
      ["status": "completed", "evidence": [
        "ok": true, "dispatched": true, "dispatchMode": "verified-foreground-fallback",
        "dispatchState": "complete",
      ]],
      ["status": "completed", "evidence": [
        "ok": true, "dispatched": false, "dispatchMode": "none",
      ]],
      ["status": "blocked", "evidence": [
        "ok": false, "dispatched": false, "dispatchMode": "unsupported",
      ]],
      ["status": "failed", "evidence": [
        "ok": false, "dispatched": true, "dispatchMode": "verified-foreground-fallback",
        "dispatchState": "partial", "reconciliationRequired": true,
      ]],
      ["status": "completed", "evidence": ["ok": true]],
    ]
    let auditBatches = auditSteps.map { [$0] } + [
      [auditSteps[0], auditSteps[2]],
      [auditSteps[1], auditSteps[3]],
      [auditSteps[1], auditSteps[4]],
      Array(repeating: auditSteps[3], count: maxMcpBatchActions),
    ]
    let auditRows = auditBatches.map { steps in
      mcpCompactResult([
        "ok": true,
        "tool": "computer.act",
        "status": "completed",
        "scopeRef": "fixture-scope",
        "steps": steps,
      ])
    }
    let diagnosticEvidence: [[String: Any]] = [
      ["dispatchAttempted": false, "dispatched": false],
      ["dispatchAttempted": false, "dispatched": false, "foregroundLease": [
        "activation": ["code": "activation-target-replaced", "verified": false],
      ]],
      ["dispatchAttempted": false, "dispatched": false, "reconciliationRequired": true,
        "foregroundLease": ["activation": [
          "code": "activation-reconciliation-required", "verified": false,
          "reconciliationRequired": true,
          "recipient": ["verified": false],
          "visibility": ["verified": false, "code": "target-window-occluded"],
          "message": String(repeating: "human detail ", count: 400),
        ]]],
      [:],
      ["dispatched": true, "dispatchState": "partial",
        "reconciliationRequired": true],
      ["dispatched": false],
    ]
    let diagnosticRows = diagnosticEvidence.enumerated().map { index, evidence in
      mcpCompactResult([
        "tool": "computer.act", "scopeRef": "fixture-scope", "status": "stopped",
        "steps": [
          ["index": 0, "status": "completed", "action": ["type": "wait"],
            "evidence": ["dispatched": false]],
          ["index": 1, "status": "failed", "action": ["type": "key"],
            "evidence": evidence],
        ],
        "error": String(repeating: "budget pressure ", count: index >= 2 ? 400 : 0),
      ])
    }
    let semanticNode: [String: Any] = [
      "role": "AXLink", "title": "Open", "pressable": true,
      "center": ["x": 12.0, "y": 14.0],
      "bounds": ["x": 10.0, "y": 10.0, "width": 4.0, "height": 8.0],
      "componentRef": String(repeating: "c", count: 600),
      "depth": 12, "parentIndex": 0,
    ]
    let chromeNodes: [[String: Any]] = [
      ["role": "AXWindow", "title": "Window"],
      ["role": "AXButton", "subrole": "AXCloseButton", "pressable": true],
    ]
    var axFirstRows: [[String: Any]] = []
    for (mode, nodes, partial, captureVisual) in [
      ("auto", [semanticNode], false, true),
      ("auto", chromeNodes, false, true),
      ("auto", [], false, true),
      ("always", [semanticNode], false, true),
      ("auto", [semanticNode], true, true),
      ("always", [], false, false),
    ] {
      let session = McpComputerUseSession(id: "ax-first", args: ["includeScreenshotData": true])
      session.visualMode = mode
      var captures = 0
      let succeeded = observeMcpSession(
        session, reason: "fixture", captureVisual: captureVisual,
        nativeObserve: { _ in [
          "ok": true, "perception": [
            "enabled": true, "accessibilityElements": nodes, "truncated": partial,
            "limitations": partial ? [["code": "accessibility-depth-truncated", "message": "depth"]] : [],
          ],
        ] },
        attachScreenshots: { observation in
          captures += 1
          observation["screenshot"] = [
            "mimeType": "image/png", "byteSize": 3,
            "dataUrl": "data:image/png;base64,AAEC",
          ]
        }
      )
      precondition(succeeded)
      let result = formatMcpToolResult([
        "ok": true, "tool": "computer.observe", "scopeRef": "fixture",
        "status": "completed", "observation": session.observation!,
      ], includeImageContent: true)
      axFirstRows.append(["captures": captures, "result": result])
    }
    let changing = McpComputerUseSession(id: "changing", args: ["includeScreenshotData": true])
    var changingCaptures = 0
    for nodes in [chromeNodes, [semanticNode], chromeNodes] {
      _ = observeMcpSession(changing, reason: "change",
        nativeObserve: { _ in ["ok": true, "perception": ["accessibilityElements": nodes]] },
        attachScreenshots: { observation in
          changingCaptures += 1
          observation["screenshot"] = ["dataUrl": "data:image/png;base64,AAEC", "byteSize": 3]
        })
      if nodes.count == 1 { precondition(changing.observation?["screenshot"] == nil) }
    }
    var oversizedNode = semanticNode
    oversizedNode["title"] = String(repeating: "界", count: 160)
    let oversizedNodes: [[String: Any]] = (0..<80).map { index in
      var node = oversizedNode
      node["bounds"] = ["x": Double(index), "y": 10.0, "width": 4.0, "height": 8.0]
      node["center"] = ["x": Double(index) + 2, "y": 14.0]
      return node
    }
    let axBudgetResult = formatMcpToolResult([
      "ok": true, "tool": "computer.act", "scopeRef": "fixture",
      "status": "stopped", "steps": [auditSteps[3]],
      "observation": [
        "sequence": 2,
        "perception": ["accessibilityElements": oversizedNodes],
      ],
    ], includeImageContent: true)
    let querySession = McpComputerUseSession(id: "deep-query", args: [:])
    let queryTarget: [String: Any] = [
      "processIdentifier": 123, "bundleIdentifier": "fixture.query",
      "window": ["windowId": 77],
    ]
    querySession.observation = [
      "targetApp": queryTarget,
      "perception": ["enabled": true, "truncated": true, "accessibilityElements": [],
        "limitations": [["code": "accessibility-elements-truncated", "message": "output cap"]]],
    ]
    querySession.bindingIdentity = mcpExactBindingIdentity(querySession.observation)
    let deepQuery = mcpFindText(query: "Open", maxMatches: 20, session: querySession,
      queryObserve: { request in
        precondition(request["accessibilityQuery"] as? String == "open")
        return ["ok": true, "targetApp": queryTarget, "perception": [
          "enabled": true, "truncated": false,
          "accessibilityElements": [semanticNode], "limitations": [],
        ]]
      })
    var queryCoverageRows: [[String: Any]] = []
    for code in ["accessibility-depth-truncated", "accessibility-children-truncated",
      "accessibility-elements-truncated",
      "accessibility-traversal-truncated", "accessibility-children-read-error"] {
      queryCoverageRows.append(mcpFindText(query: "Absent", maxMatches: 20, session: querySession,
        queryObserve: { _ in ["ok": true, "targetApp": queryTarget, "perception": [
          "enabled": true, "truncated": true, "accessibilityElements": [],
          "limitations": [["code": code, "message": "fixture partial"]],
        ]] }))
    }
    let pointGeometry: [String: Any] = ["x": 0.0, "y": 0.0, "width": 100.0, "height": 100.0]
    var manyNodes = (0..<20).map { index -> [String: Any] in
      var node = semanticNode
      node["bounds"] = ["x": Double(index * 5 + 10), "y": 10.0, "width": 4.0, "height": 8.0]
      return node
    }
    manyNodes.append(semanticNode)
    let guardMatches = mcpFindText(query: "Open", maxMatches: 400, session: querySession,
      queryObserve: { _ in ["ok": true, "targetApp": queryTarget, "perception": [
        "enabled": true, "truncated": false, "accessibilityElements": manyNodes, "limitations": [],
      ]] })
    let distantDuplicatePoint = mcpResolvePublishedAXPoint(
      point: ["x": 12, "y": 14], published: [semanticNode], current: [],
      geometry: pointGeometry, query: { _ in guardMatches["matches"] as? [[String: Any]] ?? [] })
    let budgetPublished = mcpPublishedAXPoints(axBudgetResult)
    let retainedBudgetPoint = mcpResolvePublishedAXPoint(
      point: ["x": 2, "y": 14], published: budgetPublished, current: oversizedNodes,
      geometry: pointGeometry, query: { _ in [] })
    let droppedBudgetPoint = mcpResolvePublishedAXPoint(
      point: ["x": 81, "y": 14], published: budgetPublished, current: oversizedNodes,
      geometry: pointGeometry, query: { _ in [] })
    let queryBudgetResult = formatMcpToolResult([
      "ok": true, "tool": "computer.observe", "scopeRef": "fixture",
      "status": "completed", "matches": oversizedNodes,
      "observation": ["sequence": 3, "perception": ["accessibilityElements": []]],
    ], includeImageContent: true)
    let queryPublished = mcpPublishedAXPoints(queryBudgetResult)
    let retainedQueryPoint = mcpResolvePublishedAXPoint(
      point: ["x": 2, "y": 14], published: queryPublished, current: oversizedNodes,
      geometry: pointGeometry, query: { _ in [] })
    let droppedQueryPoint = mcpResolvePublishedAXPoint(
      point: ["x": 81, "y": 14], published: queryPublished, current: oversizedNodes,
      geometry: pointGeometry, query: { _ in [] })
    let resolvedDeepPoint = mcpResolvePublishedAXPoint(
      point: ["x": 12, "y": 14], published: [semanticNode], current: [],
      geometry: pointGeometry, query: { _ in [semanticNode] })
    var movedNode = semanticNode
    movedNode["bounds"] = ["x": 20.0, "y": 10.0, "width": 4.0, "height": 8.0]
    let staleDeepPoint = mcpResolvePublishedAXPoint(
      point: ["x": 12, "y": 14], published: [semanticNode], current: [],
      geometry: pointGeometry, query: { _ in [movedNode] })
    let partialDuplicatePoint = mcpResolvePublishedAXPoint(
      point: ["x": 12, "y": 14], published: [semanticNode], current: [semanticNode],
      geometry: pointGeometry, currentPartial: true, query: { _ in [semanticNode, semanticNode] })
    let partialFailedQueryPoint = mcpResolvePublishedAXPoint(
      point: ["x": 12, "y": 14], published: [semanticNode], current: [semanticNode],
      geometry: pointGeometry, currentPartial: true, query: { _ in [] })
    let partialVerifiedPoint = mcpResolvePublishedAXPoint(
      point: ["x": 12, "y": 14], published: [semanticNode], current: [semanticNode],
      geometry: pointGeometry, currentPartial: true, query: { _ in [semanticNode] })
    let ambiguousDeepPoint = mcpResolvePublishedAXPoint(
      point: ["x": 12, "y": 14], published: [semanticNode], current: [],
      geometry: pointGeometry, query: { _ in [semanticNode, semanticNode] })
    let staleSession = McpComputerUseSession(
      id: "post-observe-failure",
      args: ["windowId": 123, "includeScreenshotData": true]
    )
    let priorImage: [String: Any] = [
      "mimeType": "image/png", "byteSize": 3,
      "dataUrl": "data:image/png;base64,AAEC",
    ]
    staleSession.sequence = 17
    staleSession.observation = [
      "ok": true,
      "sequence": 17,
      "screenshot": priorImage,
      "perception": ["windowCrop": ["screenshot": priorImage]],
    ]
    let failedPostObservation = observeMcpSession(
      staleSession,
      reason: "post-action",
      nativeObserve: { request in
        precondition(request["targetWindowId"] as? Int == 123)
        return ["ok": false, "error": "fixture target disappeared"]
      }
    )
    let stalePostResult = formatMcpToolResult([
      "ok": true,
      "tool": "computer.act",
      "status": "completed",
      "scopeRef": "fixture-scope",
      "state": "ready",
      "steps": [auditSteps[0]],
      "observation": staleSession.observation as Any,
    ], includeImageContent: true)
    var budgetRows: [[String: Any]] = []
    for opaqueBytes in [600, 2400] {
      for unknown in [false, true] {
        for oversized in [false, true] {
          let execution: [String: Any] = unknown ? [
            "dispatch": "unknown", "confirmedDispatchedCount": 0, "stepCount": 1,
          ] : [
            "executed": true, "dispatch": "verified-foreground-fallback",
            "dispatchState": "partial", "reconciliationRequired": true,
            "confirmedDispatchedCount": 1, "stepCount": 1,
          ]
          let visual: [String: Any] = oversized ? [
            "screenshot": [
              "imageContentIncluded": false,
              "omission": ["code": "screenshot-too-large"],
            ],
          ] : [
            "screenshotError": [
              "code": "current-observation-unavailable",
              "lastSuccessfulSequence": 17, "failedSequence": 18,
            ],
          ]
          let original: [String: Any] = [
            "protocol": "computer-use-facts-v1",
            "tool": "computer.act", "ok": false, "status": "stopped",
            "sequence": 17, "scopeRef": "fixture-scope",
            "observation": visual, "execution": execution,
            "matches": [["componentRef": String(repeating: "x", count: opaqueBytes)]],
          ]
          let bounded = mcpFitEssentialFactsToBudget(
            original, budgetBytes: mcpCompactBudgetBytes
          )
          budgetRows.append([
            "opaqueBytes": opaqueBytes, "unknown": unknown, "oversized": oversized,
            "rawBudget": bounded,
            "result": mcpPreserveCurrentObservationFacts(original: original, bounded: bounded),
          ])
        }
      }
    }
    var serializedBoundRows: [[String: Any]] = []
    for code in [
      "current-observation-unavailable",
      String(repeating: "a", count: 80),
      String(repeating: "a", count: 81),
      String(repeating: "\\u{0001}", count: 80),
    ] {
      let original: [String: Any] = [
        "tool": "computer.act", "status": "completed", "ok": true,
        "scopeRef": String(repeating: "A", count: 128), "sequence": 18,
        "execution": [
          "executed": true, "dispatchState": "partial",
          "reconciliationRequired": true, "confirmedDispatchedCount": 1, "stepCount": 2,
        ],
        "observation": ["screenshotError": [
          "code": code, "lastSuccessfulSequence": 17, "failedSequence": 18,
        ]],
      ]
      let bounded: [String: Any] = [
        "tool": String(repeating: "\\u{0001}", count: 2000),
        "status": String(repeating: "x", count: 2000),
        "scopeRef": String(repeating: "A", count: 128),
      ]
      let projected = mcpPreserveCurrentObservationFacts(original: original, bounded: bounded)
      serializedBoundRows.append([
        "code": code,
        "serializedBytes": try JSONSerialization.data(withJSONObject: projected).count,
        "result": projected,
      ])
    }
    var numericFactRows: [[String: Any]] = []
    for (label, value) in [
      ("fraction", 1.5 as Any), ("string", "2" as Any),
      ("bool", true as Any), ("negative", -1 as Any),
      ("infinity", Double.infinity as Any), ("nan", Double.nan as Any),
      ("zero", 0 as Any),
    ] {
      let original: [String: Any] = [
        "tool": "computer.act", "scopeRef": "fixture-scope", "sequence": value,
        "execution": [
          "executed": true, "dispatchState": "partial", "reconciliationRequired": true,
          "confirmedDispatchedCount": value, "stepCount": value,
        ],
        "observation": [
          "screenshot": ["byteSize": value],
          "screenshotError": [
            "code": "current-observation-unavailable",
            "lastSuccessfulSequence": value, "failedSequence": value,
          ],
        ],
      ]
      let projected = mcpPreserveCurrentObservationFacts(original: original, bounded: [:])
      numericFactRows.append([
        "label": label, "result": projected,
        "serializedBytes": try JSONSerialization.data(withJSONObject: projected).count,
      ])
    }
    let emptyScopeResult = mcpPreserveCurrentObservationFacts(
      original: ["tool": "computer.observe", "scopeRef": ""], bounded: [:]
    )
    let publicDefinitions = mcpToolDefinitions()
    let publicWire = try handleMcpMessageV2(
      ["method": "tools/list"], state: McpComputerUseRuntimeState()
    )
    var schemaExamples: [[String: Any]] = [
      ["type": "move", "x": 300, "y": 350],
      ["type": "click", "x": 300, "y": 350],
      ["type": "doubleClick", "x": 300, "y": 350],
      ["type": "rightClick", "x": 300, "y": 350],
      ["type": "scroll", "x": 300, "y": 350],
      ["type": "drag", "from": ["x": 300, "y": 350], "to": ["x": 320, "y": 360]],
      ["type": "findText", "text": "Continue", "maxMatches": 2],
      ["type": "clickText", "text": "Continue"],
      ["type": "pressText", "text": "Continue"],
      ["type": "setText", "query": "Name", "text": ""],
      ["type": "selectText", "query": "Name", "text": "word", "selectionType": "text", "prefix": "a", "suffix": "b"],
      ["type": "confirmText", "query": "Name"],
      ["type": "type", "text": "hello"],
      ["type": "typeText", "text": "hello"],
      ["type": "paste", "text": "hello"],
      ["type": "key", "key": "n", "modifiers": ["command"]],
      ["type": "pressKey", "key": "return"],
      ["type": "hotkey", "key": "N", "modifiers": ["CMD", "alt", "ctrl", "shift"]],
      ["type": "wait", "ms": 0],
      ["type": "pressText", "componentRef": "Name"],
      ["type": "key", "key": "tab", "componentRef": "Name"],
    ]
    for (type, selectors) in [
      ("setText", ["target", "textQuery", "componentRef"]),
      ("selectText", ["target", "componentRef"]),
      ("confirmText", ["target", "text", "componentRef"]),
      ("pressText", ["query", "target"]),
    ] {
      for selector in selectors {
        var example: [String: Any] = ["type": type, selector: "Name"]
        if type == "setText" || type == "selectText" { example["text"] = "word" }
        if type == "selectText" { example["selectionType"] = "cursor_after" }
        schemaExamples.append(example)
      }
    }
    for example in schemaExamples {
      _ = try mcpActions(["action": example], allowComponentRefSelector: true)
    }
    func acceptsActionEnvelope(_ args: [String: Any]) -> Bool {
      (try? mcpActions(args, allowComponentRefSelector: true)) != nil
    }
    let actionEnvelopeChecks = [
      "neither": acceptsActionEnvelope([:]),
      "both": acceptsActionEnvelope(["action": ["type": "wait"], "actions": [["type": "wait"]]]),
      "empty": acceptsActionEnvelope(["actions": []]),
      "sixteen": acceptsActionEnvelope(["actions": Array(repeating: ["type": "wait"], count: 16)]),
      "seventeen": acceptsActionEnvelope(["actions": Array(repeating: ["type": "wait"], count: 17)]),
      "elementIndex": acceptsActionEnvelope(["action": ["type": "wait", "elementIndex": 1]]),
      "compoundKeyHasMapping": keyCode("CMD+N") != nil,
      "singleKeyHasMapping": keyCode("n") != nil,
    ]
    let compactInventory = mcpCompactResult([
      "ok": true,
      "tool": "computer.inventory",
      "status": "completed",
      "permissions": [
        "accessibilityTrusted": true,
        "screenRecording": "granted",
      ],
      "inventory": [
        "apps": [],
        "appCount": 0,
        "windowCount": 0,
        "targetCapabilityTtlMs": 60_000,
      ],
    ])
    let compactObserve = mcpCompactResult([
      "ok": true,
      "tool": "computer.observe",
      "status": "completed",
      "matches": [[
          "role": "AXButton",
          "title": "Continue",
          "pressable": true,
          "bounds": ["x": 20, "y": 40, "width": 100, "height": 30],
          "center": ["x": 70, "y": 55],
      ]],
      "state": result["state"] as Any,
    ])
    let compactScopeSuccess = mcpCompactResult([
      "ok": true,
      "tool": "computer.start",
      "status": "completed",
      "scopeRef": "cua-scope-success",
      "state": "ready",
      "observation":
        (result["state"] as? [String: Any])?["observation"] as Any,
    ])
    let essentialScopeSuccess = mcpEssentialCompactFacts(compactScopeSuccess)
    let minimalScopeSuccess = mcpFitEssentialFactsToBudget(
      compactScopeSuccess,
      budgetBytes: 128
    )
    let compactAct = mcpCompactResult([
      "ok": true,
      "tool": "computer.act",
      "sessionId": "default",
      "status": "completed",
      "action": ["type": "setText", "characterCount": 12],
      "evidence": [
        "ok": true,
        "method": "accessibility-set-value",
        "targetVisibility": "background",
        "characterCount": 12,
        "visualProof": [
          "logicalMovement": "completed",
          "overlayPublication": "window-bound",
          "nativeDispatch": "completed",
          "ignoredDetail": "not-compact",
        ],
        "matchedElement": [
          "role": "AXTextField",
          "title": "Search",
          "writable": true,
          "bounds": ["x": 20, "y": 90, "width": 240, "height": 30],
          "center": ["x": 140, "y": 105],
        ],
      ],
      "state": result["state"] as Any,
    ])
    let compactFailure = mcpCompactResult([
      "ok": true,
      "tool": "computer.act",
      "sessionId": "default",
      "status": "blocked",
      "action": ["type": "key", "key": "return"],
      "policy": [
        "kind": "target-bound-action-unsupported",
        "allowed": false,
        "reason": "no safe target-bound implementation",
        "riskLevel": "medium",
      ],
      "evidence": [
        "ok": false,
        "dispatched": false,
        "limitation": [
          "code": "target-bound-action-unsupported",
          "message": "no safe target-bound implementation",
        ],
      ],
      "error": "no safe target-bound implementation",
      "state": result["state"] as Any,
    ])
    let activationFailureFact: [String: Any] = [
      "code": "activation-reconciliation-required",
      "retrySafe": false,
      "reconciliationRequired": true,
      "targetEverOwnedForeground": true,
      "foreground": [
        "resolution": "target",
        "systemFocusedPid": 7,
        "workspaceFrontmostPid": 4242,
        "disagreement": true,
        "verifiedBy": [
          "workspace-frontmost-application",
          "foreground-source-transition",
        ],
      ],
      "timing": [
        "requestTimeoutMs": 1_000,
        "proofWindowMs": 1_000,
        "totalCapMs": 2_200,
        "firstTargetObservedMs": 1_640,
        "completedMs": 1_820,
      ],
      "request": [
        "open": [
          "backend": "open-exact-bundle",
          "status": "permission-denied",
          "code": "activation-open-permission-denied",
          "exited": true,
          "permissionClassification": "denied",
          "targetPid": 4242,
          "requestStartMs": 0,
          "requestEndMs": 820,
        ],
      ],
    ]
    let serializedActivationFailure = mcpActivationFailureEvidence(
      error: "McpServerError(code: -32602, message: activation failed)",
      activation: activationFailureFact
    )
    let serializedActivationFailureIsJson =
      JSONSerialization.isValidJSONObject(serializedActivationFailure)
    let compactActivationFailure = mcpCompactResult([
      "ok": false,
      "tool": "computer.act",
      "status": "reconciliation-required",
      "action": ["type": "click"],
      "evidence": serializedActivationFailure,
    ])
    let activationEssential = mcpEssentialCompactFacts(compactActivationFailure)
    let activationSafety = activationEssential["activation"]
    let longText = String(repeating: "界", count: 2_000)
    var activationBudgetInput = compactActivationFailure
    activationBudgetInput["binding"] = [
      "token": "cua-target-v1.activation-budget",
      "application": [
        "processIdentifier": 4242,
        "identifier": "com.example.target",
      ],
      "window": ["id": 416674],
    ]
    activationBudgetInput["policy"] = [
      "kind": "target-bound-action-unsupported",
      "allowed": false,
      "reason": longText,
    ]
    activationBudgetInput["target"] = [
      "application": ["identifier": "com.example.target.\\(longText)"],
      "window": ["id": 416674, "category": "standard"],
    ]
    if var activationResult =
      activationBudgetInput["result"] as? [String: Any] {
      activationResult["noise"] = Dictionary(
        uniqueKeysWithValues: (0..<100).map {
          ("activation-field-\\($0)", longText)
        }
      )
      activationBudgetInput["result"] = activationResult
    }
    let activationBudgetCompact = mcpEnforceCompactBudget(
      activationBudgetInput
    )
    let longMatches: [[String: Any]] = (0..<20).map { index in
      [
        "role": "AXButton",
        "title": "Continue \\(index) \\(longText)",
        "description": longText,
        "pressable": true,
        "bounds": ["x": index, "y": index, "width": 100, "height": 30],
        "center": ["x": index + 50, "y": index + 15],
      ]
    }
    let longCompact = mcpCompactResult([
      "ok": true,
      "tool": "computer.observe",
      "status": "completed",
      "matches": longMatches,
      "limitations": (0..<12).map { index in
        ["code": "long-\\(index)-\\(longText)", "message": longText]
      },
    ])
    let forcedFallback = mcpEnforceCompactBudget([
      "protocol": "computer-use-facts-v1",
      "ok": false,
      "tool": "computer.act",
      "status": "blocked",
      "permissions": [
        "accessibilityTrusted": false,
        "screenRecording": "denied",
      ],
      "target": [
        "application": ["identifier": "target.app.\\(longText)"],
        "window": ["id": 123, "category": "standard"],
        "visibility": "background",
      ],
      "policy": [
        "kind": "target-bound-action-unsupported",
        "allowed": false,
        "reason": longText,
      ],
      "action": [
        "type": "key",
        "noise": Dictionary(
          uniqueKeysWithValues: (0..<100).map {
            ("field-\\($0)", longText)
          }
        ),
      ],
      "result": [
        "ok": false,
        "dispatched": false,
        "limitation": [
          "code": "target-bound-action-unsupported",
          "message": longText,
        ],
        "noise": Dictionary(
          uniqueKeysWithValues: (0..<100).map {
            ("field-\\($0)", longText)
          }
        ),
      ],
      "execution": [
        "executed": false,
        "dispatch": "none",
      ],
      "error": longText,
    ])
    let exactBindingToken = "cua-app-12345678-1234-1234-1234-123456789abc"
    let appInterfaceCompact = mcpEnforceCompactBudget([
      "protocol": "computer-use-facts-v1",
      "ok": true,
      "tool": "computer.observe",
      "status": "completed",
      "binding": [
        "token": exactBindingToken,
        "application": ["identifier": "com.example.target"],
        "window": ["id": 123],
      ],
      "observation": [
        "noise": Dictionary(
          uniqueKeysWithValues: (0..<100).map {
            ("field-\\($0)", longText)
          }
        ),
      ],
    ])
    let appInterfaceBlockedCompacts = [
      (
        "backgroundAxWindowOnly",
        [
          "kind": "target-bound-action-unsupported",
          "allowed": false,
          "reason": "The exact window exposes no actionable AX content node.",
        ] as [String: Any],
        [
          "code": "background-exact-window-routing-unsupported",
          "message": "Coordinate fallback is unavailable for a background exact window.",
        ] as [String: Any]
      ),
      (
        "permissionDenied",
        [
          "kind": "needs-permission",
          "allowed": false,
          "reason": "Accessibility permission is required.",
        ] as [String: Any],
        [
          "code": "accessibility-permission-required",
          "message": "Accessibility permission is not trusted.",
        ] as [String: Any]
      ),
      (
        "confirmationBlocked",
        [
          "kind": "needs-confirmation",
          "allowed": false,
          "reason": "Explicit confirmation is required.",
          "riskLevel": "high",
          "requiresConfirmation": true,
          "confirmationSatisfied": false,
        ] as [String: Any],
        [
          "code": "confirmation-required",
          "message": "The action was blocked pending confirmation.",
        ] as [String: Any]
      ),
      (
        "unsupported",
        [
          "kind": "target-bound-action-unsupported",
          "allowed": false,
          "reason": "No safe target-bound implementation is available.",
        ] as [String: Any],
        [
          "code": "target-bound-action-unsupported",
          "message": "The requested action is unsupported.",
        ] as [String: Any]
      ),
    ].reduce(into: [String: [String: Any]]()) { output, blockedCase in
      output[blockedCase.0] = mcpEnforceCompactBudget([
        "protocol": "computer-use-facts-v1",
        "ok": false,
        "tool": "computer.act",
        "status": "blocked",
        "binding": [
          "token": exactBindingToken,
          "application": [
            "processIdentifier": 4242,
            "identifier": "com.openai.codex",
          ],
          "window": ["id": 416674],
        ],
        "action": ["type": "click", "x": 780, "y": 680],
        "policy": blockedCase.1,
        "result": [
          "ok": false,
          "dispatched": false,
          "limitation": blockedCase.2,
          "recipient": [
            "initial": [
              "verified": false,
              "processIdentifier": 4242,
              "applicationIdentifier": "com.openai.codex",
              "windowId": 416674,
              "verifiedBy": (0..<100).map {
                "recipient-proof-\\($0)-\\(longText)"
              },
              "noise": Dictionary(
                uniqueKeysWithValues: (0..<100).map {
                  ("recipient-\\($0)", longText)
                }
              ),
            ],
            "before": [
              "verified": false,
              "processIdentifier": 4242,
              "applicationIdentifier": "com.openai.codex",
              "windowId": 416674,
              "verifiedBy": (0..<100).map {
                "recipient-proof-\\($0)-\\(longText)"
              },
            ],
            "after": [
              "verified": false,
              "processIdentifier": 4242,
              "applicationIdentifier": "com.openai.codex",
              "windowId": 416674,
              "verifiedBy": (0..<100).map {
                "recipient-proof-\\($0)-\\(longText)"
              },
            ],
          ],
          "executionEvidence": [
            "strength": "not-dispatched",
            "consumptionAcknowledged": false,
            "verifiedBy": (0..<100).map {
              "execution-proof-\\($0)-\\(longText)"
            },
          ],
        ],
        "execution": ["executed": false, "dispatch": "none"],
        "noise": Dictionary(
          uniqueKeysWithValues: (0..<100).map {
            ("field-\\($0)", longText)
          }
        ),
      ])
    }
    let impossibleAppInterfaceCompact = mcpEnforceCompactBudget([
      "protocol": "computer-use-facts-v1",
      "ok": true,
      "tool": "computer.observe",
      "status": "completed",
      "binding": [
        "token": exactBindingToken,
        "application": [
          "processIdentifier": 42,
          "identifier": longText,
          "name": longText,
        ],
        "window": ["id": 123, "geometry": ["x": 0, "y": 0, "width": 100, "height": 100]],
      ],
      "error": longText,
    ])
    let screenshotOptionSession = McpComputerUseSession(
      id: "screenshot-options",
      args: ["includeScreenshotData": true]
    )
    let screenshotInitiallyEnabled = screenshotOptionSession.includeScreenshotData
    screenshotOptionSession.updateOptions([:])
    let screenshotOmittedAfterEnable = screenshotOptionSession.includeScreenshotData
    screenshotOptionSession.updateOptions(["includeScreenshotData": true])
    screenshotOptionSession.updateOptions(["includeScreenshotData": false])
    let screenshotExplicitlyDisabled = screenshotOptionSession.includeScreenshotData
    func jsonBytes(_ value: Any) throws -> Int {
      try JSONSerialization.data(withJSONObject: mcpJsonValue(value)).count
    }
    let textMatchSession = McpComputerUseSession(id: "text-match", args: [:])
    textMatchSession.observation = [
      "ok": true,
      "perception": [
        "enabled": true,
        "accessibilityElements": [
          [
            "role": "AXStaticText",
            "title": "Continue",
            "pressable": false,
          ],
          [
            "role": "AXButton",
            "title": "Continue",
            "pressable": true,
          ],
        ],
      ],
    ]
    let uniquePressableMatch = mcpFindText(
      query: "Continue",
      maxMatches: 2,
      session: textMatchSession,
      requirePressable: true
    )
    textMatchSession.observation = [
      "ok": true,
      "perception": [
        "enabled": true,
        "accessibilityElements": [
          ["role": "AXButton", "title": "Continue", "pressable": true],
          ["role": "AXButton", "title": "Continue", "pressable": true],
        ],
      ],
    ]
    let ambiguousPressableMatch = mcpFindText(
      query: "Continue",
      maxMatches: 2,
      session: textMatchSession,
      requirePressable: true
    )
    let normalizedText = normalizedAccessibilityMatchText("  Ｓｅａｒｃｈ\\u{200B}\\n Field  ")
    let writableCandidate: [String: Any] = [
      "role": "AXComboBox",
      "description": "Use Google Search, or enter address",
      "writable": true,
      "bounds": ["x": 376.5, "y": 36.0, "width": 1077.5, "height": 32.0],
      "center": ["x": 915.25, "y": 52.0],
    ]
    let writableSelector = accessibilityCandidateSelector(
      writableCandidate,
      query: "google search"
    )
    let validWritableSelector = isValidAccessibilityCandidateSelector(
      writableSelector
    )
    let missingSelectorFieldsValid = isValidAccessibilityCandidateSelector([
      "version": "ax-candidate-selector-v1",
      "role": "AXComboBox",
    ])
    let unknownSelectorVersionValid = isValidAccessibilityCandidateSelector([
      "version": "ax-candidate-selector-v2",
      "role": "AXComboBox",
      "description": "google search",
      "bounds": ["x": 376.5, "y": 36.0, "width": 1077.5, "height": 32.0],
    ])
    let selectorMatches = accessibilityCandidateMatchesSelector(
      writableCandidate,
      selector: writableSelector
    )
    var changedUnmatchedFieldCandidate = writableCandidate
    changedUnmatchedFieldCandidate["value"] = "A dynamic value"
    let changedUnmatchedFieldSelectorMatches = accessibilityCandidateMatchesSelector(
      changedUnmatchedFieldCandidate,
      selector: writableSelector
    )
    let multiFieldCandidate: [String: Any] = [
      "role": "AXTextField",
      "title": "Search",
      "value": "Address",
      "description": "Dynamic status",
      "writable": true,
      "bounds": ["x": 20.0, "y": 90.0, "width": 240.0, "height": 30.0],
      "center": ["x": 140.0, "y": 105.0],
    ]
    let singleFieldSelector = accessibilityCandidateSelector(
      multiFieldCandidate,
      query: "search"
    )
    var changedDynamicFieldCandidate = multiFieldCandidate
    changedDynamicFieldCandidate["description"] = "Changed status"
    let changedDynamicFieldSelectorMatches = accessibilityCandidateMatchesSelector(
      changedDynamicFieldCandidate,
      selector: singleFieldSelector
    )
    let crossFieldSelector = accessibilityCandidateSelector(
      multiFieldCandidate,
      query: "search address"
    )
    let crossFieldSelectorValid = isValidAccessibilityCandidateSelector(
      crossFieldSelector
    )
    var movedWritableCandidate = writableCandidate
    movedWritableCandidate["bounds"] = [
      "x": 500.0,
      "y": 36.0,
      "width": 1077.5,
      "height": 32.0,
    ]
    let movedSelectorMatches = accessibilityCandidateMatchesSelector(
      movedWritableCandidate,
      selector: writableSelector
    )
    let writableSession = McpComputerUseSession(id: "writable-match", args: [:])
    writableSession.observation = [
      "ok": true,
      "perception": [
        "enabled": true,
        "accessibilityElements": [writableCandidate],
        "limitations": [],
      ],
    ]
    let uniqueWritableMatch = mcpFindText(
      query: "google search",
      maxMatches: 2,
      session: writableSession,
      requireWritable: true
    )
    writableSession.observation = [
      "ok": true,
      "perception": [
        "enabled": true,
        "accessibilityElements": [
          writableCandidate,
          [
            "role": "AXTextField",
            "title": "Google Search",
            "writable": true,
            "bounds": ["x": 10.0, "y": 10.0, "width": 200.0, "height": 30.0],
            "center": ["x": 110.0, "y": 25.0],
          ],
        ],
        "limitations": [],
      ],
    ]
    let ambiguousWritableMatch = mcpFindText(
      query: "google search",
      maxMatches: 2,
      session: writableSession,
      requireWritable: true
    )
    writableSession.observation = [
      "ok": true,
      "perception": [
        "enabled": true,
        "accessibilityElements": [writableCandidate],
        "limitations": [[
          "code": "accessibility-elements-truncated",
          "message": "candidate output was truncated",
        ]],
      ],
    ]
    let incompleteWritableMatch = mcpFindText(
      query: "google search",
      maxMatches: 2,
      session: writableSession,
      requireWritable: true
    )
    writableSession.observation = [
      "ok": true,
      "perception": [
        "enabled": true,
        "accessibilityElements": [multiFieldCandidate],
        "limitations": [],
      ],
    ]
    let crossFieldWritableMatch = mcpFindText(
      query: "search address",
      maxMatches: 2,
      session: writableSession,
      requireWritable: true
    )
    let normalizedEmptyWritableMatch = mcpFindText(
      query: "\\u{200B}",
      maxMatches: 2,
      session: writableSession,
      requireWritable: true
    )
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
    let preservedErrorSession = McpComputerUseSession(
      id: "preserved-error",
      args: [:]
    )
    preservedErrorSession.observation = before
    preservedErrorSession.status = "error"
    preservedErrorSession.error = [
      "phase": "observe",
      "message": "post-action observe failed",
      "atMs": 123,
    ]
    appendMcpTrace(
      preservedErrorSession,
      action: ["type": "pressText", "text": "Send"],
      policy: ["allowed": true],
      evidence: ["ok": true, "dispatched": true],
      status: "completed",
      error: nil,
      beforeObservation: before,
      preserveSessionError: true,
      postObservationError: preservedErrorSession.error
    )
    let preActionErrorSession = McpComputerUseSession(
      id: "pre-action-error",
      args: [:]
    )
    preActionErrorSession.observation = before
    preActionErrorSession.status = "error"
    preActionErrorSession.error = [
      "phase": "observe",
      "message": "pre-action observe failed",
      "atMs": 122,
    ]
    appendMcpTrace(
      preActionErrorSession,
      action: ["type": "findText", "text": "Send"],
      policy: ["allowed": false],
      evidence: NSNull(),
      status: "blocked",
      error: "pre-action observe failed",
      beforeObservation: before,
      preserveSessionError: true,
      preActionObservationError: preActionErrorSession.error
    )
    let frontmostSession = McpComputerUseSession(
      id: "frontmost",
      args: ["app": "target.app", "windowId": 123]
    )
    frontmostSession.observation = [
      "ok": true,
      "accessibilityTrusted": true,
      "targetVisibility": "frontmost",
      "targetApp": [
        "bundleIdentifier": "target.app",
        "window": ["windowId": 123, "minimized": false],
      ],
    ]
    let backgroundSession = McpComputerUseSession(
      id: "background",
      args: ["app": "target.app", "windowId": 123]
    )
    backgroundSession.observation = [
      "ok": true,
      "accessibilityTrusted": true,
      "targetVisibility": "background",
      "targetApp": [
        "bundleIdentifier": "target.app",
        "window": ["windowId": 123, "minimized": false],
      ],
    ]
    let keyboardFallbackActions: [[String: Any]] = [
      ["type": "key", "key": "tab"],
      ["type": "hotkey", "key": "p", "modifiers": ["command"]],
      ["type": "type", "text": "hello"],
    ]
    let unsupportedActions: [[String: Any]] = [
      ["type": "doubleClick", "x": 1, "y": 2],
      ["type": "rightClick", "x": 1, "y": 2],
      ["type": "scroll", "x": 1, "y": 2],
      ["type": "drag", "from": ["x": 1, "y": 2], "to": ["x": 3, "y": 4]],
    ]
    let frontmostUnsupportedPolicies = unsupportedActions.map {
      mcpPolicyForAction($0, session: frontmostSession)
    }
    let backgroundUnsupportedPolicies = unsupportedActions.map {
      mcpPolicyForAction($0, session: backgroundSession)
    }
    let frontmostKeyboardPolicies = keyboardFallbackActions.map {
      mcpPolicyForAction($0, session: frontmostSession)
    }
    let backgroundKeyboardPolicies = keyboardFallbackActions.map {
      mcpPolicyForAction($0, session: backgroundSession)
    }
    let clickAction: [String: Any] = [
      "type": "click",
      "x": 1,
      "y": 2,
    ]
    let frontmostClickPolicy = mcpPolicyForAction(
      clickAction,
      session: frontmostSession
    )
    let backgroundClickPolicy = mcpPolicyForAction(
      clickAction,
      session: backgroundSession
    )
    let semanticAction: [String: Any] = [
      "type": "setText",
      "query": "Search",
      "text": "value",
    ]
    let frontmostSemanticPolicy = mcpPolicyForAction(
      semanticAction,
      session: frontmostSession
    )
    let backgroundSemanticPolicy = mcpPolicyForAction(
      semanticAction,
      session: backgroundSession
    )
    let permissionSession = McpComputerUseSession(
      id: "permission",
      args: ["app": "target.app"]
    )
    permissionSession.observation = [
      "ok": true,
      "accessibilityTrusted": false,
      "targetVisibility": "frontmost",
      "targetApp": ["bundleIdentifier": "target.app"],
    ]
    let permissionPolicy = mcpPolicyForAction(
      semanticAction,
      session: permissionSession
    )
    let planOnlySession = McpComputerUseSession(
      id: "plan-only",
      args: ["app": "target.app", "planOnly": true]
    )
    planOnlySession.observation = frontmostSession.observation
    let planOnlyPolicy = mcpPolicyForAction(
      semanticAction,
      session: planOnlySession
    )
    let highRiskAction: [String: Any] = [
      "type": "pressText",
      "text": "Delete account",
    ]
    let highRiskPolicy = mcpPolicyForAction(
      highRiskAction,
      session: frontmostSession
    )
    let explicitWindowSession = McpComputerUseSession(
      id: "explicit-window",
      args: ["app": "target.app", "windowId": 999]
    )
    explicitWindowSession.observation = [
      "ok": true,
      "accessibilityTrusted": true,
      "targetVisibility": "frontmost",
      "targetApp": [
        "bundleIdentifier": "target.app",
        "window": ["windowId": 123],
      ],
    ]
    let explicitWindowPolicy = mcpPolicyForAction(
      semanticAction,
      session: explicitWindowSession
    )
    let sideEffectActions: [[String: Any]] = [
      ["type": "click", "x": 1, "y": 2],
      ["type": "clickText", "text": "Continue"],
      ["type": "pressText", "text": "Continue"],
      ["type": "setText", "query": "Search", "text": "value"],
      ["type": "confirmText", "query": "Search"],
    ]
    let missingWindowSession = McpComputerUseSession(
      id: "missing-window",
      args: ["app": "target.app", "windowId": 123]
    )
    missingWindowSession.observation = [
      "ok": true,
      "accessibilityTrusted": true,
      "targetVisibility": "frontmost",
      "targetApp": ["bundleIdentifier": "target.app"],
    ]
    let missingWindowPolicies = sideEffectActions.map {
      mcpPolicyForAction($0, session: missingWindowSession)
    }
    let minimizedWindowSession = McpComputerUseSession(
      id: "minimized-window",
      args: ["app": "target.app", "windowId": 123]
    )
    minimizedWindowSession.observation = [
      "ok": true,
      "accessibilityTrusted": true,
      "targetVisibility": "frontmost",
      "targetApp": [
        "bundleIdentifier": "target.app",
        "window": ["windowId": 123, "minimized": true],
      ],
    ]
    let minimizedWindowPolicies = sideEffectActions.map {
      mcpPolicyForAction($0, session: minimizedWindowSession)
    }
    let waitPolicy = mcpPolicyForAction(
      ["type": "wait", "ms": 0],
      session: backgroundSession
    )
    let movePolicy = mcpPolicyForAction(
      ["type": "move", "x": 1, "y": 2],
      session: backgroundSession
    )
    var legacyExecutionModeError: [String: Any] = [:]
    do {
      _ = try normalizeMcpAction([
        "type": "key",
        "key": "tab",
        "executionMode": "foreground",
      ])
    } catch let error as McpServerError {
      legacyExecutionModeError = [
        "code": error.code,
        "message": error.message,
      ]
    }
    var directLegacyError: [String: Any] = [:]
    do {
      _ = try mcpActions([
        "action": [
          "type": "key",
          "key": "tab",
          "executionMode": "foreground",
        ],
      ])
    } catch let error as McpServerError {
      directLegacyError = [
        "code": error.code,
        "message": error.message,
      ]
    }
    let targetVisibilityEvidence = mcpActionEvidence(
      ["ok": true, "method": "accessibility-set-value"],
      before: ["targetVisibility": "background"]
    )
    let visualProofFailure = mcpEvidenceWithVisualProofFailure(
      ["ok": true, "method": "accessibility-set-value"],
      action: semanticAction,
      overlay: [
        "visible": false,
        "reason": "target window disappeared",
      ]
    )
    let keyboardAction: [String: Any] = ["type": "key", "key": "tab"]
    let keyboardActionEvidence: [String: Any] = [
      "ok": true,
      "method": "keyboard-pid-fallback",
      "dispatched": true,
      "actionFact": [
        "action": "key",
        "point": ["x": 30.0, "y": 40.0],
        "state": "press",
        "method": "keyboard-pid-fallback",
        "systemCursorMoved": false,
      ],
    ]
    let keyboardSuccessProof = mcpEvidenceWithVisualProof(
      keyboardActionEvidence,
      action: keyboardAction,
      overlay: ["visible": true, "publication": "window-bound"],
      proofStatus: "completed",
      nativeDispatch: "completed"
    )
    let keyboardFailureProof = mcpEvidenceWithVisualProof(
      keyboardActionEvidence,
      action: keyboardAction,
      overlay: ["visible": true, "publication": "window-bound"],
      proofStatus: "failed",
      nativeDispatch: "failed",
      error: "dispatch failed"
    )
    let keyboardPostObservationFailureProof = mcpEvidenceWithVisualProof(
      keyboardActionEvidence,
      action: keyboardAction,
      overlay: ["visible": false, "publication": "observation-failed"],
      proofStatus: "completed",
      nativeDispatch: "completed",
      error: "post-action observation failed"
    )
    let pointlessOverlaySession = McpComputerUseSession(
      id: "pointless-overlay",
      args: ["app": "target.app"]
    )
    pointlessOverlaySession.agentCursor = ["x": 10, "y": 20]
    pointlessOverlaySession.pointerPath = [
      ["x": 10, "y": 20, "source": "old"],
    ]
    let pointlessOverlay = mcpPublishOverlay(
      pointlessOverlaySession,
      point: nil,
      actionType: "pressText",
      actionState: "failure",
      method: "accessibility-press"
    )
    let frontmostOverlayContext = mcpTargetWindowOverlayContext([
      "targetVisibility": "frontmost",
      "targetApp": [
        "window": [
          "windowId": 123,
          "minimized": false,
          "position": ["x": 10, "y": 20],
          "size": ["width": 300, "height": 200],
        ],
      ],
    ])
    let backgroundOverlayContext = mcpTargetWindowOverlayContext([
      "targetVisibility": "background",
      "targetApp": [
        "window": [
          "windowId": 123,
          "minimized": false,
          "position": ["x": 10, "y": 20],
          "size": ["width": 300, "height": 200],
        ],
      ],
    ])
    let minimizedOverlayContext = mcpTargetWindowOverlayContext([
      "targetVisibility": "frontmost",
      "targetApp": [
        "window": [
          "windowId": 123,
          "minimized": true,
          "position": ["x": 10, "y": 20],
          "size": ["width": 300, "height": 200],
        ],
      ],
    ])
    let ambiguousSelectionRanges = selectedTextRanges(
      value: "before draft after before draft end",
      selectionType: "text",
      text: "draft",
      prefix: nil,
      suffix: nil
    )
    let contextualSelectionRanges = selectedTextRanges(
      value: "before draft after before draft end",
      selectionType: "text",
      text: "draft",
      prefix: "before ",
      suffix: " after"
    )
    let cursorBeforeRanges = selectedTextRanges(
      value: "before draft after",
      selectionType: "cursor_before",
      text: "draft",
      prefix: "before ",
      suffix: " after"
    )
    let cursorAfterRanges = selectedTextRanges(
      value: "before draft after",
      selectionType: "cursor_after",
      text: "draft",
      prefix: "before ",
      suffix: " after"
    )
    let overlappingSelectionRanges = selectedTextRanges(
      value: "aaa",
      selectionType: "text",
      text: "aa",
      prefix: nil,
      suffix: nil
    )
    let emojiSelectionRanges = selectedTextRanges(
      value: "😀😀",
      selectionType: "text",
      text: "😀",
      prefix: nil,
      suffix: nil
    )
    let stringAXValue = "draft" as CFString
    let numberAXValue = NSNumber(value: 7)
    let redactedSelectionTrace = traceMcpAction([
      "type": "selectText",
      "text": "secret",
      "prefix": "private-before",
      "suffix": "private-after",
    ])
    func cursorInitializationState(
      cursor: [String: Double]?,
      minimized: Bool = false
    ) -> [String: Any] {
      let session = McpComputerUseSession(
        id: "cursor-initialization",
        args: ["app": "target.app", "windowId": 123]
      )
      session.observation = [
        "systemCursor": cursor as Any,
        "targetApp": [
          "bundleIdentifier": "target.app",
          "window": [
            "windowId": 123,
            "minimized": minimized,
            "position": ["x": 10, "y": 20],
            "size": ["width": 300, "height": 200],
          ],
        ],
      ]
      mcpInitializeSessionCursor(session)
      return session.state()
    }
    let insideCursorState = cursorInitializationState(
      cursor: ["x": 40, "y": 60]
    )
    let outsideCursorState = cursorInitializationState(
      cursor: ["x": 900, "y": 900]
    )
    let minimizedCursorState = cursorInitializationState(
      cursor: ["x": 40, "y": 60],
      minimized: true
    )
    let reboundCursorSession = McpComputerUseSession(
      id: "cursor-rebind",
      args: ["app": "target.app", "windowId": 123]
    )
    reboundCursorSession.observation = [
      "systemCursor": ["x": 40, "y": 60],
      "targetApp": [
        "window": [
          "windowId": 123,
          "minimized": false,
          "position": ["x": 10, "y": 20],
          "size": ["width": 300, "height": 200],
        ],
      ],
    ]
    mcpInitializeSessionCursor(reboundCursorSession)
    reboundCursorSession.updateOptions([
      "app": "target.app",
      "windowId": 456,
    ])
    let reboundClearedState = reboundCursorSession.state()
    reboundCursorSession.observation = [
      "systemCursor": ["x": 730, "y": 80],
      "targetApp": [
        "window": [
          "windowId": 456,
          "minimized": false,
          "position": ["x": 700, "y": 50],
          "size": ["width": 300, "height": 200],
        ],
      ],
    ]
    mcpInitializeSessionCursor(reboundCursorSession)
    let reboundInitializedState = reboundCursorSession.state()
    var trickleSockets = [Int32](repeating: -1, count: 2)
    guard socketpair(AF_UNIX, SOCK_STREAM, 0, &trickleSockets) == 0 else {
      throw NSError(domain: "Probe", code: 1)
    }
    defer {
      close(trickleSockets[0])
      close(trickleSockets[1])
    }
    let trickleWriter = trickleSockets[1]
    Thread.detachNewThread {
      var byte: UInt8 = 65
      for _ in 0..<6 {
        usleep(40_000)
        _ = Darwin.write(trickleWriter, &byte, 1)
      }
    }
    let trickleStarted = monotonicNanoseconds()
    let trickleLine = readServiceLine(
      from: trickleSockets[0],
      deadline: socketDeadline(timeoutMs: 180)
    )
    let trickleElapsedMs = (monotonicNanoseconds() - trickleStarted) / 1_000_000

    var eofSockets = [Int32](repeating: -1, count: 2)
    guard socketpair(AF_UNIX, SOCK_STREAM, 0, &eofSockets) == 0 else {
      throw NSError(domain: "Probe", code: 2)
    }
    defer {
      close(eofSockets[0])
      close(eofSockets[1])
    }
    let partial = Data("partial".utf8)
    _ = writeAll(partial, to: eofSockets[1])
    _ = Darwin.shutdown(eofSockets[1], SHUT_WR)
    let eofLine = readServiceLine(
      from: eofSockets[0],
      deadline: socketDeadline(timeoutMs: 180)
    )

    var writeSockets = [Int32](repeating: -1, count: 2)
    guard socketpair(AF_UNIX, SOCK_STREAM, 0, &writeSockets) == 0 else {
      throw NSError(domain: "Probe", code: 3)
    }
    defer {
      close(writeSockets[0])
      close(writeSockets[1])
    }
    let writerFlags = fcntl(writeSockets[0], F_GETFL, 0)
    _ = fcntl(writeSockets[0], F_SETFL, writerFlags | O_NONBLOCK)
    let writeStarted = monotonicNanoseconds()
    let writeCompleted = writeAll(
      Data(count: 8 * 1024 * 1024),
      to: writeSockets[0],
      deadline: socketDeadline(timeoutMs: 100)
    )
    let writeElapsedMs = (monotonicNanoseconds() - writeStarted) / 1_000_000

    var closedPeerSockets = [Int32](repeating: -1, count: 2)
    guard socketpair(AF_UNIX, SOCK_STREAM, 0, &closedPeerSockets) == 0 else {
      throw NSError(domain: "Probe", code: 4)
    }
    defer { close(closedPeerSockets[0]) }
    guard configureSocketNoSigPipe(closedPeerSockets[0]) else {
      throw NSError(domain: "Probe", code: 5)
    }
    close(closedPeerSockets[1])
    let closedPeerWriteFailed = !writeAll(
      Data("request\\n".utf8),
      to: closedPeerSockets[0],
      deadline: socketDeadline(timeoutMs: 100)
    )
    func coordinatorElapsedMs(
      keys: [String],
      requiresForeground: Bool
    ) -> UInt64 {
      let coordinator = McpTransactionCoordinator()
      let group = DispatchGroup()
      let queue = DispatchQueue(
        label: "computer-use-coordinator-probe",
        attributes: .concurrent
      )
      let started = monotonicNanoseconds()
      for key in keys {
        group.enter()
        queue.async {
          coordinator.withTransaction(
            targetKey: key,
            requiresForeground: requiresForeground
          ) {
            usleep(180_000)
          }
          group.leave()
        }
      }
      group.wait()
      return (monotonicNanoseconds() - started) / 1_000_000
    }
    let differentTargetAxElapsedMs = coordinatorElapsedMs(
      keys: ["101:1", "202:2"],
      requiresForeground: false
    )
    let sameTargetAxElapsedMs = coordinatorElapsedMs(
      keys: ["101:1", "101:1"],
      requiresForeground: false
    )
    let foregroundElapsedMs = coordinatorElapsedMs(
      keys: ["101:1", "202:2"],
      requiresForeground: true
    )
    let descriptorNow = nowUnixTimestampMs()
    var windowServerGeometryChecks = 0
    let currentApp = liveRunningApplications().first {
      $0.bundleIdentifier != nil && mcpProcessStartedAtMs($0) != nil
    }!
    let currentBundle = currentApp.bundleIdentifier!
    for bounds in [
      ["x": 0, "y": 32, "width": 1728, "height": 1085],
      ["x": -12.5, "y": -0.25, "width": 100.5, "height": 200.25],
    ] as [[String: Any]] {
      let summary: [String: Any] = [
        "windowId": 123, "title": "Geometry", "bounds": bounds,
        "minimized": false, "source": "window-server",
      ]
      let window = windowServerObservationWindow(summary)!
      for (key, value) in summary {
        precondition(mcpJsonObjectsEqual(["value": value], ["value": window[key]!]))
      }
      let identity: [String: Any] = [
        "processIdentifier": Int(currentApp.processIdentifier), "bundleIdentifier": currentBundle,
        "windowId": 123, "window": window,
      ]
      let geometry = mcpWindowGeometry(identity)!
      precondition(mcpJsonObjectsEqual(bounds, geometry))
      let token = try mcpEncodeTargetRef(McpTargetCapability(
        processIdentifier: currentApp.processIdentifier, processStartedAtMs: 1,
        bundleIdentifier: currentBundle, windowId: 123, geometry: bounds,
        issuedAtMs: descriptorNow, expiresAtMs: descriptorNow + mcpTargetCapabilityTtlMs
      ))
      let decoded = try mcpDecodeTargetRef(token, nowMs: descriptorNow)
      precondition(mcpJsonObjectsEqual(decoded.geometry, geometry))
      // The second guard consumes this exact observation shape. Exercise the
      // live-process checks with the current process, without creating a window.
      do {
        let startedAt = mcpProcessStartedAtMs(currentApp)!
        let session = McpComputerUseSession(id: "geometry-fixture", args: [:])
        session.bindingIdentity = identity
        session.observation = ["targetApp": [
          "processIdentifier": Int(currentApp.processIdentifier), "bundleIdentifier": currentBundle,
          "window": window,
        ]]
        let target = McpTargetCapability(
          processIdentifier: currentApp.processIdentifier, processStartedAtMs: startedAt,
          bundleIdentifier: currentBundle, windowId: 123, geometry: decoded.geometry,
          issuedAtMs: descriptorNow, expiresAtMs: descriptorNow + mcpTargetCapabilityTtlMs
        )
        try mcpValidateTargetBinding(target, session: session)
        for key in ["x", "y", "width", "height"] {
          var changed = window
          var changedBounds = bounds
          changedBounds[key] = number(bounds[key])! + 1
          changed = windowServerObservationWindow([
            "windowId": 123, "bounds": changedBounds,
          ])!
          session.observation = ["targetApp": [
            "processIdentifier": Int(currentApp.processIdentifier), "bundleIdentifier": currentBundle,
            "window": changed,
          ]]
          do {
            try mcpValidateTargetBinding(target, session: session)
            preconditionFailure("changed geometry accepted: \\(key)")
          } catch let error as McpServerError {
            precondition(error.code == -32602)
            precondition(error.message == "Computer Use target window geometry changed")
          }
        }
      }
      windowServerGeometryChecks += 1
    }
    let validBounds: [String: Any] = ["x": 0, "y": 32, "width": 100, "height": 100]
    for key in ["x", "y", "width", "height"] {
      for invalid in [NSNull(), true, "12", Double.nan, Double.infinity] as [Any] {
        var bounds = validBounds
        bounds[key] = invalid
        precondition(windowServerObservationWindow(["bounds": bounds]) == nil)
        windowServerGeometryChecks += 1
      }
      var missing = validBounds
      missing.removeValue(forKey: key)
      precondition(windowServerObservationWindow(["bounds": missing]) == nil)
    }
    for key in ["width", "height"] {
      for invalid in [0, -1] {
        var bounds = validBounds
        bounds[key] = invalid
        precondition(windowServerObservationWindow(["bounds": bounds]) == nil)
      }
    }
    precondition(windowServerObservationWindow(["bounds": validBounds, "position": [:]]) == nil)
    precondition(windowServerObservationWindow(["bounds": validBounds, "size": [:]]) == nil)
    let axWindow: [String: Any] = [
      "position": ["x": -12.5, "y": 32], "size": ["width": 100, "height": 200],
    ]
    precondition(mcpJsonObjectsEqual(mcpWindowGeometry(["window": axWindow])!,
      ["x": -12.5, "y": 32, "width": 100, "height": 200]))
    let maxBundleIdentifier = String(repeating: "a", count: 255)
    let nearLimitTargetRef = try mcpEncodeTargetRef(McpTargetCapability(
      processIdentifier: getpid(),
      processStartedAtMs: 1,
      bundleIdentifier: maxBundleIdentifier,
      windowId: 1,
      geometry: ["x": 0, "y": 0, "width": 100, "height": 100],
      issuedAtMs: descriptorNow,
      expiresAtMs: descriptorNow + mcpTargetCapabilityTtlMs
    ))
    let decodedNearLimitTarget = try mcpDecodeTargetRef(
      nearLimitTargetRef,
      nowMs: descriptorNow
    )
    let compactInventoryBoundary = mcpCompactInventory([
      "apps": [[
        "name": "Boundary",
        "bundleIdentifier": maxBundleIdentifier,
        "processIdentifier": Int(getpid()),
        "processStartedAtMs": 1,
        "windows": (0..<10).map { index in
          [
            "title": "Window \\(index)",
            "bounds": ["x": index, "y": index, "width": 100, "height": 100],
            "targetRef": nearLimitTargetRef,
            "windowId": index + 1,
          ] as [String: Any]
        },
      ]],
      "appCount": 1,
      "windowCount": 10,
      "accessibilityTrusted": true,
      "screenRecordingGranted": true,
      "targetCapabilityTtlMs": mcpTargetCapabilityTtlMs,
    ])
    let compactBoundaryApps = compactInventoryBoundary["apps"] as? [[String: Any]]
    let compactBoundaryWindows = compactBoundaryApps?.first?["windows"] as? [[String: Any]]
    let compactTokenPreserved =
      compactBoundaryWindows?.first?["targetRef"] as? String == nearLimitTargetRef
    let compactComponentRef =
      "cua-component-v1." + String(repeating: "R", count: 560)
    let compactCleanupScopeRef = String(repeating: "S", count: 43)
    let guardedObserveCompact = mcpEnforceCompactBudget([
      "protocol": "computer-use-facts-v1",
      "ok": true,
      "tool": "computer.observe",
      "status": "completed",
      "actAllowed": true,
      "foregroundDisabled": true,
      "recoveryRequired": true,
      "matches": [
        ["componentRef": compactComponentRef, "title": String(repeating: "T", count: 800)],
        ["componentRef": compactComponentRef + "2"],
      ],
      "cleanup": [
        "status": "unresolved",
        "state": "reconciliation",
        "originalScopeRef": compactCleanupScopeRef,
        "sourceStatus": "captured",
        "pollingStatus": "suspended",
        "restorationPhase": "failed",
        "reason": "source-restoration-unconfirmed",
        "restoration": [
          "status": "failed",
          "restored": false,
          "reason": String(repeating: "X", count: 800),
          "diagnostics": String(repeating: "Y", count: 800),
        ],
      ],
      "observation": ["diagnostics": String(repeating: "O", count: 2_000)],
    ])
    let guardedObserveMatches =
      guardedObserveCompact["matches"] as? [[String: Any]]
    let guardedObserveCleanup =
      guardedObserveCompact["cleanup"] as? [String: Any]
    let oversizedComponentCompact = mcpEnforceCompactBudget([
      "protocol": "computer-use-facts-v1",
      "ok": true,
      "tool": "computer.observe",
      "status": "completed",
      "actAllowed": true,
      "matches": [[
        "componentRef":
          "cua-component-v1." + String(repeating: "Z", count: 2_000),
      ]],
      "cleanup": [
        "status": "unresolved",
        "originalScopeRef": compactCleanupScopeRef,
      ],
    ])
    let captureGroup = DispatchGroup()
    let captureQueue = DispatchQueue(
      label: "computer-use-result-capture-probe",
      attributes: .concurrent
    )
    let captureLock = NSLock()
    var capturedMarkers: [String] = []
    for marker in ["alpha", "beta"] {
      captureGroup.enter()
      captureQueue.async {
        let box = NativeCommandResultBox()
        Thread.current.threadDictionary[nativeCommandResultBoxKey] = box
        usleep(marker == "alpha" ? 40_000 : 10_000)
        json(["ok": true, "marker": marker])
        let captured = box.result?["marker"] as? String
        Thread.current.threadDictionary.removeObject(
          forKey: nativeCommandResultBoxKey
        )
        if let captured {
          captureLock.lock()
          capturedMarkers.append(captured)
          captureLock.unlock()
        }
        captureGroup.leave()
      }
    }
    captureGroup.wait()
    let currentProcess = NSRunningApplication.current
    let staleSourceLease = ForegroundSourceLease(
      processIdentifier: currentProcess.processIdentifier,
      processStartedAtMs:
        (mcpProcessStartedAtMs(currentProcess) ?? 1) + 1,
      bundleIdentifier: currentProcess.bundleIdentifier ?? "probe",
      windowId: nil,
      geometry: nil,
      element: nil,
      identityKind: "application"
    )
    let output: [String: Any] = [
      "rankedIndex": ranked?.index as Any,
      "explicitIndex": explicit?.index as Any,
      "missing": missing == nil,
      "staleSourceProcessMatches":
        foregroundSourceProcessMatches(staleSourceLease),
      "staleSourceRestoration": restoreSourceAfterBoundAction(
        original: staleSourceLease,
        targetPid: currentProcess.processIdentifier,
        targetWindowId: -1
      ),
      "activationEligibility": activationEligibility,
      "foregroundResolutions": foregroundResolutions,
      "transitionThenConverged": transitionThenConverged,
      "exactRecipientChecks": exactRecipientChecks,
      "activationTimingChecks": activationTimingChecks,
      "activationFailureDispositions": activationFailureDispositions,
      "fakePermission": fakePermission,
      "fakeTimeout": fakeTimeout,
      "fakeTimeoutElapsedMs": fakeTimeoutElapsedMs,
      "coordinateKinds": coordinateKinds,
      "coordinateTraversalClassifications":
        coordinateTraversalClassifications,
      "coordinateRectClassifications": coordinateRectClassifications,
      "coordinateTraversalUpdates": coordinateTraversalUpdates,
      "missingCrop": missingCrop == nil,
      "coordinateHitIdentityClassifications":
        coordinateHitIdentityClassifications,
      "coordinateWindowBoundaryClassifications":
        coordinateWindowBoundaryClassifications,
      "keyboardVisibilityClassifications":
        keyboardVisibilityClassifications,
      "coordinateVisibilityClassifications":
        coordinateVisibilityClassifications,
      "pointVisibilityClassifications":
        pointVisibilityClassifications,
      "trustedOverlayIdentifiers": trustedOverlayIdentifiers,
      "trustedOverlayStatuses": trustedOverlayStatuses,
      "coordinateDiagnosticVisibility": coordinateDiagnosticVisibility,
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
      "withDiagnostics": withDiagnostics,
      "compactBytes": try JSONSerialization.data(
        withJSONObject: mcpJsonValue(withoutImages["structuredContent"] as Any)
      ).count,
      "diagnosticBytes": try JSONSerialization.data(
        withJSONObject: mcpJsonValue(withDiagnostics["structuredContent"] as Any)
      ).count,
      "contractSamples": [
        "inventory": compactInventory,
        "observe": compactObserve,
        "scopeSuccess": [
          "regular": compactScopeSuccess,
          "essential": essentialScopeSuccess,
          "minimal": minimalScopeSuccess,
        ],
        "act": compactAct,
        "failure": compactFailure,
        "activationFailure": compactActivationFailure,
      ],
      "contractBytes": [
        "inventory": try jsonBytes(compactInventory),
        "observe": try jsonBytes(compactObserve),
        "act": try jsonBytes(compactAct),
        "failure": try jsonBytes(compactFailure),
        "activationFailure": try jsonBytes(compactActivationFailure),
      ],
      "activationEssential": activationEssential,
      "activationSafety": activationSafety as Any,
      "serializedActivationFailureIsJson": serializedActivationFailureIsJson,
      "activationBudgetCompact": activationBudgetCompact,
      "activationBudgetCompactBytes": try jsonBytes(activationBudgetCompact),
      "longCompactBytes": try jsonBytes(longCompact),
      "longCompact": longCompact,
      "forcedFallbackBytes": try jsonBytes(forcedFallback),
      "forcedFallback": forcedFallback,
      "appInterfaceCompactBytes": try jsonBytes(appInterfaceCompact),
      "appInterfaceCompact": appInterfaceCompact,
      "appInterfaceBlockedCompacts": appInterfaceBlockedCompacts,
      "exactBindingToken": exactBindingToken,
      "impossibleAppInterfaceCompactBytes": try jsonBytes(impossibleAppInterfaceCompact),
      "impossibleAppInterfaceCompact": impossibleAppInterfaceCompact,
      "screenshotOptionSequence": [
        screenshotInitiallyEnabled,
        screenshotOmittedAfterEnable,
        screenshotExplicitlyDisabled,
      ],
      "visualRows": visualRows,
      "auditRows": auditRows,
      "diagnosticRows": diagnosticRows,
      "axFirstRows": axFirstRows,
      "changingCaptures": changingCaptures,
      "axBudgetResult": axBudgetResult,
      "deepQuery": deepQuery,
      "queryCoverageRows": queryCoverageRows,
      "pointChecks": [resolvedDeepPoint != nil, staleDeepPoint == nil, ambiguousDeepPoint == nil],
      "publicationBudgetChecks": [retainedBudgetPoint != nil, droppedBudgetPoint == nil,
        retainedQueryPoint != nil, droppedQueryPoint == nil],
      "queryBudgetResult": queryBudgetResult,
      "guardMatchCount": (guardMatches["matches"] as? [[String: Any]] ?? []).count,
      "distantDuplicateRejected": distantDuplicatePoint == nil,
      "partialUniquenessChecks": [partialDuplicatePoint == nil, partialFailedQueryPoint == nil,
        partialVerifiedPoint != nil],
      "failedPostObservation": failedPostObservation,
      "stalePostResult": stalePostResult,
      "budgetRows": budgetRows,
      "serializedBoundRows": serializedBoundRows,
      "numericFactRows": numericFactRows,
      "emptyScopeResult": emptyScopeResult,
      "publicDefinitions": publicDefinitions,
      "publicWire": publicWire as Any,
      "schemaExamples": schemaExamples,
      "actionEnvelopeChecks": actionEnvelopeChecks,
      "uniquePressableMatch": uniquePressableMatch,
      "ambiguousPressableMatch": ambiguousPressableMatch,
      "normalizedText": normalizedText as Any,
      "writableSelector": writableSelector,
      "validWritableSelector": validWritableSelector,
      "missingSelectorFieldsValid": missingSelectorFieldsValid,
      "unknownSelectorVersionValid": unknownSelectorVersionValid,
      "selectorMatches": selectorMatches,
      "changedUnmatchedFieldSelectorMatches": changedUnmatchedFieldSelectorMatches,
      "singleFieldSelector": singleFieldSelector,
      "changedDynamicFieldSelectorMatches": changedDynamicFieldSelectorMatches,
      "crossFieldSelectorValid": crossFieldSelectorValid,
      "movedSelectorMatches": movedSelectorMatches,
      "uniqueWritableMatch": uniqueWritableMatch,
      "ambiguousWritableMatch": ambiguousWritableMatch,
      "incompleteWritableMatch": incompleteWritableMatch,
      "crossFieldWritableMatch": crossFieldWritableMatch,
      "normalizedEmptyWritableMatch": normalizedEmptyWritableMatch,
      "trace": session.trace,
      "preservedErrorState": preservedErrorSession.state(),
      "preservedErrorTrace": preservedErrorSession.trace,
      "preActionErrorState": preActionErrorSession.state(),
      "preActionErrorTrace": preActionErrorSession.trace,
      "waitPolicy": waitPolicy,
      "movePolicy": movePolicy,
      "frontmostUnsupportedPolicies": frontmostUnsupportedPolicies,
      "backgroundUnsupportedPolicies": backgroundUnsupportedPolicies,
      "frontmostKeyboardPolicies": frontmostKeyboardPolicies,
      "backgroundKeyboardPolicies": backgroundKeyboardPolicies,
      "frontmostClickPolicy": frontmostClickPolicy,
      "backgroundClickPolicy": backgroundClickPolicy,
      "frontmostSemanticPolicy": frontmostSemanticPolicy,
      "backgroundSemanticPolicy": backgroundSemanticPolicy,
      "permissionPolicy": permissionPolicy,
      "planOnlyPolicy": planOnlyPolicy,
      "highRiskPolicy": highRiskPolicy,
      "explicitWindowPolicy": explicitWindowPolicy,
      "missingWindowPolicies": missingWindowPolicies,
      "minimizedWindowPolicies": minimizedWindowPolicies,
      "legacyExecutionModeError": legacyExecutionModeError,
      "directLegacyExecutionModeError": directLegacyError,
      "targetVisibilityEvidence": targetVisibilityEvidence,
      "visualProofFailure": visualProofFailure,
      "keyboardSuccessProof": keyboardSuccessProof,
      "keyboardFailureProof": keyboardFailureProof,
      "keyboardPostObservationFailureProof": keyboardPostObservationFailureProof,
      "pointlessOverlay": pointlessOverlay,
      "pointlessOverlayAgentCursor": pointlessOverlaySession.agentCursor as Any,
      "pointlessOverlayPathCount": pointlessOverlaySession.pointerPath.count,
      "frontmostOverlayContext": frontmostOverlayContext as Any,
      "backgroundOverlayContext": backgroundOverlayContext as Any,
      "minimizedOverlayContext": minimizedOverlayContext as Any,
      "selectionRanges": [
        "ambiguous": ambiguousSelectionRanges.map {
          ["location": $0.location, "length": $0.length]
        },
        "contextual": contextualSelectionRanges.map {
          ["location": $0.location, "length": $0.length]
        },
        "cursorBefore": cursorBeforeRanges.map {
          ["location": $0.location, "length": $0.length]
        },
        "cursorAfter": cursorAfterRanges.map {
          ["location": $0.location, "length": $0.length]
        },
        "overlapping": overlappingSelectionRanges.map {
          ["location": $0.location, "length": $0.length]
        },
        "emoji": emojiSelectionRanges.map {
          ["location": $0.location, "length": $0.length]
        },
      ],
      "axValueTypes": [
        "string": isStringAXValue(stringAXValue),
        "number": isStringAXValue(numberAXValue),
      ],
      "redactedSelectionTrace": redactedSelectionTrace,
      "insideCursorState": insideCursorState,
      "outsideCursorState": outsideCursorState,
      "minimizedCursorState": minimizedCursorState,
      "reboundClearedState": reboundClearedState,
      "reboundInitializedState": reboundInitializedState,
      "socketDeadline": [
        "trickleTimedOut": trickleLine == nil,
        "trickleElapsedMs": trickleElapsedMs,
        "eofLine": eofLine as Any,
        "writeTimedOut": !writeCompleted,
        "writeElapsedMs": writeElapsedMs,
        "closedPeerWriteFailed": closedPeerWriteFailed,
      ],
      "transactionCoordinator": [
        "differentTargetAxElapsedMs": differentTargetAxElapsedMs,
        "sameTargetAxElapsedMs": sameTargetAxElapsedMs,
        "foregroundElapsedMs": foregroundElapsedMs,
      ],
      "targetDescriptorBoundary": [
        "tokenBytes": nearLimitTargetRef.utf8.count,
        "bundleBytes": decodedNearLimitTarget.bundleIdentifier.utf8.count,
        "roundTripBundle": decodedNearLimitTarget.bundleIdentifier == maxBundleIdentifier,
        "compactReturnedWindowCount": compactInventoryBoundary["returnedWindowCount"] as Any,
        "compactTruncated": compactInventoryBoundary["truncated"] as Any,
        "compactTokenPreserved": compactTokenPreserved,
      ],
      "guardedObserveCompactBoundary": [
        "bytes": mcpJsonByteCount(guardedObserveCompact),
        "componentRefPreserved":
          guardedObserveMatches?.first?["componentRef"] as? String ==
            compactComponentRef,
        "matchCount": guardedObserveMatches?.count as Any,
        "matchesTruncated": guardedObserveCompact["matchesTruncated"] as Any,
        "cleanupScopeRefPreserved":
          guardedObserveCleanup?["originalScopeRef"] as? String ==
            compactCleanupScopeRef,
        "oversizedBytes": mcpJsonByteCount(oversizedComponentCompact),
        "oversizedErrorCode":
          (oversizedComponentCompact["error"] as? [String: Any])?["code"]
            as Any,
        "oversizedActAllowed":
          oversizedComponentCompact["actAllowed"] as Any,
      ],
      "windowServerGeometryChecks": windowServerGeometryChecks,
      "requestLocalCaptureMarkers": capturedMarkers.sorted(),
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
      "-framework",
      "Security",
      "-framework",
      "Network",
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

async function reserveLoopbackPort() {
  const server = net.createServer();
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  const address = server.address();
  await new Promise((resolve, reject) =>
    server.close((error) => (error ? reject(error) : resolve())),
  );
  return address.port;
}

function requestComputerUseHttp({
  port,
  token,
  method,
  path: requestPath,
  body = null,
  contentType = "application/json",
}) {
  const payload =
    body === null
      ? null
      : Buffer.from(typeof body === "string" ? body : JSON.stringify(body));
  return new Promise((resolve, reject) => {
    const headers = {};
    if (token) {
      headers.Authorization = `Bearer ${token}`;
    }
    if (payload !== null) {
      headers["Content-Type"] = contentType;
      headers["Content-Length"] = payload.length;
    }
    const request = http.request(
      {
        host: "127.0.0.1",
        port,
        method,
        path: requestPath,
        headers,
      },
      (response) => {
        const chunks = [];
        response.on("data", (chunk) => chunks.push(chunk));
        response.on("end", () => {
          const text = Buffer.concat(chunks).toString("utf8");
          resolve({
            status: response.statusCode,
            headers: response.headers,
            rawBody: text,
            body: text ? JSON.parse(text) : null,
          });
        });
      },
    );
    request.once("error", reject);
    request.setTimeout(5_000, () => {
      request.destroy(new Error("Computer Use HTTP request timed out"));
    });
    request.end(payload);
  });
}

async function createSwiftHttpMcp(t, binaryPath) {
  const port = await reserveLoopbackPort();
  const token = "test-only-bearer-token-0123456789abcdef";
  const child = spawn(binaryPath, ["http-server"], {
    env: {
      ...process.env,
      MORPHEUS_COMPUTER_USE_HTTP_PORT: String(port),
      MORPHEUS_COMPUTER_USE_HTTP_BEARER_TOKEN: token,
    },
    stdio: ["pipe", "pipe", "pipe"],
  });
  let stderr = "";
  let stdout = "";
  child.stderr.setEncoding("utf8");
  child.stdout.setEncoding("utf8");
  child.stderr.on("data", (chunk) => {
    stderr += chunk;
  });
  const stopChild = async () => {
    if (child.exitCode !== null || child.signalCode !== null) {
      return;
    }
    const closed = new Promise((resolve) => child.once("close", resolve));
    child.kill("SIGTERM");
    await closed;
  };
  t.after(stopChild);
  let ready;
  try {
    ready = await new Promise((resolve, reject) => {
      const timeout = setTimeout(() => {
        reject(new Error(`Swift HTTP MCP server did not emit READY\nstderr:\n${stderr}`));
      }, 10_000);
      const settle = (callback, value) => {
        clearTimeout(timeout);
        callback(value);
      };
      const onExit = (code) => {
        settle(
          reject,
          new Error(
            `Swift HTTP MCP server exited ${code} before READY\nstderr:\n${stderr}`,
          ),
        );
      };
      child.once("error", (error) => settle(reject, error));
      child.once("close", onExit);
      child.stdout.on("data", (chunk) => {
        stdout += chunk;
        const newline = stdout.indexOf("\n");
        if (newline < 0) {
          return;
        }
        child.off("close", onExit);
        try {
          settle(resolve, JSON.parse(stdout.slice(0, newline)));
        } catch (error) {
          settle(
            reject,
            new Error(`Invalid Swift HTTP READY line: ${error}\n${stdout}`),
          );
        }
      });
    });
  } catch (error) {
    await stopChild();
    throw error;
  }
  assert.deepEqual(Object.keys(ready).sort(), ["instanceId", "pid", "ready"]);
  assert.equal(ready.ready, true);
  assert.equal(ready.pid, child.pid);
  assert.equal(typeof ready.instanceId, "string");
  assert.ok(ready.instanceId.length > 0);
  let nextId = 1;
  const send = async (message, options = {}) => {
    const response = await requestComputerUseHttp({
      port,
      token,
      method: "POST",
      path: "/mcp",
      body: message,
      ...options,
    });
    assert.equal(response.headers["mcp-session-id"], undefined);
    return response;
  };
  return {
    child,
    port,
    token,
    ready,
    send,
    call(method, params = {}) {
      return send({
        jsonrpc: "2.0",
        id: nextId++,
        method,
        params,
      });
    },
    tool(name, argumentsValue = {}) {
      return this.call("tools/call", {
        name,
        arguments: argumentsValue,
      });
    },
  };
}

async function waitForInventoryWindow(
  server,
  fixture,
  deadline = Date.now() + 5_000,
) {
  while (Date.now() < deadline) {
    const response = await server.tool("computer.inventory", {
      bundle: fixture.bundleIdentifier,
    });
    assert.equal(response.status, 200);
    assert.equal(response.body.error, undefined);
    const app = response.body.result.structuredContent.inventory?.apps?.find(
      (candidate) =>
        candidate.processIdentifier === fixture.processIdentifier &&
        candidate.windows.length === 1,
    );
    if (app) {
      return app;
    }
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  assert.fail(`fixture window did not appear: ${fixture.fixtureName}`);
}

async function callWithFreshInventoryTarget(
  server,
  fixture,
  tool,
  argumentsValue = {},
) {
  const deadline = Date.now() + 5_000;
  while (Date.now() < deadline) {
    const app = await waitForInventoryWindow(server, fixture, deadline);
    const targetRef = app.windows[0].targetRef;
    const response = await server.tool(tool, { ...argumentsValue, targetRef });
    if (
      response.body.error?.code !== -32602 ||
      response.body.error?.message !== "Computer Use target window geometry changed"
    ) {
      return { app, response, targetRef };
    }
  }
  assert.fail(`fixture target capability did not stabilize: ${fixture.fixtureName}`);
}

test("direct HTTP Swift MCP exits when its Root Worker control pipe reaches EOF", async (t) => {
  const binaryPath = compileNativeHelper(t);
  if (!binaryPath) {
    return;
  }
  const server = await createSwiftHttpMcp(t, binaryPath);
  const closed = new Promise((resolve) => server.child.once("close", resolve));
  server.child.stdin.end();
  await closed;
  assert.notEqual(server.child.exitCode, null);
});

test("direct HTTP Swift MCP closes active connections on parent-control EOF", async (t) => {
  const binaryPath = compileNativeHelper(t);
  if (!binaryPath) {
    return;
  }
  const server = await createSwiftHttpMcp(t, binaryPath);
  const socket = net.createConnection({
    host: "127.0.0.1",
    port: server.port,
  });
  t.after(() => socket.destroy());
  await new Promise((resolve, reject) => {
    socket.once("connect", resolve);
    socket.once("error", reject);
  });
  socket.write(
    [
      "POST /mcp HTTP/1.1",
      `Authorization: Bearer ${server.token}`,
      "Content-Type: application/json",
      "Content-Length: 1024",
      "",
      "{\"jsonrpc\":\"2.0\"",
    ].join("\r\n"),
  );
  const socketClosed = new Promise((resolve, reject) => {
    socket.once("close", resolve);
    socket.once("error", (error) => {
      if (error.code === "ECONNRESET") {
        resolve();
      } else {
        reject(error);
      }
    });
  });
  const childClosed = new Promise((resolve) =>
    server.child.once("close", resolve),
  );

  server.child.stdin.end();

  await Promise.all([socketClosed, childClosed]);
  assert.notEqual(server.child.exitCode, null);
});

test("long-lived HTTP Swift MCP refreshes application lifecycle facts", async (t) => {
  const binaryPath = compileNativeHelper(t);
  if (!binaryPath) {
    return;
  }
  const existingFixture = await launchControlledWindowFixture(
    t,
    "ExistingHttpInventoryFixture",
  );
  const server = await createSwiftHttpMcp(t, binaryPath);
  await waitForInventoryWindow(server, existingFixture);

  const launchedFixture = await launchControlledWindowFixture(
    t,
    "LiveHttpInventoryFixture",
  );
  let launchedApp;
  const inventoryDeadline = Date.now() + 5_000;
  while (!launchedApp && Date.now() < inventoryDeadline) {
    const launchedResponse = await server.tool("computer.inventory", {
      bundle: launchedFixture.bundleIdentifier,
    });
    assert.equal(launchedResponse.status, 200);
    assert.equal(launchedResponse.body.error, undefined);
    launchedApp =
      launchedResponse.body.result.structuredContent.inventory?.apps?.find(
        (app) => app.processIdentifier === launchedFixture.processIdentifier,
      );
    if (!launchedApp) {
      await new Promise((resolve) => setTimeout(resolve, 50));
    }
  }
  assert.ok(launchedApp);
  assert.equal(launchedApp.bundleIdentifier, launchedFixture.bundleIdentifier);
  assert.ok(launchedApp.processStartedAtMs > 0);
  assert.equal(launchedApp.windows.length, 1);
  const launchedWindow = launchedApp.windows[0];
  const target = decodeTargetRef(launchedWindow.targetRef);
  assert.equal(target.pid, launchedFixture.processIdentifier);
  assert.equal(target.processStartedAtMs, launchedApp.processStartedAtMs);
  assert.equal(target.bundleIdentifier, launchedFixture.bundleIdentifier);
  assert.equal(target.windowId, launchedWindow.windowId);
  assert.deepEqual(target.geometry, launchedWindow.bounds);

  const { response: observeResponse } = await callWithFreshInventoryTarget(
    server,
    launchedFixture,
    "computer.observe",
  );
  assert.equal(observeResponse.status, 200);
  assert.equal(observeResponse.body.error, undefined);
  assert.equal(observeResponse.body.result.structuredContent.ok, true);
  assert.equal(
    observeResponse.body.result.structuredContent.target.application.identifier,
    launchedFixture.bundleIdentifier,
  );
  assert.equal(
    observeResponse.body.result.structuredContent.target.window.id,
    launchedWindow.windowId,
  );

  await launchedFixture.terminate();
  const exitedResponse = await server.tool("computer.inventory", {
    bundle: launchedFixture.bundleIdentifier,
  });
  assert.equal(exitedResponse.status, 200);
  assert.equal(exitedResponse.body.error, undefined);
  assert.equal(
    exitedResponse.body.result.structuredContent.inventory.appCount,
    0,
  );
  const stillExistingResponse = await server.tool("computer.inventory", {
    bundle: existingFixture.bundleIdentifier,
  });
  assert.equal(stillExistingResponse.status, 200);
  assert.equal(stillExistingResponse.body.error, undefined);
  assert.equal(
    stillExistingResponse.body.result.structuredContent.inventory.apps.some(
      (app) => app.processIdentifier === existingFixture.processIdentifier,
    ),
    true,
  );
});

test("WindowServer observation starts from one fresh target without geometry retries", async (t) => {
  const binaryPath = compileNativeHelper(t);
  if (!binaryPath) return;
  const fixture = await launchControlledWindowFixture(t, "GeometryRoundtripFixture");
  const server = await createSwiftHttpMcp(t, binaryPath);
  const app = await waitForInventoryWindow(server, fixture);
  const permissions = await server.tool("computer.inventory", {
    bundle: fixture.bundleIdentifier,
  });
  const inventory = permissions.body.result.structuredContent.inventory;
  assert.equal(inventory.screenRecordingGranted, true);
  if (inventory.accessibilityTrusted !== false) {
    t.skip("AX is trusted: AX=false HTTP regression remains unverified");
    return;
  }
  const window = app.windows[0];
  const descriptor = decodeTargetRef(window.targetRef);
  // Deliberately do not use callWithFreshInventoryTarget: it retries the bug.
  const start = await server.tool("computer.start", {
    targetRef: window.targetRef,
    prepareForeground: false,
  });
  assert.equal(start.body.error, undefined);
  const started = start.body.result.structuredContent;
  assert.ok(started.observation);
  assert.equal(started.target.application.identifier, fixture.bundleIdentifier);
  assert.equal(started.target.window.id, descriptor.windowId);
  assert.equal(typeof started.scopeRef, "string");
  const stop = await server.tool("computer.stop", { scopeRef: started.scopeRef });
  assert.equal(stop.body.error, undefined);
  for (const key of ["x", "y", "width", "height"]) {
    const rejected = await server.tool("computer.start", {
      targetRef: encodeTargetRef({
        ...descriptor,
        geometry: { ...descriptor.geometry, [key]: descriptor.geometry[key] + 1 },
      }),
      prepareForeground: false,
    });
    assert.equal(rejected.body.error?.code, -32602, key);
    assert.equal(rejected.body.error?.message,
      "Computer Use target window geometry changed", key);
  }
  const refreshed = await waitForInventoryWindow(server, fixture);
  const freshStart = await server.tool("computer.start", {
    targetRef: refreshed.windows[0].targetRef,
    prepareForeground: false,
  });
  assert.equal(freshStart.body.error, undefined);
  assert.ok(freshStart.body.result.structuredContent.observation);
  assert.equal(freshStart.body.result.structuredContent.target.application.identifier,
    fixture.bundleIdentifier);
  assert.equal(freshStart.body.result.structuredContent.target.window.id,
    refreshed.windows[0].windowId);
  const freshStop = await server.tool("computer.stop", {
    scopeRef: freshStart.body.result.structuredContent.scopeRef,
  });
  assert.equal(freshStop.body.error, undefined);
  // Public compact observations intentionally omit raw window geometry. Read
  // the actual scope-start return through the existing library fixture, using
  // the same controlled window, rather than adding a production debug route.
  const probe = compileNativeProbe(t);
  assert.ok(probe);
  const finalApp = await waitForInventoryWindow(server, fixture);
  const finalWindow = finalApp.windows[0];
  const raw = spawnSync(probe, ["geometry-scope", finalWindow.targetRef], {
    encoding: "utf8",
  });
  assert.equal(raw.status, 0, raw.stderr);
  const facts = JSON.parse(raw.stdout);
  const observed = facts.observation;
  assert.equal(observed.accessibilityTrusted, false);
  assert.equal(observed.targetApp.processIdentifier, fixture.processIdentifier);
  assert.equal(observed.targetApp.bundleIdentifier, fixture.bundleIdentifier);
  assert.equal(observed.targetApp.windowSelection.source, "window-server");
  for (const summary of [facts.forcedSummary, observed.targetApp]) {
    assert.equal(summary.window.windowId, finalWindow.windowId);
    assert.equal(summary.window.source, "window-server");
    assert.equal(summary.window.minimized, false);
    assert.deepEqual(summary.window.bounds, finalWindow.bounds);
    assert.deepEqual(summary.window.position, {
      x: finalWindow.bounds.x, y: finalWindow.bounds.y,
    });
    assert.deepEqual(summary.window.size, {
      width: finalWindow.bounds.width, height: finalWindow.bounds.height,
    });
  }
  assert.equal(facts.stopped.ok, true);
});

test("direct HTTP Swift MCP owns one isolated in-memory scope", async (t) => {
  const binaryPath = compileNativeHelper(t);
  if (!binaryPath) {
    return;
  }
  const fixture = await launchControlledWindowFixture(
    t,
    "HttpScopeFixture",
  );
  const server = await createSwiftHttpMcp(t, binaryPath);

  const unauthorized = await requestComputerUseHttp({
    port: server.port,
    token: null,
    method: "GET",
    path: "/health",
  });
  assert.equal(unauthorized.status, 401);
  assert.equal(unauthorized.headers["mcp-session-id"], undefined);
  const wrongToken = await requestComputerUseHttp({
    port: server.port,
    token: `${server.token}-wrong`,
    method: "GET",
    path: "/health",
  });
  assert.equal(wrongToken.status, 401);
  assert.equal(wrongToken.headers["mcp-session-id"], undefined);

  const health = await requestComputerUseHttp({
    port: server.port,
    token: server.token,
    method: "GET",
    path: "/health",
  });
  assert.equal(health.status, 200);
  assert.equal(health.headers["mcp-session-id"], undefined);
  assert.deepEqual(health.body, {
    ok: true,
    pid: server.ready.pid,
    instanceId: server.ready.instanceId,
  });
  const wrongPath = await requestComputerUseHttp({
    port: server.port,
    token: server.token,
    method: "GET",
    path: "/mcp",
  });
  assert.equal(wrongPath.status, 400);
  assert.equal(wrongPath.headers["mcp-session-id"], undefined);

  const wrongContentType = await server.send(
    { jsonrpc: "2.0", id: 100, method: "initialize", params: {} },
    { contentType: "text/plain" },
  );
  assert.equal(wrongContentType.status, 400);

  const initialize = await server.call("initialize");
  assert.equal(initialize.status, 200);
  assert.deepEqual(initialize.body.result.serverInfo, {
    name: "morpheus-computer-use",
    version: "0.1.0",
  });
  assert.equal(initialize.body.result.protocolVersion, "2025-06-18");

  const initialized = await server.send({
    jsonrpc: "2.0",
    method: "notifications/initialized",
  });
  assert.equal(initialized.status, 202);
  assert.equal(initialized.rawBody, "");

  const tools = await server.call("tools/list");
  assert.equal(tools.status, 200);
  assert.deepEqual(
    tools.body.result.tools.map((tool) => tool.name),
    [
      "computer.inventory",
      "computer.observe",
      "computer.start",
      "computer.act",
      "computer.stop",
    ],
  );
  const toolsByName = new Map(
    tools.body.result.tools.map((tool) => [tool.name, tool]),
  );
  const inventoryTool = toolsByName.get("computer.inventory");
  const observeTool = toolsByName.get("computer.observe");
  const startTool = toolsByName.get("computer.start");
  const actTool = toolsByName.get("computer.act");
  const stopTool = toolsByName.get("computer.stop");
  assert.deepEqual(inventoryTool.inputSchema.required, []);
  assert.deepEqual(observeTool.inputSchema.required, []);
  assert.match(observeTool.description, /exactly one targetRef or scopeRef/);
  assert.equal(observeTool.inputSchema.properties.maxMatches.maximum, 20);
  assert.deepEqual(startTool.inputSchema.required, ["targetRef"]);
  assert.match(startTool.description, /bounded AX structure/);
  assert.equal(startTool.inputSchema.properties.prepareForeground.type, "boolean");
  assert.deepEqual(actTool.inputSchema.required, ["scopeRef"]);
  assert.match(actTool.description, /post-action AX structure/);
  assert.equal(actTool.inputSchema.properties.targetRef, undefined);
  assert.equal(actTool.inputSchema.properties.actions.maxItems, 16);
  assert.equal(inventoryTool.annotations.readOnlyHint, true);
  assert.equal(observeTool.annotations.readOnlyHint, true);
  assert.equal(actTool.annotations.destructiveHint, true);
  assert.deepEqual(stopTool.inputSchema.required, ["scopeRef"]);

  const deprecatedTool = await server.tool("computer.start_session");
  assert.equal(deprecatedTool.body.error.code, -32601);
  const invalidStop = await server.tool("computer.stop", {
    scopeRef: "invalid",
  });
  assert.equal(invalidStop.body.error.code, -32602);
  assert.match(invalidStop.body.error.message, /scopeRef|256-bit capability/i);
  const unknownScopeRef = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
  for (const argumentsValue of [
    { scopeRef: unknownScopeRef, actions: [] },
    {
      scopeRef: unknownScopeRef,
      actions: Array.from({ length: 17 }, () => ({
        type: "move",
        x: 1,
        y: 1,
      })),
    },
  ]) {
    const invalidAct = await server.tool("computer.act", argumentsValue);
    assert.equal(invalidAct.body.error.code, -32602);
  }

  const initialTarget = await callWithFreshInventoryTarget(
    server,
    fixture,
    "computer.observe",
  );
  const app = initialTarget.app;
  assert.equal(app.windows.length, 1);
  let targetRef = initialTarget.targetRef;
  assert.equal(typeof targetRef, "string");
  let descriptor = decodeTargetRef(targetRef);

  const targetObserve = initialTarget.response;
  assert.equal(targetObserve.status, 200);
  assert.equal(targetObserve.body.error, undefined);
  assert.equal(targetObserve.body.result.structuredContent.ok, true);
  assert.equal(
    targetObserve.body.result.structuredContent.tool,
    "computer.observe",
  );

  for (const [name, argumentsValue] of [
    ["neither", {}],
    [
      "both",
      {
        targetRef,
        scopeRef: "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
      },
    ],
    ["targetRef-non-string", { targetRef: 42 }],
    ["scopeRef-non-string", { scopeRef: 42 }],
  ]) {
    const invalidRoute = await server.tool(
      "computer.observe",
      argumentsValue,
    );
    assert.equal(invalidRoute.status, 200, name);
    assert.equal(invalidRoute.body.error.code, -32602, name);
    assert.match(
      invalidRoute.body.error.message,
      /Exactly one of targetRef or scopeRef is required/,
      name,
    );
  }

  for (const [name, invalidTargetRef, expected] of [
    ["malformed", "cua-target-v1.not-json", /Malformed Computer Use targetRef/],
    [
      "expired",
      encodeTargetRef({ ...descriptor, issuedAtMs: 1, expiresAtMs: 60_001 }),
      /Expired Computer Use targetRef/,
    ],
    [
      "process-replaced",
      encodeTargetRef({
        ...descriptor,
        processStartedAtMs: descriptor.processStartedAtMs + 1,
      }),
      /target process was replaced/,
    ],
  ]) {
    const invalidObserve = await server.tool("computer.observe", {
      targetRef: invalidTargetRef,
    });
    assert.equal(invalidObserve.body.error.code, -32602, name);
    assert.match(invalidObserve.body.error.message, expected, name);
  }

  const oldAct = await server.tool("computer.act", {
    targetRef,
    action: { type: "move", x: 1, y: 1 },
  });
  assert.equal(oldAct.body.error.code, -32602);
  assert.match(oldAct.body.error.message, /requires scopeRef/);

  const started = await callWithFreshInventoryTarget(
    server,
    fixture,
    "computer.start",
    { prepareForeground: false },
  );
  const start = started.response;
  targetRef = started.targetRef;
  descriptor = decodeTargetRef(targetRef);
  assert.equal(start.status, 200);
  assert.equal(start.body.error, undefined);
  assert.equal(start.body.result.structuredContent.state, "ready");
  assert.equal(typeof start.body.result.structuredContent.sequence, "number");
  assert.ok(start.body.result.structuredContent.observation);
  const scopeRef = start.body.result.structuredContent.scopeRef;
  assert.equal(typeof scopeRef, "string");

  const observe = await server.tool("computer.observe", {
    scopeRef,
    query: "Harmless",
    visual: "always",
  });
  assert.equal(observe.status, 200);
  assert.equal(observe.body.error, undefined);
  assert.equal(observe.body.result.structuredContent.scopeRef, scopeRef);
  assert.equal(observe.body.result.structuredContent.state, "ready");
  assert.ok(Array.isArray(observe.body.result.structuredContent.matches));

  const returnedImages = observe.body.result.content.filter((item) => item.type === "image");
  const arbitraryPoint = {
    x: descriptor.geometry.x + 100,
    y: descriptor.geometry.y + 100,
  };
  const coordinateAct = await server.tool("computer.act", {
    scopeRef,
    action: { type: "move", ...arbitraryPoint },
  });
  if (returnedImages.length) {
    assert.equal(coordinateAct.body.error, undefined);
    assert.equal(coordinateAct.body.result.structuredContent.status, "completed");
  } else {
    assert.equal(coordinateAct.body.error.code, -32602);
    assert.match(coordinateAct.body.error.message, /latest returned image or a current AX point/);
  }
  const singleAct = await server.tool("computer.act", {
    scopeRef,
    action: { type: "wait", ms: 0 },
  });
  assert.equal(singleAct.body.error, undefined);
  assert.equal(singleAct.body.result.structuredContent.status, "completed");
  assert.ok(singleAct.body.result.structuredContent.observation);
  assert.ok(
    singleAct.body.result.structuredContent.sequence >
      observe.body.result.structuredContent.sequence,
  );

  // An image cannot authorize a second arbitrary coordinate after the first
  // batch step. Preparation rejects the whole batch before either step runs.
  const imageObserve = await server.tool("computer.observe", { scopeRef, visual: "always" });
  assert.equal(imageObserve.body.error, undefined);
  const rejectedBatch = await server.tool("computer.act", {
    scopeRef,
    actions: [
      {
        type: "move",
        x: descriptor.geometry.x + 120,
        y: descriptor.geometry.y + 120,
      },
      {
        type: "move",
        x: descriptor.geometry.x + 140,
        y: descriptor.geometry.y + 140,
      },
    ],
  });
  assert.equal(rejectedBatch.body.error.code, -32602);
  assert.match(rejectedBatch.body.error.message, /latest returned image or a current AX point/);
  const batchAct = await server.tool("computer.act", {
    scopeRef,
    actions: [{ type: "wait", ms: 0 }, { type: "wait", ms: 0 }],
  });
  assert.equal(batchAct.body.error, undefined);
  assert.equal(batchAct.body.result.structuredContent.status, "completed");
  const batchFacts = batchAct.body.result.structuredContent;
  assert.equal(batchFacts.execution.stepCount, 2);
  assert.ok(batchFacts.steps.length >= 1 && batchFacts.steps.length <= 2);
  if (batchFacts.steps.length < 2) assert.equal(batchFacts.stepsTruncated, true);
  t.diagnostic(JSON.stringify({
    imageCount: returnedImages.length,
    coordinateStatus: coordinateAct.body.result?.structuredContent.status ?? "rejected",
    rejectedBatchCode: rejectedBatch.body.error.code,
    completedBatchStepCount: batchFacts.execution.stepCount,
    returnedBatchStepDetails: batchFacts.steps.length,
  }));
  assert.ok(batchAct.body.result.structuredContent.observation);
  assert.ok(
    batchAct.body.result.structuredContent.sequence >
      singleAct.body.result.structuredContent.sequence,
  );

  const secondStart = await server.tool("computer.start", {
    targetRef,
    prepareForeground: false,
  });
  assert.equal(secondStart.status, 200);
  assert.equal(secondStart.body.error.code, -32010);

  const stop = await server.tool("computer.stop", { scopeRef });
  assert.equal(stop.status, 200);
  assert.equal(stop.body.error, undefined);
  assert.equal(stop.body.result.structuredContent.state, "stopped");
  assert.equal(stop.body.result.structuredContent.terminal, true);

  const repeatedStop = await server.tool("computer.stop", { scopeRef });
  assert.equal(repeatedStop.status, 200);
  assert.equal(repeatedStop.body.error.code, -32602);
  assert.match(repeatedStop.body.error.message, /Unknown or stale/);
});

function decodeTargetRef(targetRef) {
  const prefix = "cua-target-v1.";
  assert.ok(targetRef.startsWith(prefix));
  return JSON.parse(
    Buffer.from(targetRef.slice(prefix.length), "base64url").toString("utf8"),
  );
}

function encodeTargetRef(payload) {
  return `cua-target-v1.${Buffer.from(
    JSON.stringify(payload),
    "utf8",
  ).toString("base64url")}`;
}

test("Swift process identity falls back to kernel start time when launchDate is nil", (t) => {
  const swiftc = findSwiftc();
  if (!swiftc) return t.skip("swiftc is not available");
  const source = fs.readFileSync(nativeSourcePath, "utf8");
  const start = source.indexOf("func mcpKernelProcessStartedAtMs(");
  const end = source.indexOf("\nfunc mcpWindowServerWindows(", start);
  assert.ok(start >= 0 && end > start);
  const body = source.slice(start, end);
  assert.match(body, /PROC_PIDTBSDINFO/);
  assert.match(body, /guard readBytes == expectedBytes else/);
  assert.match(body, /if let launchDate = app\.launchDate/);
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "computer-use-start-identity-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const input = path.join(root, "fixture.swift");
  const output = path.join(root, "fixture");
  fs.writeFileSync(input, `
import Darwin
import Foundation
struct NSRunningApplication {
  var launchDate: Date?
  var processIdentifier: pid_t
}
${body}
let selfPid = getpid()
let nilLaunch = NSRunningApplication(launchDate: nil, processIdentifier: selfPid)
guard let first = mcpProcessStartedAtMs(nilLaunch) else {
  fatalError("kernel start time fallback returned nil for a live pid")
}
guard let second = mcpProcessStartedAtMs(nilLaunch) else {
  fatalError("kernel start time fallback returned nil on repeat call")
}
precondition(first > 0)
precondition(first == second)
let launchDate = Date(timeIntervalSince1970: 1_700_000_000.1234)
let withLaunchDate = NSRunningApplication(launchDate: launchDate, processIdentifier: selfPid)
precondition(mcpProcessStartedAtMs(withLaunchDate) == Int64((1_700_000_000.1234 * 1_000).rounded()))
let bogus = NSRunningApplication(launchDate: nil, processIdentifier: -1)
precondition(mcpProcessStartedAtMs(bogus) == nil)
`);
  const compiled = spawnSync(swiftc, [input, "-o", output], { encoding: "utf8", timeout: 60_000 });
  assert.equal(compiled.status, 0, compiled.stderr);
  const result = spawnSync(output, [], { encoding: "utf8", timeout: 5_000 });
  assert.equal(result.status, 0, result.stderr);
});

test("Swift MCP target descriptors are cross-process, expiring, and freshly revalidated", () => {
  const helperSource = fs.readFileSync(nativeSourcePath, "utf8");
  assert.match(
    helperSource,
    /let mcpTargetCapabilityTtlMs: Int64 = 60_000[\s\S]*let mcpTargetRefPrefix = "cua-target-v1\."/,
  );
  assert.match(
    helperSource,
    /struct McpTargetCapability[\s\S]*processIdentifier: pid_t[\s\S]*processStartedAtMs: Int64[\s\S]*windowId: Int[\s\S]*expiresAtMs: Int64/,
  );
  assert.match(
    helperSource,
    /func mcpInventory[\s\S]*guard let bundleIdentifier = app\.bundleIdentifier,\s*let processStartedAtMs = mcpProcessStartedAtMs\(app\) else \{\s*continue/,
  );
  assert.match(
    helperSource,
    /func mcpDecodeTargetRef[\s\S]*Set\(payload\.keys\) == Set\([\s\S]*subtractingReportingOverflow\(issuedAtMs\)[\s\S]*ttlMs == mcpTargetCapabilityTtlMs/,
  );
  assert.match(
    helperSource,
    /func mcpRequireTargetCapability[\s\S]*mcpProcessStartedAtMs\(app\) == capability\.processStartedAtMs[\s\S]*Computer Use target window geometry changed/,
  );
  assert.match(
    helperSource,
    /func appSummary\([\s\S]*else if !trusted, let explicitWindowId[\s\S]*mcpWindowServerWindows\(pid: app\.processIdentifier\)[\s\S]*"source": "window-server"/,
  );
  assert.match(
    helperSource,
    /let targetPid = number\(object\["targetPid"\]\)[\s\S]*candidate\.processIdentifier != targetPid[\s\S]*request\["targetPid"\] = Int\(targetPid\)/,
  );
  assert.match(
    helperSource,
    /func mcpValidateBindingGuard[\s\S]*processStartedAtMs[\s\S]*mcpBindingIdentityMatches[\s\S]*mcpJsonObjectsEqual/,
  );
  assert.match(
    helperSource,
    /let maxMcpBatchActions = 16[\s\S]*actions exceeds the maximum batch size/,
  );
  assert.match(
    helperSource,
    /state\.coordinator\.withTransaction[\s\S]*summary[\s\S]*requestedCount[\s\S]*completedCount[\s\S]*failedIndex[\s\S]*stopReason/,
  );
  assert.match(
    helperSource,
    /defer \{ mcpDestroyOverlay\(session\) \}[\s\S]*restoreSourceAfterBoundAction[\s\S]*"atomic": false[\s\S]*"externalSideEffectsRolledBack": false/,
  );
  assert.match(
    helperSource,
    /elementIndex is not supported; use a stable query selector or coordinates/,
  );
  assert.doesNotMatch(helperSource, /observationId|observationRef|storeObservation|takeObservation/);
  assert.match(
    helperSource,
    /nativeAction\["targetPid"\] = targetPid[\s\S]*nativeAction\["dispatchGuard"\] = dispatchGuard/,
  );
  assert.doesNotMatch(helperSource, /computer\.perform|completedSteps|eval\(/i);
  assert.match(
    helperSource,
    /func activateExactWindowForBoundAction\([\s\S]*requestOpenBundleActivation\([\s\S]*let request: \[String: Any\] = \["open": openRequest\][\s\S]*func proveExactTarget\(untilElapsedMs deadlineMs: Int\)[\s\S]*targetProof\.ok && visibility\.ok &&[\s\S]*activationProofSampleIsInBounds\([\s\S]*singleActivationProofDeadlineMs\([\s\S]*proveExactTarget\(untilElapsedMs: proofDeadlineMs\)/,
  );
  const activationSource = helperSource.slice(
    helperSource.indexOf("func activateExactWindowForBoundAction("),
    helperSource.indexOf("func resolveForegroundSourceWindow("),
  );
  assert.doesNotMatch(
    activationSource,
    /requestApplicationActivation|requestSystemEventsActivation|activationCanTryNextBackend/,
  );
});

test("Swift scope acquisition is side-effect free and act owns foreground fallback", () => {
  const helperSource = fs.readFileSync(nativeSourcePath, "utf8");
  const startSource = helperSource.slice(
    helperSource.indexOf("private func start(_ arguments:"),
    helperSource.indexOf("private func observe(_ arguments:"),
  );
  assert.match(startSource, /session\.status = "ready"/);
  assert.match(startSource, /mcpPublishOverlay\([\s\S]*active = scope/);
  assert.doesNotMatch(startSource, /Process\(\)|\/usr\/bin\/open|activate\(/);
  const actStart = helperSource.indexOf("private func act(_ arguments:");
  const actSource = helperSource.slice(
    actStart,
    helperSource.indexOf("private func stop(_ arguments:", actStart),
  );
  assert.match(actSource, /allowForegroundActivation: true/);
  assert.match(actSource, /restoreForegroundAtEnd: false/);
  assert.match(
    helperSource,
    /func mcpActionNeedsForegroundFallback\([\s\S]*\["type", "typeText", "key", "pressKey", "hotkey", "paste"\][\s\S]*actionType == "click"[\s\S]*hitTestExactWindowTarget\([\s\S]*case \.noActionableContent, \.trustedOverlayCover:[\s\S]*return true[\s\S]*case \.actionable, \.rejected:[\s\S]*return false/,
  );
  assert.match(
    helperSource,
    /func runBoundedOpenActivationProcess\([\s\S]*if timedOut \{[\s\S]*terminateDeadline = Date\(\)\.addingTimeInterval\(0\.1\)[\s\S]*SIGKILL[\s\S]*killDeadline = Date\(\)\.addingTimeInterval\(0\.5\)[\s\S]*guard exited else[\s\S]*fileHandleForReading\.close\(\)[\s\S]*waitUntilExit\(\)[\s\S]*readDataToEndOfFile\(\)/,
  );
  assert.match(
    helperSource,
    /func requestOpenBundleActivation\([\s\S]*candidate\.activationPolicy == \.regular[\s\S]*activationCandidateIsUnique\([\s\S]*mcpProcessStartedAtMs\(app\) == processStartedAtMs[\s\S]*explicitWindowId: windowId[\s\S]*coordinateRectsMatch\(geometry, expectedGeometry, tolerance: 0\)[\s\S]*app\.bundleURL\?\.path[\s\S]*executablePath: "\/usr\/bin\/open"[\s\S]*arguments: \[bundlePath\]/,
  );
  assert.doesNotMatch(helperSource, /func requestNativeBundleActivation\(/);
  const runActionSource = helperSource.slice(
    helperSource.indexOf("func mcpRunAction("),
    helperSource.indexOf("func scopeActionRequiresForeground("),
  );
  assert.ok(
    runActionSource.indexOf('observeMcpSession(session, reason: "pre-action", captureVisual: false)') <
      runActionSource.indexOf("mcpValidateBindingGuard(bindingGuard, session: session)"),
  );
  assert.ok(
    runActionSource.indexOf("mcpValidateBindingGuard(bindingGuard, session: session)") <
      runActionSource.indexOf("mcpActionNeedsForegroundFallback("),
  );
});

test("Swift native Computer Use helper ranks windows and bounds MCP images", (t) => {
  const binaryPath = compileNativeProbe(t);
  if (!binaryPath) {
    return;
  }
  const result = spawnSync(binaryPath, [], { encoding: "utf8" });
  assert.equal(result.status, 0, result.stderr);
  const output = JSON.parse(result.stdout);

  assert.deepEqual(output.publicWire.tools, output.publicDefinitions);
  const definitions = new Map(output.publicDefinitions.map((tool) => [tool.name, tool]));
  for (const name of ["computer.start", "computer.observe", "computer.act"]) {
    assert.deepEqual(definitions.get(name).inputSchema.properties.visual.enum, ["auto", "always"]);
  }
  assert.equal(definitions.size, 5);
  const act = definitions.get("computer.act");
  const schema = act.inputSchema.properties.action;
  assert.deepEqual(schema, act.inputSchema.properties.actions.items);
  assert.deepEqual(act.inputSchema.required, ["scopeRef"]);
  assert.equal(act.inputSchema.properties.actions.maxItems, 16);
  assert.match(act.description, /exactly one of action or actions/);
  assert.match(act.description, /OS dispatch only, not app consumption/);
  assert.match(schema.description, /inventory window's bounds/);
  assert.match(schema.description, /screen \(300,350\)/);
  assert.equal(100 + 400 * 800 / 1600, 300);
  assert.equal(200 + 300 * 600 / 1200, 350);
  const expectedTypes = [
    "move", "click", "doubleClick", "rightClick", "scroll", "drag", "findText",
    "clickText", "pressText", "setText", "selectText", "confirmText",
    "type", "typeText", "paste", "key", "pressKey", "hotkey", "wait",
  ].sort();
  assert.deepEqual([...new Set(schema.anyOf.flatMap((branch) => branch.properties.type.enum))].sort(), expectedTypes);
  assert.equal(output.schemaExamples.length, 31);
  for (const example of output.schemaExamples) {
    assert.ok(matchesActionSchema(schema, example), JSON.stringify(example));
  }
  for (const invalid of [
    { type: "click", x: 1 }, { type: "key" }, { type: "setText", text: "x" },
    { type: "wait", elementIndex: 1 }, { type: "unknown" },
  ]) assert.equal(matchesActionSchema(schema, invalid), false, JSON.stringify(invalid));
  assert.deepEqual(output.actionEnvelopeChecks, {
    neither: false, both: false, empty: false, sixteen: true, seventeen: false,
    elementIndex: false, compoundKeyHasMapping: false, singleKeyHasMapping: true,
  });
  const supportedKeywords = new Set([
    "type", "description", "properties", "required", "additionalProperties",
    "anyOf", "enum", "items", "minimum", "maximum", "minItems", "maxItems",
  ]);
  function checkKeywords(node) {
    for (const key of Object.keys(node)) assert.ok(supportedKeywords.has(key), key);
    for (const child of Object.values(node.properties || {})) checkKeywords(child);
    for (const child of node.anyOf || []) checkKeywords(child);
    if (node.items) checkKeywords(node.items);
  }
  for (const tool of output.publicDefinitions) checkKeywords(tool.inputSchema);
  assert.match(definitions.get("computer.start").description, /without activating or raising/);
  assert.match(definitions.get("computer.observe").description, /not automatically/);

  assert.equal(output.visualRows.length, 30);
  for (const row of output.visualRows) {
    const label = `${row.trusted}/${row.tool}/${row.captureStatus}`;
    const images = row.result.content.filter((item) => item.type === "image");
    const structured = row.result.structuredContent;
    assert.equal(structured.sequence, 17, label);
    assert.equal(structured.scopeRef, "fixture-scope", label);
    const shouldCapture = !["denied", "stale"].includes(row.captureStatus);
    assert.deepEqual(row.captures, shouldCapture ? [{ windowId: 123 }] : [], label);
    assert.equal(images.length, row.captureStatus === "success" ? 1 : 0, label);
    assert.ok(!JSON.stringify(structured).includes("dataUrl"), label);
    assert.ok(!JSON.stringify(structured).includes("AAEC"), label);
    const observation = structured.observation;
    if (row.captureStatus === "success") {
      assert.equal(images[0].data, "AAEC", label);
      assert.equal(images[0]._meta["computerUse/source"], "target-window", label);
      assert.equal(observation.screenshot.imageContentIncluded, true, label);
      assert.equal(observation.screenshot.source, "target-window", label);
    } else if (row.captureStatus === "oversized") {
      assert.equal(
        observation.screenshot.omission.code,
        "screenshot-too-large",
        label,
      );
    } else {
      assert.equal(
        observation.screenshotError.code,
        {
          denied: "screen-recording-permission-required",
          stale: "exact-target-window-unavailable",
          failed: "exact-target-window-capture-failed",
        }[row.captureStatus],
        label,
      );
    }
    if (row.tool === "computer.act" && row.captureStatus === "success") {
      assert.equal(row.postVisual.status, "captured", label);
      assert.equal(row.postVisual.source, "existing-post-action-observation", label);
      assert.equal(images[0]._meta["computerUse/capturePhase"], "post-action", label);
    } else if (row.tool === "computer.act") {
      assert.equal(row.postVisual.status, "omitted", label);
      assert.equal(row.postVisual.executed, true, label);
      assert.equal(
        row.postVisual.omission.code,
        {
          denied: "screen-recording-permission-required",
          stale: "exact-target-window-unavailable",
          failed: "exact-target-window-capture-failed",
          oversized: "screenshot-too-large",
        }[row.captureStatus],
        label,
      );
    }
  }
  const expectedAudit = [
    [true, 1], [false, 0], [false, 0], [true, 1], [undefined, 0],
    [true, 1], [true, 1], [undefined, 0], [true, 16],
  ];
  assert.equal(output.auditRows.length, expectedAudit.length);
  output.auditRows.forEach((row, index) => {
    assert.equal(row.execution.executed, expectedAudit[index][0], `audit ${index}`);
    assert.equal(row.execution.confirmedDispatchedCount, expectedAudit[index][1], `audit ${index}`);
  });
  assert.equal(output.auditRows[3].steps[0].execution.dispatchState, "partial");
  assert.equal(output.auditRows[3].steps[0].execution.reconciliationRequired, true);
  assert.equal(output.auditRows[5].execution.dispatch, "mixed");
  assert.equal(output.auditRows[8].execution.stepCount, 16);
  assert.equal(output.auditRows[8].execution.dispatchState, "partial");
  assert.equal(output.auditRows[8].execution.reconciliationRequired, true);
  output.diagnosticRows.forEach((row) => {
    assert.ok(Buffer.byteLength(JSON.stringify(row)) <= 1200);
  });
  assert.equal(output.diagnosticRows[0].failedStep.dispatchAttempted, false);
  assert.equal(output.diagnosticRows[0].failedStep.dispatched, false);
  assert.equal(output.diagnosticRows[0].failedStep.index, 1);
  assert.equal(output.diagnosticRows[0].failedStep.action, "key");
  assert.equal(output.diagnosticRows[1].failedStep.activation.code, "activation-target-replaced");
  const activationFailure = output.diagnosticRows[2];
  assert.equal(activationFailure.failedStep.activation.code, "activation-reconciliation-required");
  assert.equal(activationFailure.failedStep.dispatched, false);
  assert.equal(activationFailure.failedStep.activation.reconciliationRequired, true);
  assert.equal(activationFailure.failedStep.activation.recipient.verified, false);
  assert.equal(activationFailure.failedStep.activation.visibility.verified, false);
  assert.equal(activationFailure.failedStep.detailsOmitted, true);
  assert.equal(output.diagnosticRows[3].failedStep, undefined);
  assert.equal(output.diagnosticRows[3].execution.executed, undefined);
  assert.equal(output.diagnosticRows[4].failedStep.dispatched, true);
  assert.equal(output.diagnosticRows[4].execution.executed, true);
  assert.equal(output.diagnosticRows[4].execution.dispatchState, "partial");
  assert.equal(output.diagnosticRows[4].failedStep.dispatchState, "partial");
  assert.equal(output.diagnosticRows[4].failedStep.index, 1);
  assert.equal(output.diagnosticRows[4].failedStep.action, "key");
  assert.equal(output.diagnosticRows[4].failedStep.dispatchAttempted, undefined);
  assert.equal(output.diagnosticRows[5].failedStep.dispatched, false);
  assert.equal(output.diagnosticRows[5].failedStep.dispatchAttempted, undefined);
  assert.equal(output.failedPostObservation, false);
  assert.deepEqual(output.axFirstRows.map((row) => row.captures), [0, 1, 1, 1, 0, 0]);
  assert.deepEqual(output.axFirstRows.map((row) => row.result.content.filter((item) => item.type === "image").length), [0, 1, 1, 1, 0, 0]);
  const axOnly = output.axFirstRows[0].result.structuredContent.observation;
  assert.equal(axOnly.controls[0].role, "AXLink");
  assert.equal(axOnly.controls[0].depth, 12);
  assert.equal(axOnly.controls[0].componentRef.length, 600);
  assert.equal(axOnly.visual.reason, "semantic-accessibility-available");
  assert.equal(output.axFirstRows[4].result.structuredContent.observation.coverage.partial, true);
  assert.equal(output.changingCaptures, 2);
  const budgetAX = output.axBudgetResult.structuredContent;
  assert.ok(Buffer.byteLength(JSON.stringify(output.axBudgetResult)) <= 24_000);
  assert.equal(budgetAX.observation.controlsTruncated, true);
  assert.ok(budgetAX.observation.controls.length > 0);
  assert.equal(budgetAX.execution.executed, true);
  assert.equal(output.deepQuery.matchStatus, "unique");
  assert.equal(output.deepQuery.matches[0].depth, 12);
  assert.deepEqual(output.pointChecks, [true, true, true]);
  assert.equal(output.guardMatchCount, 21);
  assert.equal(output.distantDuplicateRejected, true);
  assert.deepEqual(output.partialUniquenessChecks, [true, true, true]);
  assert.deepEqual(output.publicationBudgetChecks, [true, true, true, true]);
  assert.equal(output.queryBudgetResult.structuredContent.ok, true);
  assert.equal(output.queryBudgetResult.structuredContent.matchesTruncated, true);
  assert.ok(Buffer.byteLength(JSON.stringify(output.queryBudgetResult)) <= 24_000);
  assert.deepEqual(output.queryCoverageRows.map((row) => row.matchStatus), Array(5).fill("incomplete"));
  assert.deepEqual(output.queryCoverageRows.map((row) => row.limitations[0].code), [
    "accessibility-depth-truncated", "accessibility-children-truncated",
    "accessibility-elements-truncated",
    "accessibility-traversal-truncated", "accessibility-children-read-error",
  ]);
  assert.equal(
    output.stalePostResult.content.filter((item) => item.type === "image").length,
    0,
  );
  assert.equal(output.stalePostResult.structuredContent.execution.executed, true);
  assert.equal(output.stalePostResult.structuredContent.sequence, 17);
  assert.deepEqual(
    output.stalePostResult.structuredContent.observation.screenshotError,
    {
      code: "current-observation-unavailable",
      lastSuccessfulSequence: 17,
      failedSequence: 18,
    },
  );
  assert.ok(!JSON.stringify(output.stalePostResult).includes("AAEC"));
  assert.equal(output.budgetRows.length, 8);
  for (const row of output.budgetRows) {
    assert.ok(Buffer.byteLength(JSON.stringify(row.result)) <= 1200);
    assert.equal(row.result.sequence, 17);
    if (row.opaqueBytes === 2400) {
      assert.equal(
        row.rawBudget.error.code,
        "component-capability-exceeds-compact-budget",
        "fixture must reach the terminal safety budget branch",
      );
    }
    assert.equal(row.result.execution.executed, row.unknown ? undefined : true);
    assert.equal(row.result.execution.dispatch, row.unknown ? "unknown" : "verified-foreground-fallback");
    if (!row.unknown) {
      assert.equal(row.result.execution.dispatchState, "partial");
      assert.equal(row.result.execution.reconciliationRequired, true);
    }
    if (row.oversized) {
      assert.equal(row.result.observation.screenshot.omission.code, "screenshot-too-large");
    } else {
      assert.deepEqual(row.result.observation.screenshotError, {
        code: "current-observation-unavailable",
        lastSuccessfulSequence: 17, failedSequence: 18,
      });
    }
  }
  assert.equal(output.serializedBoundRows.length, 4);
  for (const row of output.serializedBoundRows) {
    assert.ok(row.serializedBytes <= 1200, `serialized bytes ${row.serializedBytes}`);
    assert.equal(row.result.scopeRef, "A".repeat(128));
    assert.equal(row.result.sequence, 18);
    assert.equal(row.result.execution.executed, true);
    assert.equal(row.result.execution.dispatchState, "partial");
    assert.equal(row.result.execution.reconciliationRequired, true);
    assert.equal(row.result.actAllowed, false);
    if (row.code.length <= 80 && /^[a-z-]+$/.test(row.code)) {
      assert.equal(row.result.observation.screenshotError.code, row.code);
      assert.equal(row.result.observation.screenshotError.failedSequence, 18);
    } else {
      assert.equal(row.result.error.code, "invalid-observation-machine-fact");
    }
  }
  assert.equal(output.numericFactRows.length, 7);
  for (const row of output.numericFactRows) {
    assert.ok(row.serializedBytes <= 1200, row.label);
    assert.equal(row.result.execution.executed, true, row.label);
    assert.equal(row.result.execution.dispatchState, "partial", row.label);
    assert.equal(row.result.execution.reconciliationRequired, true, row.label);
    if (row.label === "zero") {
      assert.equal(row.result.sequence, 0);
      assert.equal(row.result.execution.confirmedDispatchedCount, 0);
      assert.equal(row.result.execution.stepCount, 0);
      assert.equal(row.result.observation.screenshot.byteSize, 0);
      assert.equal(row.result.observation.screenshotError.failedSequence, 0);
    } else {
      assert.equal(row.result.error.code, "invalid-observation-machine-fact", row.label);
      assert.equal(row.result.sequence, undefined, row.label);
      assert.equal(row.result.execution.confirmedDispatchedCount, undefined, row.label);
      assert.equal(row.result.execution.stepCount, undefined, row.label);
      assert.equal(row.result.observation.screenshot.byteSize, undefined, row.label);
      assert.equal(row.result.observation.screenshotError.failedSequence, undefined, row.label);
    }
  }
  assert.equal(output.emptyScopeResult.error.code, "invalid-observation-machine-fact");
  assert.equal(output.emptyScopeResult.scopeRef, undefined);

  assert.equal(output.rankedIndex, 0);
  assert.equal(output.explicitIndex, 1);
  assert.equal(output.missing, true);
  assert.equal(output.staleSourceProcessMatches, false);
  assert.equal(output.staleSourceRestoration.status, "skipped");
  assert.equal(
    output.staleSourceRestoration.reason,
    "source-process-identity-stale",
  );
  assert.deepEqual(output.activationEligibility, {
    multiple: false,
    replaced: false,
    unique: true,
  });
  assert.deepEqual(output.foregroundResolutions, {
    axSourceWorkspaceTarget: {
      disagreement: true,
      resolution: "target",
    },
    axTargetWorkspaceSource: {
      disagreement: true,
      resolution: "target",
    },
    bothTarget: {
      disagreement: false,
      resolution: "target",
    },
    bothThirdParty: {
      disagreement: false,
      resolution: "unexpected",
    },
    bothSource: {
      disagreement: false,
      resolution: "source",
    },
    bothUnknown: {
      disagreement: false,
      resolution: "unknown",
    },
    differentThirdParties: {
      disagreement: true,
      resolution: "transition",
    },
    nilSourceSingleThird: {
      disagreement: false,
      resolution: "unexpected",
    },
    axThirdWorkspaceTarget: {
      disagreement: true,
      resolution: "target",
    },
    sourceThirdTransition: {
      disagreement: true,
      resolution: "transition",
    },
  });
  assert.deepEqual(output.transitionThenConverged, ["target", "target"]);
  assert.deepEqual(output.exactRecipientChecks, {
    exact: true,
    windowMismatch: false,
  });
  assert.deepEqual(output.activationTimingChecks, {
    coldDeadlineMs: 1900,
    targetAfterCapRejected: false,
    targetAt1899Accepted: true,
    targetAt1500Accepted: true,
    targetAtDeadlineRejected: false,
  });
  assert.deepEqual(output.activationFailureDispositions, {
    neverForeground: "retry-safe",
    targetEverButProofFailed: "reconciliation",
    targetReplaced: "target-replaced",
    thirdParty: "reconciliation",
  });
  assert.equal(output.fakePermission.status, "permission-denied");
  assert.equal(output.fakePermission.permissionClassification, "denied");
  assert.equal(output.fakeTimeout.status, "timeout");
  assert.equal(output.fakeTimeout.exited, true);
  assert.ok(
    output.fakeTimeoutElapsedMs < 1_000,
    `fake timeout runner exceeded its bound: ${output.fakeTimeoutElapsedMs}ms`,
  );
  assert.equal(output.missingCrop, true);
  assert.deepEqual(output.coordinateHitIdentityClassifications, {
    samePidExactOverlay: "trusted-overlay",
    foreignExactOverlay: "trusted-overlay",
    trustedPidWrongWindow: "rejected",
    foreignOverlay: "rejected",
    missingOverlayIdentity: "rejected",
  });
  assert.deepEqual(output.coordinateWindowBoundaryClassifications, {
    exactTargetWindow: true,
    wrongWindow: false,
    missingWindow: false,
    crossPid: false,
    nonWindow: false,
  });
  assert.deepEqual(output.keyboardVisibilityClassifications, {
    unobscured: true,
    unsampledStripBlocked: false,
    trustedOverlayIgnored: true,
    transparentCoverIgnored: true,
    tinyPositiveAlphaBlocked: false,
    systemCursorSurfaceIgnored: true,
    appCursorLookalikeBlocked: false,
    windowServerCursorWrongLayerBlocked: false,
    windowServerNonCursorSurfaceBlocked: false,
    oversizedCursorSurfaceBlocked: false,
    targetMissing: false,
    crossDisplayRejected: false,
    upperDisplayAccepted: true,
    lowerDisplayAccepted: true,
    verticalSpanRejected: false,
  });
  assert.deepEqual(output.coordinateVisibilityClassifications, {
    dockOutsideActionRegionAllowed: true,
    dockCoveringActionRegionBlocked: true,
    otherAppCoveringActionRegionBlocked: true,
    transparentActionRegionCoverIgnored: true,
    targetMissingBlocked: true,
    proofKind: "coordinate-action-region",
    nonOverlappingSurfaceCount: 1,
    dockBlockerOwner: "Dock",
    dockBlockerBounds: {
      x: 99,
      y: 39,
      width: 4,
      height: 4,
    },
    edgeActionRegion: {
      x: 10,
      y: 20,
      width: 1,
      height: 1,
    },
  });
  assert.deepEqual(output.pointVisibilityClassifications, {
    strictSystemCursorAllowed: true,
    cursorLookalikeBlocked: true,
    dockBlocked: true,
    launchpadBlocked: true,
    menuBlocked: true,
    otherAppBlocked: true,
    regionAndPointAgree: true,
    ignoredSystemCursorSurfaceCount: 1,
  });
  assert.deepEqual(output.trustedOverlayIdentifiers, {
    samePidSameBounds: 9002,
    wrongWindowRejected: true,
    wrongPidRejected: true,
    titleMismatchRejected: true,
    boundsMismatchRejected: true,
    missingIdentityRejected: true,
    indistinguishableWindowRejected: true,
  });
  assert.deepEqual(output.trustedOverlayStatuses, {
    matched: "matched",
    wrongWindow: "trusted-window-missing",
    wrongPid: "trusted-pid-mismatch",
    titleMismatch: "title-mismatch",
    boundsMismatch: "geometry-mismatch",
    missingIdentity: "trusted-identity-missing",
    indistinguishable: "indistinguishable-window",
  });
  assert.deepEqual(output.coordinateDiagnosticVisibility, {
    compactOmitsDebug: true,
    compactOmitsCoordinateDiagnostic: true,
    fullReason: "parent-exhausted",
    fullOverlayStatus: "indistinguishable-window",
  });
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
    output.withoutImages.structuredContent.observation.screenshot.dataUrl,
    undefined,
  );
  assert.equal(output.withoutImages.structuredContent.state, undefined);
  assert.equal(output.withoutImages.structuredContent.trace, undefined);
  assert.equal(output.withoutImages.structuredContent.audit, undefined);
  assert.deepEqual(output.contractSamples.act.result.visualProof, {
    logicalMovement: "completed",
    overlayPublication: "window-bound",
    nativeDispatch: "completed",
  });
  assert.equal(
    output.withoutImages.structuredContent.target.window.category,
    "standard",
  );
  assert.equal(
    output.withoutImages.structuredContent.target.window.bounds,
    undefined,
  );
  assert.deepEqual(output.withoutImages.structuredContent.permissions, {
    accessibilityTrusted: true,
    screenRecording: "granted",
  });
  assert.deepEqual(output.withoutImages.structuredContent.observation.recipient, {
    verified: true,
    source: "workspace-frontmost-direct-focused-window",
  });
  assert.equal(
    output.withoutImages.structuredContent.observation.target,
    undefined,
  );
  assert.equal(
    output.withoutImages.structuredContent.observation.foregroundApplication,
    undefined,
  );
  assert.equal(output.withImages.content[1].type, "image");
  assert.equal(output.withImages.content[1].data, "AA==");
  assert.equal(
    output.withImages.structuredContent.observation.screenshot.dataUrl,
    undefined,
  );
  assert.ok(output.withDiagnostics.structuredContent.debug.fullResult.state);
  assert.ok(output.compactBytes < output.diagnosticBytes / 2);
  assert.deepEqual(Object.keys(output.contractSamples.inventory).sort(), [
    "inventory",
    "ok",
    "permissions",
    "protocol",
    "status",
    "tool",
  ]);
  assert.deepEqual(output.contractSamples.inventory.inventory, {
    appCount: 0,
    returnedWindowCount: 0,
    windowCount: 0,
    targetCapabilityTtlMs: 60000,
    truncated: false,
  });
  assert.equal(output.contractSamples.observe.matches.length, 1);
  assert.equal(output.contractSamples.scopeSuccess.regular.ok, true);
  assert.equal(output.contractSamples.scopeSuccess.essential.ok, true);
  assert.equal(output.contractSamples.scopeSuccess.minimal.ok, true);
  assert.equal(
    output.contractSamples.scopeSuccess.regular.permissions,
    undefined,
  );
  assert.equal(
    output.contractSamples.scopeSuccess.essential.permissions,
    undefined,
  );
  assert.equal(
    output.contractSamples.scopeSuccess.minimal.permissions,
    undefined,
  );
  assert.ok(output.contractSamples.scopeSuccess.regular.observation);
  assert.ok(output.contractSamples.act.observation);
  assert.equal(output.contractSamples.act.permissions, undefined);
  assert.equal(output.contractSamples.act.execution.mode, undefined);
  assert.equal(output.contractSamples.act.execution.dispatch, "unsupported");
  assert.equal(output.contractSamples.act.execution.executed, false);
  assert.equal(output.contractSamples.act.result.control.category, "text-input");
  assert.deepEqual(output.contractSamples.act.result.control.bounds, { x: 20, y: 90, width: 240, height: 30 });
  assert.equal(output.contractSamples.act.result.control.role, "AXTextField");
  assert.equal(
    output.contractSamples.failure.policy.kind,
    "target-bound-action-unsupported",
  );
  assert.equal(output.contractSamples.failure.execution.dispatch, "none");
  assert.equal(output.contractSamples.failure.execution.executed, false);
  assert.equal(output.contractSamples.failure.result.dispatched, false);
  assert.equal(output.contractSamples.failure.recipient, undefined);
  const activation =
    output.contractSamples.activationFailure.activation;
  assert.equal(output.serializedActivationFailureIsJson, true);
  assert.equal(activation.targetEverOwnedForeground, true);
  assert.deepEqual(activation.foreground, {
    disagreement: true,
    resolution: "target",
    systemFocusedPid: 7,
    workspaceFrontmostPid: 4242,
  });
  assert.deepEqual(Object.keys(activation.stages), ["open"]);
  assert.equal(activation.stages.open.status, "permission-denied");
  assert.equal(
    activation.stages.open.code,
    "activation-open-permission-denied",
  );
  assert.equal(activation.stages.open.permissionClassification, "denied");
  assert.equal(activation.stages.open.requestStartMs, 0);
  assert.equal(activation.stages.open.requestEndMs, 820);
  assert.deepEqual(activation.timing, {
    completedMs: 1820,
    firstTargetObservedMs: 1640,
    proofWindowMs: 1000,
    requestTimeoutMs: 1000,
    totalCapMs: 2200,
  });
  assert.deepEqual(
    output.activationEssential.activation,
    activation,
  );
  assert.deepEqual(output.activationSafety, activation);
  assert.ok(output.activationBudgetCompactBytes <= 1200);
  assert.deepEqual(
    output.activationBudgetCompact.activation,
    activation,
  );
  assert.equal(
    output.activationBudgetCompact.binding.application.processIdentifier,
    4242,
  );
  assert.equal(output.activationBudgetCompact.binding.window.id, 416674);
  for (const [name, bytes] of Object.entries(output.contractBytes)) {
    assert.ok(
      bytes <= 1200,
      `${name} default result must stay within the 1200-byte production budget`,
    );
    assert.doesNotMatch(
      JSON.stringify(output.contractSamples[name]),
      /:null/,
      `${name} default result must omit null fields`,
    );
  }
  assert.ok(output.longCompactBytes <= 1200);
  assert.doesNotMatch(JSON.stringify(output.longCompact), /:null/);
  assert.ok(output.forcedFallbackBytes <= 1200);
  assert.equal(
    output.forcedFallback.policy.kind,
    "target-bound-action-unsupported",
  );
  assert.ok(output.forcedFallback.policy.reason);
  assert.ok(output.forcedFallback.error);
  assert.deepEqual(output.forcedFallback.permissions, {
    accessibilityTrusted: false,
    screenRecording: "denied",
  });
  assert.match(
    output.forcedFallback.target.application.identifier,
    /^target\.app\./,
  );
  assert.equal(output.forcedFallback.target.window.id, 123);
  assert.equal(
    output.forcedFallback.result.limitation.code,
    "target-bound-action-unsupported",
  );
  assert.equal(output.forcedFallback.execution.executed, false);
  assert.ok(output.appInterfaceCompactBytes <= 1200);
  assert.equal(
    output.appInterfaceCompact.binding.token,
    output.exactBindingToken,
  );
  assert.equal(output.appInterfaceCompact.observationRef, undefined);
  const blockedExpectations = {
    backgroundAxWindowOnly: {
      policy: "target-bound-action-unsupported",
      limitation: "background-exact-window-routing-unsupported",
    },
    permissionDenied: {
      policy: "needs-permission",
      limitation: "accessibility-permission-required",
    },
    confirmationBlocked: {
      policy: "needs-confirmation",
      limitation: "confirmation-required",
    },
    unsupported: {
      policy: "target-bound-action-unsupported",
      limitation: "target-bound-action-unsupported",
    },
  };
  for (const [name, expected] of Object.entries(blockedExpectations)) {
    const compact = output.appInterfaceBlockedCompacts[name];
    assert.ok(
      Buffer.byteLength(JSON.stringify(compact), "utf8") <= 1200,
      name,
    );
    assert.equal(compact.status, "blocked", name);
    assert.deepEqual(compact.action, { type: "click" }, name);
    assert.equal(compact.binding.token, output.exactBindingToken, name);
    assert.equal(compact.binding.application.processIdentifier, 4242, name);
    assert.equal(compact.binding.application.identifier, "com.openai.codex", name);
    assert.equal(compact.binding.window.id, 416674, name);
    assert.equal(compact.execution.executed, false, name);
    assert.ok(compact.safetyEvidence.recipient, name);
    assert.equal(
      compact.safetyEvidence.execution.consumptionAcknowledged,
      false,
      name,
    );
    assert.equal(compact.policy.kind, expected.policy, name);
    assert.equal(compact.policy.allowed, false, name);
    assert.ok(compact.policy.reason, name);
    assert.equal(compact.result.limitation.code, expected.limitation, name);
    assert.ok(compact.result.limitation.message, name);
  }
  assert.equal(
    output.appInterfaceBlockedCompacts.confirmationBlocked.policy
      .requiresConfirmation,
    true,
  );
  assert.equal(
    output.appInterfaceBlockedCompacts.confirmationBlocked.policy
      .confirmationSatisfied,
    false,
  );
  assert.ok(output.impossibleAppInterfaceCompactBytes <= 1200);
  assert.equal(output.impossibleAppInterfaceCompact.status, "failed");
  assert.equal(
    output.impossibleAppInterfaceCompact.error.code,
    "app-interface-identity-exceeds-compact-budget",
  );
  assert.deepEqual(output.screenshotOptionSequence, [true, false, false]);
  assert.equal(output.uniquePressableMatch.matchStatus, "unique");
  assert.equal(output.uniquePressableMatch.matches.length, 1);
  assert.equal(output.uniquePressableMatch.matches[0].pressable, true);
  assert.equal(output.ambiguousPressableMatch.matchStatus, "multiple");
  assert.equal(output.normalizedText, "search field");
  assert.equal(output.writableSelector.version, "ax-candidate-selector-v1");
  assert.equal(output.writableSelector.role, "AXComboBox");
  assert.equal(
    output.writableSelector.description,
    "use google search, or enter address",
  );
  assert.equal(output.validWritableSelector, true);
  assert.equal(output.missingSelectorFieldsValid, false);
  assert.equal(output.unknownSelectorVersionValid, false);
  assert.equal(output.selectorMatches, true);
  assert.equal(output.changedUnmatchedFieldSelectorMatches, true);
  assert.equal(output.singleFieldSelector.title, "search");
  assert.equal(output.singleFieldSelector.value, undefined);
  assert.equal(output.singleFieldSelector.description, undefined);
  assert.equal(output.changedDynamicFieldSelectorMatches, true);
  assert.equal(output.crossFieldSelectorValid, false);
  assert.equal(output.movedSelectorMatches, false);
  assert.equal(output.uniqueWritableMatch.ok, true);
  assert.equal(output.uniqueWritableMatch.matchStatus, "unique");
  assert.equal(output.uniqueWritableMatch.matches[0].role, "AXComboBox");
  assert.equal(output.ambiguousWritableMatch.ok, false);
  assert.equal(output.ambiguousWritableMatch.matchStatus, "multiple");
  assert.equal(output.ambiguousWritableMatch.matchCount, 2);
  assert.equal(output.incompleteWritableMatch.ok, false);
  assert.equal(output.incompleteWritableMatch.matchStatus, "incomplete");
  assert.equal(output.incompleteWritableMatch.dispatched, undefined);
  assert.equal(output.crossFieldWritableMatch.ok, false);
  assert.equal(output.crossFieldWritableMatch.matchStatus, "none");
  assert.equal(output.normalizedEmptyWritableMatch.ok, false);
  assert.equal(output.normalizedEmptyWritableMatch.matchStatus, "none");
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
  assert.equal(output.preservedErrorState.status, "error");
  assert.equal(output.preservedErrorState.error.phase, "observe");
  assert.equal(
    output.preservedErrorTrace[0].audit.completion.postObservationError.message,
    "post-action observe failed",
  );
  assert.equal(
    output.preservedErrorTrace[0].audit.completion.preActionObservationError,
    null,
  );
  assert.equal(output.preActionErrorState.status, "error");
  assert.equal(output.preActionErrorState.error.phase, "observe");
  assert.equal(
    output.preActionErrorTrace[0].audit.completion.preActionObservationError
      .message,
    "pre-action observe failed",
  );
  assert.equal(
    output.preActionErrorTrace[0].audit.completion.postObservationError,
    null,
  );
  assert.equal(output.waitPolicy.allowed, true);
  assert.equal(output.coordinateKinds.firefoxComboBox, "focus");
  assert.equal(output.coordinateKinds.button, "press");
  assert.equal(output.coordinateKinds.unknownBoth, null);
  assert.deepEqual(output.coordinateTraversalClassifications, {
    directUnsupportedActionable: "unsupported-actionable",
    directFullWindowGroup: "unsupported-actionable",
    nearestRow: "unsupported-actionable",
    nonFullWindowGroup: "unsupported-actionable",
    fullWindowContainerAncestor: "continue-traversal",
    supportedButton: "supported-action",
    supportedWritable: "supported-action",
    noActionFlags: "continue-traversal",
  });
  assert.deepEqual(output.coordinateRectClassifications, {
    matching: true,
    different: false,
    outsideTolerance: false,
    missing: false,
  });
  assert.deepEqual(output.coordinateTraversalUpdates, {
    unsupportedSetsConflict: true,
    supportedAfterConflictPreservesConflict: true,
    supportedAfterConflictRejected: true,
    firstSupportedAccepted: true,
    duplicateSupportedRejected: true,
  });
  assert.equal(output.movePolicy.allowed, true);
  assert.deepEqual(
    output.frontmostUnsupportedPolicies,
    output.backgroundUnsupportedPolicies,
  );
  for (const policy of output.frontmostUnsupportedPolicies) {
    assert.equal(policy.kind, "target-bound-action-unsupported");
    assert.equal(policy.allowed, false);
  }
  assert.deepEqual(
    output.frontmostKeyboardPolicies,
    output.backgroundKeyboardPolicies,
  );
  for (const policy of output.frontmostKeyboardPolicies) {
    assert.equal(policy.kind, "side-effect");
    assert.equal(policy.allowed, true);
  }
  assert.deepEqual(output.frontmostClickPolicy, output.backgroundClickPolicy);
  assert.equal(output.frontmostClickPolicy.allowed, true);
  assert.deepEqual(
    output.frontmostSemanticPolicy,
    output.backgroundSemanticPolicy,
  );
  assert.equal(output.frontmostSemanticPolicy.allowed, true);
  assert.equal(output.permissionPolicy.kind, "needs-permission");
  assert.equal(output.permissionPolicy.allowed, false);
  assert.equal(output.planOnlyPolicy.kind, "plan-only");
  assert.equal(output.planOnlyPolicy.allowed, false);
  assert.equal(output.highRiskPolicy.kind, "side-effect");
  assert.equal(output.highRiskPolicy.allowed, true);
  assert.equal(output.highRiskPolicy.confirmationAuthority, "host-policy");
  assert.equal(output.highRiskPolicy.hostGated, true);
  assert.equal(output.highRiskPolicy.helperVerifiedApproval, false);
  assert.equal(output.explicitWindowPolicy.kind, "target-window-mismatch");
  assert.equal(output.explicitWindowPolicy.allowed, false);
  for (const policy of [
    ...output.missingWindowPolicies,
    ...output.minimizedWindowPolicies,
  ]) {
    assert.equal(policy.kind, "target-window-unavailable");
    assert.equal(policy.allowed, false);
  }
  assert.equal(output.legacyExecutionModeError.code, -32602);
  assert.match(
    output.legacyExecutionModeError.message,
    /executionMode is no longer supported/,
  );
  assert.equal(output.directLegacyExecutionModeError.code, -32602);
  assert.match(
    output.directLegacyExecutionModeError.message,
    /executionMode is no longer supported/,
  );
  assert.equal(output.targetVisibilityEvidence.targetVisibility, "background");
  assert.equal(output.visualProofFailure.visualProof.proofStatus, "failed");
  assert.match(
    output.visualProofFailure.visualProof.error,
    /target window disappeared/,
  );
  assert.equal(
    output.keyboardSuccessProof.visualProof.logicalMovement,
    "completed",
  );
  assert.equal(
    output.keyboardFailureProof.visualProof.logicalMovement,
    "completed",
  );
  assert.equal(
    output.keyboardPostObservationFailureProof.visualProof.logicalMovement,
    "completed",
  );
  assert.equal(output.pointlessOverlay.visible, false);
  assert.deepEqual(output.pointlessOverlayAgentCursor, { x: 10, y: 20 });
  assert.equal(output.pointlessOverlayPathCount, 1);
  assert.deepEqual(output.insideCursorState.agentCursor, { x: 40, y: 60 });
  assert.equal(output.insideCursorState.cursorEstablished, true);
  assert.equal(output.insideCursorState.cursorEstablishedByAction, false);
  assert.equal(output.insideCursorState.cursorSource, "session-start");
  assert.deepEqual(output.outsideCursorState.agentCursor, { x: 160, y: 120 });
  assert.deepEqual(output.outsideCursorState.cursorWindowOffset, {
    x: 150,
    y: 100,
  });
  assert.equal(output.minimizedCursorState.cursorEstablished, false);
  assert.equal(output.minimizedCursorState.agentCursor, null);
  assert.equal(output.reboundClearedState.cursorEstablished, false);
  assert.equal(output.reboundClearedState.cursorTargetWindowId, null);
  assert.deepEqual(output.reboundInitializedState.agentCursor, {
    x: 730,
    y: 80,
  });
  assert.equal(output.reboundInitializedState.cursorTargetWindowId, 456);
  assert.deepEqual(output.reboundInitializedState.cursorWindowOffset, {
    x: 30,
    y: 30,
  });
  assert.deepEqual(output.selectionRanges.ambiguous, [
    { location: 7, length: 5 },
    { location: 26, length: 5 },
  ]);
  assert.deepEqual(output.selectionRanges.contextual, [
    { location: 7, length: 5 },
  ]);
  assert.deepEqual(output.selectionRanges.cursorBefore, [
    { location: 7, length: 0 },
  ]);
  assert.deepEqual(output.selectionRanges.cursorAfter, [
    { location: 12, length: 0 },
  ]);
  assert.deepEqual(output.selectionRanges.overlapping, [
    { location: 0, length: 2 },
    { location: 1, length: 2 },
  ]);
  assert.deepEqual(output.selectionRanges.emoji, [
    { location: 0, length: 2 },
    { location: 2, length: 2 },
  ]);
  assert.deepEqual(output.axValueTypes, {
    string: true,
    number: false,
  });
  assert.deepEqual(output.redactedSelectionTrace, {
    type: "selectText",
    textOmitted: true,
    characterCount: 6,
    prefixProvided: true,
    prefixCharacterCount: 14,
    suffixProvided: true,
    suffixCharacterCount: 13,
  });
  assert.equal(output.frontmostOverlayContext.targetWindowId, 123);
  assert.deepEqual(output.frontmostOverlayContext.targetBounds, {
    x: 10,
    y: 20,
    width: 300,
    height: 200,
  });
  assert.equal(output.backgroundOverlayContext.targetWindowId, 123);
  assert.deepEqual(output.backgroundOverlayContext.targetBounds, {
    x: 10,
    y: 20,
    width: 300,
    height: 200,
  });
  assert.equal(output.minimizedOverlayContext, null);
  assert.equal(output.socketDeadline.trickleTimedOut, true);
  assert.ok(output.socketDeadline.trickleElapsedMs < 750);
  assert.equal(output.socketDeadline.eofLine, "partial");
  assert.equal(output.socketDeadline.writeTimedOut, true);
  assert.ok(output.socketDeadline.writeElapsedMs < 750);
  assert.equal(output.socketDeadline.closedPeerWriteFailed, true);
  assert.ok(
    output.transactionCoordinator.differentTargetAxElapsedMs <
      output.transactionCoordinator.sameTargetAxElapsedMs - 80,
  );
  assert.ok(output.transactionCoordinator.sameTargetAxElapsedMs >= 300);
  assert.ok(output.transactionCoordinator.foregroundElapsedMs >= 300);
  assert.equal(output.targetDescriptorBoundary.bundleBytes, 255);
  assert.equal(output.targetDescriptorBoundary.roundTripBundle, true);
  assert.ok(output.targetDescriptorBoundary.tokenBytes <= 4096);
  assert.equal(output.targetDescriptorBoundary.compactReturnedWindowCount, 8);
  assert.equal(output.targetDescriptorBoundary.compactTruncated, true);
  assert.equal(output.targetDescriptorBoundary.compactTokenPreserved, true);
  assert.ok(output.guardedObserveCompactBoundary.bytes <= 1_200);
  assert.equal(
    output.guardedObserveCompactBoundary.componentRefPreserved,
    true,
  );
  assert.equal(output.guardedObserveCompactBoundary.matchCount, 1);
  assert.equal(output.guardedObserveCompactBoundary.matchesTruncated, true);
  assert.equal(
    output.guardedObserveCompactBoundary.cleanupScopeRefPreserved,
    true,
  );
  assert.ok(output.guardedObserveCompactBoundary.oversizedBytes <= 1_200);
  assert.equal(
    output.guardedObserveCompactBoundary.oversizedErrorCode,
    "component-capability-exceeds-compact-budget",
  );
  assert.equal(output.guardedObserveCompactBoundary.oversizedActAllowed, false);
  assert.deepEqual(output.requestLocalCaptureMarkers, ["alpha", "beta"]);
  assert.equal(output.windowServerGeometryChecks, 22);
});
