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
} from "./test/tsxSource";

const app = parseSourceFile(new URL("./App.tsx", import.meta.url));

test("openCloudThread opens pending rows and delegates the connect decision", () => {
  const open = functionBody(app, "openCloudThread");
  // A pending row must no longer be swallowed: the user can open it to see the
  // creating status while provisioning continues.
  assert.equal(namedCalls(open, "isPendingCloudRow").length, 0);
  assert.equal(namedCalls(open, "openCloudThreadConversation").length, 1);
  assert.equal(namedCalls(open, "resolveCloudThreadOpenPlan").length, 1);
  assert.equal(namedCalls(open, "trackPendingCloudSpawn").length, 1);
  assert.equal(namedCalls(open, "connectCloudThreadForConversation").length, 1);
});

test("a promoted pending row switches to the real thread id and auto-connects", () => {
  // The promotion effect keys on the selected row by spawn id and only acts
  // once the row is running.
  const promotion = findBlockContaining(app, [
    "cloudRowBySpawnId.get(selectedThreadId)",
    'row.status!=="running"',
  ]);
  assert.ok(promotion, "pending-row promotion effect");
  const text = compactText(promotion!);
  assert.ok(text.includes("openCloudThread(row.threadId)"));
  assert.ok(text.includes("removeThreadLocally([placeholderId])"));
});

test("the cloud snapshot hook polls with sidebar visibility and immediate focus refresh", () => {
  const snapshotCall = namedCalls(app, "useCloudAgentSnapshot")[0];
  assert.ok(snapshotCall, "useCloudAgentSnapshot call");
  const config = snapshotCall!.arguments[1];
  assert.ok(config && ts.isObjectLiteralExpression(config), "snapshot config");
  const sidebarVisible = config.properties.find(
    (property) =>
      ts.isPropertyAssignment(property) && property.name.getText() === "sidebarVisible",
  ) as ts.PropertyAssignment | undefined;
  assert.ok(sidebarVisible, "sidebarVisible option");
  assert.equal(compactText(sidebarVisible!.initializer), 'effectiveSidebarTab==="cloud"');

  const hook = parseSourceFile(new URL("./lib/useCloudAgentSnapshot.ts", import.meta.url));
  const listeners = namedCalls(hook, "addEventListener").map((call) => call.arguments[0]?.getText());
  assert.ok(listeners.includes('"focus"'), "focus listener");
  assert.ok(listeners.includes('"visibilitychange"'), "visibilitychange listener");
  assert.equal(namedCalls(hook, "shouldPollCloudAgentSnapshot").length >= 1, true);
  assert.equal(namedCalls(hook, "startCloudAgentSnapshotPoll").length >= 1, true);
});

test("cloud thread placeholders take the control-service instance path as agentPath", () => {
  const ensure = functionBody(app, "ensureCloudThreadPlaceholder");
  const placeholderCall = namedCalls(ensure, "buildCloudThreadPlaceholder")[0];
  assert.ok(placeholderCall, "buildCloudThreadPlaceholder call");
  assert.ok(
    compactText(placeholderCall!).includes("agentPath:cloudRowAgentPath(row)"),
    "placeholder must carry the row path",
  );

  // The snapshot sync mirrors row.path onto already-hydrated cloud threads so
  // the composer never falls back to `/root` after a `thread/read`.
  const sync = findBlockContaining(app, [
    "cloudRowAgentPath(row)",
    "agentPath",
  ]);
  assert.ok(sync, "cloud row path sync effect");
  assert.ok(compactText(sync!).includes("setThreads"));
});
