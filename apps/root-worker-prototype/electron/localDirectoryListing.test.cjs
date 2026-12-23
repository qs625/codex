const assert = require("node:assert/strict");
const path = require("node:path");
const test = require("node:test");

const {
  isSameOrDescendantDirectory,
  listLocalDirectory,
  resolveLocalDirectoryPath,
} = require("./localDirectoryListing.cjs");

test("listLocalDirectory maps app-server entries and keeps directory-first order", async () => {
  const calls = [];
  const defaultWorkspace = path.resolve("default");
  const directoryPath = path.join(defaultWorkspace, "workspace");
  const request = async (method, params) => {
    calls.push({ method, params });
    if (method === "fs/getMetadata") {
      return { isDirectory: true, isFile: false };
    }
    if (method === "fs/readDirectory") {
      return {
        entries: [
          { fileName: "zeta.ts", isDirectory: false, isFile: true },
          { fileName: "alpha", isDirectory: true, isFile: false },
          { fileName: "beta", isDirectory: true, isFile: false },
          { fileName: "link", isDirectory: false, isFile: false },
          { fileName: "app.tsx", isDirectory: false, isFile: true },
        ],
      };
    }
    throw new Error(`unexpected ${method}`);
  };

  const listing = await listLocalDirectory({
    defaultWorkspace,
    request,
    target: "workspace",
  });

  assert.deepEqual(calls, [
    { method: "fs/getMetadata", params: { path: directoryPath } },
    { method: "fs/readDirectory", params: { path: directoryPath } },
  ]);
  assert.equal(listing.path, directoryPath);
  assert.deepEqual(listing.entries, [
    { path: path.join(directoryPath, "alpha"), name: "alpha", kind: "directory" },
    { path: path.join(directoryPath, "beta"), name: "beta", kind: "directory" },
    { path: path.join(directoryPath, "app.tsx"), name: "app.tsx", kind: "file" },
    { path: path.join(directoryPath, "zeta.ts"), name: "zeta.ts", kind: "file" },
  ]);
});

test("resolveLocalDirectoryPath rejects non-directories and empty targets", async () => {
  await assert.rejects(
    resolveLocalDirectoryPath({
      defaultWorkspace: path.resolve("default"),
      request: async () => ({ isDirectory: false, isFile: true }),
      target: "/some/file",
    }),
    /Only directories can be browsed/,
  );
  await assert.rejects(
    resolveLocalDirectoryPath({
      defaultWorkspace: path.resolve("default"),
      request: async () => ({ isDirectory: true, isFile: false }),
      target: "   ",
    }),
    /Cannot browse an empty directory path/,
  );
});

test("isSameOrDescendantDirectory keeps watches scoped to the root", () => {
  const root = path.resolve("workspace");
  assert.equal(isSameOrDescendantDirectory(root, root), true);
  assert.equal(
    isSameOrDescendantDirectory(root, path.join(root, "src", "components")),
    true,
  );
  assert.equal(isSameOrDescendantDirectory(root, path.resolve("other")), false);
  assert.equal(
    isSameOrDescendantDirectory(root, path.resolve("workspace-sibling")),
    false,
  );
  // A child whose name merely starts with `..` is still inside the root.
  assert.equal(
    isSameOrDescendantDirectory(root, path.join(root, "..cache", "x")),
    true,
  );
  assert.equal(isSameOrDescendantDirectory(root, path.dirname(root)), false);
  assert.equal(
    isSameOrDescendantDirectory(root, path.resolve("../outside")),
    false,
  );
});
