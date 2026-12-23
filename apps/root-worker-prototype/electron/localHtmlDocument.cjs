const fs = require("node:fs/promises");
const path = require("node:path");
const { constants } = require("node:fs");
const { randomUUID } = require("node:crypto");
const { pathToFileURL } = require("node:url");

const HTML_EXTENSIONS = new Set([".html", ".htm"]);

// A target outside the active project root cannot be served through the
// sandboxed local-document protocol. Callers may fall back to a plain text
// preview, which never registers a protocol handle for the file.
const LOCAL_DOCUMENT_OUTSIDE_ROOT_MESSAGE =
  "Local document target is outside the active project root";

function isOutsideProjectRootError(error) {
  return (
    error instanceof Error &&
    error.message === LOCAL_DOCUMENT_OUTSIDE_ROOT_MESSAGE
  );
}

function pathIsWithinRoot(rootPath, targetPath) {
  const relative = path.relative(rootPath, targetPath);
  return relative === "" || (
    relative !== ".." &&
    !relative.startsWith(`..${path.sep}`) &&
    !path.isAbsolute(relative)
  );
}

function persistedThreadParentId(thread) {
  const source =
    thread?.source && typeof thread.source === "object"
      ? thread.source
      : null;
  const subAgent = source?.subAgent ?? source?.subagent ?? null;
  const spawn =
    subAgent && typeof subAgent === "object"
      ? subAgent.thread_spawn ?? subAgent.threadSpawn ?? null
      : null;
  const spawnParent =
    spawn && typeof spawn === "object"
      ? spawn.parent_thread_id ?? spawn.parentThreadId ?? null
      : null;
  return typeof spawnParent === "string" && spawnParent
    ? spawnParent
    : typeof thread?.forkedFromId === "string" && thread.forkedFromId
      ? thread.forkedFromId
      : null;
}

function persistedProjectRoot(threads, threadId) {
  const byId = new Map(threads.map((thread) => [thread.id, thread]));
  const thread = byId.get(threadId);
  if (!thread?.cwd) {
    throw new Error("Local document thread context is unavailable");
  }
  let root = thread;
  const visited = new Set();
  while (!visited.has(root.id)) {
    visited.add(root.id);
    const parentId = persistedThreadParentId(root);
    if (!parentId) {
      break;
    }
    const parent = byId.get(parentId);
    if (!parent) {
      throw new Error("Local document project root is unavailable");
    }
    root = parent;
  }
  if (!root.cwd || persistedThreadParentId(root)) {
    throw new Error("Local document project root is unavailable");
  }
  return { threadCwd: thread.cwd, projectRoot: root.cwd };
}

async function canonicalReadableFile(filePath) {
  const canonicalPath = await fs.realpath(filePath);
  const stat = await fs.stat(canonicalPath);
  if (!stat.isFile()) {
    throw new Error("Local document target must be a regular file");
  }
  await fs.access(canonicalPath, constants.R_OK);
  return canonicalPath;
}

async function resolveLocalHtmlDocument({
  targetPath,
  threadCwd,
  projectRoot,
}) {
  if (!threadCwd || !projectRoot) {
    throw new Error("Local document project root is unavailable");
  }
  const canonicalRoot = await fs.realpath(projectRoot);
  const rootStat = await fs.stat(canonicalRoot);
  if (!rootStat.isDirectory()) {
    throw new Error("Local document project root is invalid");
  }
  const resolvedTarget = path.isAbsolute(targetPath)
    ? targetPath
    : path.resolve(threadCwd, targetPath);
  const canonicalTarget = await canonicalReadableFile(resolvedTarget);
  if (!pathIsWithinRoot(canonicalRoot, canonicalTarget)) {
    throw new Error(LOCAL_DOCUMENT_OUTSIDE_ROOT_MESSAGE);
  }
  if (!HTML_EXTENSIONS.has(path.extname(canonicalTarget).toLowerCase())) {
    return null;
  }
  return {
    canonicalRoot,
    canonicalTarget,
    kind: localHtmlDocumentKind(canonicalRoot, canonicalTarget),
  };
}

function localHtmlDocumentKind(canonicalRoot, canonicalTarget) {
  const segments = path
    .relative(canonicalRoot, canonicalTarget)
    .split(path.sep);
  return (
    segments.length === 4 &&
    segments[0] === ".morpheus" &&
    segments[1] === "design" &&
    Boolean(segments[2]) &&
    segments[3] === "review.html"
  )
    ? "trusted-local-review"
    : "local-html";
}

function sameLocalHtmlDocumentTarget(currentUrl, entryUrl) {
  try {
    const current = new URL(currentUrl);
    const entry = new URL(entryUrl);
    return (
      current.protocol === entry.protocol &&
      current.hostname === entry.hostname &&
      current.pathname === entry.pathname
    );
  } catch {
    return false;
  }
}

function createLocalHtmlDocumentRegistry({
  protocolName,
  createToken = randomUUID,
  maxEntries = 128,
} = {}) {
  const documents = new Map();
  const tokenByCanonicalTarget = new Map();

  function touch(token) {
    const document = documents.get(token);
    if (document === undefined) {
      return;
    }
    // Re-insert so the most recently used document is last in insertion order.
    documents.delete(token);
    documents.set(token, document);
  }

  function forget(token) {
    const document = documents.get(token);
    if (document === undefined) {
      return;
    }
    documents.delete(token);
    if (tokenByCanonicalTarget.get(document.canonicalTarget) === token) {
      tokenByCanonicalTarget.delete(document.canonicalTarget);
    }
  }

  function evictOverflow() {
    while (documents.size > maxEntries) {
      // Insertion order is LRU order (touched entries are re-inserted).
      forget(documents.keys().next().value);
    }
  }

  function register(document, { temporary = false } = {}) {
    const existingToken = temporary ? null : tokenByCanonicalTarget.get(
      document.canonicalTarget,
    );
    const token = existingToken ?? createToken();
    documents.delete(token);
    documents.set(token, document);
    if (!temporary) tokenByCanonicalTarget.set(document.canonicalTarget, token);
    evictOverflow();
    const entrySegments = path
      .relative(document.canonicalRoot, document.canonicalTarget)
      .split(path.sep)
      .map(encodeURIComponent)
      .join("/");
    return {
      handle: token,
      url: `${protocolName}://document/${encodeURIComponent(token)}/${entrySegments}`,
      ...(temporary ? { release: () => forget(token) } : {}),
    };
  }

  async function targetForUrl(url) {
    let parsed;
    try {
      parsed = new URL(url);
    } catch {
      return null;
    }
    if (
      parsed.protocol !== `${protocolName}:` ||
      parsed.hostname !== "document"
    ) {
      return null;
    }
    const segments = parsed.pathname.split("/").filter(Boolean);
    const token = decodeURIComponent(segments.shift() ?? "");
    const document = documents.get(token);
    if (!document || segments.length === 0) {
      return null;
    }
    touch(token);
    const relativePath = segments.map(decodeURIComponent).join(path.sep);
    const candidate = path.resolve(document.canonicalRoot, relativePath);
    const canonicalTarget = await canonicalReadableFile(candidate);
    if (documents.get(token) !== document || !pathIsWithinRoot(document.canonicalRoot, canonicalTarget)) {
      return null;
    }
    return {
      path: canonicalTarget,
      url: pathToFileURL(canonicalTarget).href,
      token,
    };
  }

  function tokenForUrl(url) {
    try {
      const parsed = new URL(url);
      if (
        parsed.protocol !== `${protocolName}:` ||
        parsed.hostname !== "document"
      ) {
        return null;
      }
      const token = decodeURIComponent(
        parsed.pathname.split("/").filter(Boolean)[0] ?? "",
      );
      if (!documents.has(token)) {
        return null;
      }
      touch(token);
      return token;
    } catch {
      return null;
    }
  }

  function documentForToken(token) {
    const document = documents.get(token);
    if (document === undefined) {
      return null;
    }
    touch(token);
    return document;
  }

  return { documentForToken, register, targetForUrl, tokenForUrl };
}

module.exports = {
  createLocalHtmlDocumentRegistry,
  isOutsideProjectRootError,
  localHtmlDocumentKind,
  persistedProjectRoot,
  resolveLocalHtmlDocument,
  sameLocalHtmlDocumentTarget,
};
