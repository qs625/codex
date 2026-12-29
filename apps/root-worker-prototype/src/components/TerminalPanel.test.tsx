import test from "node:test";
import assert from "node:assert/strict";
import ts from "typescript";
import {
  assertCssDeclarations,
  readCss,
} from "../test/cssSource";
import {
  assertCompactAbsent,
  assertCompactContains,
  assertCompactSequence,
  assertIdentifiersAbsent,
  assertMarkerOrder,
  compactText,
  findNodes,
  jsxByClassName,
  jsxElements,
  jsxPropExpression,
  namedCalls,
  parseSourceFile,
  variableInitializer,
} from "../test/tsxSource";

const terminalFile = parseSourceFile(new URL("./TerminalPanel.tsx", import.meta.url));
const terminalPanelSource = () => terminalFile.text;
const stylesFile = readCss(new URL("../styles.css", import.meta.url));

// Whitespace-insensitive source markers. The terminal wiring tests assert on
// statement ORDER inside long effects; matching on a whitespace-normalized
// copy keeps that intent without depending on line breaks or indentation
// (reflowing the effect must not fail the suite).
// Build a whitespace-flexible matcher for a source snippet: every run of
// whitespace in the needle matches any whitespace run in the source, so
// reformatting the effect does not break the assertion.
function flexiblePattern(needle: string): RegExp {
  const parts = needle.split(/\s+/).filter(Boolean).map((part) =>
    part.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"),
  );
  return new RegExp(parts.join("\\s+"));
}
function sourceIndex(source: string, needle: string, fromIndex = 0): number {
  const match = flexiblePattern(needle).exec(source.slice(fromIndex));
  assert.notEqual(match, null, `Expected source to contain ${JSON.stringify(needle)}`);
  return fromIndex + match!.index;
}
function sourceSlice(source: string, start: string, end: string, fromIndex = 0): string {
  const from = sourceIndex(source, start, fromIndex);
  const to = sourceIndex(source, end, from);
  return source.slice(from, to);
}

// The mount effect that creates the xterm instance and wires its input: the
// outermost arrow that mentions the xterm subscriptions.
function xtermMountEffect() {
  const candidates = findNodes(terminalFile, ts.isArrowFunction).filter((fn) =>
    compactText(fn).includes("dataSubscription=terminal.onData"),
  );
  assert.ok(candidates.length > 0, "xterm mount effect");
  return candidates.reduce((widest, candidate) =>
    candidate.getWidth() > widest.getWidth() ? candidate : widest,
  );
}

test("TerminalPanel header uses the compact single-title panel style", () => {
  const headers = jsxByClassName(terminalFile, "header", "panel-content-header terminal-header");
  assert.equal(headers.length, 1, "single compact panel header");
  assertIdentifiersAbsent(terminalFile, ["panel-eyebrow"]);
  assert.equal(
    findNodes(terminalFile, ts.isJsxElement).some(
      (element) =>
        element.openingElement.tagName.getText() === "p" &&
        element.openingElement.attributes.properties.some(
          (property) =>
            ts.isJsxAttribute(property) &&
            property.name.getText() === "title" &&
            property.initializer?.getText().replace(/\s+/g, "") === "{activeTab?.cwd}",
        ),
    ),
    false,
    "no cwd subtitle paragraph",
  );
});

test("TerminalPanel attaches xterm input forwarding before replay writes", () => {
  // Ordering inside the xterm mount effect: subscribe input, restore the PTY
  // size, write the replay, then fit to the current viewport.
  const mount = xtermMountEffect();
  assertCompactSequence(mount, [
    "dataSubscription = terminal.onData",
    "binarySubscription = terminal.onBinary",
    "resizeToRecordedReplaySize()",
    "decodeBase64(mountedTab.replayBase64)",
    "shouldReplayAtRecordedSize",
  ]);
  assertCompactContains(mount, "if (shouldReplayAtRecordedSize) { sendSize();");
});

test("TerminalPanel gates xterm input forwarding behind the replay state", () => {
  const mount = xtermMountEffect();
  // Both xterm input subscriptions check the replay gate before writing.
  const gatedHandlers = findNodes(mount, ts.isArrowFunction).filter((fn) => {
    const body = compactText(fn);
    return body.includes("gate.isReplaying()") &&
      (body.includes("encodeUtf8(data)") || body.includes("encodeBinary(data)"));
  });
  assert.ok(gatedHandlers.length >= 2, "onData and onBinary are both replay-gated");
  for (const handler of gatedHandlers) {
    assertCompactSequence(handler, ["gate.isReplaying()", "return", "activeTabRuntimeRef.current"]);
  }
  // Both input subscriptions are the replay-gated ones.
  for (const marker of ["encodeUtf8(data)", "encodeBinary(data)"]) {
    assert.ok(
      gatedHandlers.some((handler) => compactText(handler).includes(marker.replace(/\s+/g, ""))),
      `${marker} handler is gated`,
    );
  }
});

test("TerminalPanel releases the replay gate only from xterm write callbacks", () => {
  const source = terminalPanelSource();
  sourceIndex(source, "function writeTerminalReplay");
  sourceIndex(source, "const release = replayInputGate.beginReplay();");
  sourceIndex(source, "terminal.write(data, release);");

  // Every replay write must go through the gate, never a bare terminal.write.
  assert.doesNotMatch(
    source,
    /terminal\.write\(decodeBase64\(mountedTab\.replayBase64\)\)/,
  );
  assert.doesNotMatch(source, /terminal\.write\(pending\.bytes\)/);
  sourceIndex(
    source,
    "writeTerminalReplay(\n            terminal,\n            gate,\n            decodeBase64(mountedTab.replayBase64),\n          );",
  );
  sourceIndex(
    source,
    "writeTerminalReplay(terminal, gate, pending.bytes);",
  );
  sourceIndex(
    source,
    "replayTerminalSnapshot(terminal!, currentTab, gate);",
  );
  // A disposed terminal must reset the gate so a cancelled replay cannot stick.
  sourceIndex(source, "replayInputGate?.reset();");
});

test("TerminalPanel keeps xterm runtime modules behind one dynamic import boundary", () => {
  const source = terminalPanelSource();
  sourceIndex(
    source,
    'Promise.all([import("@xterm/xterm"), import("@xterm/addon-fit")])',
  );
  const runtimeAddonImports =
    source.match(/import\("@xterm\/addon-fit"\)/g) ?? [];

  assert.equal(
    source.includes('import { FitAddon } from "@xterm/addon-fit"'),
    false,
  );
  assert.equal(runtimeAddonImports.length, 1);
  assert.match(
    source,
    /import type \{ FitAddon as XTermFitAddon \} from "@xterm\/addon-fit"/,
  );
});

test("TerminalPanel publishes fitted size as thread preferred terminal size", () => {
  const source = terminalPanelSource();
  const fitIndex = sourceIndex(
    source,
    "const next = { rows: terminal.rows, cols: terminal.cols };",
  );
  const preferredIndex = sourceIndex(
    source,
    "publishPreferredTerminalSize(next);",
  );
  sourceIndex(source, "tabId: mountedTabId,");
  sourceIndex(source, ".resizeTerminal({");
  sourceIndex(source, "previousPreferred?.threadId !== threadId");

  assert.ok(
    fitIndex < preferredIndex,
    "preferred terminal size must come from the fitted xterm viewport",
  );
});

test("TerminalPanel sends terminal resize only when fitted rows or cols change", () => {
  const source = terminalPanelSource();
  const sendSizeIndex = sourceIndex(source, "sendSize = () => {");
  sourceIndex(
    source,
    "previous?.rows !== next.rows || previous.cols !== next.cols",
    sendSizeIndex,
  );
  sourceIndex(source, ".resizeTerminal({", sendSizeIndex);
  sourceIndex(source, "publishPreferredTerminalSize(next);", sendSizeIndex);
});

test("TerminalPanel coalesces resize observer callbacks and ignores unchanged dimensions", () => {
  const source = terminalPanelSource();
  const schedulerCalls = namedCalls(terminalFile, "createResizeFrameScheduler");
  assert.ok(schedulerCalls.length >= 2, "active and idle resize observers share the rAF scheduler");
  assert.ok(
    schedulerCalls.some((call) => compactText(call).includes("onResize:sendSize")),
    "active terminal resize callback is scheduled",
  );
  assert.ok(
    schedulerCalls.some((call) => compactText(call).includes("onResize:sendPreferredSize")),
    "idle preferred-size resize callback is scheduled",
  );
  assert.match(source, /new ResizeObserver\(resizeFrameScheduler\.schedule\)/g);
  sourceIndex(source, "resizeFrameScheduler?.cancel();");
  sourceIndex(source, "resizeFrameScheduler.cancel();");
});

test("TerminalPanel converts LF-only output only for read-only command views", () => {
  const source = terminalPanelSource();
  const helperIndex = sourceIndex(source, "function shouldConvertTerminalEol");
  sourceIndex(source, "tab.readOnlyOutput === true", helperIndex);
  sourceIndex(source, "!tab.canWrite && !tab.canResize", helperIndex);
  const constructorIndex = sourceIndex(source, "terminal = new Terminal({");
  sourceIndex(
    source,
    "convertEol: shouldConvertTerminalEol(mountedTab)",
    constructorIndex,
  );
});

test("TerminalPanel follows the resolved theme and updates the mounted xterm instance", () => {
  const source = terminalPanelSource();
  const constructorIndex = sourceIndex(source, "terminal = new Terminal({");
  sourceIndex(source, "theme: terminalThemeFor(resolvedThemeRef.current)", constructorIndex);
  sourceIndex(source, "terminal.options.theme = terminalThemeFor(resolvedTheme)");
  sourceIndex(source, "const resolvedTheme = useResolvedTheme()");

  const themesFile = parseSourceFile(
    new URL("../lib/terminalThemes.ts", import.meta.url),
  );
  const lightTheme = variableInitializer(themesFile, "LIGHT_TERMINAL_THEME");
  const darkTheme = variableInitializer(themesFile, "DARK_TERMINAL_THEME");
  assert.match(compactText(lightTheme), /background:"#fbfaf8"/);
  assert.match(compactText(lightTheme), /foreground:"#292524"/);
  assert.doesNotMatch(compactText(lightTheme), /#111827/);
  assert.match(compactText(darkTheme), /background:"#15161a"/);
  assert.match(compactText(darkTheme), /foreground:"#d8dae0"/);
});

test("TerminalPanel viewport chrome uses the light panel surface", () => {
  const shell = stylesFile.filter(
    (rule) => rule.selector.startsWith(".terminal-viewport") ||
      rule.selector.startsWith(".terminal-empty") ||
      rule.selector.startsWith(".terminal-panel"),
  );
  const values = shell.flatMap((rule) => [...rule.declarations.values()]);
  assert.ok(values.includes("#f5f3f0"), "light viewport shell surface");
  assert.ok(values.includes("#fbfaf8"), "light xterm viewport surface");
  assert.ok(
    values.some((value) => value.includes("#d6d3d1 #fbfaf8")),
    "light scrollbar colors",
  );
  assert.equal(
    values.some((value) => value.includes("#111827")),
    false,
    "no dark surface color",
  );
});

test("TerminalPanel updates live capabilities without rebuilding xterm", () => {
  const dependencies = sourceSlice(
    terminalPanelSource(),
    "  }, [\n    activeTab?.id,",
    "  ]);",
  );

  assert.doesNotMatch(dependencies, /activeTab\?\.canResize/);
  assert.doesNotMatch(dependencies, /activeTab\?\.canWrite/);
  assert.doesNotMatch(dependencies, /activeTab\?\.readOnlyOutput/);
  assert.match(
    terminalPanelSource(),
    /terminal\.options\.convertEol = shouldConvertTerminalEol\(activeTab\)/,
  );
});

test("TerminalPanel reconciles snapshot replay without rebuilding xterm", () => {
  const source = terminalPanelSource();
  const dependencies = sourceSlice(
    source,
    "  }, [\n    activeTab?.id,",
    "  ]);",
  );

  assert.doesNotMatch(dependencies, /activeTab\?\.replayBase64/);
  assert.doesNotMatch(dependencies, /activeTab\?\.replayTruncated/);
  assert.doesNotMatch(dependencies, /activeTab\?\.hasSequenceGap/);
  sourceIndex(source, "shouldReconcileTerminalSnapshot(");
  sourceIndex(source, "replayTerminalSnapshot(terminal, activeTab, replayInputGate);");
  sourceIndex(source, "terminal.reset();");
});

test("TerminalPanel does not rebuild xterm for streaming output deltas", () => {
  const source = terminalPanelSource();
  const dependencies = sourceSlice(
    source,
    "  }, [\n    activeTab?.id,",
    "  ]);",
  );
  sourceIndex(source, "terminal.write(decodeBase64(event.deltaBase64));");

  assert.doesNotMatch(dependencies, /activeTab\?\.replayThroughSequence/);
  assert.doesNotMatch(dependencies, /activeTab\?\.status/);
});

test("TerminalPanel replays the latest tab snapshot after delayed xterm loading", () => {
  const source = terminalPanelSource();
  const importIndex = sourceIndex(
    source,
    'Promise.all([import("@xterm/xterm"), import("@xterm/addon-fit")])',
  );
  const latestReplayIndex = sourceIndex(
    source,
    "const mountedTab = terminalReplayForMount(",
    importIndex,
  );
  const replayWriteIndex = sourceIndex(
    source,
    "decodeBase64(mountedTab.replayBase64),",
    latestReplayIndex,
  );
  const subscriptionIndex = sourceIndex(
    source,
    "if (!terminal && event.tabId === activeTabIdRef.current)",
  );
  const pendingReplayIndex = sourceIndex(
    source,
    "appendPendingTerminalDelta(",
    subscriptionIndex,
  );
  const guardedWriteIndex = sourceIndex(
    source,
    "terminal.write(decodeBase64(event.deltaBase64));",
    pendingReplayIndex,
  );

  assert.ok(latestReplayIndex < replayWriteIndex);
  assert.ok(subscriptionIndex < pendingReplayIndex);
  assert.ok(pendingReplayIndex < guardedWriteIndex);
  assert.match(
    source.slice(pendingReplayIndex, guardedWriteIndex),
    /if \(\s*terminal &&/,
  );
});

test("TerminalPanel input and resize handlers read the latest active tab runtime", () => {
  const source = terminalPanelSource();
  sourceIndex(source, "const activeTabRuntimeRef = useRef");
  sourceIndex(source, "activeTabRuntimeRef.current = activeTab");
  const sendSizeIndex = sourceIndex(source, "sendSize = () => {");
  sourceIndex(
    source,
    "const currentTab = activeTabRuntimeRef.current;",
    sendSizeIndex,
  );
  sourceIndex(source, "currentTab?.id === mountedTabId", sendSizeIndex);
  const dataIndex = sourceIndex(source, "dataSubscription = terminal.onData");
  sourceIndex(
    source,
    "const currentTab = activeTabRuntimeRef.current;",
    dataIndex,
  );
  sourceIndex(source, "currentTab?.id !== mountedTabId", dataIndex);
  const binaryIndex = sourceIndex(
    source,
    "binarySubscription = terminal.onBinary",
  );
  sourceIndex(
    source,
    "const currentTab = activeTabRuntimeRef.current;",
    binaryIndex,
  );
  sourceIndex(source, "currentTab?.id !== mountedTabId", binaryIndex);
});

test("TerminalPanel writes terminal exit markers without remounting xterm", () => {
  const source = terminalPanelSource();
  const helperIndex = sourceIndex(source, "function writeTerminalStatusMarker");
  const mountMarkerIndex = sourceIndex(
    source,
    "writeTerminalStatusMarker(\n          terminal,\n          mountedTab,\n          terminalStatusMarkerRef,\n        );",
  );
  sourceIndex(
    source,
    "terminal.options.cursorBlink = isInteractive(activeTab.status);",
  );
  sourceIndex(source, 'getTranslator("terminal")("disconnected")', helperIndex);
  sourceIndex(source, 'getTranslator("terminal")("exited")', helperIndex);
  sourceIndex(
    source,
    "terminalStatusMarkerRef.current = null;",
    sourceIndex(source, "return () => {", mountMarkerIndex),
  );
});

test("TerminalPanel publishes preferred size while idle with no active tab", () => {
  const source = terminalPanelSource();
  const idleEffectIndex = sourceIndex(
    source,
    "if (activeTab) {\n      return undefined;",
  );
  const measureIndex = sourceIndex(
    source,
    "measureTerminalViewportSize(viewport, displayPreferences)",
  );
  sourceIndex(source, "publishPreferredTerminalSize(next);", measureIndex);
  const viewportIndex = sourceIndex(
    source,
    'className={`terminal-viewport ${activeTab ? "" : "idle"}`}',
  );
  const emptyIndex = sourceIndex(source, "{!activeTab ? (");

  assert.ok(
    idleEffectIndex < measureIndex,
    "idle terminal effect should measure when there is no active tab",
  );
  assert.ok(
    viewportIndex < emptyIndex,
    "idle terminal viewport must remain mounted beneath the empty state",
  );
});

test("TerminalPanel focuses xterm only from explicit focus requests", () => {
  const source = terminalPanelSource();
  sourceIndex(source, "const requestTerminalViewportFocus = useCallback");
  const applyHelperIndex = sourceIndex(
    source,
    "const applyPendingTerminalFocus = useCallback",
  );
  sourceIndex(
    source,
    "lastAppliedTerminalFocusTokenRef.current = request.token;\n    terminal.focus();",
    applyHelperIndex,
  );
  sourceIndex(
    source,
    "shouldApplyTerminalViewportFocusRequest({",
    applyHelperIndex,
  );
  sourceIndex(source, "applyPendingTerminalFocus();");
  const unconditionalMountFocusIndex = source.indexOf("terminal?.focus();");
  sourceIndex(source, "requestTerminalViewportFocus(nextState.activeTabId);");
  sourceIndex(
    source,
    "requestTerminalViewportFocus(nextState.activeTabId);",
    sourceIndex(source, "const createTerminal = ("),
  );
  sourceIndex(
    source,
    "requestTerminalViewportFocus(tab.id);",
    sourceIndex(source, ".selectTerminalTab(tab.id, currentThreadId)"),
  );

  assert.equal(
    unconditionalMountFocusIndex,
    -1,
    "terminal mount/replay updates must not unconditionally steal focus",
  );
});

test("TerminalPanel passive state refreshes do not request xterm focus", () => {
  const source = terminalPanelSource();
  const subscriptionStart = sourceIndex(
    source,
    "const unsubscribe = window.codexDesktop.subscribeTerminalState",
  );
  const subscriptionEnd = sourceIndex(
    source,
    "const requestSeq = terminalStateRequestSeqRef.current.begin();",
    subscriptionStart,
  );
  const subscriptionSource = source.slice(subscriptionStart, subscriptionEnd);
  const statusEffectStart = sourceIndex(
    source,
    "terminal.options.cursorBlink = isInteractive(activeTab.status);",
  );
  const statusEffectEnd = sourceIndex(
    source,
    "  useEffect(() => {\n    queueMicrotask(applyPendingTerminalFocus);",
    statusEffectStart,
  );
  const statusEffectSource = source.slice(statusEffectStart, statusEffectEnd);

  assert.match(subscriptionSource, /setState\(event\.state\)/);
  assert.match(
    subscriptionSource,
    /terminal\.write\(decodeBase64\(event\.deltaBase64\)\)/,
  );
  assert.doesNotMatch(subscriptionSource, /requestTerminalViewportFocus/);
  assert.doesNotMatch(subscriptionSource, /terminal\.focus\(\)/);
  assert.match(statusEffectSource, /writeTerminalStatusMarker/);
  assert.doesNotMatch(statusEffectSource, /requestTerminalViewportFocus/);
  assert.doesNotMatch(statusEffectSource, /terminal\.focus\(\)/);
});

test("TerminalPanel terminal tabs are concrete workspace drag sources", () => {
  const source = terminalPanelSource();

  assert.match(source, /terminalTabDragPayload/);
  assert.match(source, /terminalTabId: tab\.id/);
  assert.match(source, /sessionId: tab\.sessionId/);
  assert.match(source, /threadId: tab\.threadId/);
  assert.match(source, /cwd: tab\.cwd/);
  assert.match(source, /commandItemId: tab\.commandItemId/);
  assert.match(source, /command: tabTitle\(tab\)/);
  assert.match(source, /draggable=\{onOpenTerminalTabInWorkspace != null\}/);
  assert.match(
    source,
    /writeWorkspaceObjectDragData\([\s\S]*terminalTabDragPayload\(tab\)/,
  );
  assert.match(source, /activeTerminalTabId/);
  assert.match(source, /selectedTerminalTabId = isManagerVariant/);
  assert.match(
    source,
    /visibleTabs\.find\(\(tab\) => tab\.id === selectedTerminalTabId\)/,
  );
  assert.match(
    source,
    /!isManagerVariant[\s\S]*!activeTerminalTabId[\s\S]*selectTerminalTab\(activeTerminalTabId, currentThreadId\)/,
  );
});

test("TerminalPanel workspace variant renders only the detached session content surface", () => {
  const source = terminalPanelSource();
  const managerStart = sourceIndex(source, "{isManagerVariant ? (");
  const viewportIndex = sourceIndex(
    source,
    'className="terminal-viewport-shell"',
    managerStart,
  );
  const managerSource = source.slice(managerStart, viewportIndex);

  assert.match(source, /variant = "manager"/);
  assert.match(source, /variant\?: "manager" \| "workspace"/);
  assert.match(
    source,
    /isManagerVariant \? "terminal-panel-manager" : "terminal-panel-workspace"/,
  );
  assert.match(managerSource, /panel-content-header terminal-header/);
  assert.doesNotMatch(managerSource, /terminal-live-commands/);
  assert.doesNotMatch(managerSource, /t\("liveCommands"\)/);
  assert.match(managerSource, /aria-label=\{t\("tabs"\)\}/);
  assert.match(managerSource, /aria-label=\{t\("newShellTerminal"\)\}/);
  assert.doesNotMatch(managerSource, /aria-label=\{t\("settings"\)\}/);
  assert.doesNotMatch(managerSource, /aria-label=\{t\("terminateActive"\)\}/);
  assert.match(source, /className="terminal-viewport-shell"/);
  assert.match(
    source,
    /isManagerVariant[\s\S]*t\("empty"\)[\s\S]*t\("unavailable"\)/,
  );
});

test("TerminalPanel manager excludes the terminal session owned by workspace", () => {
  const source = terminalPanelSource();

  assert.match(source, /detachedTerminalTabIds\?: string\[\]/);
  assert.match(source, /onWorkspaceTerminalTabBound\?: \(/);
  assert.match(source, /workspaceTerminalCreatePendingRef/);
  assert.match(
    source,
    /const detachedTerminalTabIdSet = useMemo\([\s\S]*new Set\(detachedTerminalTabIds\)/,
  );
  assert.match(
    source,
    /const visibleTabs = useMemo\([\s\S]*state\.tabs\.filter\(\(tab\) => !detachedTerminalTabIdSet\.has\(tab\.id\)\)/,
  );
  assert.match(
    source,
    /isManagerVariant \? \(visibleTabs\[0\] \?\? null\) : null/,
  );
  assert.match(source, /createTerminal\(\{ bindWorkspaceTab: true \}\)/);
  assert.match(
    source,
    /onWorkspaceTerminalTabBound\?\.\(\{[\s\S]*terminalTabId: createdTab\.id/,
  );
  assert.match(source, /\{visibleTabs\.map\(\(tab\) =>/);
  assert.match(
    source,
    /!visibleTabs\.some\(\(tab\) => tab\.id === focusTerminalTabRequest\.tabId\)/,
  );
  assert.match(source, /t\("inWorkspace"\)/);
});

test("TerminalPanel does not show a manual terminal reattach affordance", () => {
  const source = terminalPanelSource();

  assert.match(source, /detachedCount: 0/);
  assert.doesNotMatch(source, /terminal-reattach-button/);
  assert.doesNotMatch(source, /Reattach \{state\.detachedCount\}/);
  assert.doesNotMatch(source, /reattachTerminalTabs\(\)/);
});

test("TerminalPanel does not render a duplicate visible running status row below tabs", () => {
  const source = terminalPanelSource();
  const tabStripIndex = sourceIndex(source, 'aria-label={t("tabs")}');
  const viewportIndex = sourceIndex(
    source,
    'className="terminal-viewport-shell"',
    tabStripIndex,
  );
  const betweenTabsAndViewport = source.slice(tabStripIndex, viewportIndex);

  assert.doesNotMatch(
    betweenTabsAndViewport,
    /\$\{activeTab\.status\}|\$\{activeTab\?\.status/,
  );
  assert.doesNotMatch(betweenTabsAndViewport, /No terminal tabs/);
  assert.match(betweenTabsAndViewport, /localError \|\| state\.error/);
});

test("TerminalPanel localizes user shell labels and keeps model command titles", () => {
  const source = terminalPanelSource();
  const managerStart = sourceIndex(source, "{isManagerVariant ? (");
  const viewportIndex = sourceIndex(
    source,
    'className="terminal-viewport-shell"',
    managerStart,
  );
  const managerSource = source.slice(managerStart, viewportIndex);

  assert.match(source, /terminalTabTitle\(tab, \{/);
  assert.match(source, /terminalIndexed/);
  assert.match(managerSource, /title=\{tabTitle\(tab\)\}/);
  assert.match(managerSource, /\{tabTitle\(tab\)\}<\/span>/);
  assert.doesNotMatch(managerSource, /\{tab\.title\}<\/span>/);
  assert.match(source, /<h2 title=\{activeTab \? tabTitle\(activeTab\) : undefined\}>/);
});


test("TerminalPanel drops the previous thread's tabs while switching threads", () => {
  const source = terminalPanelSource();
  assert.match(source, /const currentThreadId = thread\?\.id \?\? null/);
  assert.match(
    source,
    /setTerminalStateLoaded\(false\);[\s\S]*setState\(EMPTY_STATE\);[\s\S]*subscribeTerminalState/,
  );
  assert.match(
    source,
    /if \(!terminalEventMatchesThread\(event, currentThreadId\)\) \{\s*return;/,
  );
  assert.match(source, /getTerminalState\(currentThreadId\)/);
  assert.match(source, /\}, \[currentThreadId\]\);/);
  assert.match(source, /createTerminal\(\{[\s\S]*threadId: currentThreadId/);
  assert.match(source, /selectTerminalTab\(tab\.id, currentThreadId\)/);
  assert.match(source, /closeTerminalTab\([\s\S]*currentThreadId/);
  assert.match(source, /writeTerminal\(\{[\s\S]*threadId: currentThreadId/);
  assert.match(source, /resizeTerminal\(\{[\s\S]*threadId: currentThreadId/);
});
