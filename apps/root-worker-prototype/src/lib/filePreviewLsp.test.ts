import test from "node:test";
import assert from "node:assert/strict";

import { applyLspStatusToPreview, shouldPollLspStatus } from "./filePreviewLsp";
import type { FilePreview } from "../types";

function preview(overrides: Partial<FilePreview["lsp"]> = {}): FilePreview {
  return {
    path: "/repo/a.ts",
    displayPath: "a.ts",
    content: "const a = 1;",
    language: "typescript",
    line: null,
    column: null,
    lsp: {
      enabled: true,
      languageId: "typescript",
      lspStatus: { phase: "indexing", detail: null },
      serverLabel: "tsserver",
      workspaceRoot: "/repo",
      reason: null,
      ...overrides,
    },
  };
}

test("LSP polling stops once the status reaches a terminal phase", () => {
  assert.equal(shouldPollLspStatus(preview().lsp), true);
  assert.equal(
    shouldPollLspStatus(preview({ lspStatus: { phase: "starting", detail: null } }).lsp),
    true,
  );
  for (const phase of ["ready", "plain", "unavailable", "error"] as const) {
    assert.equal(
      shouldPollLspStatus(preview({ lspStatus: { phase, detail: null } }).lsp),
      false,
      phase,
    );
  }
});

test("LSP polling is skipped when LSP is disabled or there is no workspace", () => {
  assert.equal(shouldPollLspStatus(preview({ enabled: false }).lsp), false);
  assert.equal(shouldPollLspStatus(preview({ workspaceRoot: null }).lsp), false);
  assert.equal(shouldPollLspStatus(null), false);
  assert.equal(shouldPollLspStatus(undefined), false);
});

test("applying an unchanged LSP status returns the same preview object", () => {
  const current = preview();
  const same = applyLspStatusToPreview(current, {
    enabled: true,
    lspStatus: { phase: "indexing", detail: null },
    reason: null,
    workspaceRoot: "/repo",
  });
  assert.equal(same, current, "no new object when nothing changed");

  const changed = applyLspStatusToPreview(current, {
    enabled: true,
    lspStatus: { phase: "ready", detail: "2 files" },
    reason: null,
    workspaceRoot: "/repo",
  });
  assert.notEqual(changed, current);
  assert.equal(changed.lsp.lspStatus.phase, "ready");
  assert.equal(changed.lsp.lspStatus.detail, "2 files");
  assert.equal(changed.lsp.serverLabel, "tsserver", "other lsp fields are preserved");
  assert.equal(current.lsp.lspStatus.phase, "indexing", "input preview is not mutated");
});
