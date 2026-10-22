const GIT_GRAPH_MAX_COUNT = 120;
const GIT_REF_MAX_COUNT = 200;
const GRAPH_RECORD_SEPARATOR = "\x1f";

function buildGitLogArgs(ref = null) {
  const args = [
    "log",
    "--graph",
    "--date-order",
    "--decorate=short",
    "--pretty=format:%x1f%H%x1f%h%x1f%P%x1f%D%x1f%s%x1f%an%x1f%cr",
    "--abbrev-commit",
    `--max-count=${GIT_GRAPH_MAX_COUNT}`,
  ];
  if (ref) {
    args.push(ref);
  }
  return args;
}

function buildGitRefsArgs() {
  return [
    "for-each-ref",
    "--sort=refname",
    `--count=${GIT_REF_MAX_COUNT}`,
    "--format=%(refname:short)%00%(refname)%00%(HEAD)",
    "refs/heads",
    "refs/remotes",
    "refs/tags",
  ];
}

function buildGitCommitFilesArgs(hash) {
  return [
    "show",
    "--name-status",
    "--format=",
    "--find-renames",
    "--find-copies",
    "-z",
    hash,
  ];
}

function buildGitCommitFileDiffArgs(hash, file) {
  const args = [
    "show",
    "--format=",
    "--no-ext-diff",
    "--find-renames",
    "--find-copies",
    hash,
    "--",
    file.path,
  ];
  if (file.originalPath) {
    args.push(file.originalPath);
  }
  return args;
}

function isValidCommitHash(value) {
  return typeof value === "string" && /^[0-9a-fA-F]{7,64}$/.test(value);
}

function normalizeSelectedGitRef(value) {
  if (typeof value !== "string" || !value.trim()) {
    return null;
  }
  const ref = value.trim();
  if (
    ref.length > 200 ||
    ref.startsWith("-") ||
    ref.includes("..") ||
    ref.includes("//") ||
    /[\s~^:?*[\\\x00-\x1f\x7f]/.test(ref)
  ) {
    return null;
  }
  return ref;
}

function normalizeGitFileDiffSelection(options = {}) {
  const path = normalizeGitPath(options?.path);
  if (!path) {
    return null;
  }
  return {
    path,
    originalPath: normalizeGitPath(options?.originalPath),
    mode: options?.staged ? "staged" : "unstaged",
  };
}

function normalizeGitPath(value) {
  if (value === null || value === undefined) {
    return null;
  }
  if (typeof value !== "string") {
    return null;
  }
  const gitPath = value.trim();
  if (
    !gitPath ||
    gitPath.length > 4096 ||
    gitPath.startsWith("/") ||
    gitPath.startsWith("\\") ||
    /^[A-Za-z]:[\\/]/.test(gitPath) ||
    gitPath.split(/[\\/]/).some((part) => part === "..") ||
    /[\x00-\x1f\x7f]/.test(gitPath)
  ) {
    return null;
  }
  return gitPath;
}

function languageFromPath(filePath) {
  const extension = filePath.split(".").pop()?.toLowerCase() ?? "";
  switch (extension) {
    case "cjs":
    case "js":
    case "mjs":
      return "javascript";
    case "css":
      return "css";
    case "go":
      return "go";
    case "html":
      return "html";
    case "json":
      return "json";
    case "md":
    case "mdx":
      return "markdown";
    case "py":
      return "python";
    case "rs":
      return "rust";
    case "sh":
      return "shell";
    case "tsx":
    case "ts":
      return "typescript";
    case "xml":
      return "xml";
    case "yaml":
    case "yml":
      return "yaml";
    default:
      return "plaintext";
  }
}

function parseGitGraph(stdout) {
  return stdout
    .split(/\r?\n/)
    .map((line) => parseGitGraphLine(line))
    .filter(Boolean);
}

function parseGitGraphLine(line) {
  const recordIndex = line.indexOf(GRAPH_RECORD_SEPARATOR);
  if (recordIndex < 0) {
    return parseGitGraphConnectorLine(line);
  }

  const graph = line.slice(0, recordIndex);
  const fields = line.slice(recordIndex + 1).split(GRAPH_RECORD_SEPARATOR);
  if (fields.length < 6 || !fields[0]) {
    return null;
  }

  return {
    type: "commit",
    graph,
    hash: fields[0],
    shortHash: fields[1],
    parents: fields[2] ? fields[2].split(" ").filter(Boolean) : [],
    refs: fields[3] ? fields[3].split(", ").filter(Boolean) : [],
    subject: fields[4],
    author: fields[5],
    relativeTime: fields[6] ?? "",
  };
}

function parseGitGraphConnectorLine(line) {
  if (!/[|/\\_\-]/.test(line)) {
    return null;
  }
  return {
    type: "connector",
    graph: line,
  };
}

function parseGitStatus(stdout) {
  const entries = stdout.split("\0").filter(Boolean);
  const changes = [];

  for (let index = 0; index < entries.length; index += 1) {
    const entry = entries[index];
    if (entry.length < 4) {
      continue;
    }

    const stagedCode = entry[0];
    const unstagedCode = entry[1];
    const path = entry.slice(3);
    const renamed =
      stagedCode === "R" ||
      stagedCode === "C" ||
      unstagedCode === "R" ||
      unstagedCode === "C";
    const originalPath = renamed ? (entries[index + 1] ?? null) : null;
    if (renamed) {
      index += 1;
    }

    changes.push({
      path,
      originalPath,
      stagedStatus: stagedCode === " " ? null : stagedCode,
      unstagedStatus: unstagedCode === " " ? null : unstagedCode,
      staged: stagedCode !== " " && stagedCode !== "?",
      unstaged: unstagedCode !== " " || stagedCode === "?",
    });
  }

  return changes;
}

function parseGitRefs(stdout) {
  const refs = [];
  const seen = new Set();

  for (const line of stdout.split(/\r?\n/)) {
    if (!line) {
      continue;
    }
    const [name, fullName, headMarker] = line.split("\0");
    if (!name || seen.has(name) || name.endsWith("/HEAD")) {
      continue;
    }
    seen.add(name);
    refs.push({
      name,
      fullName: fullName || name,
      head: headMarker === "*",
    });
  }

  return refs.sort((left, right) => {
    if (left.head !== right.head) {
      return left.head ? -1 : 1;
    }
    return left.name.localeCompare(right.name);
  });
}

function parseGitCommitFiles(stdout) {
  const entries = stdout.split("\0").filter(Boolean);
  const files = [];

  for (let index = 0; index < entries.length; index += 1) {
    const status = entries[index];
    if (!status) {
      continue;
    }

    if (status.startsWith("R") || status.startsWith("C")) {
      const originalPath = entries[index + 1] ?? null;
      const path = entries[index + 2] ?? "";
      if (path) {
        files.push({
          path,
          originalPath,
          status: status[0],
          score: status.length > 1 ? status.slice(1) : null,
        });
      }
      index += 2;
      continue;
    }

    const path = entries[index + 1] ?? "";
    if (path) {
      files.push({
        path,
        originalPath: null,
        status: status[0],
        score: status.length > 1 ? status.slice(1) : null,
      });
    }
    index += 1;
  }

  return files;
}

module.exports = {
  GIT_GRAPH_MAX_COUNT,
  GIT_REF_MAX_COUNT,
  buildGitCommitFileDiffArgs,
  buildGitCommitFilesArgs,
  buildGitLogArgs,
  buildGitRefsArgs,
  isValidCommitHash,
  languageFromPath,
  normalizeGitFileDiffSelection,
  normalizeGitPath,
  normalizeSelectedGitRef,
  parseGitCommitFiles,
  parseGitGraph,
  parseGitRefs,
  parseGitStatus,
};
