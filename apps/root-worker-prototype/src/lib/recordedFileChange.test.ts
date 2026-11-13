import assert from "node:assert/strict";
import test from "node:test";
import { patchFileCounts, patchFileKind, recordedPatchDiff, type RecordedFileChange } from "./recordedFileChange";
import { recordedFileChangePreview } from "../components/useGitDiffPreviewController";
import { buildConversationCells } from "./conversationCompact";
import type { ConversationEntry } from "../types";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { FileChangeRow } from "../components/FileChangeRow";
import { localeStore } from "../i18n";

test("raw add/delete counts preserve explicit empty and logical trailing LF", () => {
  for (const [diff, n] of [["", 0], ["a", 1], ["a\n", 1], ["a\n\n", 2]] as const) {
    assert.deepEqual(patchFileCounts({ path: "a", kind: "add", diff }), { added: n, removed: 0 });
    assert.deepEqual(patchFileCounts({ path: "a", kind: "delete", diff }), { added: 0, removed: n });
  }
  assert.equal(patchFileCounts({ path: "a", kind: "add" }), null);
});

const hunk = "@@ -1,2 +1,3 @@\n same\n-old\n+new\n+more\n";
test("updates count only complete valid hunks; rename uses typed target and strips only its exact trailer", () => {
  const file = { path: "old", kind: "update", move_path: "new", diff: `${hunk}\n\nMoved to: new` };
  assert.equal(patchFileKind(file), "R");
  assert.deepEqual(patchFileCounts(file), { added: 2, removed: 1 });
  assert.equal(recordedPatchDiff(file), hunk);
  assert.deepEqual(patchFileCounts({ ...file, diff: `--- old\n+++ new\n${hunk}` }), { added: 2, removed: 1 });
  for (const diff of ["", "Moved to: new", "@@ broken\n+x", "@@ -1,2 +1 @@\n-old\n+new", "@@ -1 +1 @@\n-old\n+new\n+extra", `${hunk}\n\nMoved to: wrong`, "@@ -0 +0 @@\n-a\n+b", `${hunk}@@ -1 +1 @@\n-a\n+b`]) {
    assert.equal(patchFileCounts({ ...file, diff }), null, diff);
  }
  assert.deepEqual(patchFileCounts({ path: "a", kind: "update", diff: "@@ -0,0 +1 @@\n+x\n\\ No newline at end of file" }), { added: 1, removed: 0 });
  assert.equal(patchFileCounts({ path: "a", kind: "unknown", diff: hunk }), null);
});

test("record adapter is per item, selects file index, never fabricates before/after or Git fallback", () => {
  const item: RecordedFileChange = { type: "fileChange", id: "same", status: "completed", changes: [
    { path: "old", move_path: "new", kind: "update", diff: hunk },
    { path: "empty", kind: "add", diff: "" },
    { path: "missing", kind: "update" },
  ] };
  const first = recordedFileChangePreview("thread", item, 0)!;
  const second = recordedFileChangePreview("thread", item, 1)!;
  assert.equal(first.targetId, second.targetId);
  assert.equal(first.targetId, recordedFileChangePreview("thread", structuredClone(item), 0)!.targetId);
  assert.notEqual(first.targetId, recordedFileChangePreview("other-thread", item, 0)!.targetId);
  assert.equal(first.diff!.path, "new");
  assert.equal(first.diff!.originalPath, "old");
  assert.equal(first.diff!.oldContent, "");
  assert.equal(first.diff!.newContent, "");
  assert.equal(first.diff!.available, false);
  assert.equal(first.diff!.unifiedDiff, "");
  assert.deepEqual(first.diff!.recordedPatch, {
    threadId: "thread", itemId: "same", index: 0, path: "old",
    hunks: [{
      header: "@@ -1,2 +1,3 @@", oldStart: 1, oldCount: 2, newStart: 1, newCount: 3,
      lines: [
        { kind: "context", text: "same", oldLine: 1, newLine: 1 },
        { kind: "remove", text: "old", oldLine: 2, newLine: null },
        { kind: "add", text: "new", oldLine: null, newLine: 2 },
        { kind: "add", text: "more", oldLine: null, newLine: 3 },
      ],
    }],
  });
  assert.equal(second.diff!.unifiedDiff, "");
  assert.deepEqual(second.diff!.recordedPatch!.hunks, []);
  assert.equal(second.diff!.recordedPatch!.index, 1);
  assert.equal(recordedFileChangePreview("thread", item, 2), null);
  assert.equal(recordedFileChangePreview("thread", item, -1), null);
  for (const status of ["inProgress", "completed", "failed", "declined", "unknown"]) {
    const available = ["completed", "failed", "declined"].includes(status);
    const state = recordedFileChangePreview("thread", { ...item, status }, 0);
    assert.equal(Boolean(state), available);
    if (status === "failed" || status === "declined") assert.match(state!.subtitle!, /proposal|Proposed/);
  }
});

test("row and adapter agree on terminal status and empty versus unknown patch data", () => {
  for (const status of ["completed", "failed", "declined", "inProgress", "unknown"]) {
    for (const file of [
      { path: "empty-add", kind: "add", diff: "" },
      { path: "empty-delete", kind: "delete", diff: "" },
      { path: "missing", kind: "update" },
      { path: "malformed", kind: "update", diff: "@@ broken\n+x" },
      { path: "unknown-kind", kind: "unknown", diff: hunk },
    ]) {
      const item: RecordedFileChange = { type: "fileChange", id: "gate", status, changes: [file] };
      const available = ["completed", "failed", "declined"].includes(status) && file.diff === "";
      const markup = renderToStaticMarkup(React.createElement(FileChangeRow, { item, onOpenRecordedPatch: () => {} }));
      assert.match(markup, new RegExp(`aria-disabled="${!available}"`));
      const state = recordedFileChangePreview("thread", item, 0);
      assert.equal(state !== null, available);
      if (available) {
        assert.deepEqual(state!.diff!.recordedPatch!.hunks, []);
        assert.match(markup, /\+0/);
        assert.match(markup, /−0/);
      }
      const withoutCallback = renderToStaticMarkup(React.createElement(FileChangeRow, { item }));
      assert.match(withoutCallback, /aria-disabled="true"/);
    }
  }
});

test("FileChange remains a standalone conversation cell between ordinary tools/messages", () => {
  const entry = (id: string, kind: ConversationEntry["kind"]): ConversationEntry => ({ id, kind, author: "Agent", role: "agent", text: id, timestamp: "", attachments: [] });
  const patch = { ...entry("patch", "tool"), fileChange: { type: "fileChange" as const, id: "patch", status: "completed", changes: [] } };
  const cells = buildConversationCells([entry("before", "message"), entry("tool", "tool"), patch, entry("tool-after", "tool"), entry("after", "message")]);
  assert.deepEqual(cells.map(cell => cell.entries.map(e => e.id)), [["before"], ["tool"], ["patch"], ["tool-after"], ["after"]]);
});

test("renderer retains per-file availability, proposal labels, complete totals and no history announcement", () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const item: RecordedFileChange = { type: "fileChange", id: "p", status: "completed", changes: [
      { path: "m", kind: "update", diff: hunk },
      { path: "a", kind: "add", diff: "" },
      { path: "d", kind: "delete", diff: "old\n" },
      { path: "old", kind: "update", move_path: "new", diff: "@@ -1 +1 @@\n-a\n+b" },
    ] };
    const render = (record: RecordedFileChange) => renderToStaticMarkup(React.createElement(FileChangeRow, { item: record, isOpen: true, onOpenRecordedPatch: () => {} }));
    const markup = render(item);
    assert.match(markup, /\+3/);
    assert.match(markup, /−3/);
    assert.match(markup, /old → new/);
    assert.equal((markup.match(/aria-disabled="false"/g) ?? []).length, 4);
    assert.match(markup, /aria-live="polite"><\/span>/);
    const running = render({ ...item, status: "inProgress" });
    assert.equal((running.match(/aria-disabled="true"/g) ?? []).length, 4);
    assert.match(running, /Proposal/);
    for (const status of ["failed", "declined"]) {
      const result = render({ ...item, status });
      assert.match(result, /Proposal/);
      assert.equal((result.match(/aria-disabled="false"/g) ?? []).length, 4);
    }
    const missing = render({ ...item, changes: [...item.changes, { path: "missing", kind: "update" }] });
    assert.match(missing, /Incomplete statistics/);
    assert.equal((missing.match(/aria-disabled="true"/g) ?? []).length, 1);
    const noFiles = render({ ...item, changes: [] });
    assert.match(noFiles, /File information unavailable/);
    assert.doesNotMatch(noFiles, /aria-expanded|role="group"/);
  } finally { localeStore.setPreference(previous); }
});
