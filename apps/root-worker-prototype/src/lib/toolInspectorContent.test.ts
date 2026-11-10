import test from "node:test";
import assert from "node:assert/strict";
import { inspectorCode, inspectorCapturedPatch, inspectorContentParts, inspectorInputMayBeBounded, inspectorJavaScriptTokens, supportedInspectorImageSource } from "./toolInspectorContent";
import { buildToolInspectorViewModel, formatInspectorValue, type InspectableToolItem } from "./toolInspector";

const builtin = (tool: string, output: unknown): Extract<InspectableToolItem, { type: "builtinToolCall" }> => ({
  type: "builtinToolCall", id: "call1", tool, arguments: {}, status: "completed", output,
});
const parts = [
  { type: "input_text", text: "<image id=\"captured-id\" />" },
  { type: "input_image", image_url: "https://example.test/recorded.png", detail: "original" },
];

test("native output array and existing exec content body are distinct known envelopes", () => {
  const native = builtin("functions.view_image", { type: "function_call_output", call_id: "call1", output: parts });
  const exec = builtin("exec", { content: parts });
  const expected = [{ type: "text", text: parts[0].text }, { type: "image", src: parts[1].image_url, detail: "original" }];
  assert.deepEqual(inspectorContentParts(native, native.output), expected);
  assert.deepEqual(inspectorContentParts(exec, exec.output), expected);
  assert.equal(inspectorContentParts(native, { type: "function_call_output", call_id: "call1", output: { content: parts } }), null);
  assert.equal(inspectorContentParts(native, { content: parts }), null);
  assert.equal(inspectorContentParts(exec, { type: "function_call_output", call_id: "call1", output: parts }), null);
  assert.deepEqual(inspectorContentParts(native, { type: "function_call_output", call_id: "call1", output: "" }), [{ type: "text", text: "" }]);
});

test("generic image-shaped JSON, paths, tags and unknown siblings never authorize preview", () => {
  const item = builtin("custom", null);
  for (const value of [
    { image_url: "https://example.test/x.png" }, { path: "/tmp/x.png" },
    { output: parts }, JSON.stringify({ content: parts }), { nested: { type: "input_image", image_url: "https://example.test/x.png" } },
  ]) assert.equal(inspectorContentParts(item, value), null);
  assert.equal(inspectorContentParts(builtin("functions.view_image", null), { type: "function_call_output", call_id: "provider-original", output: [...parts, { type: "unknown" }] }), null);
  assert.equal(inspectorContentParts(builtin("exec", null), { content: [...parts, { type: "unknown" }] }), null);
});

test("image sources keep existing remote/raster policy without constructing data URLs", () => {
  for (const source of ["https://example.test/x.png", "http://127.0.0.1:5188/x.jpg", "data:image/png;base64,cG5n"]) {
    assert.equal(supportedInspectorImageSource(source), source);
  }
  for (const source of ["/tmp/x.png", "file:///tmp/x.png", "javascript:alert(1)", "data:image/svg+xml;base64,PHN2Zz4=", "[REDACTED]", "cG5n", "data:image/png;base64,?"]) {
    assert.equal(supportedInspectorImageSource(source), null);
  }
});

test("dynamic typed camelCase content and MCP text are bounded to their original content envelope", () => {
  const dynamic: InspectableToolItem = { type: "dynamicToolCall", id: "d", namespace: null, tool: "x", arguments: {}, status: "completed", success: true, durationMs: 0, contentItems: [] };
  assert.deepEqual(inspectorContentParts(dynamic, [{ type: "inputImage", imageUrl: "https://example.test/image" }]), [{ type: "image", src: "https://example.test/image" }]);
  const mcp: InspectableToolItem = { type: "mcpToolCall", id: "m", server: "captured", tool: "x", status: "completed", arguments: {}, result: null, error: null, durationMs: null };
  assert.deepEqual(inspectorContentParts(mcp, { content: [{ type: "text", text: "reported" }] }), [{ type: "text", text: "reported" }]);
  assert.equal(inspectorContentParts(mcp, { content: [{ type: "image", mimeType: "image/png", data: "cG5n" }] }), null);
});

test("JS identity is canonical exec only, code tokens preserve exact Unicode and whitespace", () => {
  const source = "\uFEFF  const 值 = \"<script>\";\r\n// comment\nawait tools.x(`a${b}`); /* unterminated";
  for (const name of ["exec", "functions.exec"]) assert.equal(inspectorCode(builtin(name, null), { code: source }), source);
  assert.equal(inspectorCode(builtin("custom", null), { code: source }), null);
  assert.equal(inspectorCode(builtin("exec", null), { code: 1 }), null);
  const tokens = inspectorJavaScriptTokens(source);
  assert.equal(tokens.map(token => token.text).join(""), source);
  assert.ok(tokens.some(token => token.kind === "keyword"));
  assert.ok(tokens.some(token => token.kind === "string"));
  assert.deepEqual(inspectorJavaScriptTokens("x".repeat(100001)), [{ kind: "plain", text: "x".repeat(100001) }]);
});

test("producer bounded fallback never infers completeness from 4096 character threshold", () => {
  for (const length of [0, 3, 4096, 5000]) {
    assert.equal(inspectorInputMayBeBounded({ input: "x".repeat(length) }), true);
    assert.equal(inspectorInputMayBeBounded({ unparsed: "x".repeat(length) }), true);
  }
  assert.equal(inspectorInputMayBeBounded({ code: "full" }), false);
  assert.equal(inspectorCapturedPatch(builtin("functions.apply_patch", null), { input: "  *** Begin Patch\r\n" }), "  *** Begin Patch\r\n");
  assert.equal(inspectorCapturedPatch(builtin("custom", null), { input: "patch-looking text" }), null);
});

test("partial and projections use the same redacted source as the audit", () => {
  const item = builtin("exec", { content: "partial", api_key: "sensitive" });
  item.status = "running";
  const before = JSON.stringify(item);
  const model = buildToolInspectorViewModel(item);
  assert.deepEqual(model.result, { kind: "pending", partial: true, value: { content: "partial", api_key: "[REDACTED]" } });
  assert.deepEqual(inspectorContentParts(item, model.recordedResult), [{ type: "text", text: "partial" }]);
  assert.equal(JSON.stringify(model).includes("sensitive"), false);
  assert.equal(JSON.stringify(item), before);
});

test("unserializable audit values remain readable and new audit projections preserve redaction", () => {
  assert.equal(typeof formatInspectorValue(undefined), "string");
  assert.equal(formatInspectorValue(Symbol("opaque")), "Symbol(opaque)");
  const items: InspectableToolItem[] = [
    { type: "mcpToolCall", id: "m", server: "docs", tool: "read", status: "failed", arguments: { token: "hidden" }, result: { content: [{ type: "text", text: "partial" }], password: "hidden" }, error: { message: "failed", secret: "hidden" }, durationMs: 0 },
    { type: "dynamicToolCall", id: "d", namespace: "captured", tool: "read", status: "running", arguments: { password: "hidden" }, contentItems: [{ type: "inputText", text: "partial", secret: "hidden" }], success: null, durationMs: null },
  ];
  for (const item of items) {
    const model = buildToolInspectorViewModel(item);
    assert.equal(JSON.stringify(model).includes("hidden"), false);
    assert.equal(JSON.stringify(model).includes("[REDACTED]"), true);
    assert.equal(model.source.type, item.type);
  }
});
