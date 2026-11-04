const assert = require("node:assert/strict");
const { spawn, spawnSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");
const { pathToFileURL } = require("node:url");
const {
  createComputerUseOverlayBridgeServer,
} = require("./computerUseOverlayBridge.cjs");
const {
  createComputerUseScopeController,
} = require("./computerUseScopeController.cjs");

const nativeSourcePath = path.join(__dirname, "computerUseMacNative.swift");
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

function readScopeLease(leasePath) {
  return JSON.parse(fs.readFileSync(leasePath, "utf8"));
}

function readScopeAuthority(leasePath) {
  const lease = readScopeLease(leasePath);
  return lease.version === 2 ? lease.authority : lease;
}

test("Swift MCP activation restore preserves typed exact or app-level source proof", () => {
  const source = fs.readFileSync(nativeSourcePath, "utf8");
  assert.match(source, /func foregroundSourceLeaseMatches/);
  assert.match(source, /func requestApplicationActivation/);
  assert.match(source, /func restoreSourceAfterBoundAction/);
  assert.match(source, /foregroundSourceLeaseMatches\(original\)/);
  assert.match(
    source,
    /identityKind == "application"[\s\S]*foregroundSourceApplicationMatches\(original\)[\s\S]*"restorationStrength": "application"/,
  );
  assert.match(source, /AXUIElementPerformAction\([\s\S]*freshSelection\.element,[\s\S]*kAXRaiseAction/);
});

test("Swift helper exposes only the stdio MCP entrypoint", () => {
  const source = fs.readFileSync(nativeSourcePath, "utf8");
  assert.match(
    source,
    /CommandLine\.arguments\.count == 2 && CommandLine\.arguments\[1\] == "mcp-server"/,
  );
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
    "computerUseOverlay.cjs",
    "computerUseOverlayBridge.cjs",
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
  assert.match(
    mainSource,
    /desktopCapturer\.getSources\(\{\s*types: \["window"\],\s*thumbnailSize: \{ width: 0, height: 0 \},\s*fetchWindowIcons: false,\s*\}\)/,
  );
  assert.equal(
    mainSource.match(/\bdesktopCapturer\b/g)?.length,
    2,
    "Electron may only enumerate zero-thumbnail window identities for the overlay ordering barrier",
  );
  const helperSource = fs.readFileSync(nativeSourcePath, "utf8");
  assert.match(helperSource, /AXIsProcessTrusted/);
  assert.match(helperSource, /SCShareableContent/);
  assert.match(helperSource, /CGEvent\(/);
  assert.match(
    helperSource,
    /for attempt in 0\.\.\.1[\s\S]*response\["superseded"\][\s\S]*response\["ignored"\]/,
  );
  const ignoredBranch = helperSource.indexOf(
    'guard attempt == 0 else',
  );
  const visibleParse = helperSource.indexOf(
    'let visible = response["visible"] as? Bool',
    ignoredBranch,
  );
  assert.ok(ignoredBranch >= 0);
  assert.ok(visibleParse > ignoredBranch);
  assert.match(
    helperSource.slice(ignoredBranch, visibleParse),
    /session\.overlay = \[[\s\S]*"visible": false,[\s\S]*"publication": "superseded"[\s\S]*session\.overlayOwnerLease = nil[\s\S]*return session\.overlay/,
  );
  assert.doesNotMatch(
    helperSource.slice(ignoredBranch, visibleParse),
    /pointerPath|agentCursor|mcpDestroyOverlay|mcpOverlayRequest\(\["type": "destroy"\]\)/,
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

test("Swift helper bounds socket waits and requires verifiable signing continuity", () => {
  const helperSource = fs.readFileSync(nativeSourcePath, "utf8");
  assert.match(helperSource, /func connectUnixSocket\(/);
  assert.match(helperSource, /clock_gettime\(CLOCK_MONOTONIC/);
  assert.match(helperSource, /func remainingSocketTimeoutMs\(/);
  assert.match(helperSource, /func waitForSocket\(/);
  assert.match(helperSource, /Darwin\.poll\(/);
  assert.match(helperSource, /func configureSocketNoSigPipe\(/);
  assert.match(helperSource, /SO_NOSIGPIPE/);
  assert.match(helperSource, /writeAll\(framed, to: client, deadline: deadline\)/);
  assert.match(
    helperSource,
    /readServiceLine\(from: client, deadline: deadline\)/,
  );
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
    /status == "completed" && evidenceObject\?\["dispatched"\] as\? Bool == true/,
  );
  assert.match(
    visualSource,
    /mode == "auto" && !accessibilityElements\.isEmpty/,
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
    /bounds: \["windowId": expectedWindowId\],[\s\S]*includeScreenshotData: true/,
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

test("Swift P2 routing limits activation to fresh bound exact-window leases and keeps raw input recipient gates", () => {
  const helperSource = fs.readFileSync(nativeSourcePath, "utf8");
  const start = helperSource.indexOf("func verifiedKeyboardFallback(");
  const end = helperSource.indexOf("func hitTestExactWindowTarget(", start);
  const routingSource = helperSource.slice(start, end);

  assert.match(
    helperSource,
    /func resolveForegroundTransition\([\s\S]*if available\.contains\(targetPid\)[\s\S]*resolution = "target"[\s\S]*resolution = "unexpected"[\s\S]*resolution = "transition"[\s\S]*func exactForegroundRecipientIsVerified\([\s\S]*foregroundResolution == "target"[\s\S]*focusedWindowId == targetWindowId[\s\S]*func exactForegroundRecipient\([\s\S]*systemFocusedPid: focused\?\.processIdentifier[\s\S]*workspaceFrontmostPid: workspace\?\.processIdentifier[\s\S]*foregroundResolution: foreground\.resolution[\s\S]*direct-application-focused-exact-window/,
  );
  assert.match(
    helperSource,
    /func foregroundSourceLease\([\s\S]*NSWorkspace\.shared\.frontmostApplication[\s\S]*app\.activationPolicy == \.regular[\s\S]*systemFocused == nil \|\| systemFocused\?\.processIdentifier == app\.processIdentifier[\s\S]*focusedWindowElement\(pid: app\.processIdentifier\)/,
  );
  assert.match(
    helperSource,
    /func exactWindowOcclusionProof\([\s\S]*blockerBounds\.intersects\(proofRegion\)[\s\S]*coordinate-action-region-occlusion-scan[\s\S]*func exactWindowVisibilityProof\([\s\S]*actionRegion: nil[\s\S]*func exactWindowActionRegionVisibilityProof\([\s\S]*coordinateActionRegion\(around: point\)/,
  );
  assert.doesNotMatch(
    helperSource,
    /ownerName.*Dock|bundleIdentifier.*com\.apple\.dock/,
  );
  assert.match(
    helperSource,
    /func isNonOccludingSystemCursorSurface\([\s\S]*kCGWindowOwnerName[\s\S]*kCGWindowName[\s\S]*CGWindowLevelForKey\(\.cursorWindow\)[\s\S]*kCGWindowIsOnscreen[\s\S]*CGWindowSharingType\.readOnly[\s\S]*CGWindowBackingType\.backingStoreBuffered/,
  );
  assert.match(
    helperSource,
    /func exactWindowPointVisibilityProof\([\s\S]*isNonOccludingSystemCursorSurface\(window\)[\s\S]*strict-system-cursor-surface-exclusion/,
  );
  assert.match(
    helperSource,
    /func quartzDisplayBounds\([\s\S]*NSScreenNumber[\s\S]*CGDisplayBounds/,
  );
  assert.doesNotMatch(routingSource, /window-server-full-window-sampling/);
  assert.match(
    helperSource,
    /func secureKeyboardInputReason\([\s\S]*IsSecureEventInputEnabled\(\)[\s\S]*kAXSecureTextFieldSubrole/,
  );
  assert.match(routingSource, /for event in events \{[\s\S]*event\.postToPid\(pid\)/);
  assert.match(
    routingSource,
    /let dispatchRecipient = exactForegroundRecipient\([\s\S]*let dispatchVisibility = exactWindowVisibility\([\s\S]*guard dispatchRecipient\.ok, dispatchVisibility\.ok,[\s\S]*secureKeyboardInputReason\(pid: pid\) == nil/,
  );
  assert.match(
    helperSource,
    /func verifiedCoordinateFallback\([\s\S]*let initialVisibility = exactWindowActionRegionVisibility\([\s\S]*guard initialRecipient\.ok, initialVisibility\.ok[\s\S]*let dispatchVisibility = exactWindowActionRegionVisibility\([\s\S]*guard dispatchRecipient\.ok, dispatchVisibility\.ok/,
  );
  assert.match(routingSource, /keyboardSetUnicodeString\(/);
  assert.match(routingSource, /modifierKeyCode\([\s\S]*modifiers\.reversed\(\)/);
  assert.match(routingSource, /keyboard-dispatch-guard-mismatch/);
  assert.match(routingSource, /consumptionAcknowledged": false/);
  assert.match(routingSource, /strength": "recipient-stable"/);
  assert.match(routingSource, /dispatchMode": "verified-foreground-fallback"/);
  assert.match(routingSource, /keyboard-recipient-focus-drift/);
  assert.match(routingSource, /paste-consumption-unverifiable/);
  assert.doesNotMatch(routingSource, /NSPasteboard\.general|clearContents\(\)/);
  assert.match(routingSource, /let targetPid = number\(object\["targetPid"\]\)/);
  assert.match(routingSource, /guard let selection = preferredWindow\(/);
  assert.match(
    routingSource,
    /background-exact-window-routing-unsupported/,
  );
  assert.doesNotMatch(routingSource, /\.activate\(|activateIgnoringOtherApps|makeKeyAndOrderFront|CGWarpMouseCursorPosition/);
  assert.match(
    helperSource,
    /func activateExactWindowForBoundAction\([\s\S]*coordinateActionPoint: CGPoint\?[\s\S]*func visibilityProof\(\)[\s\S]*exactWindowActionRegionVisibility\([\s\S]*if alreadyForeground\.ok && alreadyVisible\.ok[\s\S]*requestOpenBundleActivation\([\s\S]*processIdentifier: targetPid[\s\S]*freshSelection[\s\S]*kAXRaiseAction[\s\S]*targetProof\.ok && visibility\.ok/,
  );
  assert.match(
    helperSource,
    /func activationFailureDisposition\([\s\S]*if !targetStillMatches \{[\s\S]*return "target-replaced"[\s\S]*if targetEverOwnedForeground \|\| unexpectedForegroundObserved \{[\s\S]*return "reconciliation"[\s\S]*return "retry-safe"/,
  );
  assert.match(
    helperSource,
    /targetEverOwnedForeground =[\s\S]*targetEverOwnedForeground \|\| targetOwnsForeground[\s\S]*let failureDisposition = activationFailureDisposition\([\s\S]*if failureDisposition == "retry-safe" \{[\s\S]*"retrySafe": true[\s\S]*"The exact target did not acquire foreground; no target dispatch occurred\."[\s\S]*"activated": targetEverOwnedForeground[\s\S]*"reconciliationRequired": true/,
  );
  assert.doesNotMatch(
    helperSource,
    /sourceStillExact|The exact source still owns foreground/,
  );
  assert.doesNotMatch(helperSource, /if requestOk && targetExact/);
  assert.match(
    helperSource,
    /func requestApplicationActivation\([\s\S]*app\.activate\(options: \[\.activateAllWindows\]\)[\s\S]*kAXFrontmostAttribute/,
  );
  assert.match(
    helperSource,
    /func activationCandidateIsUnique\([\s\S]*matches\.count == 1[\s\S]*processStartedAtMs == processStartedAtMs/,
  );
  assert.match(
    helperSource,
    /func runBoundedOpenActivationProcess\([\s\S]*terminateDeadline = min\(deadline[\s\S]*SIGKILL[\s\S]*guard exited else[\s\S]*fileHandleForReading\.close\(\)[\s\S]*readDataToEndOfFile\(\)/,
  );
  assert.match(
    helperSource,
    /func activationProcessOutcome\([\s\S]*activation-open-permission-denied/,
  );
  assert.match(
    helperSource,
    /func requestOpenBundleActivation\([\s\S]*candidate\.activationPolicy == \.regular[\s\S]*activationCandidateIsUnique\([\s\S]*mcpProcessStartedAtMs\(app\) == processStartedAtMs[\s\S]*explicitWindowId: windowId[\s\S]*coordinateRectsMatch\(geometry, expectedGeometry, tolerance: 0\)[\s\S]*app\.bundleURL\?\.path[\s\S]*executablePath: "\/usr\/bin\/open"/,
  );
  assert.doesNotMatch(
    helperSource,
    /makeKeyAndOrderFront|CGWarpMouseCursorPosition|NSPasteboard\.general|GetProcessForPID|SetFrontProcessWithOptions/,
  );
  assert.match(
    helperSource,
    /requestOpenBundleActivation\([\s\S]*deadline: Date\(\)\.addingTimeInterval\(1\)[\s\S]*let request: \[String: Any\] = \["open": openRequest\][\s\S]*latestForeground = currentForegroundTransition\([\s\S]*targetOwnsForeground = latestForeground\.resolution == "target"[\s\S]*targetEverOwnedForeground \|\| targetOwnsForeground[\s\S]*latestForeground\.resolution == "unexpected"[\s\S]*unexpectedForegroundObserved = true[\s\S]*AXUIElementPerformAction\([\s\S]*kAXRaiseAction[\s\S]*targetProof\.ok && visibility\.ok &&[\s\S]*activationProofSampleIsInBounds\([\s\S]*singleActivationProofDeadlineMs\([\s\S]*proveExactTarget\(untilElapsedMs: proofDeadlineMs\)/,
  );
  assert.match(
    helperSource,
    /mcpProcessStartedAtMs\(freshTarget\) == targetProcessStartedAtMs[\s\S]*freshSelection[\s\S]*coordinateRectsMatch\(freshGeometry, expectedGeometry, tolerance: 0\)[\s\S]*targetProof\.ok && visibility\.ok/,
  );
  assert.match(
    helperSource,
    /evidenceObject\?\["dispatchMode"\] as\? String == "unsupported"[\s\S]*evidenceObject\?\["dispatched"\] as\? Bool != true[\s\S]*status = "blocked"/,
  );
});

test("Swift act transactions own controlled activation and one best-effort source restoration", () => {
  const helperSource = fs.readFileSync(nativeSourcePath, "utf8");
  const runStart = helperSource.indexOf("func mcpRunAction(");
  const runEnd = helperSource.indexOf(
    "func mcpPostActionVisualFeedback(",
    runStart,
  );
  const runSource = helperSource.slice(runStart, runEnd);
  const restoreStart = helperSource.indexOf(
    "func restoreSourceAfterBoundAction(",
  );
  const restoreEnd = helperSource.indexOf(
    "func exactWindowPointVisibility(",
    restoreStart,
  );
  const restoreSource = helperSource.slice(restoreStart, restoreEnd);

  assert.match(
    runSource,
    /foregroundLeaseEligible = bindingGuard != nil[\s\S]*actionType == "click"[\s\S]*"typeText"[\s\S]*"pressKey"[\s\S]*"hotkey"/,
  );
  assert.match(
    runSource,
    /actionType == "click"[\s\S]*mcpPoint\(normalized\)[\s\S]*activateExactWindowForBoundAction\([\s\S]*coordinateActionPoint: coordinateActionPoint[\s\S]*observeMcpSession\(session, reason: "pre-dispatch-foreground"\)[\s\S]*mcpValidateBindingGuard/,
  );
  assert.match(
    runSource,
    /usleep\(1_000_000\)[\s\S]*reason: foregroundLeaseActivation == nil[\s\S]*"post-action-target-settle"[\s\S]*mcpPostActionVisualFeedback\(/,
  );
  assert.match(
    runSource,
    /mcpForegroundLeaseEvidence\([\s\S]*activation: foregroundLeaseActivation[\s\S]*restoration: foregroundLeaseRestoration/,
  );
  assert.match(
    runSource,
    /let failureEvidence = mcpActivationFailureEvidence\([\s\S]*activation: foregroundLeaseActivation[\s\S]*rawEvidence = failureEvidence/,
  );
  assert.doesNotMatch(
    runSource,
    /foregroundLeaseActivation as Any|foregroundLeaseRestoration as Any/,
  );
  assert.match(
    helperSource,
    /func mcpForegroundLeaseEvidence\([\s\S]*if let activation \{[\s\S]*evidence\["activation"\] = activation[\s\S]*if let restoration \{[\s\S]*evidence\["restoration"\] = restoration/,
  );
  assert.match(
    helperSource,
    /func mcpActivationFailureEvidence\([\s\S]*if let activation \{[\s\S]*evidence\["foregroundLease"\] = \[[\s\S]*"activation": activation/,
  );
  assert.match(
    helperSource,
    /func mcpActCapability\([\s\S]*restoreForegroundAtEnd: false[\s\S]*restoreSourceAfterBoundAction\([\s\S]*"foregroundRestoration": restoration/,
  );
  assert.match(
    restoreSource,
    /func targetStillOwnsForeground\(\) -> Bool \{[\s\S]*requireExactTargetWindow[\s\S]*exactForegroundRecipient\(target: target, windowId: targetWindowId\)\.ok[\s\S]*partialForegroundRecipient\(targetPid: targetPid\)[\s\S]*guard targetStillOwnsForeground\(\) else \{[\s\S]*"foreground-changed-before-restore"/,
  );
  assert.match(
    restoreSource,
    /resolveForegroundSourceWindow\(original\)[\s\S]*coordinateRectsMatch\(geometry, expectedGeometry, tolerance: 0\)[\s\S]*"source-window-lease-changed-before-restore"/,
  );
  assert.match(
    restoreSource,
    /identityKind == "application"[\s\S]*guard targetStillOwnsForeground\(\)[\s\S]*requestApplicationActivation\([\s\S]*if !restored \{[\s\S]*guard targetStillOwnsForeground\(\) else \{[\s\S]*"status": "skipped"[\s\S]*"restored": false[\s\S]*"reason": "foreground-changed-before-restore"[\s\S]*"sourcePid"[\s\S]*"sourceIdentityKind"[\s\S]*requestSystemEventsActivation\([\s\S]*"source-window-lease-changed-before-restore"[\s\S]*guard targetStillOwnsForeground\(\)[\s\S]*requestApplicationActivation\([\s\S]*resolveForegroundSourceWindow\(original\)[\s\S]*freshSelection\.element[\s\S]*foregroundSourceLeaseMatches\(original\)[\s\S]*if !restored \{[\s\S]*guard targetStillOwnsForeground\(\) else \{[\s\S]*"status": "skipped"[\s\S]*"restored": false[\s\S]*"reason": "foreground-changed-before-restore"[\s\S]*"sourcePid"[\s\S]*"sourceIdentityKind"[\s\S]*requestSystemEventsActivation\(/,
  );
  assert.match(
    helperSource,
    /func partialForegroundRecipient\(targetPid: pid_t\) -> Bool[\s\S]*currentForegroundTransition\([\s\S]*resolution == "target"[\s\S]*focusedWindowElement\(pid: targetPid\) != nil/,
  );
  assert.doesNotMatch(helperSource, /activateIgnoringOtherApps/);
  assert.match(
    helperSource,
    /func mcpCompactActivationStage\([\s\S]*"permissionClassification"[\s\S]*"requestStartMs"[\s\S]*"requestEndMs"[\s\S]*func mcpCompactForegroundLeaseActivation\([\s\S]*for stage in \["open"\][\s\S]*"targetEverOwnedForeground"[\s\S]*"systemFocusedPid"[\s\S]*"workspaceFrontmostPid"[\s\S]*"disagreement"[\s\S]*"requestTimeoutMs"[\s\S]*"proofWindowMs"[\s\S]*func mcpCompactActionResult\([\s\S]*foregroundLease\["activation"\][\s\S]*mcpCompactForegroundLeaseActivation/,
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
    /let observationSucceeded = observeMcpSession\(session, reason: "pre-action"\)[\s\S]*if !observationSucceeded[\s\S]*"dispatchAttempted": false[\s\S]*"dispatched": false/,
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

test("Swift exact-window lifecycle rejects stale snapshots and reports binding failure", () => {
  const helperSource = fs.readFileSync(nativeSourcePath, "utf8");
  const lifecycleStart = helperSource.indexOf(
    "final class McpWindowLifecycleBinding",
  );
  const lifecycleEnd = helperSource.indexOf(
    "final class McpComputerUseSession",
    lifecycleStart,
  );
  const lifecycleSource = helperSource.slice(lifecycleStart, lifecycleEnd);
  const reconcileStart = lifecycleSource.indexOf(
    "func reconcileCurrentWindow(",
  );
  const reconcileSource = lifecycleSource.slice(reconcileStart);

  assert.match(lifecycleSource, /private var revision: UInt64 = 0/);
  assert.match(lifecycleSource, /revision &\+= 1/);
  assert.match(
    reconcileSource,
    /let minimized =[\s\S]*let bounds =[\s\S]*let resolvedWindowId =[\s\S]*lock\.lock\(\)[\s\S]*guard active && revision == snapshot\.revision else \{[\s\S]*return \.stale[\s\S]*defer \{ lock\.unlock\(\) \}/,
  );
  assert.match(
    reconcileSource,
    /"type": "update",[\s\S]*"targetVisibility": "hidden"[\s\S]*return \.hidden/,
  );
  assert.match(
    reconcileSource,
    /resolvedWindowId == targetWindowId \|\|[\s\S]*event == kAXWindowDeminiaturizedNotification/,
  );
  assert.doesNotMatch(
    lifecycleSource,
    /cursorOffset == snapshot\.offset|status == snapshot\.status/,
  );
  assert.match(
    lifecycleSource,
    /defer \{[\s\S]*AXObserverRemoveNotification[\s\S]*if sourceAdded \{[\s\S]*CFRunLoopRemoveSource/,
  );
  assert.match(
    helperSource,
    /case \.unavailable, \.stale:[\s\S]*"publication": "binding-failed"/,
  );
  assert.match(
    helperSource,
    /case \.hidden:[\s\S]*"publication": "window-hidden"/,
  );
  assert.match(
    helperSource,
    /if let binding = session\.windowLifecycleBinding,[\s\S]*let outcome = binding\.reconcileCurrentWindow[\s\S]*if outcome == \.unavailable \|\| outcome == \.stale \{[\s\S]*mcpTerminalizeWindowLifecycle/,
  );
  assert.match(
    helperSource,
    /for attempt in 0\.\.\.1[\s\S]*mcpRotateOverlayOwner\(session\)[\s\S]*session\.overlayOwnerLease = number\(response\["ownerLease"\]\)/,
  );
  assert.doesNotMatch(helperSource, /observations:|func cleanup\(\)/);
  assert.match(
    helperSource,
    /func mcpDestroyOverlay\(\s*_ session: McpComputerUseSession,/,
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
  await focusControlledWindowFixture(processIdentifier);
  return {
    bundleIdentifier,
    fixtureName,
    processIdentifier,
    terminate,
  };
}

async function focusControlledWindowFixture(processIdentifier) {
  const focused = spawnSync(
    "osascript",
    [
      "-e",
      `tell application "System Events" to set frontmost of first process whose unix id is ${processIdentifier} to true`,
    ],
    { encoding: "utf8" },
  );
  assert.equal(
    focused.status,
    0,
    `could not focus fixture process ${processIdentifier}\nstderr:\n${focused.stderr}`,
  );
  const deadline = Date.now() + 5_000;
  let observedPid = null;
  let lastError = "";
  while (Date.now() < deadline) {
    const frontmost = spawnSync(
      "osascript",
      [
        "-e",
        'tell application "System Events" to get unix id of first application process whose frontmost is true',
      ],
      { encoding: "utf8" },
    );
    lastError = frontmost.stderr;
    observedPid =
      frontmost.status === 0 ? Number(frontmost.stdout.trim()) : null;
    if (observedPid === processIdentifier) {
      return;
    }
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  assert.fail(
    `fixture process ${processIdentifier} did not become frontmost; observed ${observedPid}; stderr:\n${lastError}`,
  );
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
    let activationOutcomes: [String: [String: Any]] = [
      "success": activationProcessOutcome(
        timedOut: false,
        exited: true,
        exitedNormally: true,
        exitCode: 0,
        permissionDenied: false
      ),
      "permission": activationProcessOutcome(
        timedOut: false,
        exited: true,
        exitedNormally: true,
        exitCode: 1,
        permissionDenied: true
      ),
      "timeout": activationProcessOutcome(
        timedOut: true,
        exited: false,
        exitedNormally: false,
        exitCode: -1,
        permissionDenied: false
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
      deadline: Date().addingTimeInterval(0.1)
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
      "tool": "computer.observe",
      "status": "completed",
      "scopeRef": "cua-scope-success",
      "state": "ready",
      "recoveryOnly": false,
      "actAllowed": true,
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
      "staleSourceFact": scopeSourceFact(staleSourceLease),
      "staleSourceRestoration": restoreSourceAfterBoundAction(
        original: staleSourceLease,
        targetPid: currentProcess.processIdentifier,
        targetWindowId: -1
      ),
      "activationEligibility": activationEligibility,
      "foregroundResolutions": foregroundResolutions,
      "transitionThenConverged": transitionThenConverged,
      "exactRecipientChecks": exactRecipientChecks,
      "activationOutcomes": activationOutcomes,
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

function callSwiftMcp(
  binaryPath,
  messages,
  commandArguments = ["mcp-server"],
  { env = process.env } = {},
) {
  return new Promise((resolve, reject) => {
    const child = spawn(binaryPath, commandArguments, {
      env,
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
            .map((line) => JSON.parse(line))
            .sort((left, right) => Number(left.id) - Number(right.id)),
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

function createPersistentSwiftMcp(t, binaryPath) {
  const child = spawn(binaryPath, ["mcp-server"], {
    env: process.env,
    stdio: ["pipe", "pipe", "pipe"],
  });
  let stdoutBuffer = "";
  let stderr = "";
  let nextRequestId = 1;
  const pending = new Map();
  child.stdout.setEncoding("utf8");
  child.stderr.setEncoding("utf8");
  child.stderr.on("data", (chunk) => {
    stderr += chunk;
  });
  child.stdout.on("data", (chunk) => {
    stdoutBuffer += chunk;
    while (true) {
      const newline = stdoutBuffer.indexOf("\n");
      if (newline < 0) {
        return;
      }
      const line = stdoutBuffer.slice(0, newline).trim();
      stdoutBuffer = stdoutBuffer.slice(newline + 1);
      if (!line) {
        continue;
      }
      const response = JSON.parse(line);
      const request = pending.get(response.id);
      if (request) {
        pending.delete(response.id);
        request.resolve(response);
      }
    }
  });
  child.on("error", (error) => {
    for (const request of pending.values()) {
      request.reject(error);
    }
    pending.clear();
  });
  child.on("close", (code) => {
    const error = new Error(
      `Persistent Swift MCP server exited ${code}\nstderr:\n${stderr}`,
    );
    for (const request of pending.values()) {
      request.reject(error);
    }
    pending.clear();
  });
  t.after(async () => {
    child.stdin.end();
    if (child.exitCode === null) {
      await new Promise((resolve) => child.once("close", resolve));
    }
  });
  return {
    request(name, argumentsValue = {}) {
      const id = nextRequestId++;
      return new Promise((resolve, reject) => {
        pending.set(id, { resolve, reject });
        child.stdin.write(`${JSON.stringify({
          jsonrpc: "2.0",
          id,
          method: "tools/call",
          params: { name, arguments: argumentsValue },
        })}\n`);
      });
    },
  };
}

test("long-lived Swift MCP inventory refreshes application lifecycle facts", async (t) => {
  const binaryPath = compileNativeHelper(t);
  if (!binaryPath) {
    return;
  }
  const existingFixture = await launchControlledWindowFixture(
    t,
    "ExistingInventoryFixture",
  );
  const server = createPersistentSwiftMcp(t, binaryPath);
  const existingResponse = await server.request("computer.inventory", {
    bundle: existingFixture.bundleIdentifier,
  });
  assert.equal(existingResponse.error, undefined);
  assert.equal(
    existingResponse.result.structuredContent.inventory.apps.some(
      (app) => app.processIdentifier === existingFixture.processIdentifier,
    ),
    true,
  );

  const launchedFixture = await launchControlledWindowFixture(
    t,
    "LiveInventoryFixture",
  );
  const launchedResponse = await server.request("computer.inventory", {
    app: launchedFixture.fixtureName,
    bundle: launchedFixture.bundleIdentifier,
  });
  assert.equal(launchedResponse.error, undefined);
  const launchedInventory = launchedResponse.result.structuredContent.inventory;
  const launchedApp = launchedInventory.apps.find(
    (app) => app.processIdentifier === launchedFixture.processIdentifier,
  );
  assert.ok(launchedApp);
  assert.equal(launchedApp.bundleIdentifier, launchedFixture.bundleIdentifier);
  assert.ok(launchedApp.processStartedAtMs > 0);
  assert.equal(launchedApp.windows.length, 1);
  const target = decodeTargetRef(launchedApp.windows[0].targetRef);
  assert.equal(target.pid, launchedFixture.processIdentifier);
  assert.equal(target.processStartedAtMs, launchedApp.processStartedAtMs);
  assert.equal(target.bundleIdentifier, launchedFixture.bundleIdentifier);
  assert.equal(target.windowId, launchedApp.windows[0].windowId);
  assert.deepEqual(target.geometry, launchedApp.windows[0].bounds);
  const observeResponse = await server.request("computer.observe", {
    targetRef: launchedApp.windows[0].targetRef,
  });
  assert.equal(observeResponse.error, undefined);
  assert.equal(observeResponse.result.structuredContent.ok, true);
  assert.equal(
    observeResponse.result.structuredContent.target.application.identifier,
    launchedFixture.bundleIdentifier,
  );
  assert.equal(
    observeResponse.result.structuredContent.target.window.id,
    launchedApp.windows[0].windowId,
  );

  const exactWindowResponse = await server.request("computer.inventory", {
    bundle: launchedFixture.bundleIdentifier,
    windowId: launchedApp.windows[0].windowId,
  });
  assert.equal(
    exactWindowResponse.result.structuredContent.inventory.windowCount,
    1,
  );
  const missingWindowResponse = await server.request("computer.inventory", {
    bundle: launchedFixture.bundleIdentifier,
    windowId: Number.MAX_SAFE_INTEGER,
  });
  assert.equal(
    missingWindowResponse.result.structuredContent.inventory.appCount,
    0,
  );

  await launchedFixture.terminate();
  const exitedResponse = await server.request("computer.inventory", {
    bundle: launchedFixture.bundleIdentifier,
  });
  assert.equal(
    exitedResponse.result.structuredContent.inventory.appCount,
    0,
  );
  const stillExistingResponse = await server.request("computer.inventory", {
    bundle: existingFixture.bundleIdentifier,
  });
  assert.equal(
    stillExistingResponse.result.structuredContent.inventory.apps.some(
      (app) => app.processIdentifier === existingFixture.processIdentifier,
    ),
    true,
  );
});

function decodeTargetRef(targetRef) {
  const prefix = "cua-target-v1.";
  assert.ok(targetRef.startsWith(prefix));
  return JSON.parse(
    Buffer.from(targetRef.slice(prefix.length), "base64url").toString("utf8"),
  );
}

function decodeComponentRefFingerprint(componentRef) {
  const prefix = "cua-component-v1.";
  assert.ok(componentRef.startsWith(prefix));
  const [payload] = componentRef.slice(prefix.length).split(".");
  return JSON.parse(
    Buffer.from(payload, "base64url").toString("utf8"),
  ).fingerprint;
}

function encodeTargetRef(payload) {
  return `cua-target-v1.${Buffer.from(
    JSON.stringify(payload),
    "utf8",
  ).toString("base64url")}`;
}

function encodeTargetRefWithRawTimes(payload, issuedAtMs, expiresAtMs) {
  const json = JSON.stringify(payload)
    .replace(/"issuedAtMs":-?\d+/, `"issuedAtMs":${issuedAtMs}`)
    .replace(/"expiresAtMs":-?\d+/, `"expiresAtMs":${expiresAtMs}`);
  return `cua-target-v1.${Buffer.from(json, "utf8").toString("base64url")}`;
}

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
    helperSource.indexOf("private func startScope("),
    helperSource.indexOf("private func actScope("),
  );
  assert.match(startSource, /session\.status = "ready"/);
  assert.match(startSource, /"openIntent": false/);
  assert.match(startSource, /"openCommitted": false/);
  assert.doesNotMatch(startSource, /Process\(\)|\/usr\/bin\/open|startScopeWatcher\(/);
  const actStart = helperSource.indexOf("private func actScope(");
  const actSource = helperSource.slice(
    actStart,
    helperSource.indexOf("private func requestStop(", actStart),
  );
  assert.match(actSource, /allowForegroundActivation: true/);
  assert.doesNotMatch(
    actSource,
    /Foreground input requires an exact-ready Computer Use scope/,
  );
  assert.match(
    helperSource,
    /func mcpActionNeedsForegroundFallback\([\s\S]*\["type", "typeText", "key", "pressKey", "hotkey", "paste"\][\s\S]*actionType == "click"[\s\S]*hitTestExactWindowTarget\([\s\S]*case \.noActionableContent, \.trustedOverlayCover:[\s\S]*return true[\s\S]*case \.actionable, \.rejected:[\s\S]*return false/,
  );
  assert.match(
    helperSource,
    /func requestOpenBundleActivation\([\s\S]*app\.bundleURL\?\.path[\s\S]*executablePath: "\/usr\/bin\/open"[\s\S]*arguments: \[bundlePath\]/,
  );
  const runActionSource = helperSource.slice(
    helperSource.indexOf("func mcpRunAction("),
    helperSource.indexOf("func scopeActionRequiresForeground("),
  );
  assert.ok(
    runActionSource.indexOf('observeMcpSession(session, reason: "pre-action")') <
      runActionSource.indexOf("mcpValidateBindingGuard(bindingGuard, session: session)"),
  );
  assert.ok(
    runActionSource.indexOf("mcpValidateBindingGuard(bindingGuard, session: session)") <
      runActionSource.indexOf("mcpActionNeedsForegroundFallback("),
  );
});

test("Swift native Computer Use helper serves MCP tools over stdio", async (t) => {
  const binaryPath = compileNativeHelper(t);
  if (!binaryPath) {
    return;
  }
  const fixture = await launchControlledWindowFixture(t);
  const directObserve = spawnSync(
    binaryPath,
    ["observe"],
    { encoding: "utf8" },
  );
  assert.equal(directObserve.status, 1);
  assert.equal(JSON.parse(directObserve.stdout).ok, false);

  const responses = await callSwiftMcp(binaryPath, [
    { jsonrpc: "2.0", id: 1, method: "initialize", params: {} },
    { jsonrpc: "2.0", id: 2, method: "tools/list", params: {} },
    {
      jsonrpc: "2.0",
      id: 3,
      method: "tools/call",
      params: {
        name: "computer.inventory",
        arguments: { bundle: fixture.bundleIdentifier },
      },
    },
    ...[
      "computer.start_session",
      "computer.permissions_status",
      "computer.find_text",
      "computer.bind_app",
    ].map((name, index) => ({
      jsonrpc: "2.0",
      id: index + 4,
      method: "tools/call",
      params: { name, arguments: {} },
    })),
  ]);

  assert.equal(responses.length, 7);
  assert.deepEqual(responses[0].result.serverInfo, {
    name: "morpheus-computer-use",
    version: "0.1.0",
  });
  assert.equal(responses[0].result.protocolVersion, "2025-06-18");
  assert.deepEqual(
    responses[1].result.tools.map((tool) => tool.name),
    [
      "computer.inventory",
      "computer.observe",
      "computer.start",
      "computer.act",
      "computer.stop",
    ],
  );
  const inventoryTool = responses[1].result.tools.find(
    (tool) => tool.name === "computer.inventory",
  );
  const observeTool = responses[1].result.tools.find(
    (tool) => tool.name === "computer.observe",
  );
  const actTool = responses[1].result.tools.find(
    (tool) => tool.name === "computer.act",
  );
  const startTool = responses[1].result.tools.find(
    (tool) => tool.name === "computer.start",
  );
  const stopTool = responses[1].result.tools.find(
    (tool) => tool.name === "computer.stop",
  );
  assert.deepEqual(inventoryTool.inputSchema.required, []);
  assert.deepEqual(observeTool.inputSchema.required, []);
  assert.equal(observeTool.inputSchema.oneOf, undefined);
  assert.match(observeTool.description, /exactly one targetRef or scopeRef/);
  assert.equal(observeTool.inputSchema.properties.targetRef.type, "string");
  assert.equal(observeTool.inputSchema.properties.scopeRef.type, "string");
  assert.equal(observeTool.inputSchema.properties.query.type, "string");
  assert.equal(observeTool.inputSchema.properties.maxMatches.maximum, 20);
  assert.deepEqual(startTool.inputSchema.required, ["targetRef"]);
  assert.equal(startTool.inputSchema.properties.prepareForeground.type, "boolean");
  assert.deepEqual(actTool.inputSchema.required, ["scopeRef"]);
  assert.equal(actTool.inputSchema.properties.scopeRef.type, "string");
  assert.equal(actTool.inputSchema.properties.targetRef, undefined);
  assert.equal(actTool.inputSchema.properties.observationId, undefined);
  assert.equal(actTool.inputSchema.properties.actions.maxItems, 16);
  assert.equal(actTool.inputSchema.properties.actions.minItems, 1);
  assert.equal(actTool.inputSchema.oneOf, undefined);
  assert.equal(inventoryTool.annotations.readOnlyHint, true);
  assert.equal(observeTool.annotations.readOnlyHint, true);
  assert.equal(actTool.annotations.destructiveHint, true);
  assert.equal(actTool.annotations.openWorldHint, true);
  assert.deepEqual(stopTool.inputSchema.required, ["scopeRef"]);
  assert.match(actTool.description, /may activate the exact target immediately before dispatch/);
  assert.match(startTool.description, /persistent exact-window frame/);
  const inventory = responses[2].result.structuredContent.inventory;
  assert.equal(inventory.targetCapabilityTtlMs, 60_000);
  assert.ok(Array.isArray(inventory.apps));
  assert.equal(typeof inventory.accessibilityTrusted, "boolean");
  assert.equal(typeof inventory.screenRecordingGranted, "boolean");
  for (const response of responses.slice(3)) {
    assert.equal(response.error.code, -32601);
    assert.match(response.error.message, /Unsupported Computer Use MCP tool/);
  }

  const syntacticallyValidUnknownScopeRef =
    "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
  const invalidActionShapes = await callSwiftMcp(binaryPath, [
    {},
    { action: { type: "move", x: 1, y: 1 }, actions: [{ type: "move", x: 1, y: 1 }] },
    { actions: [] },
    {
      actions: Array.from({ length: 17 }, () => ({
        type: "move",
        x: 1,
        y: 1,
      })),
    },
    { action: { type: "setText", elementIndex: 0, text: "x", query: "Field" } },
  ].map((arguments_, index) => ({
    jsonrpc: "2.0",
    id: index + 1,
    method: "tools/call",
    params: {
      name: "computer.act",
      arguments: { scopeRef: syntacticallyValidUnknownScopeRef, ...arguments_ },
    },
  })));
  for (const response of invalidActionShapes) {
    assert.equal(response.error.code, -32602);
  }

  const invalidStop = await callSwiftMcp(binaryPath, [{
    jsonrpc: "2.0",
    id: 1,
    method: "tools/call",
    params: {
      name: "computer.stop",
      arguments: { scopeRef: "invalid" },
    },
  }]);
  assert.equal(invalidStop[0].error.code, -32602);
  assert.match(invalidStop[0].error.message, /scopeRef|256-bit capability/i);

  const oldAct = await callSwiftMcp(binaryPath, [{
    jsonrpc: "2.0",
    id: 1,
    method: "tools/call",
    params: {
      name: "computer.act",
      arguments: {
        targetRef: inventory.apps
          .flatMap((app) => app.windows)
          .find((window) => typeof window.targetRef === "string")?.targetRef,
        action: { type: "move", x: 1, y: 1 },
      },
    },
  }]);
  assert.equal(oldAct[0].error.code, -32602);
  assert.match(oldAct[0].error.message, /requires scopeRef/);

  const firstWindow = inventory.apps
    .flatMap((app) => app.windows)
    .find((window) => typeof window.targetRef === "string");
  assert.ok(firstWindow, "controlled fixture must produce an inventory targetRef");
  {
    const crossProcessObserve = await callSwiftMcp(binaryPath, [{
      jsonrpc: "2.0",
      id: 1,
      method: "tools/call",
      params: {
        name: "computer.observe",
        arguments: { targetRef: firstWindow.targetRef },
      },
    }]);
    assert.equal(
      crossProcessObserve[0].error,
      undefined,
      JSON.stringify(crossProcessObserve[0]),
    );
    assert.equal(crossProcessObserve[0].result.structuredContent.ok, true);
    assert.equal(crossProcessObserve[0].result.structuredContent.observationId, undefined);
    assert.equal(crossProcessObserve[0].result.structuredContent.observationRef, undefined);

    const descriptor = decodeTargetRef(firstWindow.targetRef);
    const titleBarPoint = {
      x: descriptor.geometry.x + descriptor.geometry.width / 2,
      y: descriptor.geometry.y + 12,
    };
    const invalidRefs = [
      ["malformed", "cua-target-v1.not-json", /Malformed Computer Use targetRef/],
      [
        "overflowing-ttl",
        encodeTargetRefWithRawTimes(
          descriptor,
          "-9223372036854775808",
          "9223372036854775807",
        ),
        /Malformed Computer Use targetRef/,
      ],
      [
        "out-of-range-int64",
        encodeTargetRefWithRawTimes(
          descriptor,
          "9223372036854775808",
          "9223372036854835808",
        ),
        /Malformed Computer Use targetRef/,
      ],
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
      [
        "window-changed",
        encodeTargetRef({ ...descriptor, windowId: Number.MAX_SAFE_INTEGER }),
        /target window changed/,
      ],
      [
        "geometry-changed",
        encodeTargetRef({
          ...descriptor,
          geometry: {
            ...descriptor.geometry,
            width: descriptor.geometry.width + 1,
          },
        }),
        /target window geometry changed/,
      ],
    ];
    for (const [name, targetRef, expected] of invalidRefs) {
      const [response] = await callSwiftMcp(binaryPath, [{
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "computer.observe",
          arguments: { targetRef },
        },
      }]);
      assert.equal(response.error.code, -32602, name);
      assert.match(response.error.message, expected, name);
    }

    const leaseFaultRoot = fs.mkdtempSync(
      path.join(os.tmpdir(), "computer-use-lease-fault-"),
    );
    fs.chmodSync(leaseFaultRoot, 0o700);
    t.after(() =>
      fs.rmSync(leaseFaultRoot, { force: true, recursive: true }),
    );
    const scopeRef = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    const generation = "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB";
    for (const stage of [
      "temp-open",
      "write",
      "file-fsync",
      "rename",
      "parent-open",
      "parent-fsync",
    ]) {
      const leasePath = path.join(leaseFaultRoot, `${stage}.json`);
      fs.writeFileSync(
        leasePath,
        JSON.stringify({
          version: 1,
          generation,
          scopeRef,
          identity: {
            bundleIdentifier: descriptor.bundleIdentifier,
            pid: descriptor.pid,
            processStartedAtMs: descriptor.processStartedAtMs,
            windowId: descriptor.windowId,
            geometry: descriptor.geometry,
          },
          source: null,
          openIntent: false,
          openCommitted: false,
          requestedStop: false,
          quitTakeover: false,
          state: "ready",
          createdAtMs: Date.now(),
          updatedAtMs: Date.now(),
        }),
        { mode: 0o600 },
      );
      const faultResponses = await callSwiftMcp(
        binaryPath,
        [
          {
            id: "handshake",
            operation: "handshake",
            arguments: { protocolVersion: 1 },
          },
          {
            id: "stop",
            operation: "stop",
            arguments: { scopeRef },
          },
        ],
        ["scope-controller", "--lease-path", leasePath],
        {
          env: {
            ...process.env,
            MORPHEUS_COMPUTER_USE_SCOPE_LEASE_FAULT: stage,
          },
        },
      );
      assert.equal(faultResponses[0].ok, true, stage);
      assert.equal(faultResponses[1].ok, false, stage);
      assert.equal(faultResponses[1].code, -32020, stage);
      assert.match(faultResponses[1].error, /Injected .*Computer Use scope lease/, stage);
      assert.equal(fs.existsSync(leasePath), true, stage);
    }

    const chainRoot = fs.mkdtempSync(
      path.join(os.tmpdir(), "computer-use-real-chain-"),
    );
    fs.chmodSync(chainRoot, 0o700);
    const socketPath = path.join(chainRoot, "overlay.sock");
    let leasePath = path.join(chainRoot, "scope.json");
    let scopeController;
    const bridge = createComputerUseOverlayBridgeServer({
      socketPath,
      scopeRequest: (operation, argumentsValue) =>
        scopeController.request(operation, argumentsValue),
      overlayControllerFactory: async () => ({
        async update() {
          return { available: true, visible: true, ownerLease: 1 };
        },
        async destroy() {
          return { available: true, visible: false, destroyed: true };
        },
      }),
    });
    scopeController = createComputerUseScopeController({
      executablePath: binaryPath,
      leasePath,
      overlaySocketPath: socketPath,
    });
    t.after(async () => {
      await scopeController.forceClose();
      await bridge.close();
      fs.rmSync(chainRoot, { force: true, recursive: true });
    });
    await bridge.start();
    const chainAdmission = await scopeController.start();
    assert.equal(chainAdmission.mode, "ready");
    const chainEnv = {
      ...process.env,
      MORPHEUS_COMPUTER_USE_OVERLAY_SOCKET_PATH: socketPath,
    };
    const delayedFixture = await launchControlledWindowFixture(
      t,
      "DelayedTargetFixture",
      { reopenDelaySeconds: 9 },
    );
    const foregroundSourceFixture = await launchControlledWindowFixture(
      t,
      "ForegroundSourceFixture",
    );
    const [beforeInventoryResponse] = await callSwiftMcp(
      binaryPath,
      [{
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: { name: "computer.inventory", arguments: {} },
      }],
      ["mcp-server"],
      { env: chainEnv },
    );
    const beforeInventory =
      beforeInventoryResponse.result.structuredContent.inventory;
    const sourcePidResult = spawnSync(
      "osascript",
      [
        "-e",
        'tell application "System Events" to get unix id of first application process whose frontmost is true',
      ],
      { encoding: "utf8" },
    );
    assert.equal(sourcePidResult.status, 0, sourcePidResult.stderr);
    const sourcePid = foregroundSourceFixture.processIdentifier;
    assert.equal(Number(sourcePidResult.stdout.trim()), sourcePid);
    assert.notEqual(sourcePid, fixture.processIdentifier);
    const chainTarget = beforeInventory.apps
      .find((app) => app.processIdentifier === fixture.processIdentifier)
      ?.windows.find((window) => typeof window.targetRef === "string");
    assert.ok(chainTarget?.targetRef);

    const [startResponse] = await callSwiftMcp(
      binaryPath,
      [{
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "computer.start",
          arguments: {
            targetRef: chainTarget.targetRef,
            prepareForeground: false,
          },
        },
      }],
      ["mcp-server"],
      { env: chainEnv },
    );
    const chainScopeRef =
      startResponse.result.structuredContent.scopeRef;
    assert.equal(typeof chainScopeRef, "string");
    assert.equal(startResponse.result.structuredContent.ok, true);
    assert.equal(startResponse.result.structuredContent.permissions, undefined);

    const [observeResponse] = await callSwiftMcp(
      binaryPath,
      [{
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "computer.observe",
          arguments: { scopeRef: chainScopeRef, query: "Harmless Field" },
        },
      }],
      ["mcp-server"],
      { env: chainEnv },
    );
    const componentRef = observeResponse.result.structuredContent.matches
      ?.find((match) => typeof match.componentRef === "string")
      ?.componentRef;
    assert.equal(typeof componentRef, "string");
    assert.equal(observeResponse.result.structuredContent.ok, true);
    assert.equal(
      observeResponse.result.structuredContent.permissions,
      undefined,
    );
    const [buttonObserveResponse] = await callSwiftMcp(
      binaryPath,
      [{
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "computer.observe",
          arguments: { scopeRef: chainScopeRef, query: "Harmless Button" },
        },
      }],
      ["mcp-server"],
      { env: chainEnv },
    );
    const buttonComponentRef =
      buttonObserveResponse.result.structuredContent.matches
        ?.find((match) => typeof match.componentRef === "string")
        ?.componentRef;
    assert.equal(typeof buttonComponentRef, "string");
    const buttonBounds =
      decodeComponentRefFingerprint(buttonComponentRef).relativeBounds;
    const chainDescriptor = decodeTargetRef(chainTarget.targetRef);
    const buttonPoint = {
      x: chainDescriptor.geometry.x + buttonBounds.x + buttonBounds.width / 2,
      y: chainDescriptor.geometry.y + buttonBounds.y + buttonBounds.height / 2,
    };

    const [actResponse] = await callSwiftMcp(
      binaryPath,
      [{
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "computer.act",
          arguments: {
            scopeRef: chainScopeRef,
            action: { type: "setText", componentRef, text: "after" },
          },
        },
      }],
      ["mcp-server"],
      { env: chainEnv },
    );
    assert.equal(actResponse.error, undefined, JSON.stringify(actResponse));
    assert.equal(actResponse.result.structuredContent.status, "completed");

    const [afterObserve] = await callSwiftMcp(
      binaryPath,
      [
        {
          jsonrpc: "2.0",
          id: 1,
          method: "tools/call",
          params: {
            name: "computer.observe",
            arguments: { scopeRef: chainScopeRef, query: "after" },
          },
        },
      ],
      ["mcp-server"],
      { env: chainEnv },
    );
    assert.ok(afterObserve.result.structuredContent.matches.length > 0);
    const afterActForegroundResult = spawnSync(
      "osascript",
      [
        "-e",
        'tell application "System Events" to get unix id of first application process whose frontmost is true',
      ],
      { encoding: "utf8" },
    );
    assert.equal(
      afterActForegroundResult.status,
      0,
      afterActForegroundResult.stderr,
    );
    assert.equal(
      Number(afterActForegroundResult.stdout.trim()),
      sourcePid,
    );

    const [backgroundAxClick] = await callSwiftMcp(
      binaryPath,
      [{
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "computer.act",
          arguments: {
            scopeRef: chainScopeRef,
            action: { type: "click", x: buttonPoint.x, y: buttonPoint.y },
          },
        },
      }],
      ["mcp-server"],
      { env: chainEnv },
    );
    assert.equal(backgroundAxClick.error, undefined, JSON.stringify(backgroundAxClick));
    assert.equal(backgroundAxClick.result.structuredContent.status, "completed");
    assert.equal(backgroundAxClick.result.structuredContent.activation, undefined);
    const afterAxClickForeground = spawnSync(
      "osascript",
      [
        "-e",
        'tell application "System Events" to get unix id of first application process whose frontmost is true',
      ],
      { encoding: "utf8" },
    );
    assert.equal(afterAxClickForeground.status, 0, afterAxClickForeground.stderr);
    assert.equal(Number(afterAxClickForeground.stdout.trim()), sourcePid);

    const blankPoint = {
      x: chainDescriptor.geometry.x + chainDescriptor.geometry.width - 30,
      y: chainDescriptor.geometry.y + chainDescriptor.geometry.height - 60,
    };
    const [backgroundCoordinateClick] = await callSwiftMcp(
      binaryPath,
      [{
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "computer.act",
          arguments: {
            scopeRef: chainScopeRef,
            action: { type: "click", x: blankPoint.x, y: blankPoint.y },
          },
        },
      }],
      ["mcp-server"],
      { env: chainEnv },
    );
    assert.equal(
      backgroundCoordinateClick.error,
      undefined,
      JSON.stringify(backgroundCoordinateClick),
    );
    assert.equal(
      backgroundCoordinateClick.result.structuredContent.status,
      "completed",
    );
    assert.equal(
      backgroundCoordinateClick.result.structuredContent.activation.activated,
      true,
    );
    const foregroundClickResult = spawnSync(
      "osascript",
      [
        "-e",
        'tell application "System Events" to get unix id of first application process whose frontmost is true',
      ],
      { encoding: "utf8" },
    );
    assert.equal(foregroundClickResult.status, 0, foregroundClickResult.stderr);
    assert.equal(
      Number(foregroundClickResult.stdout.trim()),
      fixture.processIdentifier,
    );
    const [foregroundCoordinateClick] = await callSwiftMcp(
      binaryPath,
      [{
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "computer.act",
          arguments: {
            scopeRef: chainScopeRef,
            action: { type: "click", x: blankPoint.x, y: blankPoint.y },
          },
        },
      }],
      ["mcp-server"],
      { env: chainEnv },
    );
    assert.equal(
      foregroundCoordinateClick.error,
      undefined,
      JSON.stringify(foregroundCoordinateClick),
    );
    assert.equal(foregroundCoordinateClick.result.structuredContent.status, "completed");
    assert.equal(
      foregroundCoordinateClick.result.structuredContent.activation.activated,
      false,
    );
    await focusControlledWindowFixture(sourcePid);
    const [backgroundAxClickAfterFallback] = await callSwiftMcp(
      binaryPath,
      [{
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "computer.act",
          arguments: {
            scopeRef: chainScopeRef,
            action: { type: "click", x: buttonPoint.x, y: buttonPoint.y },
          },
        },
      }],
      ["mcp-server"],
      { env: chainEnv },
    );
    assert.equal(
      backgroundAxClickAfterFallback.error,
      undefined,
      JSON.stringify(backgroundAxClickAfterFallback),
    );
    assert.equal(
      backgroundAxClickAfterFallback.result.structuredContent.status,
      "completed",
    );
    assert.equal(
      backgroundAxClickAfterFallback.result.structuredContent.activation,
      undefined,
    );

    const originalControllerGeneration = chainAdmission.controllerGeneration;
    await scopeController.forceClose();
    scopeController = createComputerUseScopeController({
      executablePath: binaryPath,
      leasePath,
      overlaySocketPath: socketPath,
    });
    const recoveredAdmission = await scopeController.start();
    assert.equal(recoveredAdmission.mode, "recovery-blocked");
    assert.notEqual(
      recoveredAdmission.controllerGeneration,
      originalControllerGeneration,
    );
    const [recoveredObserveResponse, recoveredActResponse, blockedStartResponse] =
      await callSwiftMcp(
        binaryPath,
        [
          {
            jsonrpc: "2.0",
            id: 1,
            method: "tools/call",
            params: {
              name: "computer.observe",
              arguments: { scopeRef: chainScopeRef },
            },
          },
          {
            jsonrpc: "2.0",
            id: 2,
            method: "tools/call",
            params: {
              name: "computer.act",
              arguments: {
                scopeRef: chainScopeRef,
                action: { type: "setText", text: "must-not-run", query: "after" },
              },
            },
          },
          {
            jsonrpc: "2.0",
            id: 3,
            method: "tools/call",
            params: {
              name: "computer.start",
              arguments: {
                targetRef: chainTarget.targetRef,
                prepareForeground: false,
              },
            },
          },
        ],
        ["mcp-server"],
        { env: chainEnv },
      );
    assert.equal(
      recoveredObserveResponse.result.structuredContent.recoveryOnly,
      true,
    );
    assert.equal(recoveredObserveResponse.result.structuredContent.ok, true);
    assert.equal(
      recoveredObserveResponse.result.structuredContent.permissions,
      undefined,
    );
    assert.equal(recoveredActResponse.error.code, -32010);
    assert.equal(blockedStartResponse.error.code, -32010);

    const [stopResponse] = await callSwiftMcp(
      binaryPath,
      [{
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "computer.stop",
          arguments: { scopeRef: chainScopeRef },
        },
      }],
      ["mcp-server"],
      { env: chainEnv },
    );
    assert.equal(stopResponse.result.structuredContent.state, "stopped");
    assert.equal(stopResponse.result.structuredContent.ok, true);

    const [repeatedStopResponse] = await callSwiftMcp(
      binaryPath,
      [{
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "computer.stop",
          arguments: { scopeRef: chainScopeRef },
        },
      }],
      ["mcp-server"],
      { env: chainEnv },
    );
    assert.equal(repeatedStopResponse.result.structuredContent.ok, true);
    assert.equal(
      repeatedStopResponse.result.structuredContent.terminal,
      true,
    );

    await focusControlledWindowFixture(sourcePid);
    const [delayedInventoryResponse] = await callSwiftMcp(
      binaryPath,
      [{
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "computer.inventory",
          arguments: { bundle: delayedFixture.bundleIdentifier },
        },
      }],
      ["mcp-server"],
      { env: chainEnv },
    );
    const delayedTarget =
      delayedInventoryResponse.result.structuredContent.inventory.apps
        .flatMap((app) => app.windows)
        .find((window) => typeof window.targetRef === "string");
    assert.ok(delayedTarget?.targetRef);
    const [delayedStartResponse] = await callSwiftMcp(
      binaryPath,
      [{
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "computer.start",
          arguments: {
            targetRef: delayedTarget.targetRef,
            prepareForeground: true,
          },
        },
      }],
      ["mcp-server"],
      { env: chainEnv },
    );
    const delayedScopeRef =
      delayedStartResponse.result.structuredContent.scopeRef;
    assert.equal(delayedStartResponse.result.structuredContent.state, "ready");
    assert.equal(delayedStartResponse.result.structuredContent.openIntent, false);
    assert.equal(delayedStartResponse.result.structuredContent.openCommitted, false);
    const delayedStartForegroundResult = spawnSync(
      "osascript",
      [
        "-e",
        'tell application "System Events" to get unix id of first application process whose frontmost is true',
      ],
      { encoding: "utf8" },
    );
    assert.equal(delayedStartForegroundResult.status, 0);
    assert.equal(Number(delayedStartForegroundResult.stdout.trim()), sourcePid);
    const [delayedStopResponse] = await callSwiftMcp(
      binaryPath,
      [{
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "computer.stop",
          arguments: { scopeRef: delayedScopeRef },
        },
      }],
      ["mcp-server"],
      { env: chainEnv },
    );
    assert.equal(
      delayedStopResponse.error,
      undefined,
      JSON.stringify(delayedStopResponse),
    );
    assert.equal(delayedStopResponse.result.structuredContent.state, "stopped");
    assert.equal(delayedStopResponse.result.structuredContent.terminal, true);
    assert.equal(delayedStopResponse.result.structuredContent.cleanup, undefined);

    await scopeController.forceClose();
    leasePath = path.join(chainRoot, "quit-scope.json");
    scopeController = createComputerUseScopeController({
      executablePath: binaryPath,
      leasePath,
      overlaySocketPath: socketPath,
    });
    assert.equal((await scopeController.start()).mode, "ready");
    const quitFixture = await launchControlledWindowFixture(
      t,
      "QuitTargetFixture",
    );
    const quitSourceFixture = await launchControlledWindowFixture(
      t,
      "QuitSourceFixture",
    );
    const quitInitialSourceFocused = spawnSync(
      "osascript",
      [
        "-e",
        `tell application "System Events" to set frontmost of first process whose unix id is ${quitSourceFixture.processIdentifier} to true`,
      ],
      { encoding: "utf8" },
    );
    assert.equal(
      quitInitialSourceFocused.status,
      0,
      quitInitialSourceFocused.stderr,
    );
    let quitInitialForegroundPid = null;
    const quitInitialForegroundDeadline = Date.now() + 3_000;
    while (
      quitInitialForegroundPid !== quitSourceFixture.processIdentifier &&
      Date.now() < quitInitialForegroundDeadline
    ) {
      const foregroundPidResult = spawnSync(
        "osascript",
        [
          "-e",
          'tell application "System Events" to get unix id of first application process whose frontmost is true',
        ],
        { encoding: "utf8" },
      );
      quitInitialForegroundPid = foregroundPidResult.status === 0
        ? Number(foregroundPidResult.stdout.trim())
        : null;
      if (quitInitialForegroundPid !== quitSourceFixture.processIdentifier) {
        await new Promise((resolve) => setTimeout(resolve, 100));
      }
    }
    assert.equal(
      quitInitialForegroundPid,
      quitSourceFixture.processIdentifier,
    );
    assert.notEqual(quitInitialForegroundPid, quitFixture.processIdentifier);
    const [quitInventoryResponse] = await callSwiftMcp(
      binaryPath,
      [{
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "computer.inventory",
          arguments: { bundle: quitFixture.bundleIdentifier },
        },
      }],
      ["mcp-server"],
      { env: chainEnv },
    );
    const quitTarget =
      quitInventoryResponse.result.structuredContent.inventory.apps
        .flatMap((app) => app.windows)
        .find((window) => typeof window.targetRef === "string");
    assert.ok(quitTarget?.targetRef);
    const [quitStartResponse] = await callSwiftMcp(
      binaryPath,
      [{
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "computer.start",
          arguments: {
            targetRef: quitTarget.targetRef,
            prepareForeground: true,
          },
        },
      }],
      ["mcp-server"],
      { env: chainEnv },
    );
    assert.equal(quitStartResponse.result.structuredContent.state, "ready");
    assert.equal(quitStartResponse.result.structuredContent.openIntent, false);
    assert.equal(quitStartResponse.result.structuredContent.openCommitted, false);
    const quitScopeRef = quitStartResponse.result.structuredContent.scopeRef;
    assert.equal(readScopeAuthority(leasePath).state, "ready");
    const quitStartForegroundResult = spawnSync(
      "osascript",
      [
        "-e",
        'tell application "System Events" to get unix id of first application process whose frontmost is true',
      ],
      { encoding: "utf8" },
    );
    assert.equal(quitStartForegroundResult.status, 0);
    assert.equal(
      Number(quitStartForegroundResult.stdout.trim()),
      quitSourceFixture.processIdentifier,
    );
    const quitTakeover = await scopeController.prepareQuitTakeover();
    assert.equal(quitTakeover.acknowledged, true);
    assert.equal(quitTakeover.terminal, true);
    assert.equal(quitTakeover.recoveryRequired, false);
    assert.equal(quitTakeover.disposition, "terminal-clean");
    assert.equal(quitTakeover.preparation.flushed, true);
    assert.equal(quitTakeover.preparation.takeoverDurable, true);
    assert.equal(quitTakeover.preparation.recoveryRequired, false);
    assert.deepEqual(
      await scopeController.closeAfterTakeover(quitTakeover),
      {
        closed: true,
        disposition: "terminal-clean",
      },
    );
    fs.rmSync(leasePath, { force: true });
    await focusControlledWindowFixture(sourcePid);

    const syntheticCleanupIdentity = {
      bundleIdentifier: descriptor.bundleIdentifier,
      pid: descriptor.pid,
      processStartedAtMs: descriptor.processStartedAtMs,
      windowId: descriptor.windowId,
      geometry: descriptor.geometry,
    };
    const syntheticCleanupSource = {
      ...syntheticCleanupIdentity,
      identityKind: "window",
    };
    const quitEnvelope = {
      cleanupGuard: {
        identity: syntheticCleanupIdentity,
        source: syntheticCleanupSource,
      },
    };
    const legacyScopeRef =
      "CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC";
    const legacyRecord = {
      version: 1,
      generation: "DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDD",
      scopeRef: legacyScopeRef,
      identity: quitEnvelope.cleanupGuard.identity,
      source: quitEnvelope.cleanupGuard.source,
      openIntent: true,
      openCommitted: true,
      openCommittedAtMs: Date.now() - 1_000,
      requestedStop: true,
      requestedStopAtMs: Date.now() - 500,
      quitTakeover: false,
      state: "stopping",
      createdAtMs: Date.now() - 2_000,
      updatedAtMs: Date.now() - 500,
    };
    fs.writeFileSync(leasePath, JSON.stringify(legacyRecord), { mode: 0o600 });
    scopeController = createComputerUseScopeController({
      executablePath: binaryPath,
      leasePath,
      overlaySocketPath: socketPath,
    });
    const unsafeLegacyAdmission = await scopeController.start();
    assert.equal(unsafeLegacyAdmission.mode, "recovery-blocked");
    assert.equal(
      (await scopeController.request("prepareRestart", {})).blocked,
      true,
    );
    assert.equal(readScopeLease(leasePath).version, 1);
    await scopeController.forceClose();

    const incompleteLegacySource = { ...legacyRecord.source };
    delete incompleteLegacySource.processStartedAtMs;
    fs.writeFileSync(
      leasePath,
      JSON.stringify({
        ...legacyRecord,
        quitTakeover: true,
        source: incompleteLegacySource,
      }),
      { mode: 0o600 },
    );
    scopeController = createComputerUseScopeController({
      executablePath: binaryPath,
      leasePath,
      overlaySocketPath: socketPath,
    });
    const incompleteLegacyAdmission = await scopeController.start();
    assert.equal(incompleteLegacyAdmission.mode, "recovery-blocked");
    assert.equal(readScopeLease(leasePath).version, 1);
    await scopeController.forceClose();

    fs.writeFileSync(
      leasePath,
      JSON.stringify({ ...legacyRecord, quitTakeover: true }),
      { mode: 0o600 },
    );
    scopeController = createComputerUseScopeController({
      executablePath: binaryPath,
      leasePath,
      overlaySocketPath: socketPath,
    });
    const migratedLegacyAdmission = await scopeController.start();
    assert.equal(migratedLegacyAdmission.mode, "ready");
    assert.equal(readScopeLease(leasePath).version, 2);
    assert.equal(readScopeLease(leasePath).authority, null);
    assert.equal(
      readScopeLease(leasePath).cleanupGuard.originalScopeRef,
      legacyScopeRef,
    );
    assert.equal(
      (await scopeController.request("observe", {
        scopeRef: legacyScopeRef,
      })).state,
      "stopped",
    );
    await scopeController.forceClose();
    fs.rmSync(leasePath, { force: true });

    const suspendedScopeRef =
      "EEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEE";
    fs.writeFileSync(
      leasePath,
      JSON.stringify({
        version: 2,
        authority: null,
        terminalTombstone: {
          scopeRef: suspendedScopeRef,
          stoppedAtMs: Date.now() - 1_000,
        },
        cleanupGuard: {
          version: 1,
          originalScopeRef: suspendedScopeRef,
          status: "unresolved",
          state: "reconciliation",
          identity: quitEnvelope.cleanupGuard.identity,
          source: quitEnvelope.cleanupGuard.source,
          sourceStatus: "captured",
          openCommittedAtMs: Date.now() - 2_000,
          quitTakeover: false,
          createdAtMs: Date.now() - 2_000,
          updatedAtMs: Date.now() - 1_000,
          pollDeadlineAtMs: Date.now() - 1,
          pollingStatus: "suspended",
          reason: "expired-unobserved",
        },
        updatedAtMs: Date.now(),
      }),
      { mode: 0o600 },
    );
    scopeController = createComputerUseScopeController({
      executablePath: binaryPath,
      leasePath,
      overlaySocketPath: socketPath,
    });
    assert.equal((await scopeController.start()).mode, "ready");
    const guardedAxFixture = await launchControlledWindowFixture(
      t,
      "GuardedAxFixture",
    );
    const [guardedInventory] = await callSwiftMcp(
      binaryPath,
      [{
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "computer.inventory",
          arguments: { bundle: guardedAxFixture.bundleIdentifier },
        },
      }],
      ["mcp-server"],
      { env: chainEnv },
    );
    const guardedTarget = guardedInventory.result.structuredContent.inventory.apps
      .flatMap((app) => app.windows)
      .find((window) => typeof window.targetRef === "string");
    assert.ok(guardedTarget?.targetRef);
    const [guardedStart] = await callSwiftMcp(
      binaryPath,
      [{
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "computer.start",
          arguments: {
            targetRef: guardedTarget.targetRef,
            prepareForeground: false,
          },
        },
      }],
      ["mcp-server"],
      { env: chainEnv },
    );
    assert.equal(guardedStart.result.structuredContent.ok, true);
    assert.equal(
      guardedStart.result.structuredContent.foregroundDisabled,
      true,
    );
    assert.equal(
      guardedStart.result.structuredContent.cleanup.status,
      "unresolved",
    );
    const guardedScopeRef =
      guardedStart.result.structuredContent.scopeRef;
    assert.equal(readScopeAuthority(leasePath).foregroundDisabled, true);
    const [guardedObserve] = await callSwiftMcp(
      binaryPath,
      [{
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "computer.observe",
          arguments: {
            scopeRef: guardedScopeRef,
            query: "Harmless Field",
          },
        },
      }],
      ["mcp-server"],
      { env: chainEnv },
    );
    const guardedComponentRef =
      guardedObserve.result.structuredContent.matches
        ?.find((match) => typeof match.componentRef === "string")
        ?.componentRef;
    assert.equal(
      typeof guardedComponentRef,
      "string",
      JSON.stringify(guardedObserve.result.structuredContent),
    );
    const [guardedAxAct, guardedForegroundAct, guardedMismatchedQuery] =
      await callSwiftMcp(
      binaryPath,
      [
        {
          jsonrpc: "2.0",
          id: 1,
          method: "tools/call",
          params: {
            name: "computer.act",
            arguments: {
              scopeRef: guardedScopeRef,
              action: {
                type: "setText",
                componentRef: guardedComponentRef,
                text: "guarded-ax",
              },
            },
          },
        },
        {
          jsonrpc: "2.0",
          id: 2,
          method: "tools/call",
          params: {
            name: "computer.act",
            arguments: {
              scopeRef: guardedScopeRef,
              action: { type: "key", key: "return" },
            },
          },
        },
        {
          jsonrpc: "2.0",
          id: 3,
          method: "tools/call",
          params: {
            name: "computer.act",
            arguments: {
              scopeRef: guardedScopeRef,
              action: {
                type: "setText",
                componentRef: guardedComponentRef,
                query: "Different Writable Element",
                text: "must-not-dispatch",
              },
            },
          },
        },
      ],
      ["mcp-server"],
      { env: chainEnv },
    );
    assert.equal(guardedAxAct.result.structuredContent.status, "completed");
    assert.equal(guardedForegroundAct.error.code, -32013);
    assert.equal(guardedMismatchedQuery.error.code, -32013);
    assert.equal(
      (await scopeController.request("stop", {
        scopeRef: guardedScopeRef,
      })).terminal,
      true,
    );
    const guardedCompatibilityStart = await scopeController.request("start", {
      targetRef: guardedTarget.targetRef,
      prepareForeground: true,
    });
    assert.equal(guardedCompatibilityStart.state, "ready");
    assert.equal(guardedCompatibilityStart.openIntent, false);
    assert.equal(guardedCompatibilityStart.openCommitted, false);
    assert.equal(guardedCompatibilityStart.foregroundDisabled, true);
    assert.equal(
      (await scopeController.request("stop", {
        scopeRef: guardedCompatibilityStart.scopeRef,
      })).terminal,
      true,
    );
    const guardedRestart = await scopeController.request("prepareRestart", {});
    assert.equal(guardedRestart.blocked, false);
    assert.equal(guardedRestart.cleanupHandoffDurable, true);
    assert.equal(readScopeLease(leasePath).cleanupGuard.status, "unresolved");
    await scopeController.forceClose();
    fs.rmSync(leasePath, { force: true });

    fs.writeFileSync(leasePath, "{\"version\":1,\"state\":\"ready\"}", {
      mode: 0o600,
    });
    scopeController = createComputerUseScopeController({
      executablePath: binaryPath,
      leasePath,
      overlaySocketPath: socketPath,
    });
    const corruptAdmission = await scopeController.start();
    assert.equal(corruptAdmission.mode, "recovery-blocked");
    assert.equal(corruptAdmission.recovery.status, "reconciliation");
    assert.equal(corruptAdmission.recovery.leaseReadable, false);

    await scopeController.forceClose();
    const validEmptyEnvelope = {
      version: 2,
      authority: null,
      terminalTombstone: null,
      cleanupGuard: null,
      updatedAtMs: Date.now(),
    };
    const unavailableCleanup = {
      ...quitEnvelope.cleanupGuard,
      source: null,
      sourceStatus: "unavailable",
    };
    const missingUnavailableSource = { ...unavailableCleanup };
    delete missingUnavailableSource.source;
    const malformedV2Records = [
      { ...validEmptyEnvelope, authority: true },
      { ...validEmptyEnvelope, terminalTombstone: [] },
      { ...validEmptyEnvelope, cleanupGuard: "garbage" },
      {
        version: 2,
        authority: null,
        terminalTombstone: null,
        updatedAtMs: Date.now(),
      },
      { ...validEmptyEnvelope, cleanupGuard: missingUnavailableSource },
      {
        ...validEmptyEnvelope,
        cleanupGuard: { ...unavailableCleanup, source: false },
      },
    ];
    for (const [index, malformed] of malformedV2Records.entries()) {
      fs.writeFileSync(leasePath, JSON.stringify(malformed), { mode: 0o600 });
      scopeController = createComputerUseScopeController({
        executablePath: binaryPath,
        leasePath,
        overlaySocketPath: socketPath,
      });
      const malformedAdmission = await scopeController.start();
      assert.equal(malformedAdmission.mode, "recovery-blocked", index);
      assert.equal(
        malformedAdmission.recovery.status,
        "reconciliation",
        index,
      );
      assert.equal(malformedAdmission.recovery.leaseReadable, false, index);
      await scopeController.forceClose();
    }
    fs.rmSync(leasePath, { force: true });
    const [faultStartInventoryResponse] = await callSwiftMcp(
      binaryPath,
      [{
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "computer.inventory",
          arguments: { bundle: fixture.bundleIdentifier },
        },
      }],
      ["mcp-server"],
      { env: chainEnv },
    );
    const faultStartTarget =
      faultStartInventoryResponse.result.structuredContent.inventory.apps
        .flatMap((app) => app.windows)
        .find((window) => typeof window.targetRef === "string");
    assert.ok(faultStartTarget?.targetRef);
    for (const stage of ["parent-open", "parent-fsync"]) {
      scopeController = createComputerUseScopeController({
        executablePath: binaryPath,
        leasePath,
        overlaySocketPath: socketPath,
        environment: {
          ...process.env,
          MORPHEUS_COMPUTER_USE_SCOPE_LEASE_FAULT: stage,
        },
      });
      const injectedAdmission = await scopeController.start();
      assert.equal(injectedAdmission.mode, "ready", stage);
      const [failedStart] = await callSwiftMcp(
        binaryPath,
        [{
          jsonrpc: "2.0",
          id: 1,
          method: "tools/call",
          params: {
            name: "computer.start",
            arguments: {
              targetRef: faultStartTarget.targetRef,
              prepareForeground: false,
            },
          },
        }],
        ["mcp-server"],
        { env: chainEnv },
      );
      assert.equal(failedStart.error.code, -32020, stage);
      const restartGate = await scopeController.request("prepareRestart", {});
      assert.equal(restartGate.blocked, true, stage);
      assert.equal(restartGate.recovery.status, "reconciliation", stage);
      const persistedScopeRef = readScopeAuthority(leasePath).scopeRef;
      const [secondStart] = await callSwiftMcp(
        binaryPath,
        [{
          jsonrpc: "2.0",
          id: 1,
          method: "tools/call",
          params: {
            name: "computer.start",
            arguments: {
              targetRef: faultStartTarget.targetRef,
              prepareForeground: false,
            },
          },
        }],
        ["mcp-server"],
        { env: chainEnv },
      );
      assert.equal(secondStart.error.code, -32010, stage);
      await scopeController.forceClose();

      scopeController = createComputerUseScopeController({
        executablePath: binaryPath,
        leasePath,
        overlaySocketPath: socketPath,
      });
      const restartedAdmission = await scopeController.start();
      assert.equal(restartedAdmission.mode, "recovery-blocked", stage);
      assert.equal(
        restartedAdmission.recovery.scopeRef,
        persistedScopeRef,
        stage,
      );
      const stopped = await scopeController.request("stop", {
        scopeRef: persistedScopeRef,
      });
      assert.equal(stopped.state, "stopped", stage);
      await scopeController.forceClose();
      fs.rmSync(leasePath, { force: true });
    }
  }
});

test("tracked development launcher builds a missing helper and rebuilds stale Swift source", async (t) => {
  if (process.platform !== "darwin") {
    t.skip("Swift native Computer Use helper is macOS-only");
    return;
  }
  if (!findSwiftc()) {
    t.skip("swiftc is not available");
    return;
  }

  const previous = fs.existsSync(developmentHelperPath)
    ? {
        data: fs.readFileSync(developmentHelperPath),
        mode: fs.statSync(developmentHelperPath).mode,
      }
    : null;
  t.after(() => {
    fs.rmSync(developmentHelperPath, { force: true });
    if (previous) {
      fs.mkdirSync(path.dirname(developmentHelperPath), { recursive: true });
      fs.writeFileSync(developmentHelperPath, previous.data, {
        mode: previous.mode,
      });
    }
  });

  fs.rmSync(developmentHelperPath, { force: true });
  const firstResponses = await callSwiftMcp(
    developmentHelperLauncherPath,
    [{ jsonrpc: "2.0", id: 1, method: "initialize", params: {} }],
    ["run"],
  );
  assert.equal(firstResponses[0].result.serverInfo.name, "morpheus-computer-use");
  assert.equal(fs.statSync(developmentHelperPath).isFile(), true);
  const firstInode = fs.statSync(developmentHelperPath).ino;

  fs.utimesSync(developmentHelperPath, new Date(0), new Date(0));
  const secondResponses = await callSwiftMcp(
    developmentHelperLauncherPath,
    [{ jsonrpc: "2.0", id: 1, method: "initialize", params: {} }],
    ["run"],
  );
  assert.equal(secondResponses[0].result.serverInfo.name, "morpheus-computer-use");
  const rebuilt = fs.statSync(developmentHelperPath);
  assert.notEqual(rebuilt.ino, firstInode);
  assert.ok(rebuilt.mtimeMs >= fs.statSync(nativeSourcePath).mtimeMs);

  const packageJson = JSON.parse(
    fs.readFileSync(path.join(repoRoot, "apps", "root-worker-prototype", "package.json")),
  );
  assert.equal(packageJson.scripts.predev, "pnpm run build:computer-use-helper");
  assert.equal(packageJson.scripts.prebuild, "pnpm run build:computer-use-helper");
  assert.equal(packageJson.scripts.prestart, "pnpm run build:computer-use-helper");
  assert.equal(
    packageJson.scripts["build:computer-use-helper"],
    "node ../../scripts/computer-use-helper.mjs build",
  );
});

test("development helper platform gate skips standard hooks and launch outside macOS", async () => {
  const helperModule = await import(
    `${pathToFileURL(developmentHelperLauncherPath).href}?platform-gate-test`
  );

  for (const platform of ["linux", "win32"]) {
    let spawnCalls = 0;
    const buildResult = helperModule.buildComputerUseHelper({
      platform,
      spawnSyncImpl() {
        spawnCalls += 1;
        return { status: 0 };
      },
    });
    assert.deepEqual(buildResult, {
      status: "skipped",
      reason: "macOS-only",
    });
    assert.equal(spawnCalls, 0);
    assert.throws(
      () =>
        helperModule.launchComputerUseHelper({
          platform,
          spawnSyncImpl() {
            spawnCalls += 1;
            return { status: 0 };
          },
          spawnImpl() {
            spawnCalls += 1;
          },
        }),
      (error) => error.code === "computer-use-platform-unsupported",
    );
    assert.equal(spawnCalls, 0);
  }

  const calls = [];
  const buildResult = helperModule.buildComputerUseHelper({
    platform: "darwin",
    spawnSyncImpl(command, args, options) {
      calls.push({ command, args, options });
      return { status: 0 };
    },
  });
  assert.equal(buildResult.status, "built");
  assert.match(calls[0].command, /build-computer-use-helper\.sh$/);

  const fakeChild = {};
  const launched = helperModule.launchComputerUseHelper({
    platform: "darwin",
    spawnSyncImpl(command, args, options) {
      calls.push({ command, args, options });
      return { status: 0 };
    },
    spawnImpl(command, args, options) {
      calls.push({ command, args, options });
      return fakeChild;
    },
  });
  assert.equal(launched, fakeChild);
  assert.match(calls.at(-1).command, /root-worker-computer-use$/);
  assert.deepEqual(calls.at(-1).args, ["mcp-server"]);
  assert.deepEqual(calls.at(-1).options, { stdio: "inherit" });
});

test("development helper wrapper forwards termination and preserves the child signal exit", async (t) => {
  if (process.platform === "win32") {
    t.skip("POSIX signal forwarding");
    return;
  }
  const helperUrl = pathToFileURL(developmentHelperLauncherPath).href;
  const fixture = `
    import { spawn } from "node:child_process";
    import { mirrorChildLifecycle } from ${JSON.stringify(helperUrl)};
    const child = spawn(process.execPath, ["-e", "setInterval(() => {}, 1000)"], {
      stdio: "ignore",
    });
    const lifecycle = mirrorChildLifecycle(child);
    process.stdout.write("ready\\n");
    await lifecycle;
  `;
  const wrapper = spawn(process.execPath, ["--input-type=module", "-e", fixture], {
    detached: true,
    stdio: ["ignore", "pipe", "pipe"],
  });
  const killProcessGroup = () => {
    try {
      process.kill(-wrapper.pid, "SIGKILL");
    } catch (error) {
      if (error.code !== "ESRCH") {
        throw error;
      }
    }
  };
  t.after(killProcessGroup);
  let stderr = "";
  wrapper.stderr.on("data", (chunk) => {
    stderr += chunk;
  });
  await new Promise((resolve, reject) => {
    let timeout;
    const cleanup = () => {
      clearTimeout(timeout);
      wrapper.off("error", onError);
      wrapper.stdout.off("data", onData);
    };
    const onError = (error) => {
      cleanup();
      reject(error);
    };
    const onData = (chunk) => {
      cleanup();
      try {
        assert.equal(chunk.toString(), "ready\n");
        resolve();
      } catch (error) {
        reject(error);
      }
    };
    timeout = setTimeout(() => {
      cleanup();
      reject(new Error("wrapper did not become ready"));
    }, 5_000);
    wrapper.once("error", onError);
    wrapper.stdout.once("data", onData);
  });
  wrapper.kill("SIGTERM");
  const [code, signal] = await new Promise((resolve, reject) => {
    let timeout;
    const cleanup = () => {
      clearTimeout(timeout);
      wrapper.off("error", onError);
      wrapper.off("exit", onExit);
    };
    const onError = (error) => {
      cleanup();
      reject(error);
    };
    const onExit = (exitCode, exitSignal) => {
      cleanup();
      resolve([exitCode, exitSignal]);
    };
    timeout = setTimeout(() => {
      cleanup();
      reject(new Error(`wrapper did not exit after SIGTERM: ${stderr}`));
    }, 5_000);
    wrapper.once("error", onError);
    wrapper.once("exit", onExit);
  });
  assert.equal(code, null, stderr);
  assert.equal(signal, "SIGTERM", stderr);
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
  assert.equal(output.staleSourceProcessMatches, false);
  assert.equal(
    typeof output.staleSourceFact.processStartedAtMs,
    "number",
  );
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
  assert.equal(output.activationOutcomes.success.status, "completed");
  assert.equal(output.activationOutcomes.permission.status, "permission-denied");
  assert.equal(output.activationOutcomes.timeout.status, "timeout");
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
  assert.equal(output.fakeTimeout.exited, false);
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
  assert.equal(output.contractSamples.act.observation, undefined);
  assert.equal(output.contractSamples.act.permissions, undefined);
  assert.equal(output.contractSamples.act.execution.mode, undefined);
  assert.equal(output.contractSamples.act.execution.dispatch, "unsupported");
  assert.equal(output.contractSamples.act.execution.executed, false);
  assert.equal(output.contractSamples.act.result.control.category, "text-input");
  assert.equal(output.contractSamples.act.result.control.bounds, undefined);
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
});
