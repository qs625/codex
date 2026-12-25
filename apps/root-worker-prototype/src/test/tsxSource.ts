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
