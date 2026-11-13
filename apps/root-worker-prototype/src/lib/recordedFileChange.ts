import type { ThreadItem } from "../types";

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

function contentLines(content: string) {
  if (content === "") return [];
  return content.replace(/\n$/, "").split("\n");
}

// Updates contain recorded unified hunks, not complete before/after files.
// Reject incomplete or extra hunk data rather than inventing historical totals.
export function patchFileCounts(file: RecordedPatchFile): PatchCounts | null {
  if (typeof file.diff !== "string") return null;
  const kind = patchFileKind(file);
  if (kind === "A" || kind === "D") {
    const lines = contentLines(file.diff).length;
    return { added: kind === "A" ? lines : 0, removed: kind === "D" ? lines : 0 };
  }
  if (kind !== "M" && kind !== "R") return null;
  const lines = contentLines(recordedPatchDiff(file));
  let hunk: { old: number; next: number; wantOld: number; wantNext: number } | null = null;
  let seen = false;
  let added = 0;
  let removed = 0;
  let oldEnd = 0;
  let nextEnd = 0;
  const complete = () => hunk !== null && hunk.old === hunk.wantOld && hunk.next === hunk.wantNext;
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (line.startsWith("@@")) {
      if (hunk && !complete()) return null;
      const match = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@(?:.*)$/.exec(line);
      if (!match) return null;
      const startOld = Number(match[1]);
      const wantOld = Number(match[2] ?? 1);
      const startNext = Number(match[3]);
      const wantNext = Number(match[4] ?? 1);
      if (![startOld, wantOld, startNext, wantNext, startOld + wantOld, startNext + wantNext].every(Number.isSafeInteger) ||
        (startOld === 0 && wantOld !== 0) || (startNext === 0 && wantNext !== 0) ||
        startOld < oldEnd || startNext < nextEnd) return null;
      oldEnd = startOld + wantOld;
      nextEnd = startNext + wantNext;
      hunk = { old: 0, next: 0, wantOld, wantNext };
      seen = true;
    } else if (!hunk) {
      if (!/^(?:--- |\+\+\+ |diff --git |index )/.test(line)) return null;
    } else if (line === "\\ No newline at end of file") {
      continue;
    } else if (complete()) {
      return null;
    } else {
      if (line.startsWith("+")) { added++; hunk.next++; }
      else if (line.startsWith("-")) { removed++; hunk.old++; }
      else if (line.startsWith(" ")) { hunk.old++; hunk.next++; }
      else return null;
      if (hunk.old > hunk.wantOld || hunk.next > hunk.wantNext) return null;
    }
  }
  return seen && complete() ? { added, removed } : null;
}

export function patchFileAvailable(item: RecordedFileChange, index: number) {
  return ["completed", "failed", "declined"].includes(item.status) &&
    Boolean(item.changes[index] && patchFileCounts(item.changes[index]));
}

export function recordedPatchDiff(file: RecordedPatchFile) {
  const kind = patchFileKind(file);
  if (kind === "A" || kind === "D") {
    return contentLines(file.diff ?? "").map(line => `${kind === "A" ? "+" : "-"}${line}`).join("\n");
  }
  const trailer = file.move_path != null ? `\n\nMoved to: ${file.move_path}` : "";
  return trailer && file.diff?.endsWith(trailer) ? file.diff.slice(0, -trailer.length) : file.diff ?? "";
}
