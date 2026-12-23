const { errorMessage } = require("./errorMessage.cjs");

const path = require("node:path");
const gitPanelParsing = require("./gitPanelParsing.cjs");

const {
  buildGitCommitFileDiffArgs,
  buildGitCommitFilesArgs,
  buildGitLogArgs,
  buildGitRefsArgs,
  isValidCommitHash,
  languageFromPath,
  normalizeGitFileDiffSelection,
  normalizeSelectedGitRef,
  parseGitCommitFiles,
  parseGitGraph,
  parseGitRefs,
  parseGitStatus,
} = gitPanelParsing;

const GIT_TIMEOUT_MS = 5000;
const GIT_DIFF_TEXT_MAX_BYTES = 1024 * 1024;
// Windows sandbox rejects a custom `outputBytesCap`, so only request a cap on
// platforms where the executor honors it. Ask for one extra byte so a payload
// that exactly fills the preview limit is still a success.
const GIT_OUTPUT_CAP_SUPPORTED = process.platform !== "win32";
const GIT_OUTPUT_CAP = GIT_OUTPUT_CAP_SUPPORTED
  ? GIT_DIFF_TEXT_MAX_BYTES + 1
  : null;

let requestAppServer = null;

// Git and working-tree reads are served by the app-server so the panel works
// the same way against a remote backend. The executor is injected once by
// Electron main; tests inject a local executor to keep real-git coverage.
function configureGitPanelTransport(request) {
  requestAppServer = request;
}

function requireGitPanelTransport() {
  if (typeof requestAppServer !== "function") {
    throw new Error("Git panel transport is not configured.");
  }
  return requestAppServer;
}

async function resolveGitRoot(cwd) {
  const result = await runGit(cwd, ["rev-parse", "--show-toplevel"]);
  return result.ok ? result.stdout.trim() : null;
}

async function readGitSnapshot(cwd, options = {}) {
  if (typeof cwd !== "string" || !cwd.trim()) {
    return unavailableSnapshot("No workspace is selected.");
  }

  const resolvedRoot = await resolveGitRoot(cwd);
  if (resolvedRoot === null) {
    return unavailableSnapshot("This workspace is not a Git repository.");
  }

  const { root, treeRoot } = await gitRootInfoForCwd(cwd, resolvedRoot);
  const [branchResult, refsResult, statusResult] = await Promise.all([
    runGit(root, ["branch", "--show-current"]),
    runGit(root, buildGitRefsArgs()),
    runGit(root, ["status", "--porcelain=v1", "-z"]),
  ]);
  const refs = refsResult.ok ? parseGitRefs(refsResult.stdout) : [];
  const requestedRef = normalizeSelectedGitRef(options?.ref);
  const selectedRef =
    requestedRef && refs.some((ref) => ref.name === requestedRef)
      ? requestedRef
      : null;
  const graphResult = await runGit(root, buildGitLogArgs(selectedRef));

  return {
    available: true,
    root,
    treeRoot,
    branch: branchResult.ok ? branchResult.stdout.trim() || null : null,
    selectedRef,
    refs,
    graph: graphResult.ok ? parseGitGraph(graphResult.stdout) : [],
    changes: statusResult.ok ? parseGitStatus(statusResult.stdout) : [],
    error:
      graphResult.ok && statusResult.ok ? null : "Git snapshot is incomplete.",
  };
}

async function readGitCommitFiles(cwd, hash) {
  if (typeof cwd !== "string" || !cwd.trim()) {
    return unavailableCommitFiles("No workspace is selected.");
  }
  if (!isValidCommitHash(hash)) {
    return unavailableCommitFiles("Invalid commit hash.");
  }

  const root = await resolveGitRoot(cwd);
  if (root === null) {
    return unavailableCommitFiles("This workspace is not a Git repository.");
  }

  const result = await runGit(root, buildGitCommitFilesArgs(hash));
  if (!result.ok) {
    return unavailableCommitFiles("Failed to read commit files.");
  }

  return {
    available: true,
    files: parseGitCommitFiles(result.stdout),
    error: null,
  };
}

async function readGitFileDiff(cwd, options = {}) {
  if (typeof cwd !== "string" || !cwd.trim()) {
    return unavailableFileDiff("No workspace is selected.");
  }

  const selected = requireGitSelection(options);
  if (!selected.ok) {
    return selected.response;
  }
  const { selection } = selected;

  const root = await resolveGitRoot(cwd);
  if (root === null) {
    return unavailableFileDiff("This workspace is not a Git repository.");
  }

  const statusResult = await runGit(root, ["status", "--porcelain=v1", "-z"]);
  if (!statusResult.ok) {
    return unavailableFileDiff("Failed to read Git status.");
  }

  const changes = parseGitStatus(statusResult.stdout);
  const change = findWorkingTreeDiffChange(changes, selection);
  if (!change) {
    return unavailableFileDiff(
      "This file is no longer present in the Git changes list.",
      {
        root,
        path: selection.path,
        originalPath: selection.originalPath,
        staged: selection.mode === "staged",
      },
    );
  }

  return projectGitFileDiff(
    root,
    await buildWorkingTreeFileDiffTarget(root, change, selection.mode),
  );
}

async function readGitCommitFileDiff(cwd, options = {}) {
  if (typeof cwd !== "string" || !cwd.trim()) {
    return unavailableFileDiff("No workspace is selected.");
  }

  const hash = typeof options?.hash === "string" ? options.hash.trim() : "";
  if (!isValidCommitHash(hash)) {
    return unavailableFileDiff("Invalid commit hash.");
  }
  const selected = requireGitSelection(options);
  if (!selected.ok) {
    return selected.response;
  }
  const { selection } = selected;

  const root = await resolveGitRoot(cwd);
  if (root === null) {
    return unavailableFileDiff("This workspace is not a Git repository.");
  }
  const commitFilesResult = await runGit(root, buildGitCommitFilesArgs(hash));
  if (!commitFilesResult.ok) {
    return unavailableFileDiff("Failed to read commit files.", {
      root,
      path: selection.path,
      originalPath: selection.originalPath,
      commit: hash,
    });
  }

  const files = parseGitCommitFiles(commitFilesResult.stdout);
  const file = findCommitDiffFile(files, selection);
  if (!file) {
    return unavailableFileDiff(
      "This file is not present in the selected commit.",
      {
        root,
        path: selection.path,
        originalPath: selection.originalPath,
        commit: hash,
      },
    );
  }

  return projectGitFileDiff(
    root,
    await buildCommitFileDiffTarget(root, hash, file),
  );
}

function findWorkingTreeDiffChange(changes, selection) {
  return changes.find(
    (entry) =>
      entry.path === selection.path &&
      (selection.originalPath === null ||
        entry.originalPath === selection.originalPath) &&
      (selection.mode === "staged" ? entry.staged : entry.unstaged),
  );
}

function findCommitDiffFile(files, selection) {
  return files.find(
    (entry) =>
      entry.path === selection.path &&
      (selection.originalPath === null ||
        entry.originalPath === selection.originalPath),
  );
}

async function buildWorkingTreeFileDiffTarget(root, change, mode) {
  const status = selectedWorkingTreeStatus(change, mode);
  const originalPath = change.originalPath ?? null;
  const oldPath = oldPathForDiff(change.path, originalPath, status);
  const staged = mode === "staged";
  return {
    base: {
      available: true,
      root,
      path: change.path,
      originalPath,
      staged,
      status,
      language: languageFromPath(change.path),
      oldLabel: staged ? "HEAD" : "Index",
      newLabel: staged ? "Index" : "Working tree",
      unifiedDiff: await readUnifiedDiff(root, change, mode),
      error: null,
      binary: false,
    },
    oldContent:
      status === "A" || status === "?"
        ? emptyGitContent()
        : gitObjectContent(staged ? `HEAD:${oldPath}` : `:${oldPath}`),
    newContent:
      status === "D"
        ? emptyGitContent()
        : staged
          ? gitObjectContent(`:${change.path}`)
          : workingTreeContent(change.path),
    fallbackError: "Failed to read file diff.",
  };
}

async function buildCommitFileDiffTarget(root, hash, file) {
  const status = file.status || "M";
  const originalPath = file.originalPath ?? null;
  const oldPath = oldPathForDiff(file.path, originalPath, status);
  const shortHash = hash.slice(0, 7);
  return {
    base: {
      available: true,
      root,
      path: file.path,
      originalPath,
      staged: false,
      status,
      language: languageFromPath(file.path),
      oldLabel: `${shortHash}^`,
      newLabel: shortHash,
      modeLabel: "commit",
      commit: hash,
      parent: `${hash}^`,
      unifiedDiff: await readCommitUnifiedDiff(root, hash, file),
      error: null,
      binary: false,
    },
    oldContent:
      status === "A"
        ? emptyGitContent()
        : gitObjectContent(`${hash}^:${oldPath}`),
    newContent:
      status === "D"
        ? emptyGitContent()
        : gitObjectContent(`${hash}:${file.path}`),
    fallbackError: "Failed to read commit file diff.",
  };
}

async function projectGitFileDiff(root, target) {
  try {
    const oldContent = await readGitContent(root, target.oldContent);
    const newContent = await readGitContent(root, target.newContent);
    return {
      ...target.base,
      oldContent,
      newContent,
    };
  } catch (error) {
    return {
      ...target.base,
      available: false,
      oldContent: "",
      newContent: "",
      error: error instanceof Error ? error.message : target.fallbackError,
      binary: isBinaryReadError(error),
    };
  }
}

function selectedWorkingTreeStatus(change, mode) {
  return (
    (mode === "staged" ? change.stagedStatus : change.unstagedStatus) ??
    change.stagedStatus ??
    change.unstagedStatus ??
    "M"
  );
}

function oldPathForDiff(path, originalPath, status) {
  return originalPath && (status === "R" || status === "C")
    ? originalPath
    : path;
}

function emptyGitContent() {
  return { type: "empty" };
}

function gitObjectContent(spec) {
  return { type: "gitObject", spec };
}

function workingTreeContent(path) {
  return { type: "workingTree", path };
}

async function readGitContent(root, content) {
  if (content.type === "empty") {
    return "";
  }
  if (content.type === "gitObject") {
    return await readGitTextObject(root, content.spec);
  }
  return await readWorkingTreeText(root, content.path);
}

function unavailableSnapshot(reason) {
  return {
    available: false,
    root: null,
    treeRoot: null,
    branch: null,
    selectedRef: null,
    refs: [],
    graph: [],
    changes: [],
    error: reason,
  };
}

function unavailableCommitFiles(reason) {
  return {
    available: false,
    files: [],
    error: reason,
  };
}

async function gitRootInfoForCwd(cwd, root) {
  const prefixResult = await runGit(cwd, ["rev-parse", "--show-prefix"]);
  return {
    root,
    treeRoot: prefixResult.ok
      ? gitTreeRootForCwd(cwd, prefixResult.stdout.trim())
      : root,
  };
}

function gitTreeRootForCwd(cwd, gitPrefix) {
  const cwdPath = path.resolve(cwd);
  const prefixParts = gitPrefix.split("/").filter(Boolean);
  if (prefixParts.length === 0) {
    return cwdPath;
  }
  return path.resolve(cwdPath, ...prefixParts.map(() => ".."));
}

function unavailableFileDiff(reason, context = {}) {
  return {
    available: false,
    root: context.root ?? null,
    path: context.path ?? null,
    originalPath: context.originalPath ?? null,
    staged: Boolean(context.staged),
    status: null,
    language: "plaintext",
    oldLabel: null,
    newLabel: null,
    oldContent: "",
    newContent: "",
    unifiedDiff: "",
    error: reason,
    binary: false,
  };
}

async function runGit(cwd, args) {
  try {
    const result = await runGitExec(cwd, args);
    const stdout = typeof result?.stdout === "string" ? result.stdout : "";
    const stderr = typeof result?.stderr === "string" ? result.stderr : "";
    return {
      ok: result?.exitCode === 0 && !outputWasCapped(stdout),
      stdout,
      stderr,
    };
  } catch (error) {
    return {
      ok: false,
      stdout: "",
      stderr: errorMessage(error),
    };
  }
}

async function runGitBuffer(cwd, args) {
  try {
    const result = await runGitExec(cwd, args);
    const stdout = typeof result?.stdout === "string" ? result.stdout : "";
    return {
      ok: result?.exitCode === 0 && !outputWasCapped(stdout),
      stdout: Buffer.from(stdout, "utf8"),
    };
  } catch (error) {
    return {
      ok: false,
      stdout: Buffer.alloc(0),
      stderr: errorMessage(error),
      code: error?.code ?? null,
    };
  }
}

function requireGitSelection(options) {
  const selection = normalizeGitFileDiffSelection(options);
  return selection
    ? { ok: true, selection }
    : { ok: false, response: unavailableFileDiff("Invalid file path.") };
}

async function runGitExec(cwd, args) {
  const request = requireGitPanelTransport();
  return request("command/exec", {
    command: ["git", ...args],
    cwd: path.resolve(cwd),
    timeoutMs: GIT_TIMEOUT_MS,
    ...(GIT_OUTPUT_CAP_SUPPORTED ? { outputBytesCap: GIT_OUTPUT_CAP } : {}),
  });
}

// The buffered `command/exec` response has no truncation flag, so a captured
// payload beyond the preview limit is treated as a failure. This mirrors the
// previous `maxBuffer` behavior, where oversized git output rejected instead of
// silently returning a partial diff. On platforms without a custom cap the
// server's default cap equals our limit, so a full payload may already be
// truncated and is treated as a failure.
function outputWasCapped(stdout) {
  const capturedBytes = Buffer.byteLength(stdout, "utf8");
  // Without a custom cap the server default is exactly our limit, so a payload
  // at the limit may already be truncated; prefer a false positive over
  // silently rendering a partial diff.
  return GIT_OUTPUT_CAP_SUPPORTED
    ? capturedBytes > GIT_DIFF_TEXT_MAX_BYTES
    : capturedBytes >= GIT_DIFF_TEXT_MAX_BYTES;
}

async function readGitTextObject(root, spec) {
  const result = await runGitBuffer(root, ["show", spec]);
  if (!result.ok) {
    throw new Error("Failed to read Git object content.");
  }
  // `command/exec` returns decoded text, so byte-for-byte fidelity is only
  // guaranteed for UTF-8 content. Binary blobs that contain a NUL byte are
  // still detected as binary by `bufferToGitPreviewText`.
  return bufferToGitPreviewText(result.stdout);
}

async function readWorkingTreeText(root, gitPath) {
  const request = requireGitPanelTransport();
  const target = path.resolve(root, gitPath);
  if (!isGitPathWithinRoot(root, gitPath)) {
    throw new Error("Git path escapes the repository root.");
  }
  // `fs/getMetadata` carries no size, so oversized files are read once and then
  // rejected. The server caps a single read well above this preview limit.
  const metadata = await request("fs/getMetadata", { path: target });
  if (!metadata?.isFile) {
    throw new Error("Changed path is not a file.");
  }
  const { dataBase64 } = await request("fs/readFile", { path: target });
  const buffer = Buffer.from(dataBase64 ?? "", "base64");
  if (buffer.length > GIT_DIFF_TEXT_MAX_BYTES) {
    throw new Error("File is too large to preview as a diff.");
  }
  return bufferToGitPreviewText(buffer);
}

function bufferToGitPreviewText(buffer) {
  if (buffer.includes(0)) {
    const error = new Error(
      "Binary files cannot be previewed as side-by-side text.",
    );
    error.code = "ERR_GIT_DIFF_BINARY";
    throw error;
  }
  return buffer.toString("utf8");
}

// `relative.startsWith("..")` would also reject in-repo entries whose names
// start with dots (for example `..cache/x`), so compare whole path segments.
function isGitPathWithinRoot(root, gitPath) {
  const relative = path.relative(root, path.resolve(root, gitPath));
  return (
    relative !== ".." &&
    !relative.startsWith(`..${path.sep}`) &&
    !path.isAbsolute(relative)
  );
}

function isBinaryReadError(error) {
  return error?.code === "ERR_GIT_DIFF_BINARY";
}

async function readUnifiedDiff(root, change, mode) {
  const args =
    mode === "staged"
      ? [
          "diff",
          "--cached",
          "--no-ext-diff",
          "--find-renames",
          "--",
          change.path,
        ]
      : ["diff", "--no-ext-diff", "--find-renames", "--", change.path];
  if (change.originalPath) {
    args.push(change.originalPath);
  }
  const result = await runGit(root, args);
  return result.ok ? result.stdout : "";
}

async function readCommitUnifiedDiff(root, hash, file) {
  const result = await runGit(root, buildGitCommitFileDiffArgs(hash, file));
  return result.ok ? result.stdout : "";
}

module.exports = {
  ...gitPanelParsing,
  configureGitPanelTransport,
  isGitPathWithinRoot,
  readGitFileDiff,
  readGitCommitFileDiff,
  readGitCommitFiles,
  readGitSnapshot,
};
