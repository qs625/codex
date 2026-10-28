import assert from "node:assert/strict";
import test from "node:test";
import { renderToStaticMarkup } from "react-dom/server";

import { ToolInspectorPanel } from "./ToolInspector";
import type { ThreadItem } from "../types";

test("ordinary inspector has only Parameters and Result primary sections", () => {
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
  assert.match(markup, />Parameters</);
  assert.match(markup, />Result</);
  assert.match(markup, /Open full result/);
  assert.match(markup, /Copy full/);
  assert.doesNotMatch(markup, />Overview</);
  assert.doesNotMatch(markup, />Audit</);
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
