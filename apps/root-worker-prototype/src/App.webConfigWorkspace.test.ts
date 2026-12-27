import test from "node:test";
import assert from "node:assert/strict";
import ts from "typescript";
import {
  compactText,
  findIfStatement,
  findNodes,
  functionBody,
  jsxElements,
  jsxPropExpression,
  namedCalls,
  parseSourceFile,
} from "./test/tsxSource";

const app = parseSourceFile(new URL("./App.tsx", import.meta.url));
const configWorkspace = parseSourceFile(
  new URL("./components/ConfigWorkspace.tsx", import.meta.url),
);

function hasWebRuntimeEarlyReturn(body: ts.Node, marker: string): boolean {
  return findNodes(body, ts.isIfStatement).some(
    (statement) =>
      compactText(statement.expression) === "webRuntime" &&
      statement.getText().includes(marker),
  );
}

test("web settings entry opens the config workspace instead of signing out", () => {
  const open = functionBody(app, "openConfigWorkspace");
  // No web-only sign-out redirect remains: the workspace itself is backed by
  // the selected cloud thread's sandbox app-server through the web bridge.
  assert.equal(hasWebRuntimeEarlyReturn(open, "cloudLogout"), false);
  assert.equal(compactText(open).includes("requestCloudLogin"), false);
  assert.equal(namedCalls(open, "requestUserConfig").length, 1);
  assert.equal(namedCalls(open, "upsertWorkspaceObjectTab").length, 1);
});

test("web cloud thread gear selects the thread and opens its config", () => {
  const open = functionBody(app, "openThreadConfig");
  const webBranch = findIfStatement(open, (statement) =>
    compactText(statement.expression) === "webRuntime",
  );
  assert.ok(webBranch, "openThreadConfig keeps a web branch");
  const branchText = compactText(webBranch!.thenStatement);
  assert.ok(branchText.includes("openCloudThread(threadId)"), "selects the cloud thread");
  assert.ok(branchText.includes("upsertWorkspaceObjectTab"), "opens the config tab");
  assert.ok(branchText.includes("connectCloudThreadForConversation"), "opens the sandbox socket");
  // The web branch never pins a thread scope: the sandbox User layer owns the
  // cloud providers, so the workspace must show the User (providers) config.
  assert.equal(branchText.includes("requestThreadConfig"), false);
});

test("cloud sidebar rows keep the config gear in the web client", () => {
  const sidebar = jsxElements(app, "CloudAgentSidebarGroup")[0];
  assert.ok(sidebar, "CloudAgentSidebarGroup render site");
  const prop = jsxPropExpression(sidebar!, "onOpenThreadConfig");
  assert.ok(prop, "onOpenThreadConfig prop");
  assert.equal(prop!.getText(), "sidebarOnOpenThreadConfig");
});

test("Cmd+, opens the config workspace in both runtimes", () => {
  const effect = namedCalls(app, "addEventListener").find(
    (call) => call.arguments[0]?.getText() === '"keydown"',
  );
  assert.ok(effect, "keydown listener");
  const listener = findNodes(app, ts.isFunctionDeclaration).find(
    (declaration) => declaration.name?.text === "openSettings",
  );
  assert.ok(listener, "openSettings listener");
  assert.equal(compactText(listener!).includes("webRuntime"), false);
  assert.equal(namedCalls(listener!, "openConfigWorkspaceRef").length, 0);
  assert.ok(listener!.getText().includes("openConfigWorkspaceRef.current()"));
});

test("web account action keeps the control-plane sign-in/sign-out flow", () => {
  const open = functionBody(app, "openAccountSettings");
  assert.ok(
    hasWebRuntimeEarlyReturn(open, "cloudLogout"),
    "web account action signs out through the control plane",
  );
  assert.ok(
    hasWebRuntimeEarlyReturn(open, "requestCloudLogin"),
    "web account action signs in through /login",
  );
});

test("ConfigWorkspace receives the web runtime flag", () => {
  const workspace = jsxElements(app, "ConfigWorkspace")[0];
  assert.ok(workspace, "ConfigWorkspace render site");
  assert.equal(jsxPropExpression(workspace!, "webRuntime")?.getText(), "webRuntime");
});

test("ConfigWorkspace receives the cloud thread ids in both runtimes", () => {
  const workspace = jsxElements(app, "ConfigWorkspace")[0];
  assert.ok(workspace, "ConfigWorkspace render site");
  // The prop is not gated on webRuntime: the desktop client needs it to know
  // which pinned threads expose their sandbox User layer (Providers).
  assert.equal(jsxPropExpression(workspace!, "cloudThreadIds")?.getText(), "cloudThreadIds");
});

test("ConfigWorkspace hides local-only settings and source-file opening in the web client", () => {
  const settingsPanels = jsxElements(configWorkspace, "SettingsPanel");
  assert.equal(settingsPanels.length, 1);
  const embedded = jsxPropExpression(settingsPanels[0]!, "embeddedSection");
  assert.ok(embedded, "SettingsPanel embeddedSection");
  assert.match(embedded!.getText(), /props\.webRuntime \|\| !props\.isActive/);
  // The mobile sub-page has no local listener in the web client, so the web
  // runtime renders the connection card directly from the bridge facts.
  const mobile = findNodes(configWorkspace, ts.isJsxExpression).find(
    (expression) =>
      expression.expression !== undefined &&
      expression.expression.getText().replace(/\s+/g, "") ===
        'section==="application"&&subpage==="mobile"&&props.webRuntime&&<WebAndroidConnection/>',
  );
  assert.ok(mobile, "web mobile connection conditional");
  assert.equal(jsxElements(mobile!, "WebAndroidConnection").length, 1);
  // Appearance/terminal sub-pages are shared with the desktop and only go
  // through the SettingsPanel portal for the mobile connection card.
  assert.equal(jsxElements(configWorkspace, "AppearanceSettings").length, 1);
  assert.equal(jsxElements(configWorkspace, "TerminalDisplaySettings").length, 1);
  // The sandbox config file cannot be opened in a local editor from the web:
  // every open-file affordance is gated on !props.webRuntime.
  const openFileButtons = findNodes(configWorkspace, ts.isJsxElement).filter(
    (element) =>
      (element.openingElement.tagName.getText() === "button" ||
        element.openingElement.tagName.getText() === "Button" ||
        element.openingElement.tagName.getText() === "IconButton") &&
      element.getText().includes("props.onOpenFile"),
  );
  assert.equal(openFileButtons.length, 3, "open-file buttons");
  for (const button of openFileButtons) {
    // The gate sits on the conditional JSX expression wrapping the button.
    let node: ts.Node | undefined = button.parent;
    let gated = false;
    for (let depth = 0; node && depth < 3; depth += 1, node = node.parent) {
      if (node.getText().includes("props.webRuntime")) {
        gated = true;
        break;
      }
    }
    assert.ok(gated, `button gated on webRuntime: ${button.getText().slice(0, 80)}`);
  }
});
