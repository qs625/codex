import type { ThreadItem } from "../types";
import { logicalContentLines, parseUnifiedPatch, type PatchHunk, type PatchLine } from "./unifiedPatch";

export type RecordedFileChange = Extract<ThreadItem, { type: "fileChange" }>;
export type RecordedPatchFile = RecordedFileChange["changes"][number];
export type PatchCounts = { added: number; removed: number };

export function patchFileKind(file: RecordedPatchFile): "M" | "A" | "D" | "R" | "?" {
  if (file.kind === "add" || file.kind === "added") return "A";
  if (file.kind === "delete" || file.kind === "deleted") return "D";
  if (file.kind === "update" || file.kind === "updated") return file.move_path != null ? "R" : "M";
  return "?";
}

export function patchFilePath(file: RecordedPatchFile) {
  return file.move_path != null ? `${file.path} → ${file.move_path}` : file.path;
}

export function recordedPatchHunks(file: RecordedPatchFile): PatchHunk[] | null {
  if (typeof file.diff !== "string") return null;
  const kind = patchFileKind(file);
  if (kind === "A" || kind === "D") {
    const lines = logicalContentLines(file.diff);
    if (!lines.length) return [];
    const adding = kind === "A";
    const rows: PatchLine[] = lines.map((text, index) => ({
      kind: adding ? "add" : "remove", text,
      oldLine: adding ? null : index + 1, newLine: adding ? index + 1 : null,
    }));
    if (!file.diff.endsWith("\n")) rows.push({
      kind: "meta", text: "\\ No newline at end of file", oldLine: null, newLine: null,
    });
    return [{
      header: adding ? `@@ -0,0 +1,${lines.length} @@` : `@@ -1,${lines.length} +0,0 @@`,
      oldStart: adding ? 0 : 1, oldCount: adding ? 0 : lines.length,
      newStart: adding ? 1 : 0, newCount: adding ? lines.length : 0,
      lines: rows,
    }];
  }
  if (kind !== "M" && kind !== "R") return null;
  return parseUnifiedPatch(recordedPatchDiff(file));
}

export function patchFileCounts(file: RecordedPatchFile): PatchCounts | null {
  const hunks = recordedPatchHunks(file);
  if (!hunks) return null;
  const counts = { added: 0, removed: 0 };
  for (const hunk of hunks) for (const line of hunk.lines) {
    if (line.kind === "add") counts.added++;
    if (line.kind === "remove") counts.removed++;
  }
  return counts;
}

export function patchFileAvailable(item: RecordedFileChange, index: number) {
  return ["completed", "failed", "declined"].includes(item.status) &&
    Boolean(item.changes[index] && patchFileCounts(item.changes[index]));
}

export function recordedPatchDiff(file: RecordedPatchFile) {
  const kind = patchFileKind(file);
  if (kind === "A" || kind === "D") {
    return logicalContentLines(file.diff ?? "").map(line => `${kind === "A" ? "+" : "-"}${line}`).join("\n");
  }
  const trailer = file.move_path != null ? `\n\nMoved to: ${file.move_path}` : "";
  return trailer && file.diff?.endsWith(trailer) ? file.diff.slice(0, -trailer.length) : file.diff ?? "";
}
