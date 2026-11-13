const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const source = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
const normalizers = source.slice(source.indexOf("function normalizeItem("), source.indexOf("function normalizeThreadSkillKind("));
const normalize = vm.runInNewContext(`${normalizers}; normalizeItem`);

test("actual Electron live/history normalizer retains typed record and move target idempotently", () => {
  for (const status of ["inProgress", "completed", "failed", "declined"]) {
    const input = { type: "fileChange", id: "patch", status, changes: [
      { path: "a", kind: { type: "update", move_path: "b" }, diff: "@@ -1 +1 @@\n-a\n+b" },
      { path: "empty", kind: { type: "add" }, diff: "" },
      { path: "unknown", kind: null },
    ] };
    const result = JSON.parse(JSON.stringify(normalize(input)));
    assert.equal(result.changes[0].move_path, "b");
    assert.equal(result.changes[0].kind, "update");
    assert.equal(result.changes[0].diff, input.changes[0].diff);
    assert.equal(result.changes[1].diff, "");
    assert.equal(result.changes[2].kind, "unknown");
    assert.equal(result.id, "patch");
    assert.deepEqual(JSON.parse(JSON.stringify(normalize(result))), result);
  }
});
