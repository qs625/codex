import test from "node:test";
import assert from "node:assert/strict";
import ts from "typescript";
import {
  compactText,
  findBlockContaining,
  findNodes,
  functionBody,
  namedCalls,
  parseSourceFile,
  resolvedCaseClause,
} from "./test/tsxSource";

const app = parseSourceFile(new URL("./App.tsx", import.meta.url));
const statusBar = parseSourceFile(
  new URL("./components/CloudThreadStatusBar.tsx", import.meta.url),
);

test("resumeCloudThread delegates polling to the shared async resume flow and keeps resuming active", () => {
  const resume = functionBody(app, "resumeCloudThread");
  const flow = namedCalls(resume, "resumeCloudThreadFlow")[0];
  assert.ok(flow, "delegates to resumeCloudThreadFlow");
  const config = flow!.arguments[0];
  assert.ok(config && ts.isObjectLiteralExpression(config), "resume flow config");
  const props = new Map(
    config.properties
      .filter(ts.isPropertyAssignment)
      .map((property) => [property.name.getText(), compactText(property.initializer)]),
  );
  assert.equal(
    props.get("reloadRows"),
    "()=>cloudAgentSnapshotReloadRef.current()",
  );
  assert.equal(
    props.get("connect"),
    "(targetId)=>cloudThreadConnectionsRef.current.connect(targetId)",
  );
  // The thread stays marked resuming until the flow settles.
  assert.ok(
    namedCalls(resume, "setCloudResumingThreadIds").some((call) =>
      compactText(call).includes("withoutId(current,id)"),
    ),
  );
  // Timeout and resume_failed map to the failure copy.
  for (const [kind, marker] of [
    ["timeout", "cloudThreadResumeFailed"],
    ["resume_failed", "outcome.errorMessage"],
  ] as const) {
    const clause = findNodes(resume, ts.isCaseClause).find(
      (candidate) => candidate.expression.getText() === `"${kind}"`,
    );
    assert.ok(clause, `${kind} case`);
    assert.ok(
      compactText(resolvedCaseClause(clause!)).includes(marker),
      `${kind} reports ${marker}`,
    );
  }
});

test("CloudThreadStatusBar renders the rebuilding state before pending creating state", () => {
  // Both branches exist, and resuming wins over creating.
  const resumingIf = findNodes(statusBar, ts.isIfStatement).find(
    (statement) => statement.expression.getText() === "resuming",
  );
  const creatingIf = findNodes(statusBar, ts.isIfStatement).find(
    (statement) => statement.expression.getText() === "creating",
  );
  assert.ok(resumingIf, "explicit resuming branch");
  assert.ok(creatingIf, "creating branch");
  assert.ok(resumingIf!.getStart() < creatingIf!.getStart(), "resuming checked first");
});
