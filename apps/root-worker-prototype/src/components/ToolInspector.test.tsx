import assert from "node:assert/strict";
import test from "node:test";
import { renderToStaticMarkup } from "react-dom/server";

import { ToolInspectorPanel } from "./ToolInspector";
import ts from "typescript";
import {
  ancestorOfType,
  compactText,
  dynamicImportSpecifiers,
  findNodes,
  functionBody,
  hasIdentifier,
  hasStringContaining,
  hasStringLiteral,
  jsxElements,
  jsxPropExpression,
  namedCalls,
  normalizeText,
  parseSourceFile,
  returnStatements,
  variableInitializer,
} from "../test/tsxSource";
import type { ThreadItem } from "../types";

test("tool inspector is an independent workspace surface", () => {
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));
  const rightPanel = parseSourceFile(new URL("./RightPanel.tsx", import.meta.url));
  const rightPanelView = parseSourceFile(new URL("../lib/rightPanelView.ts", import.meta.url));
  const types = parseSourceFile(new URL("../types.ts", import.meta.url));

  // The inspector renders in its own overlay layer, gated on the resolved
  // selection: selection and open state are one derived flag.
  const inspectorPanels = jsxElements(app, "ToolInspectorPanel");
  assert.equal(inspectorPanels.length, 1, "single ToolInspectorPanel render site");
  const layer = ancestorOfType(
    inspectorPanels[0]!,
    (candidate): candidate is ts.JsxElement =>
      ts.isJsxElement(candidate) &&
      candidate.openingElement.attributes.properties.some(
        (property) =>
          ts.isJsxAttribute(property) &&
          ts.isIdentifier(property.name) &&
          property.name.text === "className" &&
          property.initializer?.getText().includes("tool-inspector-layer") === true,
      ),
  );
  assert.ok(layer, "ToolInspectorPanel lives inside a tool-inspector-layer overlay");
  const overlayCondition = ancestorOfType(layer!, ts.isConditionalExpression);
  assert.ok(overlayCondition, "overlay is conditionally rendered");
  assert.equal(
    normalizeText(overlayCondition!.condition).replace(/\s+/g, ""),
    "selectedToolInspectorItem",
  );

  // ... and the shell treats an open inspector as a modal (blocks other UI).
  const modalGuard = variableInitializer(app, "browserNativeModalOverlayActive");
  assert.ok(
    hasIdentifier(modalGuard, "isToolInspectorOpen"),
    "the derived inspector-open flag is part of the shell's modal guard",
  );
  const derivedOpen = variableInitializer(app, "isToolInspectorOpen");
  assert.equal(compactText(derivedOpen), "selectedToolInspectorItem!=null");
  assert.equal(
    findNodes(app, ts.isVariableDeclaration).some(
      (declaration) =>
        ts.isIdentifier(declaration.name) &&
        declaration.name.text === "isToolInspectorOpen" &&
        declaration.initializer?.getText().startsWith("useState") === true,
    ),
    false,
    "no separate open/closed state can disagree with the selection",
  );

  // Opening from a tool transaction captures the trigger and never touches the
  // right panel.
  const select = functionBody(app, "selectToolTransaction");
  const selectCalls = namedCalls(select, "setToolInspectorSelection");
  assert.equal(selectCalls.length, 1);
  assert.equal(namedCalls(select, "setIsToolInspectorOpen").length, 0);
  assert.ok(
    findNodes(select, ts.isBinaryExpression).some(
      (binary) =>
        binary.left.getText() === "toolInspectorTriggerRef.current" &&
        binary.right.getText() === "trigger",
    ),
    "opening records the trigger element",
  );
  for (const forbidden of ["setRightPanelView", "setIsRightPanelCollapsed"]) {
    assert.equal(namedCalls(select, forbidden).length, 0, `open must not call ${forbidden}`);
  }
  assert.equal(hasIdentifier(select, "previousRightPanelView"), false);

  // Closing clears the selection — which is the open state — and restores
  // focus from the selection captured before the state reset.
  const close = functionBody(app, "closeToolInspector");
  assert.equal(namedCalls(close, "setIsToolInspectorOpen").length, 0);
  assert.equal(namedCalls(close, "setToolInspectorSelection")[0]?.arguments[0]?.getText(), "null");
  assert.ok(
    findNodes(close, ts.isVariableDeclaration).some(
      (declaration) =>
        ts.isIdentifier(declaration.name) &&
        declaration.name.text === "selection" &&
        declaration.initializer?.getText() === "toolInspectorSelection",
    ),
    "focus restoration reads the selection before it is cleared",
  );
  assert.ok(hasStringContaining(close, "data-tool-group-entry-ids"));
  for (const forbidden of ["setRightPanelView", "setIsRightPanelCollapsed"]) {
    assert.equal(namedCalls(close, forbidden).length, 0, `close must not call ${forbidden}`);
  }
  assert.equal(hasIdentifier(close, "previousRightPanelView"), false);

  // Switching to an annotation inspector closes the tool inspector by clearing
  // the one selection state; opening a tool closes the annotation inspector in
  // the same way.
  const inspectAnnotation = functionBody(app, "inspectAnnotationInput");
  assert.equal(namedCalls(inspectAnnotation, "setToolInspectorSelection")[0]?.arguments[0]?.getText(), "null");
  assert.equal(hasIdentifier(inspectAnnotation, "isToolInspectorOpen"), false);
  assert.equal(namedCalls(select, "setAnnotationInspectorSelection")[0]?.arguments[0]?.getText(), "null");

  // The right panel and the typed view union know nothing about the inspector.
  assert.equal(hasIdentifier(rightPanel, "ToolInspector"), false);
  assert.equal(hasIdentifier(rightPanel, "toolInspector"), false);
  assert.equal(hasStringLiteral(rightPanel, "context-inspector-close"), false);
  assert.equal(hasStringLiteral(rightPanelView, "tool-inspector"), false);
  const rightPanelViewType = findNodes(types, ts.isTypeAliasDeclaration).find(
    (alias) => alias.name.text === "RightPanelView",
  );
  assert.ok(rightPanelViewType, "RightPanelView type");
  assert.equal(rightPanelViewType!.getText().includes("tool-inspector"), false);
});

test("tool inspector Escape handlers yield to an already-consumed top overlay", () => {
  const inspector = parseSourceFile(new URL("./ToolInspector.tsx", import.meta.url));

  // Both Escape listeners bail on an already-prevented event and stop
  // propagation once they handle it.
  const escapeGuards = findNodes(inspector, ts.isIfStatement).filter((statement) => {
    const text = statement.expression.getText().replace(/\s+/g, "");
    return text === 'event.key!=="Escape"||event.defaultPrevented';
  });
  assert.equal(escapeGuards.length, 1, "one Escape guard");
  const stops = namedCalls(inspector, "stopImmediatePropagation");
  assert.equal(stops.length, 1, "the Escape handler stops propagation");
  // The Escape listener defers to the image lightbox first.
  const lightboxGuard = findNodes(inspector, ts.isIfStatement).find((statement) => {
    const text = statement.expression.getText();
    return text.includes('querySelector(".image-lightbox")');
  });
  assert.ok(lightboxGuard, "lightbox guard");
  assert.ok(
    findNodes(lightboxGuard!.thenStatement, ts.isReturnStatement).length >= 1,
    "guard returns without closing",
  );
});

test("ordinary inspector has one-row header and only Input and Result sections", () => {
  const item = {
    type: "builtinToolCall",
    id: "tool-1",
    tool: "list_agents",
    arguments: { path: "/root" },
    status: "completed",
    output: { agents: Array.from({ length: 80 }, (_, index) => ({ index })) },
  } satisfies Extract<ThreadItem, { type: "builtinToolCall" }>;
  const markup = renderToStaticMarkup(
    <ToolInspectorPanel item={item} onClose={() => {}} />,
  );
  assert.equal(
    [...markup.matchAll(/class="tool-inspector-section"/g)].length,
    2,
  );
  assert.match(markup, />Input</);
  assert.match(markup, />Result</);
  assert.match(markup, /Copy full/);
  assert.doesNotMatch(markup, />Overview</);
  assert.doesNotMatch(markup, /tool-inspector-audit|Raw audit|Source metadata|Recorded result/);
  assert.doesNotMatch(markup, /Captured input — may be bounded|available captured value/);
  const titleRow = markup.slice(
    markup.indexOf("tool-inspector-title-row"),
    markup.indexOf("</header>"),
  );
  assert.match(titleRow, /<h2[^>]*>list_agents<\/h2>/);
  assert.match(titleRow, /tool-inspector-status completed/);
  assert.doesNotMatch(markup, /tool-inspector-header-meta/);
});

test("pending, empty, and error result states stay distinct", () => {
  const render = (
    overrides: Partial<
      Extract<ThreadItem, { type: "builtinToolCall" }>
    >,
  ) =>
    renderToStaticMarkup(
      <ToolInspectorPanel
        item={{
          type: "builtinToolCall",
          id: "tool-1",
          tool: "read",
          arguments: {},
          status: "completed",
          output: null,
          ...overrides,
        }}
        onClose={() => {}}
      />,
    );
  assert.match(
    render({ status: "running", output: null }),
    /Waiting for result/,
  );
  assert.match(render({ output: [] }), /Completed with no result/);
  assert.match(render({ status: "failed" }), /Tool failed/);
});

test("command result uses the pure output renderer without terminal controls", () => {
  const markup = renderToStaticMarkup(
    <ToolInspectorPanel
      item={{
        type: "commandExecution",
        id: "command-1",
        command: "pnpm test",
        cwd: "/work",
        status: "failed",
        aggregatedOutput: "\u001b[31mfailed\u001b[0m",
        exitCode: 1,
        durationMs: 900,
      }}
      onClose={() => {}}
    />,
  );
  assert.match(markup, /aria-label="Tool command output"/);
  assert.match(markup, /Auto-scroll on/);
  assert.match(markup, /Exited 1/);
  assert.doesNotMatch(markup, /Open in Terminal/);
  assert.doesNotMatch(markup, /New shell/);
  assert.doesNotMatch(markup, /terminal-tab/);
});

test("unknown result format is explicitly labeled", () => {
  const markup = renderToStaticMarkup(
    <ToolInspectorPanel
      item={{
        type: "builtinToolCall",
        id: "tool-unknown",
        tool: "custom",
        arguments: {},
        status: "completed",
        output: Symbol("opaque"),
      }}
      onClose={() => {}}
    />,
  );
  assert.match(markup, /Unknown result format/);
  assert.match(markup, /Symbol\(opaque\)/);
});

test("exec projects escaped exact JavaScript and running partial result from redacted captured values", () => {
  const code = "  const text = '<script>never execute</script>';\r\nawait tools.x();";
  const markup = renderToStaticMarkup(<ToolInspectorPanel item={{
    type: "builtinToolCall", id: "exec1", tool: "exec", arguments: { code, api_key: "hide-me" },
    status: "running", output: { content: "partial result" },
  }} onClose={() => {}} />);
  assert.match(markup, /Input · JavaScript/);
  assert.match(markup, /tool-js-keyword/);
  assert.match(markup, /&lt;script&gt;/);
  assert.doesNotMatch(markup, /<script>|hide-me/);
  assert.match(markup, /Partial — waiting for completion/);
  assert.match(markup, /partial result/);
  assert.match(markup, /Copy code/);
});

test("known native images use recorded URL, paths and arbitrary objects remain generic", () => {
  const render = (output: unknown) => renderToStaticMarkup(<ToolInspectorPanel item={{
    type: "builtinToolCall", id: "display-attempt", tool: "functions.view_image", arguments: { path: "/private/image.png" },
    status: "completed", output,
  }} onClose={() => {}} />);
  const image = render({ type: "function_call_output", call_id: "provider-call", output: [
    { type: "input_image", image_url: "https://example.test/image.jpg", detail: "original" },
  ] });
  assert.match(image, /src="https:\/\/example.test\/image.jpg"/);
  assert.match(image, /image-zoom-trigger/);
  assert.match(image, /original/);
  for (const value of [{ path: "/private/image.png" }, { image_url: "https://example.test/x.jpg" }]) {
    const markup = render(value);
    assert.doesNotMatch(markup, /image-zoom-trigger/);
    assert.match(markup, /No supported typed image content/);
  }
  assert.match(render({ type: "function_call_output", call_id: "provider-call", output: [] }), /empty array/);
  assert.match(render({ type: "function_call_output", call_id: "provider-call", output: "" }), /empty string/);
  assert.match(render({ type: "function_call_output", call_id: "provider-call", output: [{ type: "input_text", text: "attachment tag only" }] }), /No typed image content was recorded/);
  const unknownSibling = render({
    type: "function_call_output", call_id: "provider-call",
    output: [
      { type: "input_image", image_url: "https://example.test/image.jpg" },
      { type: "unknown", secret: "hidden-sibling", diagnostic: "retained diagnostic" },
    ],
  });
  assert.doesNotMatch(unknownSibling, /image-zoom-trigger|hidden-sibling/);
  assert.match(unknownSibling, /No supported typed image content/);
  assert.match(unknownSibling, /retained diagnostic/);
  assert.match(unknownSibling, /\[REDACTED\]/);
  assert.match(unknownSibling, /Copy full/);
});

test("unknown status remains neutral and bounded fallback does not claim original completeness", () => {
  const markup = renderToStaticMarkup(<ToolInspectorPanel item={{
    type: "builtinToolCall", id: "b", tool: "custom", arguments: { unparsed: "short" },
    status: "brand_new_status", output: null,
  }} onClose={() => {}} />);
  assert.match(markup, /tool-inspector-status unknown/);
  assert.doesNotMatch(markup, /· complete</);
  assert.doesNotMatch(markup, /Captured input — may be bounded|Original completeness unknown/);
});

test("inspector actions are icon buttons with accessible names and no captured-value footer copy", () => {
  const markup = renderToStaticMarkup(
    <ToolInspectorPanel
      item={{
        type: "builtinToolCall",
        id: "tool-icons",
        tool: "custom",
        arguments: { unparsed: "short" },
        status: "completed",
        output: { ok: true },
      }}
      onClose={() => {}}
    />,
  );
  const iconButton = (label: string) =>
    new RegExp(`<button[^>]*aria-label="${label}"[^>]*title="${label}"[^>]*><svg`);
  for (const label of ["Copy full", "Copy"]) {
    assert.match(markup, iconButton(label), label);
  }
  assert.doesNotMatch(markup, /Open full parameters|Open full result/);
  assert.doesNotMatch(markup, /Open full recorded result|Open full source metadata/);
  assert.doesNotMatch(markup, />Open full [^<]+</);
  assert.doesNotMatch(markup, />Copy[^<]*</);
  assert.doesNotMatch(markup, /Captured input — may be bounded|available captured value/);
  assert.match(markup, /aria-live="polite"/);
});


test("tool and annotation inspectors dismiss on outside pointerdown while preserving trigger targets", () => {
  const inspector = parseSourceFile(new URL("./ToolInspector.tsx", import.meta.url));
  const annotation = parseSourceFile(new URL("./AnnotationInputInspector.tsx", import.meta.url));

  for (const [label, file] of [["tool", inspector], ["annotation", annotation]] as const) {
    assert.ok(
      file.statements.some(
        (statement) =>
          ts.isImportDeclaration(statement) &&
          statement.moduleSpecifier.getText() === '"../lib/outsidePointerDismiss"',
      ),
      `${label}: imports outsidePointerDismiss`,
    );
    assert.ok(namedCalls(file, "shouldDismissOnOutsidePointer").length >= 1, `${label}: uses the shared dismiss policy`);
    const listener = namedCalls(file, "addEventListener").find((call) => {
      const [type, , capture] = call.arguments;
      return type?.getText() === '"pointerdown"' && capture?.getText() === "true";
    });
    assert.ok(listener, `${label}: listens for pointerdown in capture phase`);
    assert.ok(
      findNodes(file, ts.isPropertyAccessExpression).some(
        (access) => access.getText().replace(/\s+/g, "") === "panelRef.current?.contains",
      ) ||
        findNodes(file, ts.isBinaryExpression).some((binary) =>
          binary.getText().replace(/\s+/g, "").includes("panelRef.current?.contains"),
        ),
      `${label}: checks whether the target is inside the panel`,
    );
    assert.ok(
      namedCalls(file, "contains").some((call) => call.expression.getText().includes("panelRef.current")),
      `${label}: containment check uses panelRef`,
    );
    assert.ok(
      findNodes(file, ts.isPropertyAccessExpression).some(
        (access) => access.getText().replace(/\s+/g, "") === "onCloseRef.current",
      ),
      `${label}: calls the latest onClose through onCloseRef`,
    );
  }

  // The tool inspector's focus-restore fallbacks key off these data attributes.
  assert.ok(hasStringContaining(inspector, "data-tool-transaction-id"));
  assert.ok(hasStringContaining(inspector, "data-tool-group-entry-ids"));
  assert.ok(hasStringContaining(inspector, "image-lightbox"));
  assert.equal(hasStringContaining(inspector, "tool-inspector-full-view"), false);
  assert.equal(hasStringContaining(inspector, "tool-inspector-value-expand"), false);
  assert.equal(hasStringContaining(inspector, "tool-inspector-close"), false);
});

test("copy button falls back to execCommand when the async clipboard rejects", () => {
  const inspector = parseSourceFile(new URL("./ToolInspector.tsx", import.meta.url));

  assert.ok(
    findNodes(inspector, ts.isPropertyAccessExpression).some(
      (access) => access.getText().replace(/\s+/g, "") === "navigator.clipboard?.writeText",
    ),
    "prefers the async clipboard",
  );
  assert.ok(
    namedCalls(inspector, "execCommand").some((call) => call.arguments[0]?.getText() === '"copy"'),
    "falls back to execCommand(copy)",
  );
  assert.ok(namedCalls(inspector, "select").some((call) => call.expression.getText() === "textarea.select"));
  const range = namedCalls(inspector, "setSelectionRange")[0];
  assert.ok(range, "selects the whole textarea");
  assert.deepEqual(
    range!.arguments.map((argument) => normalizeText(argument)),
    ["0", "textarea.value.length"],
  );
});

test("the tool inspector stays off the first-paint bundle", () => {
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));
  // It only mounts after the user opens a tool result, so a static import would
  // pull ~18KB back onto the critical path.
  const specifier = "./components/ToolInspector";
  const staticValueImports = app.statements
    .filter(ts.isImportDeclaration)
    .filter((statement) => statement.moduleSpecifier.getText() === `"${specifier}"`)
    .filter((statement) => !statement.importClause?.isTypeOnly);
  assert.equal(staticValueImports.length, 0, "no static ToolInspector import");
  assert.ok(dynamicImportSpecifiers(app).includes(specifier), "ToolInspector is dynamically imported");

  const lazyInitializer = variableInitializer(app, "ToolInspectorPanel");
  assert.ok(ts.isCallExpression(lazyInitializer) && lazyInitializer.expression.getText() === "lazy");
  const loader = lazyInitializer.arguments[0];
  assert.ok(loader && ts.isArrowFunction(loader));
  const lazyImport = findNodes(loader!, ts.isCallExpression).filter(
    (call) => call.expression.kind === ts.SyntaxKind.ImportKeyword,
  );
  assert.equal(lazyImport[0]?.arguments[0]?.getText(), `"${specifier}"`);
  const lazyReturn = returnStatements(loader!).at(-1)?.expression;
  assert.equal(normalizeText(lazyReturn!), "{ default: module.ToolInspectorPanel }");

  // The overlay wraps the lazy panel in its own Suspense with a status fallback
  // so the panel cannot collapse while the chunk loads.
  const panels = jsxElements(app, "ToolInspectorPanel");
  assert.equal(panels.length, 1);
  const suspension = ancestorOfType(
    panels[0]!,
    (candidate): candidate is ts.JsxElement =>
      ts.isJsxElement(candidate) &&
      candidate.openingElement.tagName.getText() === "Suspense",
  );
  assert.ok(suspension, "panel is inside Suspense");
  const fallback = jsxPropExpression(suspension!, "fallback");
  assert.ok(fallback, "Suspense has a fallback");
  assert.ok(
    findNodes(fallback!, ts.isJsxElement).some(
      (element) =>
        element.openingElement.attributes.properties.some(
          (property) =>
            ts.isJsxAttribute(property) &&
            property.name.getText() === "className" &&
            property.initializer?.getText().includes("tool-inspector-loading") === true,
        ),
    ),
    "fallback uses the tool-inspector-loading shell",
  );
  const roleAttributes = findNodes(fallback!, ts.isJsxAttribute).filter(
    (attribute) => attribute.name.getText() === "role",
  );
  assert.ok(
    roleAttributes.some((attribute) => attribute.initializer?.getText() === '"status"'),
    "fallback exposes role=status",
  );
});

test("one result renders one continuous text block with one copy button and no footer row", () => {
  const markup = renderToStaticMarkup(
    <ToolInspectorPanel
      item={{
        type: "builtinToolCall",
        id: "exec-multi",
        tool: "exec",
        arguments: { code: "console.log(1)" },
        status: "completed",
        output: {
          content: [
            { type: "input_text", text: "Script completed\nWall time 0.1 seconds\nOutput:" },
            { type: "input_text", text: "hello\nworld" },
          ],
        },
      }}
      onClose={() => {}}
    />,
  );
  assert.equal([...markup.matchAll(/class="tool-inspector-value"/g)].length, 2);
  assert.equal([...markup.matchAll(/tool-inspector-value-expand/g)].length, 0);
  assert.match(markup, /Script completed\nWall time 0.1 seconds\nOutput:\nhello\nworld/);
  assert.doesNotMatch(markup, /tool-inspector-value-footer/);
  assert.doesNotMatch(markup, /tool-inspector-section-actions/);
  const resultSection = markup.slice(markup.indexOf('aria-labelledby="tool-result-title"'));
  assert.equal([...resultSection.matchAll(/class="tool-inspector-copy /g)].length, 1);
  assert.match(resultSection, /aria-label="Copy full"/);
});

test("result section header carries the single copy button for command output", () => {
  const markup = renderToStaticMarkup(
    <ToolInspectorPanel
      item={{
        type: "commandExecution",
        id: "cmd-copy",
        command: "echo hi",
        cwd: "/work",
        status: "completed",
        aggregatedOutput: "hi\n",
        exitCode: 0,
        durationMs: 5,
      }}
      onClose={() => {}}
    />,
  );
  const resultHeader = markup.slice(
    markup.indexOf('aria-labelledby="tool-result-title"'),
    markup.indexOf("tool-command-result"),
  );
  assert.match(resultHeader, /<h3 id="tool-result-title">Result<\/h3>/);
  assert.match(resultHeader, /aria-label="Copy output"/);
  assert.doesNotMatch(markup, /tool-inspector-section-actions/);
});

test("result copy button copies the merged result text once", () => {
  const inspector = parseSourceFile(new URL("./ToolInspector.tsx", import.meta.url));

  // One merged copy string per result, built once and handed to one CopyButton.
  const resultCopy = variableInitializer(inspector, "resultCopy");
  const copyCall = namedCalls(resultCopy, "inspectorResultCopy")[0];
  assert.ok(copyCall, "resultCopy derives from inspectorResultCopy");
  assert.deepEqual(
    copyCall!.arguments.map((argument) => normalizeText(argument)),
    ["item", "model"],
  );

  const copyButtons = jsxElements(inspector, "CopyButton");
  const withResultCopy = copyButtons.filter(
    (button) => jsxPropExpression(button, "value")?.getText() === "resultCopy",
  );
  assert.equal(withResultCopy.length, 1, "exactly one result-level CopyButton");
  assert.equal(
    jsxPropExpression(withResultCopy[0]!, "label")?.getText(),
    "resultCopyLabel",
  );

  // The label switches between output / error / full.
  const label = variableInitializer(inspector, "resultCopyLabel");
  const labelText = label.getText();
  for (const key of ['t("copyOutput")', 't("copyError")', 't("copyFull")']) {
    assert.ok(labelText.includes(key), `label covers ${key}`);
  }
  assert.ok(labelText.includes("model.command"));

  // The helper joins the parts with newlines.
  const helper = functionBody(inspector, "inspectorResultCopy");
  assert.ok(
    namedCalls(helper, "join").some((call) => call.arguments[0]?.getText() === '"\\n"'),
    "parts joined with newlines",
  );

  // No per-part copy button and no footer chrome.
  assert.equal(hasStringLiteral(inspector, "tool-inspector-value-footer"), false);
  assert.equal(hasStringLiteral(inspector, "tool-inspector-section-actions"), false);
  assert.equal(
    copyButtons.some((button) => jsxPropExpression(button, "value")?.getText() === "part.text"),
    false,
    "no per-part copy button",
  );
});
