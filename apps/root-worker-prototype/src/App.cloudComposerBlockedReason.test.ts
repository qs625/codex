import test from "node:test";
import assert from "node:assert/strict";
import ts from "typescript";
import {
  compactText,
  findNodes,
  parseSourceFile,
  stringLiterals,
  variableInitializer,
} from "./test/tsxSource";

const app = parseSourceFile(new URL("./App.tsx", import.meta.url));
const cloudAgentCatalog = parseSourceFile(
  new URL("./i18n/catalogs/cloudAgent.ts", import.meta.url),
);

test("cloud composer blocked reason maps a failed connection to its dedicated copy", () => {
  // The memo maps a failed connection to the dedicated copy key.
  const reason = variableInitializer(app, "selectedCloudComposerBlockedReason");
  const memo = findNodes(reason, ts.isCallExpression).find(
    (call) => call.expression.getText() === "useMemo",
  );
  assert.ok(memo, "selectedCloudComposerBlockedReason is memoized");
  const text = compactText(memo!.arguments[0]!);
  assert.ok(text.includes('state.connection.status==="failed"'), "failed connection branch");
  assert.ok(text.includes('tCloud("cloudThreadSendBlockedFailed")'), "maps to the dedicated key");

  // The catalog carries the English and Chinese copy for that key.
  const literals = stringLiterals(cloudAgentCatalog);
  assert.ok(
    literals.includes(
      "Could not connect to the cloud instance. Retry the connection before sending.",
    ),
    "English copy present",
  );
  assert.ok(
    literals.includes("连接云端实例失败，请重试连接后再发送。"),
    "Chinese copy present",
  );
  // The key itself is defined (object property name), not just referenced.
  assert.ok(
    findNodes(cloudAgentCatalog, ts.isPropertyAssignment).some(
      (property) => property.name.getText().replace(/"/g, "") === "cloudThreadSendBlockedFailed",
    ),
    "cloudThreadSendBlockedFailed defined in the catalog",
  );
});
