const path = require("node:path");

// Relative targets resolve against the workspace by default. When an HTML
// target outside the active project root falls back to a plain text preview,
// it must keep the base it was originally resolved against (`threadCwd`);
// otherwise `../notes.html` could silently point at a different file.
function localFilePreviewBase(fallbackBase, defaultWorkspace) {
  return typeof fallbackBase === "string" && fallbackBase.trim()
    ? fallbackBase.trim()
    : defaultWorkspace;
}

// Tab subtitle for a previewed file: relative inside the workspace, absolute
// once it escapes it. `..cache/x` is inside, so compare whole path segments
// instead of a `..` prefix.
function localFileDisplayPath(defaultWorkspace, filePath) {
  const relativePath = path.relative(defaultWorkspace, filePath);
  const escapesWorkspace =
    relativePath === ".." || relativePath.startsWith(`..${path.sep}`);
  return relativePath && !escapesWorkspace ? relativePath : filePath;
}

module.exports = { localFileDisplayPath, localFilePreviewBase };
