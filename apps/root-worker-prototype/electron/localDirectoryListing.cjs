const path = require("node:path");

// Directory browsing goes through the app-server filesystem protocol so the
// tree works against a remote backend. `fs/readDirectory` returns child names
// only, so the absolute entry paths are rebuilt here.
async function listLocalDirectory({ defaultWorkspace, request, target }) {
  const directoryPath = await resolveLocalDirectoryPath({
    defaultWorkspace,
    request,
    target,
  });
  const { entries } = await request("fs/readDirectory", {
    path: directoryPath,
  });
  return {
    path: directoryPath,
    entries: entries
      .filter((entry) => entry.isDirectory || entry.isFile)
      .map((entry) => ({
        path: path.join(directoryPath, entry.fileName),
        name: entry.fileName,
        kind: entry.isDirectory ? "directory" : "file",
      }))
      .sort(
        (left, right) =>
          Number(left.kind === "file") - Number(right.kind === "file") ||
          left.name.localeCompare(right.name),
      ),
  };
}

async function resolveLocalDirectoryPath({ defaultWorkspace, request, target }) {
  if (typeof target !== "string" || !target.trim()) {
    throw new Error("Cannot browse an empty directory path");
  }

  const trimmed = target.trim();
  const directoryPath = path.isAbsolute(trimmed)
    ? trimmed
    : path.resolve(defaultWorkspace, trimmed);
  const metadata = await request("fs/getMetadata", { path: directoryPath });
  if (!metadata.isDirectory) {
    throw new Error("Only directories can be browsed");
  }
  return directoryPath;
}

module.exports = {
  isSameOrDescendantDirectory,
  listLocalDirectory,
  resolveLocalDirectoryPath,
};

// A renderer can list absolute directories outside the workspace root. Only
// directories inside the active watch root belong to this tree's watch.
function isSameOrDescendantDirectory(rootPath, candidatePath) {
  const relative = path.relative(path.resolve(rootPath), path.resolve(candidatePath));
  // Compare whole path segments: a sibling named `..cache` produces
  // `..cache/x`, which is inside the root, so a bare `..` prefix check is
  // wrong. `..` itself and `../outside` are outside.
  return (
    relative === "" ||
    (relative !== ".." &&
      !relative.startsWith(`..${path.sep}`) &&
      !path.isAbsolute(relative))
  );
}
