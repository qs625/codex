import test from "node:test";
import assert from "node:assert/strict";
import ts from "typescript";
import {
  compactText,
  findNodes,
  functionBody,
  namedCalls,
  parseSourceFile,
} from "../test/tsxSource";

const workspace = parseSourceFile(new URL("./ConfigWorkspace.tsx", import.meta.url));

test("a successful config save shows a transient saved notice that clears itself", () => {
  const autosave = functionBody(workspace, "autosaveOnce");
  const noticeCalls = namedCalls(autosave, "showNotice");
  assert.equal(noticeCalls.length, 1, "autosave shows the saved notice once");
  assert.match(compactText(noticeCalls[0]!), /savedTarget/);
  // The notice is no longer set with a bare setNotice that would never clear.
  assert.equal(namedCalls(autosave, "setNotice").length, 0);
});

test("the saved notice auto-expires via a short timer and resets on edit / new save / unmount", () => {
  const showNotice = functionBody(workspace, "showNotice");
  assert.equal(namedCalls(showNotice, "createTransientNoticeTimer").length, 1);
  assert.ok(
    compactText(showNotice).includes("timer.show()"),
    "showNotice starts the countdown",
  );
  assert.ok(
    compactText(showNotice).includes("setNotice(null)"),
    "the timer expiry clears the notice",
  );

  const clearNotice = functionBody(workspace, "clearNotice");
  assert.ok(compactText(clearNotice).includes("noticeTimer.current?.clear()"));
  assert.ok(compactText(clearNotice).includes("setNotice(null)"));

  // Editing a draft cancels the pending saved notice.
  const editDraft = functionBody(workspace, "editDraft");
  assert.equal(namedCalls(editDraft, "clearNotice").length, 1);

  // Unmounting the workspace disposes the timer so it cannot fire on a dead
  // component.
  const disposeOnUnmount = findNodes(workspace, ts.isArrowFunction).some((fn) =>
    compactText(fn).includes("noticeTimer.current?.dispose()"),
  );
  assert.ok(disposeOnUnmount, "unmount effect disposes the saved notice timer");
});

test("the saved notice duration stays short enough to disappear on its own", async () => {
  const { SAVED_NOTICE_DURATION_MS } = await import("../lib/transientNotice");
  assert.ok(SAVED_NOTICE_DURATION_MS > 0 && SAVED_NOTICE_DURATION_MS <= 5000);
});
