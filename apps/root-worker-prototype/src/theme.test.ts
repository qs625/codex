import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { cssRulesFor, parseCss, readCss } from "./test/cssSource";

const DARK = '[data-resolved-theme="dark"]';

function darkSelector(selector: string): string {
  return `${DARK} ${selector}`;
}

// Final declaration for a property among the dark rules that target exactly
// `selector` (last rule wins; all dark selectors share one specificity).
function darkValue(rules: ReturnType<typeof readCss>, selector: string, property: string) {
  let value: string | undefined;
  for (const rule of cssRulesFor(rules, darkSelector(selector))) {
    if (rule.declarations.has(property)) value = rule.declarations.get(property);
  }
  return value;
}

test("dark theme: HoverRow compatibility rows use shared semantic tokens", () => {
  const theme = readCss(new URL("./theme.css", import.meta.url));
  const styles = readCss(new URL("./styles.css", import.meta.url));
  const primitives = readCss(new URL("./ui-primitives.css", import.meta.url));
  assert.equal(
    darkValue(theme, ".chat-list-row-shell:hover", "color"),
    undefined,
    "dark overrides are unnecessary once the row recipe is token-only",
  );
  assert.equal(
    cssRulesFor(styles, ".chat-list-row-shell:hover").some((rule) => rule.declarations.get("color") === "#18181b"),
    false,
    "styles.css no longer carries a light-only hover color",
  );
  assert.equal(
    cssRulesFor(primitives, ".chat-list-row-shell:hover").some((rule) =>
      rule.declarations.get("background") === "var(--bg-hover)" &&
      rule.declarations.get("color") === "var(--text-primary)",
    ),
    true,
    "ui-primitives.css owns the shared hover recipe",
  );
});

test("dark theme: tool inspector error heading and preview error stay dark", () => {
  const theme = readCss(new URL("./theme.css", import.meta.url));
  assert.equal(
    darkValue(theme, ".tool-inspector-error strong", "color"),
    "var(--text-primary)",
  );
  assert.equal(darkValue(theme, ".preview-edit-error", "color"), "var(--status-danger)");
  assert.equal(
    darkValue(theme, ".preview-edit-error", "background"),
    "var(--status-danger-bg)",
  );
  assert.equal(
    darkValue(theme, ".preview-edit-error", "border-color"),
    "rgba(248, 113, 113, 0.28)",
  );
});

test("dark theme: context inspector unavailable button is not left on the light surface", () => {
  const theme = readCss(new URL("./theme.css", import.meta.url));
  assert.equal(
    darkValue(theme, ".context-inspector-unavailable button", "background"),
    "var(--bg-raised-2)",
  );
  assert.equal(
    darkValue(theme, ".context-inspector-unavailable button", "border-color"),
    "var(--border-default)",
  );
  assert.equal(
    darkValue(theme, ".context-inspector-unavailable button", "color"),
    "var(--accent)",
  );
  assert.equal(
    darkValue(theme, ".context-inspector-unavailable button:hover", "background"),
    "var(--accent-soft)",
  );
});

test("dark theme: compact cards stay flat like the light baseline", () => {
  const theme = readCss(new URL("./theme.css", import.meta.url));
  assert.equal(
    cssRulesFor(theme, darkSelector(".compact-card")).length,
    0,
    "theme.css must not re-card the flat compact-card",
  );
  // The light flat reset remains the only compact-card surface.
  const styles = readCss(new URL("./styles.css", import.meta.url));
  const flat = cssRulesFor(styles, ".compact-card").at(-1);
  assert.equal(flat?.declarations.get("border"), "0");
  assert.equal(flat?.declarations.get("background"), "transparent");
});

test("dark theme: merged rules keep their effective declarations", () => {
  const theme = readCss(new URL("./theme.css", import.meta.url));
  assert.equal(darkValue(theme, ".tool-inspector-section", "box-shadow"), "none");
  assert.equal(darkValue(theme, ".tool-inspector-section", "background"), "transparent");
  assert.equal(darkValue(theme, ".context-inspector-tab", "background"), "var(--bg-raised-2)");
  assert.equal(darkValue(theme, ".context-inspector-tab", "color"), "var(--text-secondary)");
  assert.equal(
    darkValue(theme, ".context-inspector-tab.selected", "border-color"),
    "rgba(111, 168, 255, 0.32)",
  );
  assert.equal(
    darkValue(theme, ".context-inspector-semantic-group", "border-color"),
    "var(--border-subtle)",
  );
  assert.equal(darkValue(theme, ".app-annotation-editor", "box-shadow"), "var(--shadow-popover)");
  assert.equal(
    darkValue(theme, ".android-connect-payload-row code", "border-color"),
    "var(--border-subtle)",
  );
  assert.equal(
    darkValue(theme, ".config-workspace-nav", "border-bottom-color"),
    "var(--border-subtle)",
  );
  assert.equal(
    darkValue(theme, ".config-resource-detail", "border-top-color"),
    "var(--border-subtle)",
  );
  assert.equal(darkValue(theme, ".composer-usage-popover", "color"), "var(--text-secondary)");
  assert.equal(darkValue(theme, ".artifact-card", "border-color"), "rgba(111, 168, 255, 0.18)");
  assert.equal(darkValue(theme, ".artifact-card", "background"), "var(--bg-raised)");
  assert.equal(darkValue(theme, ".markdown-code-block", "background"), "var(--bg-code)");
  assert.equal(darkValue(theme, ".markdown-code-block", "border-color"), "var(--border-subtle)");
  assert.equal(darkValue(theme, ".markdown-code-block", "box-shadow"), "none");
  assert.equal(darkValue(theme, ".artifact-markdown-preview", "background"), "var(--bg-code)");
  assert.equal(darkValue(theme, ".artifact-markdown-preview", "border-color"), "var(--border-subtle)");
  assert.equal(darkValue(theme, ".artifact-source pre", "background"), "var(--bg-code)");
  assert.equal(darkValue(theme, ".artifact-source pre", "border-color"), "var(--border-subtle)");
});

test("dark theme: dead selectors and duplicate blocks are gone", () => {
  const css = readFileSync(new URL("./theme.css", import.meta.url), "utf8");
  const rules = parseCss(css);
  for (const selector of [
    ".context-inspector-section-size",
    ".context-inspector-tab-count",
    ".panel-rail-badge",
    ".cloud-agent-console",
    // T69-77 replaced the old Thread Analysis hierarchy with `.ta__*` rules.
    ".goal-detail-card",
    ".goal-detail-actions",
    ".goal-detail-cancel",
    ".goal-detail-objective",
    ".goal-detail-empty",
    ".goal-detail-error",
    ".goal-detail-metrics",
    ".goal-detail-primary-action",
    ".context-budget-card",
    ".context-budget-header",
    ".context-budget-note",
    ".context-section-card",
    ".context-inline-metric",
    ".context-skill-list",
    ".context-skill-row",
    ".context-skill-copy",
    ".monitor-section-list",
    ".monitor-section",
    ".monitor-section-title",
    ".monitor-kind-dot",
    ".monitor-list",
    ".monitor-row",
    ".monitor-row-main",
    ".monitor-status",
    ".monitor-empty",
    ".thread-analysis-metadata",
    ".analysis-section-title",
    ".project-task-list-tabs",
    ".project-task-list-tab",
    ".project-task-list-tab-label",
    ".project-task-list-tab-count",
  ]) {
    assert.equal(
      rules.some((rule) => rule.selector === darkSelector(selector)),
      false,
      `${selector} has no producer in src and must not carry a dark override`,
    );
  }
  // The eight duplicated selector blocks were folded into a single rule each.
  for (const selector of [
    ".tool-inspector-section",
    ".context-inspector-tab",
    ".context-inspector-tab.selected",
    ".context-inspector-semantic-group",
    ".app-annotation-editor",
    ".android-connect-payload-row code",
    ".config-workspace-nav",
    ".config-resource-detail",
  ]) {
    assert.equal(
      cssRulesFor(rules, darkSelector(selector)).length,
      1,
      `${selector} must have exactly one dark rule`,
    );
  }
});

test("dark theme: header comment documents the real selector contract", () => {
  const css = readFileSync(new URL("./theme.css", import.meta.url), "utf8");
  assert.match(css, /data-resolved-theme="dark"/);
  assert.doesNotMatch(css, /flat-card independence tests/);
});

test("dark theme: provider badges and provider description stay readable", () => {
  const theme = readCss(new URL("./theme.css", import.meta.url));
  const styles = readCss(new URL("./styles.css", import.meta.url));
  assert.equal(
    darkValue(theme, ".tree-node-provider-badge", "color"),
    "var(--accent-text)",
  );
  assert.equal(
    darkValue(theme, ".tree-node-provider-badge", "background"),
    "rgba(111, 168, 255, 0.16)",
  );
  assert.equal(
    darkValue(theme, ".thread-chip-provider", "color"),
    "var(--accent-text)",
  );
  assert.equal(
    darkValue(theme, ".sidebar-create-provider-description", "color"),
    "var(--text-tertiary)",
  );
  // The light rules stay present so the light appearance is unchanged.
  assert.ok(
    cssRulesFor(styles, ".tree-node-provider-badge").some((rule) =>
      rule.declarations.has("background"),
    ),
  );
  assert.ok(
    cssRulesFor(styles, ".sidebar-create-provider-description").some((rule) =>
      rule.declarations.has("color"),
    ),
  );
});

test("dark theme: sidebar row action hover keeps the row background only", () => {
  const theme = readCss(new URL("./theme.css", import.meta.url));
  for (const selector of [
    ".chat-delete-button:hover",
    ".chat-delete-button:focus-visible",
    ".tree-delete-button:hover",
    ".tree-delete-button:focus-visible",
    ".cloud-agent-sidebar-delete:hover",
    ".cloud-agent-sidebar-delete:focus-visible",
  ]) {
    assert.equal(darkValue(theme, selector, "color"), "var(--status-danger)", selector);
    assert.equal(
      darkValue(theme, selector, "background"),
      undefined,
      `${selector} must not paint its own background in dark theme`,
    );
  }
  for (const selector of [
    ".chat-config-button:hover",
    ".chat-config-button:focus-visible",
    ".tree-config-button:hover",
    ".tree-config-button:focus-visible",
    ".cloud-agent-sidebar-config:hover",
    ".cloud-agent-sidebar-config:focus-visible",
  ]) {
    assert.equal(darkValue(theme, selector, "color"), "var(--text-primary)", selector);
    assert.equal(
      darkValue(theme, selector, "background"),
      undefined,
      `${selector} must not paint its own background in dark theme`,
    );
  }
});
