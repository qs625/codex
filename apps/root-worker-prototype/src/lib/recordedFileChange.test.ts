import assert from "node:assert/strict";
import test from "node:test";
import {
  dropRecordedPatchStatesForThreads,
  patchFileCounts,
  patchFileKind,
  recordedFileChangeTargetId,
  recordedPatchDiff,
  recordedPatchTargetThreadId,
  type RecordedFileChange,
} from "./recordedFileChange";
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

test("recorded patch targets identify their owning thread and drop with it", () => {
  const mine = recordedFileChangeTargetId("thread-a", "item-1");
  const other = recordedFileChangeTargetId("thread-b", "item-1");
  assert.equal(recordedPatchTargetThreadId(mine), "thread-a");
  assert.equal(recordedPatchTargetThreadId("worktree:/repo:M:a.ts"), null);
  assert.equal(recordedPatchTargetThreadId("fileChange:not-json"), null);
  const states = { [mine]: 1, [other]: 2, worktree: 3 };
  const next = dropRecordedPatchStatesForThreads(states, new Set(["thread-a"]));
  assert.deepEqual(next, { [other]: 2, worktree: 3 });
  assert.equal(
    dropRecordedPatchStatesForThreads(states, new Set(["thread-c"])),
    states,
    "no removed thread leaves the map untouched",
  );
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

test("patches merge with ordinary tools inside one known turn", () => {
  const entry = (id: string, kind: ConversationEntry["kind"], turnId?: string): ConversationEntry => ({ id, turnId, kind, author: "Agent", role: "agent", text: id, timestamp: "", attachments: [] });
  const patch = (id: string, turnId?: string): ConversationEntry => ({ ...entry(id, "tool", turnId), fileChange: { type: "fileChange" as const, id, status: "completed", changes: [] } });
  const cells = buildConversationCells([
    entry("before", "message", "turn-1"),
    entry("tool", "tool", "turn-1"),
    patch("patch", "turn-1"),
    entry("tool-after", "tool", "turn-1"),
    entry("after", "message", "turn-1"),
  ]);
  assert.deepEqual(cells.map(cell => cell.entries.map(e => e.id)),
    [["before"], ["tool", "patch", "tool-after"], ["after"]]);
  // Order inside the merged cell is preserved exactly.
  assert.deepEqual(cells[1]!.entries.map(e => e.id), ["tool", "patch", "tool-after"]);
  assert.equal(cells[1]!.entries[1]!.fileChange?.id, "patch");
});

test("patch keeps every existing tool-group exception", () => {
  const tool = (id: string, turnId = "turn-1"): ConversationEntry => ({ id, turnId, kind: "tool", author: "Agent", role: "agent", text: id, timestamp: "", attachments: [] });
  const patch = (id: string, turnId = "turn-1"): ConversationEntry => ({ ...tool(id, turnId), fileChange: { type: "fileChange" as const, id, status: "completed", changes: [] } });
  const ids = (entries: ConversationEntry[]) =>
    buildConversationCells(entries).map(cell => cell.entries.map(e => e.id));

  // Standalone notifications require both sides to be command notifications.
  assert.deepEqual(ids([
    { ...tool("notice"), toolCategory: "commandNotification" },
    patch("patch"),
  ]), [["notice"], ["patch"]]);
  assert.deepEqual(ids([
    patch("patch"),
    { ...tool("notice"), toolCategory: "commandNotification" },
  ]), [["patch"], ["notice"]]);

  // Context tools break the group.
  assert.deepEqual(ids([{ ...tool("ctx"), toolCategory: "context" }, patch("patch")]),
    [["ctx"], ["patch"]]);
  assert.deepEqual(ids([patch("patch"), { ...tool("ctx"), toolCategory: "context" }]),
    [["patch"], ["ctx"]]);

  // Inter-agent entries render on their own; they never join a tool group.
  const interAgent: ConversationEntry["interAgent"] = {
    kind: "status", direction: "event", targetPaths: [], primaryPath: "/root/a", title: "a",
  };
  assert.deepEqual(ids([{ ...tool("agent"), interAgent }, patch("patch")]),
    [["agent"], ["patch"]]);
  assert.deepEqual(ids([patch("patch"), { ...tool("agent"), interAgent }]),
    [["patch"], ["agent"]]);

  // Cross-turn never merges.
  assert.deepEqual(ids([tool("a", "turn-1"), patch("patch", "turn-2")]),
    [["a"], ["patch"]]);

  // A patch with an unknown turn is not assumed to share a turn.
  assert.deepEqual(ids([
    { ...patch("unknown-a"), turnId: undefined },
    { ...patch("unknown-b"), turnId: undefined },
  ]), [["unknown-a"], ["unknown-b"]]);
  assert.deepEqual(ids([
    { ...tool("unknown-tool"), turnId: undefined },
    { ...patch("unknown-patch"), turnId: undefined },
  ]), [["unknown-tool"], ["unknown-patch"]]);
});

test("patches merge with tools inside a known turn and retain each record", () => {
  const patch = (id: string, turnId: string | undefined = "turn-1"): ConversationEntry => ({
    id, turnId, kind: "tool", author: "Agent", role: "agent", text: id, timestamp: "", attachments: [],
    fileChange: { type: "fileChange", id, status: "completed", changes: [{ path: "same.ts", kind: "add", diff: id }] },
  });
  const a = patch("a");
  const b = patch("b");
  const c = patch("c", "turn-2");
  const tool: ConversationEntry = { ...a, id: "tool", fileChange: undefined };
  const message: ConversationEntry = { ...tool, id: "message", kind: "message" };
  const entries = [a, b, tool, patch("d"), message, patch("e"), c, patch("f", "turn-2")];
  const cells = buildConversationCells(entries);
  assert.deepEqual(cells.map(cell => cell.entries.map(entry => entry.id)),
    [["a", "b", "tool", "d"], ["message"], ["e"], ["c", "f"]]);
  assert.equal(cells[0]!.id, "a");
  assert.equal(cells[0]!.entries[0], a);
  assert.equal(cells[0]!.entries[1], b);
  assert.notEqual(recordedFileChangePreview("thread", a.fileChange!, 0)!.targetId,
    recordedFileChangePreview("thread", b.fileChange!, 0)!.targetId);
  assert.equal(buildConversationCells([a])[0]!.entries[0], a);
  assert.equal(buildConversationCells([
    { ...patch("unknown-a"), turnId: undefined }, { ...patch("unknown-b"), turnId: undefined },
  ]).length, 2);
  for (const kind of ["event", "compact", "context", "artifact"] as const) {
    const boundary: ConversationEntry = { ...tool, id: kind, kind };
    assert.deepEqual(buildConversationCells([a, boundary, b]).map(cell => cell.entries.length), [1, 1, 1]);
  }
});

test("patch cell reuse keeps the first-entry id through append and status updates", () => {
  const a: ConversationEntry = {
    id: "a", turnId: "turn", kind: "tool", author: "Agent", role: "agent",
    text: "", timestamp: "", attachments: [],
    fileChange: { type: "fileChange", id: "a", status: "completed", changes: [] },
  };
  const b: ConversationEntry = { ...a, id: "b", fileChange: { ...a.fileChange!, id: "b", status: "inProgress" } };
  const initial = buildConversationCells([a, b]);
  assert.equal(buildConversationCells([a, b], initial)[0], initial[0]);
  const c: ConversationEntry = { ...a, id: "c", fileChange: { ...a.fileChange!, id: "c" } };
  const appended = buildConversationCells([a, b, c], initial);
  assert.equal(appended[0]!.id, initial[0]!.id);
  assert.equal(appended[0]!.entries[0], a);
  const completed = { ...b, fileChange: { ...b.fileChange!, status: "failed" } };
  const updated = buildConversationCells([a, completed, c], appended);
  assert.equal(updated[0]!.id, initial[0]!.id);
  assert.notEqual(updated[0], appended[0]);
  assert.equal(updated[0]!.entries[1], completed);
  assert.equal(buildConversationCells([a, completed, c], updated)[0], updated[0]);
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
    const titleIndex = markup.indexOf("<strong>apply_patch</strong>");
    const summaryIndex = markup.indexOf('class="tool-v3-summary"');
    const disclosureIndex = markup.indexOf(
      'class="ui-disclosure__chevron is-open tool-v3-disclosure"',
    );
    const headerCopyIndex = markup.indexOf('class="tool-v3-header-copy"');
    assert.ok(titleIndex >= 0 && disclosureIndex > titleIndex);
    assert.ok(
      headerCopyIndex > disclosureIndex,
      "disclosure sits directly after the title, before the header copy",
    );
    assert.ok(summaryIndex > disclosureIndex, "summary stays right of the disclosure");
    assert.match(markup.slice(disclosureIndex), /<svg viewBox="0 0 24 24" aria-hidden="true">/);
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
    assert.doesNotMatch(noFiles, /tool-v3-disclosure/);
  } finally { localeStore.setPreference(previous); }
});
