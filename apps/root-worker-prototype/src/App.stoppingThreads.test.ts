import test from "node:test";
import assert from "node:assert/strict";
import ts from "typescript";
import {
  compactText,
  findNodes,
  functionBody,
  jsxElements,
  jsxPropExpression,
  namedCalls,
  parseSourceFile,
  statePairs,
} from "./test/tsxSource";

const app = parseSourceFile(new URL("./App.tsx", import.meta.url));

test("stop-in-flight state is per thread, not a single global flag", () => {
  // No boolean global; the state is a Set keyed by thread id.
  const pairs = new Map(statePairs(app).map(([value, setter]) => [value, setter]));
  assert.equal(pairs.get("stoppingThreadIds"), "setStoppingThreadIds");
  const stopping = findNodes(app, ts.isVariableDeclaration).find(
    (declaration) =>
      ts.isArrayBindingPattern(declaration.name) &&
      declaration.name.elements.some((element) => element.getText() === "stoppingThreadIds"),
  );
  assert.ok(stopping, "stoppingThreadIds state");
  assert.ok(
    compactText(stopping!.initializer!).startsWith("useState<Set<string>>"),
    "stoppingThreadIds is a Set<string>",
  );
  assert.equal(
    findNodes(app, ts.isVariableDeclaration).some(
      (declaration) => declaration.name.getText() === "isStoppingTurn",
    ),
    false,
    "no single global isStoppingTurn flag",
  );

  const interrupt = functionBody(app, "interruptCurrentTurn");
  assert.ok(compactText(interrupt).includes("stoppingThreadIds.has(selectedThreadId)"));
  assert.equal(namedCalls(interrupt, "addStoppingThreadId").length, 1);
  assert.equal(namedCalls(interrupt, "removeStoppingThreadId").length, 1);
});

test("turn/completed clears the stopping flag for its own thread even when another thread is selected", () => {
  // The turn/completed handler clears by the notification's own thread id and
  // never consults the current selection.
  const handler = findNodes(app, ts.isIfStatement).find(
    (statement) =>
      compactText(statement.expression) === 'method==="turn/completed"' &&
      compactText(statement.thenStatement).includes("removeStoppingThreadId"),
  );
  assert.ok(handler, "turn/completed branch that clears the stopping flag");
  const handlerText = compactText(handler!.thenStatement);
  assert.ok(handlerText.includes("removeStoppingThreadId(current,completedThreadId)"));
  assert.equal(handlerText.includes("selectedThreadId"), false);
});

test("the Stop button only reflects the currently selected thread's stopping state", () => {
  const stopProps = findNodes(app, ts.isJsxAttribute).filter(
    (attribute) => attribute.name.getText() === "isStoppingTurn",
  );
  assert.equal(stopProps.length, 1, "one isStoppingTurn prop site");
  assert.equal(
    compactText(stopProps[0]!),
    "isStoppingTurn={selectedThreadId!=null&&stoppingThreadIds.has(selectedThreadId)}",
  );
});

test("removing threads forgets their stopping state", () => {
  const remove = functionBody(app, "removeThreadLocally");
  assert.equal(namedCalls(remove, "removeStoppingThreadIds").length, 1);
  assert.ok(compactText(remove).includes("removeStoppingThreadIds(current,threadIdSet)"));
});
