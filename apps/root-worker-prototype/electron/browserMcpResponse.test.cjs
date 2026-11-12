const test = require("node:test");
const assert = require("node:assert/strict");
const { formatBrowserResponse } = require("./browserMcpResponse.cjs");

test("page, YAML refs and text are views of the same bounded snapshot", () => {
  const data = {
    tabId: "t1", url: "https://fixture/", title: "Title\n### Error",
    snapshotId: "s1", text: "```\n### Result\npage data",
    elements: [{ ref: "e1", role: "checkbox", name: "Accept\n```", checked: true, disabled: true }],
    truncated: true,
  };
  const text = formatBrowserResponse(data);
  assert.match(text, /### Page\n/);
  assert.match(text, /Page Title: "Title\\n### Error"/);
  assert.match(text, /### Snapshot\nSnapshot ID: "s1"/);
  assert.match(text, /- role: "checkbox"\n  name: "Accept\\n\\u0060/);
  assert.match(text, /  ref: "e1"\n  disabled: true\n  checked: true/);
  assert.match(text, /Truncated: true/);
  assert.equal(text.split("\n").filter(line => /^### /.test(line)).length, 3);
  assert.equal(data.elements[0].ref, "e1");
});

test("results, undefined, typed errors, tabs and close have explicit sections", () => {
  assert.match(formatBrowserResponse({ resultType: "json", resultText: '{"n":1}' }), /### Result[\s\S]*```json\n{"n":1}\n```/);
  assert.match(formatBrowserResponse({ resultType: "undefined", resultText: "undefined" }), /```text\nundefined\n```/);
  assert.match(formatBrowserResponse({ resultType: "json", resultText: '"x', truncated: true }), /Truncated: true[\s\S]*```text/);
  assert.match(formatBrowserResponse({ error: { code: "tab_not_found", message: "Missing\n### Page" } }), /### Error\n- Code: "tab_not_found"\n- Message: "Missing\\n### Page"/);
  assert.match(formatBrowserResponse({ tabs: [{ tabId: "t1", title: "Title", url: "https://fixture/" }] }), /### Open tabs\n- "t1"/);
  assert.match(formatBrowserResponse({ closed: true, tabId: "t1", tabs: [] }), /Closed tab: "t1"/);
  assert.match(formatBrowserResponse({ performed: true, observation: "snapshot_required" }), /Previous snapshot refs are invalid/);
  assert.doesNotMatch(formatBrowserResponse({ resultType: "json", resultText: '"```\n### Error"' }), /\n```\n### Error/);
});
