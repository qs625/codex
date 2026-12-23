const test = require("node:test");
const assert = require("node:assert/strict");
const path = require("node:path");

const { parseLocalFileTarget } = require("./fileTargets.cjs");
const os = require("node:os");

test("parseLocalFileTarget keeps line and column for relative local files", () => {
  const defaultWorkspace = "/workspace/root";
  const result = parseLocalFileTarget("./src/lib.rs:14:9", defaultWorkspace);

  assert.deepEqual(result, {
    path: path.resolve(defaultWorkspace, "./src/lib.rs"),
    line: 14,
    column: 9,
  });
});

test("parseLocalFileTarget ignores location parsing for extensionless paths", () => {
  const defaultWorkspace = "/workspace/root";
  const result = parseLocalFileTarget("./BUILD:12", defaultWorkspace);

  assert.deepEqual(result, {
    path: path.resolve(defaultWorkspace, "./BUILD:12"),
    line: null,
    column: null,
  });
});

test("parseLocalFileTarget resolves bare relative paths against the workspace", () => {
  const defaultWorkspace = "/workspace/root";
  assert.deepEqual(parseLocalFileTarget("src/app.ts", defaultWorkspace), {
    path: path.resolve(defaultWorkspace, "src/app.ts"),
    line: null,
    column: null,
  });
  assert.deepEqual(parseLocalFileTarget("docs/a.md:3", defaultWorkspace), {
    path: path.resolve(defaultWorkspace, "docs/a.md"),
    line: 3,
    column: null,
  });
  assert.deepEqual(parseLocalFileTarget("notes.md", defaultWorkspace), {
    path: path.resolve(defaultWorkspace, "notes.md"),
    line: null,
    column: null,
  });
});

test("parseLocalFileTarget keeps absolute, home and Windows paths untouched", () => {
  const defaultWorkspace = "/workspace/root";
  assert.equal(
    parseLocalFileTarget("/etc/hosts", defaultWorkspace).path,
    "/etc/hosts",
  );
  assert.equal(
    parseLocalFileTarget("~/notes.md", defaultWorkspace).path,
    path.join(os.homedir(), "notes.md"),
  );
  assert.equal(
    parseLocalFileTarget("C:\\repo\\src\\app.ts", defaultWorkspace).path,
    "C:\\repo\\src\\app.ts",
  );
  assert.equal(
    parseLocalFileTarget("\\\\server\\share\\file.ts", defaultWorkspace).path,
    "\\\\server\\share\\file.ts",
  );
});
