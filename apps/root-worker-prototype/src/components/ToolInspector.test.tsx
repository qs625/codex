import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { renderToStaticMarkup } from "react-dom/server";

import { ToolInspectorPanel } from "./ToolInspector";
import type { ThreadItem } from "../types";

test("tool inspector is an independent workspace surface", () => {
  const appSource = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
  const rightPanelSource = readFileSync(
    new URL("./RightPanel.tsx", import.meta.url),
    "utf8",
  );
  const rightPanelViewSource = readFileSync(
    new URL("../lib/rightPanelView.ts", import.meta.url),
    "utf8",
  );
  const typesSource = readFileSync(new URL("../types.ts", import.meta.url), "utf8");

  assert.match(
    appSource,
    /isToolInspectorOpen && selectedToolInspectorItem \? \([\s\S]*className="tool-inspector-layer"[\s\S]*<ToolInspectorPanel/,
  );
  assert.match(
    appSource,
    /isCreatingChatThread \|\|[\s\S]*isToolInspectorOpen && selectedToolInspectorItem != null/,
  );
  const selectHandler = appSource.slice(
    appSource.indexOf("function selectToolTransaction"),
    appSource.indexOf("function closeToolInspector"),
  );
  assert.match(selectHandler, /toolInspectorTriggerRef\.current = trigger/);
  assert.match(selectHandler, /setToolInspectorSelection\(selection\)/);
  assert.match(selectHandler, /setIsToolInspectorOpen\(true\)/);
  assert.doesNotMatch(
    selectHandler,
    /setRightPanelView|setIsRightPanelCollapsed|previousRightPanelView/,
  );
  const closeHandler = appSource.slice(
    appSource.indexOf("function closeToolInspector"),
    appSource.indexOf("function selectInjectedContext"),
  );
  assert.match(closeHandler, /setIsToolInspectorOpen\(false\)/);
  assert.doesNotMatch(closeHandler, /setToolInspectorSelection\(null\)/);
  assert.match(closeHandler, /data-tool-group-entry-ids/);
  assert.doesNotMatch(closeHandler, /setRightPanelView|previousRightPanelView/);
  assert.doesNotMatch(rightPanelSource, /ToolInspector|toolInspector/);
  assert.doesNotMatch(rightPanelSource, /context-inspector-close/);
  assert.doesNotMatch(
    rightPanelSource,
    /document\.getElementById\("tool-inspector-panel"\)[\s\S]*return;/,
  );
  assert.doesNotMatch(rightPanelViewSource, /tool-inspector/);
  assert.doesNotMatch(
    typesSource.slice(
      typesSource.indexOf("export type RightPanelView"),
      typesSource.indexOf("export type FilePanelView"),
    ),
    /tool-inspector/,
  );
});

test("tool inspector Escape handlers yield to an already-consumed top overlay", () => {
  const source = readFileSync(new URL("./ToolInspector.tsx", import.meta.url), "utf8");
  assert.equal(
    source.match(
      /event\.key !== "Escape" \|\| event\.defaultPrevented/g,
    )?.length,
    2,
  );
  assert.match(
    source,
    /querySelector\("\.tool-inspector-full-view"\) != null[\s\S]*querySelector\("\.image-lightbox"\) != null[\s\S]*return;/,
  );
  assert.equal(source.match(/event\.stopImmediatePropagation\(\)/g)?.length, 2);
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
  assert.match(markup, /Open full result/);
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
  for (const label of [
    "Open full parameters",
    "Open full result",
    "Copy full",
    "Copy",
  ]) {
    assert.match(markup, iconButton(label), label);
  }
  assert.doesNotMatch(markup, /Open full recorded result|Open full source metadata/);
  assert.doesNotMatch(markup, />Open full [^<]+</);
  assert.doesNotMatch(markup, />Copy[^<]*</);
  assert.doesNotMatch(markup, /Captured input — may be bounded|available captured value/);
  assert.match(markup, /aria-live="polite"/);
});


test("tool and annotation inspectors dismiss on outside pointerdown while preserving trigger targets", () => {
  const toolSource = readFileSync(new URL("./ToolInspector.tsx", import.meta.url), "utf8");
  const annotationSource = readFileSync(
    new URL("./AnnotationInputInspector.tsx", import.meta.url),
    "utf8",
  );
  for (const source of [toolSource, annotationSource]) {
    assert.match(source, /shouldDismissOnOutsidePointer/);
    assert.match(source, /document\.addEventListener\("pointerdown", handleOutsidePointer, true\)/);
    assert.match(source, /panelRef\.current\?\.contains\(target\)/);
    assert.match(source, /onCloseRef\.current\(\)/);
  }
  assert.match(toolSource, /data-tool-transaction-id/);
  assert.match(toolSource, /data-tool-group-entry-ids/);
  assert.match(toolSource, /tool-inspector-full-view/);
  assert.match(toolSource, /image-lightbox/);
});

test("copy button falls back to execCommand when the async clipboard rejects", () => {
  const source = readFileSync(new URL("./ToolInspector.tsx", import.meta.url), "utf8");
  assert.match(source, /navigator\.clipboard\?\.writeText/);
  assert.match(source, /document\.execCommand\("copy"\)/);
  assert.match(source, /textarea\.select\(\)/);
  assert.match(source, /textarea\.setSelectionRange\(0, textarea\.value\.length\)/);
});

test("the tool inspector stays off the first-paint bundle", () => {
  const appSource = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
  // It only mounts after the user opens a tool result, so a static import would
  // pull ~18KB back onto the critical path.
  assert.doesNotMatch(
    appSource,
    /import\s*\{[^}]*\bToolInspectorPanel\b[^}]*\}\s*from\s*"\.\/components\/ToolInspector"/,
  );
  assert.match(
    appSource,
    /const ToolInspectorPanel = lazy\(async \(\) => \{\s*const module = await import\("\.\/components\/ToolInspector"\);\s*return \{ default: module\.ToolInspectorPanel \};/,
  );
  // Slice the inspector overlay exactly: it must be wrapped in its own
  // Suspense with a fixed-size fallback, so the panel cannot collapse while
  // the chunk loads.
  const start = appSource.indexOf(
    "isToolInspectorOpen && selectedToolInspectorItem ? (",
  );
  assert.ok(start !== -1, "tool inspector render site not found");
  const end = appSource.indexOf(") : null}", start);
  const overlay = appSource.slice(start, end);
  assert.match(overlay, /<Suspense\b[\s\S]*?tool-inspector-loading[\s\S]*?<ToolInspectorPanel\b/);
  assert.match(overlay, /role="status"/);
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
  assert.equal([...markup.matchAll(/tool-inspector-value-expand/g)].length, 2);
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
  const source = readFileSync(new URL("./ToolInspector.tsx", import.meta.url), "utf8");
  assert.match(source, /const resultCopy = inspectorResultCopy\(item, model\)/);
  assert.match(source, /\{resultCopy \? <CopyButton value=\{resultCopy\} label=\{resultCopyLabel\} \/> : null\}/);
  assert.match(source, /const resultCopyLabel = model\.command[\s\S]*t\("copyOutput"\)[\s\S]*t\("copyError"\)[\s\S]*t\("copyFull"\)/);
  assert.match(source, /function inspectorResultCopy\(/);
  assert.match(source, /const text = parts[\s\S]*\.join\("\\n"\)/);
  assert.doesNotMatch(source, /tool-inspector-value-footer/);
  assert.doesNotMatch(source, /tool-inspector-section-actions/);
  assert.doesNotMatch(source, /<CopyButton value=\{part\.text\} label=\{t\("copyText"\)\} \/>/);
});
