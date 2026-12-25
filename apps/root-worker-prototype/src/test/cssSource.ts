// Minimal CSS reader for assertions.
//
// Stylesheet tests used to regex the raw text (`.panel-resizer {[\s\S]*background: transparent;`),
// which breaks on comments, reordering or reformatting. Parsing rules into
// selector -> declarations keeps the same intent (which declarations a
// selector carries) without depending on layout.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

export type CssRule = {
  selector: string;
  declarations: Map<string, string>;
  // Enclosing grouping at-rule prelude (e.g. `@media (max-width: 720px)`), if any.
  media?: string;
};

function normalizeSelector(selector: string): string {
  return selector.replace(/\s+/g, " ").replace(/\s*,\s*/g, ",").trim();
}

export function parseCss(cssText: string): CssRule[] {
  const text = cssText.replace(/\/\*[\s\S]*?\*\//g, "");
  const rules: CssRule[] = [];
  parseBlock(text, 0, text.length, rules);
  return rules;
}

function parseBlock(
  text: string,
  start: number,
  end: number,
  rules: CssRule[],
  media?: string,
): void {
  let index = start;
  let selectorStart = start;
  while (index < end) {
    const char = text[index];
    if (char === "{") {
      const selector = normalizeSelector(text.slice(selectorStart, index));
      const close = findMatchingBrace(text, index, end);
      const body = text.slice(index + 1, close);
      if (selector.startsWith("@")) {
        parseBlock(body, 0, body.length, rules, media ?? selector);
      } else {
        // A selector list applies to each selector independently.
        for (const part of selector.split(",")) {
          rules.push({
            selector: normalizeSelector(part),
            declarations: parseDeclarations(body),
            ...(media ? { media } : {}),
          });
        }
      }
      index = close + 1;
      selectorStart = index;
      continue;
    }
    index += 1;
  }
}

function findMatchingBrace(text: string, openIndex: number, end: number): number {
  let depth = 0;
  for (let index = openIndex; index < end; index += 1) {
    if (text[index] === "{") depth += 1;
    else if (text[index] === "}") {
      depth -= 1;
      if (depth === 0) return index;
    }
  }
  assert.fail(`unbalanced CSS block starting at ${openIndex}`);
}

function parseDeclarations(body: string): Map<string, string> {
  const declarations = new Map<string, string>();
  for (const chunk of body.split(";")) {
    const colon = chunk.indexOf(":");
    if (colon === -1) continue;
    const property = chunk.slice(0, colon).trim();
    const value = chunk.slice(colon + 1).replace(/\s+/g, " ").trim();
    if (property) declarations.set(property, value);
  }
  return declarations;
}

export function readCss(url: URL): CssRule[] {
  return parseCss(readFileSync(url, "utf8"));
}

export function cssRule(rules: CssRule[], selector: string): Map<string, string> {
  const wanted = normalizeSelector(selector);
  const matches = rules.filter((rule) => rule.selector === wanted);
  assert.ok(matches.length > 0, `expected CSS rule for ${selector}`);
  const merged = new Map<string, string>();
  for (const rule of matches) {
    for (const [property, value] of rule.declarations) merged.set(property, value);
  }
  return merged;
}

export function assertCssDeclarations(
  rules: CssRule[],
  selector: string,
  expected: Record<string, string>,
): void {
  const declarations = cssRule(rules, selector);
  for (const [property, value] of Object.entries(expected)) {
    assert.equal(
      declarations.get(property),
      value.replace(/\s+/g, " ").trim(),
      `${selector} { ${property} }`,
    );
  }
}

export function hasCssSelector(rules: CssRule[], selector: string): boolean {
  const wanted = normalizeSelector(selector);
  return rules.some((rule) => rule.selector === wanted);
}

export function cssRulesFor(rules: CssRule[], selector: string): CssRule[] {
  const wanted = normalizeSelector(selector);
  return rules.filter((rule) => rule.selector === wanted);
}

// Asserts some rule for `selector` carries exactly these declarations. Use it
// when later rules are allowed to override the property (check the cascade
// separately) — the point here is that the intent is expressed at all.
export function assertAnyCssRuleDeclarations(
  rules: CssRule[],
  selector: string,
  expected: Record<string, string>,
): void {
  const candidates = cssRulesFor(rules, selector);
  assert.ok(candidates.length > 0, `expected CSS rule for ${selector}`);
  const matches = candidates.some((rule) =>
    Object.entries(expected).every(
      ([property, value]) =>
        rule.declarations.get(property) === value.replace(/\s+/g, " ").trim(),
    ),
  );
  assert.ok(
    matches,
    `expected a ${selector} rule with ${JSON.stringify(expected)}, got ${JSON.stringify(
      candidates.map((rule) => Object.fromEntries(rule.declarations)),
    )}`,
  );
}

// The last declaration for a property across all rules, i.e. the cascade value.
export function cascadedCssValue(rules: CssRule[], selector: string, property: string): string | undefined {
  let value: string | undefined;
  for (const rule of cssRulesFor(rules, selector)) {
    if (rule.declarations.has(property)) value = rule.declarations.get(property);
  }
  return value;
}

export function cssSelectors(cssText: string): string[] {
  return parseCss(cssText).map((rule) => rule.selector);
}

export function assertCssSelectorAbsent(rules: CssRule[], selector: string): void {
  assert.equal(hasCssSelector(rules, selector), false, `unexpected CSS rule for ${selector}`);
}

export function assertCssPropertyAbsent(
  rules: CssRule[],
  selector: string,
  property: string,
): void {
  const declarations = cssRule(rules, selector);
  assert.equal(declarations.has(property), false, `${selector} must not declare ${property}`);
}

// A CSS custom property value (`--name: value`), looked up across all rules
// (custom properties are usually declared on :root or a theme selector).
export function cssCustomProperty(rules: CssRule[], name: string): string {
  const property = name.startsWith("--") ? name : `--${name}`;
  for (const rule of rules) {
    const value = rule.declarations.get(property);
    if (value !== undefined) return value;
  }
  assert.fail(`missing CSS custom property ${property}`);
}
