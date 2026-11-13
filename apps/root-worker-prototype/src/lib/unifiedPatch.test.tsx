import assert from "node:assert/strict";
import test from "node:test";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { parseUnifiedPatch } from "./unifiedPatch";
import { recordedPatchHunks, patchFileCounts } from "./recordedFileChange";
import { recordedFileChangePreview } from "../components/useGitDiffPreviewController";
import { UnifiedPatchView } from "../components/UnifiedPatchView";
import { GitDiffPreviewPanel } from "../components/RightPanel";

const patch = "diff --git a/a.ts b/b.ts\nsimilarity index 80%\nrename from a.ts\nrename to b.ts\nindex 123..456 100644\n--- a/a.ts\n+++ b/b.ts\n@@ -10,2 +10,3 @@ function one\n same\n-old\n+new\n+more\n@@ -50 +51 @@ function two\n-last\n\\ No newline at end of file\n+final\n\\ No newline at end of file\n";

test("standard Git headers and multiple hunks retain exact source coordinates without filling gaps", () => {
  const hunks = parseUnifiedPatch(patch)!;
  assert.equal(hunks.length, 2);
  assert.deepEqual(hunks[0].lines.map(row => [row.kind, row.oldLine, row.newLine]), [
    ["context", 10, 10], ["remove", 11, null], ["add", null, 11], ["add", null, 12],
  ]);
  assert.deepEqual(hunks[1].lines.map(row => [row.kind, row.oldLine, row.newLine]), [
    ["remove", 50, null], ["meta", null, null], ["add", null, 51], ["meta", null, null],
  ]);
  assert.equal(hunks.flatMap(hunk => hunk.lines).length, 8);
  assert.equal(hunks[1].lines[0].text, "last");
});

test("truncated, malformed, overlapping and extra data never become a legal partial view", () => {
  for (const value of [
    "", "Binary files a and b differ", "@@ bad\n+x", "@@ -1,2 +1 @@\n-old\n+new",
    "@@ -1 +1 @@\n-old\n+new\n+extra", "@@ -0 +0 @@\n-a\n+b",
    "@@ -1 +1 @@\n-a\n+b\n@@ -1 +1 @@\n-c\n+d",
    "@@ -1 +1 @@\n\\ No newline at end of file\n-a\n+b",
    "@@ -1,2 +1,2 @@\n a\n\\ No newline at end of file\n b",
    "@@ -1,2 +1 @@\n-a\n\\ No newline at end of file\n-b\n+c",
    "@@ -1 +1,2 @@\n-a\n+b\n\\ No newline at end of file\n+c",
    "@@ -1 +1 @@\n-a\n\\ No newline at end of file\n+b\n@@ -10 +10 @@\n-c\n+d",
  ]) assert.equal(parseUnifiedPatch(value), null, value);
});

test("EOF markers close only their corresponding side and permit a legal final replacement", () => {
  const hunks = parseUnifiedPatch("@@ -8 +8 @@\n-old\n\\ No newline at end of file\n+new\n\\ No newline at end of file");
  assert.deepEqual(hunks![0].lines.map(line => line.kind), ["remove", "meta", "add", "meta"]);
  assert.equal(hunks![0].lines[0].oldLine, 8);
  assert.equal(hunks![0].lines[2].newLine, 8);
});

test("record Add/Delete content is raw text, including diff-like text, blank lines and missing LF", () => {
  const add = recordedPatchHunks({ path: "a", kind: "add", diff: "@@ literal\n+literal\n\n" })!;
  assert.deepEqual(add[0].lines.map(row => row.text), ["@@ literal", "+literal", ""]);
  assert.deepEqual(add[0].lines.map(row => row.newLine), [1, 2, 3]);
  const del = recordedPatchHunks({ path: "a", kind: "delete", diff: "last" })!;
  assert.deepEqual(del[0].lines.map(row => row.kind), ["remove", "meta"]);
  assert.equal(del[0].lines[0].oldLine, 1);
  assert.deepEqual(recordedPatchHunks({ path: "a", kind: "add", diff: "" }), []);
  assert.equal(recordedPatchHunks({ path: "a", kind: "update" }), null);
  const rename = { path: "a", kind: "update", move_path: "b", diff: `${patch}\n\nMoved to: b` };
  assert.equal(recordedPatchHunks(rename)!.length, 2);
  assert.deepEqual(patchFileCounts(rename), { added: 3, removed: 2 });
});

test("patch component presents semantic add/remove/context rows and escaped code, not one raw diff dump", () => {
  const hunks = parseUnifiedPatch("@@ -4 +4,2 @@\n-<script>old</script>\n+<img onerror='bad'>\n+new")!;
  const html = renderToStaticMarkup(<UnifiedPatchView hunks={hunks} />);
  assert.match(html, /patch-line-remove/);
  assert.equal((html.match(/data-change-kind="add"/g) ?? []).length, 2);
  assert.match(html, /&lt;script&gt;old&lt;\/script&gt;/);
  assert.doesNotMatch(html, /<script>|<img /);
  assert.match(html, /patch-old">4<\/td>/);
  assert.match(html, /patch-new">5<\/td>/);
  assert.doesNotMatch(html, /<textarea|monaco/);
});

test("actual panel uses shared patch view for recorded and Git unified-only sources, retaining status and identity", () => {
  const state = recordedFileChangePreview("thread", {
    type: "fileChange", id: "item", status: "failed",
    changes: [{ path: "a", kind: "update", move_path: "b", diff: `${patch}\n\nMoved to: b` }],
  }, 0)!;
  assert.equal(state.diff!.oldContent, "");
  assert.equal(state.diff!.newContent, "");
  const recordHtml = renderToStaticMarkup(<GitDiffPreviewPanel diff={state.diff} error={null} loading={false} />);
  assert.match(recordHtml, /Recorded proposal · Failed/);
  assert.match(recordHtml, /patch-view-table/);
  assert.match(recordHtml, /patch-line-remove/);
  assert.doesNotMatch(recordHtml, /Moved to:|preview-git-diff-fallback/);
  assert.equal(recordHtml, renderToStaticMarkup(<GitDiffPreviewPanel diff={{ ...state.diff!, unifiedDiff: patch }} error={null} loading={false} />));
  const { recordedPatch: _record, ...git } = state.diff!;
  const gitHtml = renderToStaticMarkup(<GitDiffPreviewPanel diff={{ ...git, unifiedDiff: patch }} error={null} loading={false} />);
  assert.match(gitHtml, /patch-view-table/);
  assert.match(gitHtml, /patch-line-add/);
  const invalidRecord = { ...state.diff!, recordedPatch: { ...state.diff!.recordedPatch!, hunks: undefined as never } };
  const invalidHtml = renderToStaticMarkup(<GitDiffPreviewPanel diff={invalidRecord} error={null} loading={false} />);
  assert.doesNotMatch(invalidHtml, /patch-view-table|preview-git-diff-fallback/);
});
