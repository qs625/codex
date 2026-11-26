// Pure wrapper around the "Open file…" dialog so the selection contract can be
// tested without an Electron runtime.
//
// Only the picker lives here: the returned path is consumed by the existing
// `codex:readLocalFile` chain, which keeps every safety check of its own.
function selectLocalFileWithDialog({
  dialog,
  window,
  defaultPath,
  fallbackPath,
}) {
  const startPath =
    typeof defaultPath === "string" && defaultPath.trim()
      ? defaultPath
      : fallbackPath;
  return Promise.resolve(
    dialog.showOpenDialog(window ?? undefined, {
      defaultPath: startPath,
      properties: ["openFile", "dontAddToRecent"],
    }),
  ).then((result) => {
    if (
      !result ||
      result.canceled ||
      !Array.isArray(result.filePaths) ||
      result.filePaths.length === 0
    ) {
      return { path: null };
    }
    return { path: result.filePaths[0] };
  });
}

module.exports = { selectLocalFileWithDialog };
