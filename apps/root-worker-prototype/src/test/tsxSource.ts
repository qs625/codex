// Structural (AST-based) source assertions.
//
// The older `assert.match(readSource(...), /.../)` style couples tests to
// formatting: adding a comment, wrapping a prop or reflowing a JSX expression
// breaks them even though the behaviour is unchanged. These helpers parse the
// file with the TypeScript compiler (already a dev dependency) and assert on
// the syntax tree instead, so assertions survive reformatting while still
// pinning the structure that matters.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import ts from "typescript";

export function parseSourceFile(url: URL): ts.SourceFile {
  const text = readFileSync(url, "utf8");
  const kind = url.pathname.endsWith(".tsx") ? ts.ScriptKind.TSX : ts.ScriptKind.TS;
  return ts.createSourceFile(url.pathname, text, ts.ScriptTarget.Latest, true, kind);
}

export function walk(node: ts.Node, visit: (node: ts.Node) => void): void {
  visit(node);
  ts.forEachChild(node, (child) => walk(child, visit));
}

export function findNodes<T extends ts.Node>(
  root: ts.Node,
  predicate: (node: ts.Node) => node is T,
): T[] {
  const found: T[] = [];
  walk(root, (node) => {
    if (predicate(node)) found.push(node);
  });
  return found;
}

export function namedCalls(root: ts.Node, name: string): ts.CallExpression[] {
  return findNodes(root, ts.isCallExpression).filter((call) => callName(call.expression) === name);
}

export function callName(expression: ts.Expression): string | null {
  if (ts.isIdentifier(expression)) return expression.text;
  if (ts.isPropertyAccessExpression(expression)) return expression.name.text;
  return null;
}

export function functionBody(root: ts.Node, name: string): ts.Node {
  const declarations = findNodes(
    root,
    (node): node is ts.FunctionDeclaration | ts.VariableDeclaration =>
      (ts.isFunctionDeclaration(node) || ts.isVariableDeclaration(node)) &&
      node.name !== undefined &&
      ts.isIdentifier(node.name) &&
      node.name.text === name,
  );
  assert.equal(declarations.length, 1, `expected exactly one declaration named ${name}`);
  const declaration = declarations[0]!;
  if (ts.isFunctionDeclaration(declaration)) {
    assert.ok(declaration.body, `${name} must have a body`);
    return declaration.body;
  }
  assert.ok(declaration.initializer, `${name} must have an initializer`);
  return declaration.initializer;
}

export type JsxElementNode = ts.JsxElement | ts.JsxSelfClosingElement;

export function jsxElements(root: ts.Node, tagName: string): JsxElementNode[] {
  return findNodes(root, (node): node is JsxElementNode => {
    if (ts.isJsxElement(node)) return tagNameOf(node.openingElement.tagName) === tagName;
    if (ts.isJsxSelfClosingElement(node)) return tagNameOf(node.tagName) === tagName;
    return false;
  });
}

export function tagNameOf(tagName: ts.JsxTagNameExpression): string {
  return ts.isIdentifier(tagName) ? tagName.text : tagName.getText();
}

export function attributesOf(element: JsxElementNode): ts.JsxAttributes {
  return ts.isJsxElement(element) ? element.openingElement.attributes : element.attributes;
}

export function jsxProp(element: JsxElementNode, name: string): ts.JsxAttribute | undefined {
  for (const property of attributesOf(element).properties) {
    if (ts.isJsxAttribute(property) && ts.isIdentifier(property.name) && property.name.text === name) {
      return property;
    }
  }
  return undefined;
}

export function jsxPropExpression(element: JsxElementNode, name: string): ts.Expression | undefined {
  const prop = jsxProp(element, name);
  if (!prop?.initializer) return undefined;
  return ts.isJsxExpression(prop.initializer) ? prop.initializer.expression : undefined;
}

export function staticImportSpecifiers(root: ts.SourceFile): string[] {
  return root.statements
    .filter(ts.isImportDeclaration)
    .map((statement) => ts.isStringLiteral(statement.moduleSpecifier) ? statement.moduleSpecifier.text : "");
}

export function dynamicImportSpecifiers(root: ts.SourceFile): string[] {
  return findNodes(root, ts.isCallExpression)
    .filter((call) => call.expression.kind === ts.SyntaxKind.ImportKeyword)
    .map((call) => {
      const [first] = call.arguments;
      return first && ts.isStringLiteral(first) ? first.text : "";
    });
}

export function hasIdentifier(root: ts.Node, name: string): boolean {
  return findNodes(root, ts.isIdentifier).some((identifier) => identifier.text === name);
}

export function assertNoIdentifier(root: ts.Node, name: string, message?: string): void {
  assert.equal(hasIdentifier(root, name), false, message ?? `unexpected reference to ${name}`);
}

export function textOf(node: ts.Node): string {
  return node.getText();
}

export function jsxStringProp(element: JsxElementNode, name: string): string | undefined {
  const initializer = jsxProp(element, name)?.initializer;
  return initializer && ts.isStringLiteral(initializer) ? initializer.text : undefined;
}

export function jsxByClassName(root: ts.Node, tagName: string, className: string): JsxElementNode[] {
  return jsxElements(root, tagName).filter(
    (element) => jsxStringProp(element, "className") === className,
  );
}

export function callNamesIn(node: ts.Node): string[] {
  return findNodes(node, ts.isCallExpression)
    .map((call) => callName(call.expression))
    .filter((name): name is string => name !== null);
}

export function propertyNamesOf(node: ts.Node): string[] {
  return findNodes(node, ts.isPropertyAssignment)
    .map((property) => (ts.isIdentifier(property.name) ? property.name.text : property.name.getText()))
    .concat(
      findNodes(node, ts.isShorthandPropertyAssignment).map((property) => property.name.text),
    );
}

export function jsxChildren(element: JsxElementNode): readonly ts.Node[] {
  return ts.isJsxElement(element)
    ? element.children
    : [];
}

export function containsJsxTag(node: ts.Node, tagName: string): boolean {
  return jsxElements(node, tagName).length > 0;
}

export function normalizeText(node: ts.Node): string {
  return node.getText().replace(/\s+/g, " ").trim();
}

export function templateText(node: ts.Node): string {
  if (ts.isTemplateExpression(node)) {
    let text = node.head.text;
    for (const span of node.templateSpans) {
      text += `\${${normalizeText(span.expression)}}${span.literal.text}`;
    }
    return text.replace(/\s+/g, " ").trim();
  }
  if (ts.isNoSubstitutionTemplateLiteral(node)) return node.text.replace(/\s+/g, " ").trim();
  return normalizeText(node);
}

export function variableInitializer(root: ts.Node, name: string): ts.Expression {
  const declarations = findNodes(
    root,
    (node): node is ts.VariableDeclaration =>
      ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && node.name.text === name,
  );
  assert.equal(declarations.length, 1, `expected exactly one variable named ${name}`);
  const initializer = declarations[0]!.initializer;
  assert.ok(initializer, `${name} must have an initializer`);
  return initializer;
}

export function ifStatements(root: ts.Node): ts.IfStatement[] {
  return findNodes(root, ts.isIfStatement);
}

export function stringLiterals(root: ts.Node): string[] {
  return findNodes(root, ts.isStringLiteral).map((literal) => literal.text);
}

export function callsWithText(root: ts.Node, calleeText: string): ts.CallExpression[] {
  return findNodes(root, ts.isCallExpression).filter(
    (call) => normalizeText(call.expression) === calleeText,
  );
}

export function jsxPropHandlerBody(element: JsxElementNode, name: string): ts.Node {
  const expression = jsxPropExpression(element, name);
  assert.ok(expression, `expected ${name} prop`);
  if (ts.isArrowFunction(expression) || ts.isFunctionExpression(expression)) {
    assert.ok(expression.body, `${name} handler must have a body`);
    return expression.body;
  }
  return expression;
}

export function firstStatement(node: ts.Node): ts.Statement | undefined {
  return ts.isBlock(node) ? node.statements[0] : undefined;
}

export function conditionText(statement: ts.IfStatement): string {
  return normalizeText(statement.expression);
}

export function callArguments(call: ts.CallExpression): ts.Expression[] {
  return [...call.arguments];
}

export function ancestorOfType<T extends ts.Node>(
  node: ts.Node,
  predicate: (candidate: ts.Node) => candidate is T,
): T | undefined {
  let current: ts.Node | undefined = node.parent;
  while (current) {
    if (predicate(current)) return current;
    current = current.parent;
  }
  return undefined;
}

export function containsCall(node: ts.Node, name: string): boolean {
  return findNodes(node, ts.isCallExpression).some((call) => callName(call.expression) === name);
}

export function returnStatements(node: ts.Node): ts.ReturnStatement[] {
  return findNodes(node, ts.isReturnStatement);
}

export function findIfStatement(
  node: ts.Node,
  predicate: (statement: ts.IfStatement) => boolean,
): ts.IfStatement | undefined {
  return ifStatements(node).find(predicate);
}

export function countCalls(
  node: ts.Node,
  predicate: (call: ts.CallExpression) => boolean,
): number {
  return findNodes(node, ts.isCallExpression).filter(predicate).length;
}

export function callArgumentTexts(call: ts.CallExpression): string[] {
  return call.arguments.map((argument) => normalizeText(argument));
}

export function objectLiteralProps(node: ts.Node): string[] {
  if (!ts.isObjectLiteralExpression(node)) return [];
  return node.properties.map((property) =>
    ts.isPropertyAssignment(property) || ts.isShorthandPropertyAssignment(property)
      ? (ts.isIdentifier(property.name) ? property.name.text : property.name.getText())
      : property.getText(),
  );
}

export function callByName(root: ts.Node, name: string): ts.CallExpression {
  const calls = namedCalls(root, name);
  assert.equal(calls.length, 1, `expected exactly one call to ${name}`);
  return calls[0]!;
}

export function objectProps(node: ts.Node): string[] {
  return objectLiteralProps(node);
}

export function hasStringLiteral(root: ts.Node, value: string): boolean {
  return stringLiterals(root).includes(value);
}

export function hasStringContaining(root: ts.Node, needle: string): boolean {
  return stringLiterals(root).some((literal) => literal.includes(needle));
}

export function statementsOf(node: ts.Node): readonly ts.Statement[] {
  return ts.isBlock(node) ? node.statements : [];
}

export function parseSourceText(fileName: string, text: string): ts.SourceFile {
  const kind = /\.tsx?$/.test(fileName) && !/\.ts$/.test(fileName) ? ts.ScriptKind.TSX : ts.ScriptKind.TS;
  return ts.createSourceFile(fileName, text, ts.ScriptTarget.Latest, true, kind);
}

export function identifierSet(root: ts.Node): Set<string> {
  const names = new Set<string>();
  walk(root, (node) => {
    if (ts.isIdentifier(node)) names.add(node.text);
  });
  return names;
}

// Replaces `assert.doesNotMatch(source, /a|b|c/)`: asserts the listed
// identifiers never appear, regardless of formatting or comments.
export function assertIdentifiersAbsent(
  root: ts.Node,
  names: readonly string[],
  message?: string,
): void {
  const present = identifierSet(root);
  for (const name of names) {
    assert.equal(present.has(name), false, message ?? `unexpected reference to ${name}`);
  }
}

export function assertIdentifiersPresent(
  root: ts.Node,
  names: readonly string[],
  message?: string,
): void {
  const present = identifierSet(root);
  for (const name of names) {
    assert.equal(present.has(name), true, message ?? `expected reference to ${name}`);
  }
}

export function assertCalls(
  root: ts.Node,
  names: readonly string[],
): void {
  const called = new Set(
    findNodes(root, ts.isCallExpression)
      .map((call) => callName(call.expression))
      .filter((name): name is string => name !== null),
  );
  for (const name of names) {
    assert.ok(called.has(name), `expected a call to ${name}`);
  }
}

export function assertNoCalls(root: ts.Node, names: readonly string[]): void {
  const called = new Set(
    findNodes(root, ts.isCallExpression)
      .map((call) => callName(call.expression))
      .filter((name): name is string => name !== null),
  );
  for (const name of names) {
    assert.equal(called.has(name), false, `unexpected call to ${name}`);
  }
}

export function stringLiteralSet(root: ts.Node): Set<string> {
  return new Set(stringLiterals(root));
}

export function assertStringsAbsent(root: ts.Node, values: readonly string[]): void {
  const present = stringLiteralSet(root);
  for (const value of values) {
    assert.equal(present.has(value), false, `unexpected string literal ${JSON.stringify(value)}`);
  }
}

// Document-order check over identifiers: each name must occur and each must
// appear after the previous one (by first occurrence position).
export function assertIdentifierOrder(root: ts.Node, names: readonly string[]): void {
  const first = new Map<string, number>();
  walk(root, (node) => {
    if (ts.isIdentifier(node) && !first.has(node.text)) {
      first.set(node.text, node.getStart());
    }
  });
  let previous = -1;
  for (const name of names) {
    const at = first.get(name);
    assert.notEqual(at, undefined, `expected identifier ${name}`);
    assert.ok(at! > previous, `expected ${name} after the previous marker`);
    previous = at!;
  }
}

export function firstIdentifierPosition(root: ts.Node, name: string): number {
  let found = -1;
  walk(root, (node) => {
    if (found === -1 && ts.isIdentifier(node) && node.text === name) found = node.getStart();
  });
  return found;
}

// Asserts each group's identifiers all occur, and groups occur in order
// (group N's last marker before group N+1's first marker). Replaces
// `assert.match(source, /a[\s\S]*b[\s\S]*c/)` in a formatting-proof way.
export function assertSourceSequence(
  root: ts.Node,
  groups: readonly (readonly string[])[],
  message?: string,
): void {
  const positions = new Map<string, number>();
  walk(root, (node) => {
    if (!ts.isIdentifier(node)) return;
    const previous = positions.get(node.text);
    if (previous === undefined || node.getStart() < previous) {
      positions.set(node.text, node.getStart());
    }
  });
  let previousEnd = -1;
  for (const group of groups) {
    let groupStart = Number.POSITIVE_INFINITY;
    for (const name of group) {
      const at = positions.get(name);
      assert.notEqual(at, undefined, message ?? `expected identifier ${name}`);
      assert.ok(
        at! > previousEnd,
        message ?? `expected ${group.join(",")} after the previous marker`,
      );
      groupStart = Math.min(groupStart, at!);
    }
    previousEnd = groupStart;
  }
}

// Asserts calls to each named callee exist in this order (using each name's
// first call position). Use for "X then Y then Z" wiring contracts.
export function assertCallSequence(root: ts.Node, names: readonly string[], message?: string): void {
  let previous = -1;
  for (const name of names) {
    const call = namedCalls(root, name)[0];
    assert.ok(call, message ?? `expected a call to ${name}`);
    assert.ok(call!.getStart() > previous, message ?? `expected ${name} after the previous call`);
    previous = call!.getStart();
  }
}

export function assertCallCount(root: ts.Node, name: string, count: number): void {
  assert.equal(namedCalls(root, name).length, count, `call count for ${name}`);
}

// The `[value, setValue]` names of every useState() destructuring, in order.
export function statePairs(root: ts.Node): Array<[string, string]> {
  const pairs: Array<[string, string]> = [];
  for (const declaration of findNodes(root, ts.isVariableDeclaration)) {
    if (!ts.isArrayBindingPattern(declaration.name)) continue;
    if (!declaration.initializer?.getText().startsWith("useState")) continue;
    const names = declaration.name.elements.map((element) => element.getText());
    if (names.length >= 2) pairs.push([names[0]!, names[1]!]);
  }
  return pairs;
}

// Whitespace-insensitive source text of a node (comments included).
export function compactText(node: ts.Node): string {
  return node.getText().replace(/\s+/g, "");
}

// First function-like node whose text mentions every needle; returns it.
export function findBlockContaining(root: ts.Node, needles: readonly string[]): ts.Node | undefined {
  let found: ts.Node | undefined;
  walk(root, (node) => {
    if (!ts.isArrowFunction(node) && !ts.isFunctionDeclaration(node) && !ts.isFunctionExpression(node)) return;
    const text = compactText(node);
    if (!needles.every((needle) => text.includes(needle))) return;
    // Prefer the innermost (smallest) block that still mentions every needle.
    if (!found || node.getWidth() < found.getWidth()) found = node;
  });
  return found;
}

// Returns the clause that carries the statements for a (possibly fall-through)
// case label: `case "a": case "b": body` resolves both labels to the same clause.
export function resolvedCaseClause(clause: ts.CaseClause): ts.CaseClause {
  if (clause.statements.length > 0) return clause;
  const clauses: readonly ts.CaseOrDefaultClause[] =
    clause.parent && ts.isCaseBlock(clause.parent) ? clause.parent.clauses : [];
  const index = clauses.indexOf(clause);
  for (let next = index + 1; next < clauses.length; next += 1) {
    const candidate = clauses[next]!;
    if (ts.isCaseClause(candidate) && candidate.statements.length > 0) return candidate;
    if (ts.isDefaultClause(candidate)) return clause;
    return clause;
  }
  return clause;
}

// Ordered marker scan: each marker (identifier or call name) must occur after
// the previous marker's match, so repeated markers like setIsSending work.
export function assertMarkerOrder(root: ts.Node, markers: readonly string[], message?: string): void {
  const occurrences = new Map<string, number[]>();
  walk(root, (node) => {
    const marker =
      ts.isIdentifier(node) ? node.text
      : ts.isCallExpression(node) ? callName(node.expression)
      : null;
    if (!marker) return;
    const list = occurrences.get(marker) ?? [];
    list.push(node.getStart());
    occurrences.set(marker, list);
  });
  let cursor = -1;
  for (const marker of markers) {
    const positions = occurrences.get(marker);
    assert.ok(positions && positions.length > 0, message ?? `expected ${marker}`);
    const next = positions!.find((position) => position > cursor);
    assert.notEqual(next, undefined, message ?? `expected ${marker} after the previous marker`);
    cursor = next!;
  }
}

export function assertMarkerAbsent(root: ts.Node, marker: string, message?: string): void {
  let found = false;
  walk(root, (node) => {
    if (found) return;
    if (ts.isIdentifier(node) && node.text === marker) found = true;
    if (ts.isCallExpression(node) && callName(node.expression) === marker) found = true;
  });
  assert.equal(found, false, message ?? `unexpected ${marker}`);
}

// Whitespace-insensitive source checks. Use when a test genuinely must assert
// on the shape of a code block (e.g. a long call sequence inside an effect)
// and AST-level checks would be impractical: the check survives reformatting
// and comment edits, unlike a raw regex over the file text.
export function assertCompactContains(root: ts.Node, needle: string, message?: string): void {
  const haystack = compactText(root);
  const target = needle.replace(/\s+/g, "");
  assert.ok(haystack.includes(target), message ?? `expected source to contain ${needle}`);
}

export function assertCompactAbsent(root: ts.Node, needle: string, message?: string): void {
  const haystack = compactText(root);
  const target = needle.replace(/\s+/g, "");
  assert.equal(haystack.includes(target), false, message ?? `unexpected source ${needle}`);
}

export function assertCompactSequence(root: ts.Node, needles: readonly string[], message?: string): void {
  const haystack = compactText(root);
  let cursor = -1;
  for (const needle of needles) {
    const target = needle.replace(/\s+/g, "");
    const at = haystack.indexOf(target, cursor + 1);
    assert.notEqual(at, -1, message ?? `expected source to contain ${needle} in order`);
    cursor = at;
  }
}
