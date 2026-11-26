const assert = require("node:assert/strict");
const path = require("node:path");
const test = require("node:test");

const {
  localFileDisplayPath,
  localFilePreviewBase,
} = require("./localFileFallback.cjs");

test("an outside-root HTML fallback keeps resolving against the thread cwd", () => {
  const defaultWorkspace = "/app/workspace";
  const threadCwd = "/app/project";
  // Without the fallback base this would resolve under defaultWorkspace.
  assert.equal(localFilePreviewBase(threadCwd, defaultWorkspace), threadCwd);
  assert.equal(
    path.resolve(localFilePreviewBase(threadCwd, defaultWorkspace), "../notes.html"),
    "/app/notes.html",
  );
  assert.equal(
    path.resolve(localFilePreviewBase(null, defaultWorkspace), "../notes.html"),
    "/app/notes.html",
  );
  // A padded base is trimmed before use, not passed through verbatim.
  assert.equal(
    localFilePreviewBase("  /app/project  ", defaultWorkspace),
    "/app/project",
  );
  // Sanity: with bases at different depths the two resolutions really differ,
  // so the assertion above can catch a regression.
  const deepWorkspace = "/app/a/b/workspace";
  const shallowThreadCwd = "/app/project";
  assert.notEqual(
    path.resolve(deepWorkspace, "../notes.html"),
    path.resolve(shallowThreadCwd, "../notes.html"),
  );
});

test("a blank fallback base falls back to the default workspace", () => {
  for (const base of [null, undefined, "", "   "]) {
    assert.equal(localFilePreviewBase(base, "/app/workspace"), "/app/workspace");
  }
});

test("display paths stay relative inside the workspace, absolute outside", () => {
  const workspace = path.join(path.sep, "ws");
  assert.equal(localFileDisplayPath(workspace, path.join(workspace, "src/App.tsx")), "src/App.tsx");
  assert.equal(localFileDisplayPath(workspace, path.join(workspace, "README.md")), "README.md");
  // A directory literally named `..cache` is inside the workspace.
  assert.equal(
    localFileDisplayPath(workspace, path.join(workspace, "..cache/a.md")),
    path.join("..cache", "a.md"),
  );
  // Escaping the workspace shows the absolute path.
  assert.equal(localFileDisplayPath(workspace, path.join(path.sep, "other", "x.ts")), path.join(path.sep, "other", "x.ts"));
  assert.equal(localFileDisplayPath(workspace, path.join(workspace, "..", "sibling", "y.ts")), path.join(workspace, "..", "sibling", "y.ts"));
});
