import test from "node:test";
import assert from "node:assert/strict";

import { readSource, sourceSlice } from "./test/sourceAssertions";

const appSource = readSource(new URL("./App.tsx", import.meta.url));

test("openCloudThread opens pending rows and delegates the connect decision", () => {
  const source = sourceSlice(
    appSource,
    "  function openCloudThread(",
    "  // A pending spawn's placeholder id becomes the real thread id",
  );
  // A pending row must no longer be swallowed: the user can open it to see the
  // creating status while provisioning continues.
  assert.doesNotMatch(source, /isPendingCloudRow\(threadId\)/);
  assert.match(source, /openCloudThreadConversation\(threadId\)/);
  assert.match(source, /resolveCloudThreadOpenPlan\(/);
  assert.match(source, /trackPendingCloudSpawn\(/);
  assert.match(source, /connectCloudThreadForConversation\(threadId\)/);
});

test("a promoted pending row switches to the real thread id and auto-connects", () => {
  const source = sourceSlice(
    appSource,
    "  // A pending spawn's placeholder id becomes the real thread id",
    "  // A freshly created cloud instance only becomes clickable",
  );
  assert.match(source, /const row = cloudRowBySpawnId\.get\(selectedThreadId\)/);
  assert.match(source, /row\.status !== "running"/);
  assert.match(source, /openCloudThread\(row\.threadId\)/);
  assert.match(source, /removeThreadLocally\(\[placeholderId\]\)/);
});

test("the cloud snapshot hook polls with sidebar visibility and immediate focus refresh", () => {
  assert.match(
    appSource,
    /useCloudAgentSnapshot\(cloudAgentApi, \{[\s\S]*?sidebarVisible: effectiveSidebarTab === "cloud"/,
  );
  const hookSource = readSource(
    new URL("./lib/useCloudAgentSnapshot.ts", import.meta.url),
  );
  assert.match(hookSource, /addEventListener\("focus", onFocus\)/);
  assert.match(hookSource, /addEventListener\("visibilitychange", onVisibilityChange\)/);
  assert.match(hookSource, /shouldPollCloudAgentSnapshot\(/);
  assert.match(hookSource, /startCloudAgentSnapshotPoll\(/);
});
