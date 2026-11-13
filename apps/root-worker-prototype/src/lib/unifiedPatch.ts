export type PatchLine = {
  kind: "context" | "add" | "remove" | "meta";
  text: string;
  oldLine: number | null;
  newLine: number | null;
};

export type PatchHunk = {
  header: string;
  oldStart: number;
  oldCount: number;
  newStart: number;
  newCount: number;
  lines: PatchLine[];
};

export function logicalContentLines(content: string) {
  return content === "" ? [] : content.replace(/\n$/, "").split("\n");
}

/** Parse supplied ranges only. This never reconstructs a complete file. */
export function parseUnifiedPatch(diff: string): PatchHunk[] | null {
  const hunks: PatchHunk[] = [];
  let current: PatchHunk | null = null;
  let old = 0;
  let next = 0;
  let oldEnd = 0;
  let nextEnd = 0;
  let oldEof = false;
  let newEof = false;
  const complete = () => current !== null && old === current.oldCount && next === current.newCount;
  for (const line of logicalContentLines(diff)) {
    if (line.startsWith("@@")) {
      if (current && !complete()) return null;
      const match = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@(?:.*)$/.exec(line);
      if (!match) return null;
      const oldStart = Number(match[1]);
      const oldCount = Number(match[2] ?? 1);
      const newStart = Number(match[3]);
      const newCount = Number(match[4] ?? 1);
      if (![oldStart, oldCount, newStart, newCount, oldStart + oldCount, newStart + newCount].every(Number.isSafeInteger) ||
        (oldStart === 0 && oldCount !== 0) || (newStart === 0 && newCount !== 0) ||
        (oldEof && oldCount > 0) || (newEof && newCount > 0) ||
        oldStart < oldEnd || newStart < nextEnd) return null;
      current = { header: line, oldStart, oldCount, newStart, newCount, lines: [] };
      hunks.push(current);
      oldEnd = oldStart + oldCount;
      nextEnd = newStart + newCount;
      old = 0; next = 0;
    } else if (!current) {
      if (!/^(?:--- |\+\+\+ |diff --git |index |new file mode |deleted file mode |old mode |new mode |similarity index |rename from |rename to )/.test(line)) return null;
    } else if (line === "\\ No newline at end of file") {
      const previous = current.lines.at(-1);
      if (!previous || previous.kind === "meta") return null;
      if (previous.kind === "remove" || previous.kind === "context") oldEof = true;
      if (previous.kind === "add" || previous.kind === "context") newEof = true;
      current.lines.push({ kind: "meta", text: line, oldLine: null, newLine: null });
    } else if (complete()) {
      return null;
    } else {
      const oldLine = current.oldStart + old;
      const newLine = current.newStart + next;
      if (line.startsWith("+")) {
        if (newEof) return null;
        current.lines.push({ kind: "add", text: line.slice(1), oldLine: null, newLine });
        next++;
      } else if (line.startsWith("-")) {
        if (oldEof) return null;
        current.lines.push({ kind: "remove", text: line.slice(1), oldLine, newLine: null });
        old++;
      } else if (line.startsWith(" ")) {
        if (oldEof || newEof) return null;
        current.lines.push({ kind: "context", text: line.slice(1), oldLine, newLine });
        old++; next++;
      } else return null;
      if (old > current.oldCount || next > current.newCount) return null;
    }
  }
  return hunks.length && complete() ? hunks : null;
}
