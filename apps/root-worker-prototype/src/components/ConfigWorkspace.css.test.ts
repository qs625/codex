import assert from "node:assert/strict";
import test from "node:test";
import {
  assertCssDeclarations,
  assertCssSelectorAbsent,
  cssRulesFor,
  readCss,
} from "../test/cssSource";

const workspaceCss = readCss(new URL("./ConfigWorkspace.css", import.meta.url));
const primitivesCss = readCss(new URL("../ui-primitives.css", import.meta.url));
const themeCss = readCss(new URL("../theme.css", import.meta.url));

test("config list rows override ui-btn centering so labels hug the left edge", () => {
  assertCssDeclarations(primitivesCss, ".ui-btn", { "justify-content": "center" });
  assertCssDeclarations(workspaceCss, "button.config-resource-select", {
    display: "grid",
    "grid-template-columns": "minmax(0, 1fr)",
    "justify-content": "start",
    "justify-items": "stretch",
    "white-space": "normal",
  });
  assertCssDeclarations(workspaceCss, ".config-provider-list button.config-provider-option", {
    display: "grid",
    "grid-template-columns": "minmax(0, 1fr)",
    "justify-content": "start",
    "justify-items": "stretch",
    "white-space": "normal",
  });
});

test("stream idle timeout keeps the same 160px width as the other retry inputs", () => {
  assertCssDeclarations(workspaceCss, ".config-provider-retry-control .ui-input", { "max-width": "160px" });
  assertCssDeclarations(workspaceCss, ".config-provider-retry-field-full", { "grid-column": "1 / -1" });
  assertCssSelectorAbsent(workspaceCss, ".config-provider-retry-field-full .config-provider-retry-control .ui-input");
});

test("config navigation tabs reuse the shared .ui-tab recipe instead of overriding it", () => {
  assertCssDeclarations(primitivesCss, ".ui-tab", {
    "border-radius": "var(--radius-pill)",
    background: "var(--bg-hover)",
    color: "var(--text-secondary)",
  });
  assertCssDeclarations(primitivesCss, ".ui-tab:hover", { background: "var(--bg-active)", color: "var(--text-primary)" });
  assertCssDeclarations(primitivesCss, ".ui-tab[aria-selected=\"true\"]", {
    background: "var(--accent-soft)",
    color: "var(--accent-text)",
  });
  // The workspace only adjusts the vertical-list layout; it must not reset the
  // shared radius/background/selected recipe (which made Config tabs look
  // different from every other tab).
  const baseTab = cssRulesFor(workspaceCss, ".config-workspace-nav [role=\"tab\"]").find((rule) => !rule.media);
  assert.ok(baseTab, "base Config navigation tab rule");
  assert.equal(baseTab!.declarations.get("justify-content"), "flex-start");
  assert.equal(baseTab!.declarations.get("width"), "100%");
  assert.equal(baseTab!.declarations.get("border-radius"), "var(--radius-sm)");
  assert.equal(baseTab!.declarations.get("text-align"), "left");
  assertCssSelectorAbsent(workspaceCss, ".config-workspace-nav [role=\"tab\"][aria-selected=\"true\"]");
  assertCssSelectorAbsent(workspaceCss, ".config-workspace-nav [role=\"tab\"]:hover");
  // Dark mode also delegates to the same `.ui-tab` recipe (resting bg-hover,
  // hover bg-active, selected accent-soft) instead of its own palette.
  assertCssDeclarations(themeCss, '[data-resolved-theme="dark"] .config-workspace-nav [role="tab"]', {
    background: "var(--bg-hover)",
    color: "var(--text-secondary)",
  });
  assertCssDeclarations(themeCss, '[data-resolved-theme="dark"] .config-workspace-nav [role="tab"]:not([aria-selected="true"]):hover', {
    background: "var(--bg-active)",
    color: "var(--text-primary)",
  });
  assertCssDeclarations(themeCss, '[data-resolved-theme="dark"] .config-workspace-nav [aria-selected="true"]', {
    background: "var(--accent-soft)",
    color: "var(--accent-text)",
  });
  assert.equal(
    cssRulesFor(themeCss, '[data-resolved-theme="dark"] .config-workspace-nav [role="tab"]').some((rule) => rule.declarations.get("background") === "transparent"),
    false,
    "dark Config tabs keep the shared .ui-tab resting surface",
  );
  // Grouped navigation + local tag + scope line are styled here (the narrow
  // container flips the group row, so only the base rule is asserted).
  const baseGroup = cssRulesFor(workspaceCss, ".config-workspace-nav .ngroup").find((rule) => !rule.media);
  assert.ok(baseGroup, "base navigation group rule");
  assert.equal(baseGroup!.declarations.get("display"), "flex");
  assert.equal(baseGroup!.declarations.get("flex-direction"), "column");
  assertCssDeclarations(workspaceCss, ".config-nav-tag", { "font-size": "10px", "white-space": "nowrap" });
  assertCssDeclarations(workspaceCss, ".config-scope-line", { display: "flex", "justify-content": "space-between" });
});
