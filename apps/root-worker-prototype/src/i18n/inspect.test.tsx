import assert from "node:assert/strict";
import test from "node:test";
import { renderToStaticMarkup } from "react-dom/server";
import { localeStore, assertCatalogParity } from "./index";
import { en, zhCN } from "./catalogs/inspect";
import { en as shellEn, zhCN as shellZh } from "./catalogs/shell";
import { ToolInspectorPanel } from "../components/ToolInspector";
import { JsonSchemaViewer } from "../components/JsonSchemaViewer";
import { AppErrorFallback, rootMountErrorFallbackHtml } from "../components/AppErrorBoundary";
import { reduceSelfCommandState, INITIAL_SELF_COMMAND_STATE } from "../components/useSelfCommandController";

test("Inspect/Shell catalog parity and bilingual projection keep code, IDs, schema and raw diagnostics exact", () => {
  assertCatalogParity(en, zhCN);
  assertCatalogParity(shellEn, shellZh);
  try {
    localeStore.setPreference("zh-CN");
    const raw = "const Provider_ID = '<script>raw</script>';";
    const markup = renderToStaticMarkup(<ToolInspectorPanel item={{
      type: "builtinToolCall", id: "tool-id", tool: "functions.exec",
      status: "running", arguments: { code: raw }, output: null,
    }} onClose={() => {}} />);
    assert.match(markup, /输入 · JavaScript/);
    assert.match(markup, /等待结果/);
    assert.match(markup, /functions\.exec/);
    assert.match(markup, /Provider_ID/);
    assert.doesNotMatch(markup, /<script>/);
    const schema = renderToStaticMarkup(<JsonSchemaViewer schema={{
      properties: { Provider_ID: { type: "string", description: "Original Tool description" } },
      required: ["Provider_ID"],
    }} />);
    assert.match(schema, /属性/);
    assert.match(schema, /必填/);
    assert.match(schema, /Provider_ID/);
    assert.match(schema, /Original Tool description/);
    const error = renderToStaticMarkup(<AppErrorFallback error={new Error("RAW_E_PROVIDER")} />);
    assert.match(error, /重新加载/);
    assert.match(error, /RAW_E_PROVIDER/);
    assert.match(rootMountErrorFallbackHtml("<raw>"), /&lt;raw&gt;/);
    localeStore.setPreference("en");
    assert.match(renderToStaticMarkup(<JsonSchemaViewer schema={{}} />), /Input JSON Schema/);
    const duration = renderToStaticMarkup(<ToolInspectorPanel item={{
      type: "commandExecution", id: "rounding", command: "raw command", cwd: "/raw",
      status: "completed", aggregatedOutput: "", exitCode: 0, durationMs: 2550,
    }} onClose={() => {}} />);
    assert.match(duration, /2\.5 s/);
    assert.doesNotMatch(duration, /2\.6 s/);
  } finally { localeStore.setPreference("en"); }
});

test("self command retains product message identity independently of current locale and raw error text", () => {
  const unavailable = reduceSelfCommandState(INITIAL_SELF_COMMAND_STATE, { type: "unavailableInBrowser" });
  assert.deepEqual(unavailable.unavailableMessage, { messageKey: "desktopOnly" });
  const failed = reduceSelfCommandState(unavailable, { type: "loadFailed", error: "RAW_E_CONFIG" });
  assert.equal(failed.error, "RAW_E_CONFIG");
  assert.deepEqual(failed.unavailableMessage, { messageKey: "selfUnavailable" });
});
