"use strict";

// A presentation of structuredContent, never a second observation or ref store.
// Quoting keeps untrusted page strings on one line, including backticks/newlines.
const quoted = value => JSON.stringify(String(value ?? "")).replace(/`/g, "\\u0060");
function formatBrowserResponse(data) {
  const sections = [];
  const section = (name, lines) => sections.push(`### ${name}\n${lines.join("\n")}`);
  if (data.error && typeof data.error === "object") {
    section("Error", [`- Code: ${quoted(data.error.code)}`, `- Message: ${quoted(data.error.message)}`]);
    return sections.join("\n");
  }
  if (data.tabId && !data.closed) {
    section("Page", [
      `- Tab ID: ${quoted(data.tabId)}`,
      `- Page URL: ${quoted(data.url)}`,
      `- Page Title: ${quoted(data.title)}`,
      ...(data.loading ? ["- Status: loading"] : []),
      ...(data.status ? [`- Status: ${quoted(data.status)}`] : []),
    ]);
  }
  if (Array.isArray(data.tabs)) section("Open tabs", data.tabs.length ? data.tabs.map(tab =>
    `- ${quoted(tab.tabId)}: ${quoted(tab.title)} (URL: ${quoted(tab.url)})${tab.loading ? " [loading]" : ""}`) : ["No open tabs."]);
  if (data.closed) section("Result", [`- Closed tab: ${quoted(data.tabId)}`]);
  if (data.recovered) section("Result", [
    `- Released the stuck Browser operation on ${quoted(data.tabId)}; the page was not closed.`,
  ]);
  if (data.performed) section("Action", [
    "Completed.",
    ...(data.observation === "snapshot_required" ? ["Previous snapshot refs are invalid. Take a fresh snapshot before interacting."] : []),
  ]);
  if (typeof data.resultText === "string") section("Result", [
    `- Type: ${data.resultType}`,
    ...(data.truncated ? ["- Truncated: true (value is incomplete)"] : []),
    `\`\`\`${data.resultType === "json" && !data.truncated ? "json" : "text"}`,
    data.resultText.replace(/`/g, "\\u0060"),
    "```",
  ]);
  if (data.snapshotId && Array.isArray(data.elements)) {
    const lines = data.elements.map(entry => {
      const lines = [`- role: ${quoted(entry.role)}`, `  name: ${quoted(entry.name)}`, `  ref: ${quoted(entry.ref)}`];
      if (entry.disabled) lines.push("  disabled: true");
      for (const key of ["checked", "expanded", "selected"]) {
        if (entry[key] !== undefined) lines.push(`  ${key}: ${typeof entry[key] === "boolean" ? entry[key] : quoted(entry[key])}`);
      }
      return lines.join("\n");
    });
    section("Snapshot", [
      `Snapshot ID: ${quoted(data.snapshotId)}`,
      "DOM-derived entries (not a complete accessibility tree):",
      "```yaml",
      ...(lines.length ? lines : ["[]"]),
      "```",
      ...(data.truncated ? ["Truncated: true; only listed refs are returned."] : []),
    ]);
    if (data.text) section("Text", [quoted(data.text)]);
  }
  return sections.join("\n");
}

module.exports = { formatBrowserResponse };
