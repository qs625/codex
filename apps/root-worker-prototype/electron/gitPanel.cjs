const { execFile } = require("node:child_process");
const fs = require("node:fs/promises");
const path = require("node:path");
const { promisify } = require("node:util");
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

const execFileAsync = promisify(execFile);
const GIT_TIMEOUT_MS = 5000;
const GIT_DIFF_TEXT_MAX_BYTES = 1024 * 1024;

async function readGitSnapshot(cwd, options = {}) {
  if (typeof cwd !== "string" || !cwd.trim()) {
    return unavailableSnapshot("No workspace is selected.");
  }

  const rootResult = await runGit(cwd, ["rev-parse", "--show-toplevel"]);
  if (!rootResult.ok) {
    return unavailableSnapshot("This workspace is not a Git repository.");
  }

  const { root, treeRoot } = await gitRootInfoForCwd(
    cwd,
    rootResult.stdout.trim(),
  );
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

  const rootResult = await runGit(cwd, ["rev-parse", "--show-toplevel"]);
  if (!rootResult.ok) {
    return unavailableCommitFiles("This workspace is not a Git repository.");
  }

  const result = await runGit(
    rootResult.stdout.trim(),
    buildGitCommitFilesArgs(hash),
  );
  if (!result.ok) {
    return unavailableCommitFiles("Failed to read commit files.");
  }

  return {
    available: true,
    files: parseGitCommitFiles(result.stdout),
    error: null,
  };
}

async function readGitStatusSnapshot(cwd) {
  if (typeof cwd !== "string" || !cwd.trim()) {
    return unavailableStatusSnapshot("No workspace is selected.");
  }

  const rootResult = await runGit(cwd, ["rev-parse", "--show-toplevel"]);
  if (!rootResult.ok) {
    return unavailableStatusSnapshot("This workspace is not a Git repository.");
  }

  const { root, treeRoot } = await gitRootInfoForCwd(
    cwd,
    rootResult.stdout.trim(),
  );
  const statusResult = await runGit(root, ["status", "--porcelain=v1", "-z"]);
  if (!statusResult.ok) {
    return unavailableStatusSnapshot(
      "Failed to read Git status.",
      root,
      treeRoot,
    );
  }

  return {
    available: true,
    root,
    treeRoot,
    changes: parseGitStatus(statusResult.stdout),
    error: null,
  };
}

async function readGitFileDiff(cwd, options = {}) {
  if (typeof cwd !== "string" || !cwd.trim()) {
    return unavailableFileDiff("No workspace is selected.");
  }

  const selection = normalizeGitFileDiffSelection(options);
  if (!selection) {
    return unavailableFileDiff("Invalid file path.");
  }

  const rootResult = await runGit(cwd, ["rev-parse", "--show-toplevel"]);
  if (!rootResult.ok) {
    return unavailableFileDiff("This workspace is not a Git repository.");
  }
  const root = rootResult.stdout.trim();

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
  const selection = normalizeGitFileDiffSelection(options);
  if (!selection) {
    return unavailableFileDiff("Invalid file path.");
  }

  const rootResult = await runGit(cwd, ["rev-parse", "--show-toplevel"]);
  if (!rootResult.ok) {
    return unavailableFileDiff("This workspace is not a Git repository.");
  }
  const root = rootResult.stdout.trim();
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

function unavailableStatusSnapshot(reason, root = null, treeRoot = null) {
  return {
    available: false,
    root,
    treeRoot,
    changes: [],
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
    const { stdout } = await execFileAsync("git", args, {
      cwd,
      encoding: "utf8",
      maxBuffer: 1024 * 1024,
      timeout: GIT_TIMEOUT_MS,
    });
    return { ok: true, stdout };
  } catch (error) {
    return {
      ok: false,
      stdout: typeof error?.stdout === "string" ? error.stdout : "",
      stderr: typeof error?.stderr === "string" ? error.stderr : "",
    };
  }
}

async function runGitBuffer(cwd, args) {
  try {
    const { stdout } = await execFileAsync("git", args, {
      cwd,
      encoding: "buffer",
      maxBuffer: GIT_DIFF_TEXT_MAX_BYTES,
      timeout: GIT_TIMEOUT_MS,
    });
    return { ok: true, stdout };
  } catch (error) {
    return {
      ok: false,
      stdout: Buffer.isBuffer(error?.stdout) ? error.stdout : Buffer.alloc(0),
      stderr: Buffer.isBuffer(error?.stderr)
        ? error.stderr.toString("utf8")
        : typeof error?.stderr === "string"
          ? error.stderr
          : "",
      code: error?.code ?? null,
    };
  }
}

async function readGitTextObject(root, spec) {
  const result = await runGitBuffer(root, ["show", spec]);
  if (!result.ok) {
    throw new Error("Failed to read Git object content.");
  }
  return bufferToGitPreviewText(result.stdout);
}

async function readWorkingTreeText(root, gitPath) {
  const target = path.resolve(root, gitPath);
  const relative = path.relative(root, target);
  if (relative.startsWith("..") || path.isAbsolute(relative)) {
    throw new Error("Git path escapes the repository root.");
  }
  const stat = await fs.stat(target);
  if (!stat.isFile()) {
    throw new Error("Changed path is not a file.");
  }
  if (stat.size > GIT_DIFF_TEXT_MAX_BYTES) {
    throw new Error("File is too large to preview as a diff.");
  }
  return bufferToGitPreviewText(await fs.readFile(target));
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
  GIT_DIFF_TEXT_MAX_BYTES,
  readGitFileDiff,
  readGitCommitFileDiff,
  readGitCommitFiles,
  readGitStatusSnapshot,
  readGitSnapshot,
};
