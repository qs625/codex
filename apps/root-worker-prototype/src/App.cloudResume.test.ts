import test from "node:test";
import assert from "node:assert/strict";

import { readSource, sourceSlice } from "./test/sourceAssertions";

const appSource = readSource(new URL("./App.tsx", import.meta.url));
const statusBarSource = readSource(
  new URL("./components/CloudThreadStatusBar.tsx", import.meta.url),
);

test("resumeCloudThread delegates polling to the shared async resume flow and keeps resuming active", () => {
  const source = sourceSlice(appSource, "  async function resumeCloudThread(", "  function openCloudThread(");
  assert.match(source, /resumeCloudThreadFlow\(/);
  assert.match(source, /reloadRows: \(\) => cloudAgentSnapshotReloadRef\.current\(\)/);
  assert.match(source, /connect: \(targetId\) => cloudThreadConnectionsRef\.current\.connect\(targetId\)/);
  assert.match(source, /setCloudResumingThreadIds\(\(current\) => withoutId\(current, id\)\)/);
  assert.match(source, /case "timeout":[\s\S]*?cloudThreadResumeFailed/);
  assert.match(source, /case "resume_failed":[\s\S]*?outcome\.errorMessage/);
});

test("CloudThreadStatusBar renders the rebuilding state before pending creating state", () => {
  const resumingIndex = statusBarSource.indexOf("if (resuming)");
  const creatingIndex = statusBarSource.indexOf("if (creating)");
  assert.ok(resumingIndex >= 0, "status bar must have an explicit resuming branch");
  assert.ok(creatingIndex >= 0, "status bar must keep the creating branch");
  assert.ok(resumingIndex < creatingIndex);
});
