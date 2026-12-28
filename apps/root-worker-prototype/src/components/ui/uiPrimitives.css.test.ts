import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import {
  assertAnyCssRuleDeclarations,
  assertCssDeclarations,
  assertCssPropertyAbsent,
  cssRulesFor,
  hasCssSelector,
  readCss,
} from "../../test/cssSource";
import {
  staticImportSpecifiers,
  parseSourceFile,
} from "../../test/tsxSource";

const theme = readCss(new URL("../../theme.css", import.meta.url));
const primitives = readCss(new URL("../../ui-primitives.css", import.meta.url));

const geometryTokens: Record<string, string> = {
  "--radius-xs": "4px",
  "--radius-sm": "6px",
  "--radius-md": "8px",
  "--radius-lg": "12px",
  "--radius-pill": "999px",
  "--control-h-sm": "24px",
  "--control-h-md": "28px",
  "--control-h-lg": "32px",
  "--row-h": "34px",
  "--focus-w": "2px",
  "--focus-o": "2px",
  "--space-1": "4px",
  "--space-2": "8px",
  "--space-3": "12px",
  "--space-4": "16px",
  "--text-xs": "11px",
  "--text-sm": "12px",
  "--text-md": "13px",
};

test("geometry and state tokens are added once to the light :root block", () => {
  const roots = cssRulesFor(theme, ":root");
  assert.equal(roots.length, 1, "theme.css keeps a single :root token block");
  for (const [token, value] of Object.entries(geometryTokens)) {
    assert.equal(
      roots[0]!.declarations.get(token),
      value,
      `${token} must keep its P1 geometry value`,
    );
  }
  const css = readFile("../../theme.css");
  for (const token of Object.keys(geometryTokens)) {
    assert.equal(
      [...css.matchAll(new RegExp(`${token}\\s*:`, "g"))].length,
      1,
      `${token} is defined once and inherited by both themes`,
    );
  }
});

test("ui-primitives.css uses only theme tokens and has no dark override block", () => {
  const css = readFile("../../ui-primitives.css");
  assert.doesNotMatch(css, /#[0-9a-fA-F]{3,8}\b/);
  assert.doesNotMatch(css, /\brgba?\(/);
  assert.doesNotMatch(css, /data-(?:resolved-)?theme/);
  assert.doesNotMatch(css, /prefers-color-scheme/);
  assert.match(css, /var\(--ui-row-depth/);
});

test("both renderer entries import theme, app styles, then primitives in order", () => {
  for (const entry of ["main.tsx", "web-main.tsx"]) {
    const source = parseSourceFile(new URL(`../../${entry}`, import.meta.url));
    const imports = staticImportSpecifiers(source);
    const themeIndex = imports.indexOf("./theme.css");
    const stylesIndex = imports.indexOf("./styles.css");
    const primitivesIndex = imports.indexOf("./ui-primitives.css");
    assert.ok(themeIndex >= 0, `${entry} imports theme.css`);
    assert.ok(stylesIndex > themeIndex, `${entry} loads styles.css after theme.css`);
    assert.ok(
      primitivesIndex > stylesIndex,
      `${entry} loads ui-primitives.css after styles.css`,
    );
  }
});

test("shared focus and disabled recipes are expressed once as token-only rules", () => {
  for (const selector of [
    ".ui-btn:focus-visible",
    ".ui-icon-btn:focus-visible",
    ".ui-select__trigger:focus-visible",
    ".ui-switch:focus-visible",
    ".ui-tab:focus-visible",
    ".ui-menu__item:focus-visible",
    ".ui-input:focus-visible",
    ".ui-row:focus-visible",
  ]) {
    assertCssDeclarations(primitives, selector, {
      outline: "var(--focus-w) solid var(--focus-ring)",
      "outline-offset": "var(--focus-o)",
    });
  }
  for (const selector of [
    ".ui-btn:disabled",
    ".ui-icon-btn:disabled",
    ".ui-select__trigger:disabled",
    ".ui-switch:disabled",
    ".ui-row[aria-disabled=\"true\"]",
  ]) {
    assertCssDeclarations(primitives, selector, {
      opacity: "0.42",
      cursor: "not-allowed",
      "pointer-events": "none",
    });
  }
  assertCssDeclarations(primitives, ".ui-input:disabled", {
    background: "var(--bg-raised-2)",
    opacity: "0.5",
  });
});

test("primitive geometry follows the P1 control and row tokens", () => {
  assertCssDeclarations(primitives, ".ui-btn", {
    height: "var(--control-h-md)",
    "border-radius": "var(--radius-sm)",
  });
  assertCssDeclarations(primitives, ".ui-btn--sm", {
    height: "var(--control-h-sm)",
    "border-radius": "var(--radius-xs)",
  });
  assertCssDeclarations(primitives, ".ui-icon-btn", {
    width: "28px",
    height: "28px",
    "border-radius": "var(--radius-pill)",
  });
  assertCssDeclarations(primitives, ".ui-select__trigger", {
    height: "var(--control-h-lg)",
    "border-radius": "var(--radius-md)",
  });
  assertCssDeclarations(primitives, ".ui-select__menu", {
    "border-radius": "var(--radius-lg)",
    "box-shadow": "var(--shadow-popover)",
    "min-width": "100%",
  });
  assertCssDeclarations(primitives, ".ui-switch__track", {
    width: "32px",
    height: "18px",
    "border-radius": "var(--radius-pill)",
  });
  assertCssDeclarations(primitives, ".ui-switch__thumb", {
    width: "14px",
    height: "14px",
    "border-radius": "var(--radius-pill)",
  });
  assertCssDeclarations(primitives, ".ui-tab", {
    height: "var(--control-h-md)",
    "border-radius": "var(--radius-pill)",
  });
  assertCssDeclarations(primitives, ".ui-tabstrip__add", {
    position: "sticky",
    right: "0",
  });
  assertCssDeclarations(primitives, ".ui-menu__item", {
    "min-height": "var(--control-h-md)",
    "border-radius": "var(--radius-sm)",
  });
  assertCssDeclarations(primitives, ".ui-row", {
    "min-height": "var(--row-h)",
    "border-radius": "var(--radius-sm)",
  });
  assertCssDeclarations(primitives, ".ui-field", {
    "grid-template-columns": "128px minmax(0, 1fr)",
  });
  assertCssDeclarations(primitives, ".ui-context-swatch", {
    width: "8px",
    height: "8px",
    "border-radius": "2px",
    background: "var(--ctx-other-tools)",
  });
  assertCssDeclarations(primitives, ".ui-context-swatch--sm", {
    width: "7px",
    height: "7px",
  });
  assertCssDeclarations(primitives, ".ui-disclosure", {
    width: "28px",
    height: "28px",
    "border-radius": "var(--radius-sm)",
  });
  assertCssDeclarations(primitives, ".ui-disclosure--sm", {
    width: "var(--control-h-sm)",
    height: "var(--control-h-sm)",
    "border-radius": "var(--radius-sm)",
  });
  assertCssDeclarations(primitives, ".ui-disclosure__chevron", {
    width: "16px",
    height: "16px",
    transform: "rotate(-90deg)",
  });
  assertAnyCssRuleDeclarations(primitives, ".ui-disclosure__chevron", {
    transition: "transform 150ms cubic-bezier(0.2, 0.8, 0.2, 1)",
  });
  assertCssDeclarations(primitives, ".ui-disclosure__chevron.is-open", {
    transform: "rotate(0deg)",
  });
});

test("state recipes match hover, active, selected, error and invalid contracts", () => {
  assertCssDeclarations(primitives, ".ui-btn--secondary:hover", {
    background: "var(--bg-hover)",
    color: "var(--text-primary)",
  });
  assertCssDeclarations(primitives, ".ui-btn--primary:active", {
    filter: "brightness(0.9)",
  });
  assertCssDeclarations(primitives, ".ui-select__option[aria-selected=\"true\"]", {
    background: "var(--accent-soft)",
    color: "var(--accent-text)",
  });
  assertCssDeclarations(primitives, ".ui-tab[aria-selected=\"true\"]", {
    background: "var(--accent-soft)",
    color: "var(--accent-text)",
  });
  assertCssDeclarations(primitives, ".ui-row[aria-current=\"true\"]", {
    background: "var(--bg-active)",
    color: "var(--text-primary)",
    "font-weight": "600",
  });
  assertCssDeclarations(primitives, ".ui-input:focus", {
    "border-color": "var(--accent)",
    "box-shadow": "0 0 0 1px var(--accent)",
    outline: "none",
  });
  assertCssDeclarations(primitives, ".ui-input[aria-invalid=\"true\"]", {
    "border-color": "var(--status-danger)",
    "box-shadow": "0 0 0 1px var(--status-danger)",
  });
  assertCssDeclarations(primitives, ".ui-row:hover .ui-row__actions", {
    display: "inline-flex",
  });
  assertCssDeclarations(primitives, ".ui-row:focus-within .ui-row__actions", {
    display: "inline-flex",
  });
  // Sidebar row actions share the row's hover background instead of painting
  // their own surface behind the icons.
  for (const selector of [
    ".ui-row__act:hover",
    ".ui-row__act--danger:hover",
    ".tree-config-button:hover",
    ".tree-delete-button:hover",
    ".chat-config-button:hover",
    ".chat-delete-button:hover",
  ]) {
    assertCssPropertyAbsent(primitives, selector, "background");
  }
});

test("all P1 primitive class families are present", () => {
  for (const selector of [
    ".ui-btn",
    ".ui-icon-btn",
    ".ui-disclosure",
    ".ui-disclosure__chevron",
    ".ui-select__trigger",
    ".ui-switch",
    ".ui-check__box",
    ".ui-check__radio",
    ".ui-segmented",
    ".ui-tabs",
    ".ui-tabstrip",
    ".ui-menu",
    ".ui-input",
    ".ui-textarea",
    ".ui-field",
    ".ui-badge",
    ".ui-chip",
    ".ui-context-swatch",
    ".ui-dot",
    ".ui-row",
  ]) {
    assert.equal(hasCssSelector(primitives, selector), true, `${selector} exists`);
  }
  assertCssDeclarations(primitives, ".ui-tabs--vertical .ui-tab[aria-selected=\"true\"]", {
    "border-color": "transparent",
  });
});

function readFile(relativePath: string): string {
  return readFileSync(new URL(relativePath, import.meta.url), "utf8");
}
