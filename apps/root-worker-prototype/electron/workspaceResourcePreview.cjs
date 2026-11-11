const fs = require("node:fs/promises");
const { constants } = require("node:fs");
const path = require("node:path");

const MAX_RESOURCE_BYTES = 256 * 1024;
const unavailable = () => new Error("Resource preview is unavailable. Retry the source read.");
const contextKeys = ["threadId", "cwd", "cwdIdentity", "filesystem", "unavailableReason"];
function sameContext(left, right) {
  return left && right && contextKeys.every((key) => left[key] === right[key]);
}

// Uses the existing configuration owner for eligibility. No renderer path is
// read until it is rediscovered in this exact section and context.
async function previewWorkspaceResource(payload, { discover, read }) {
  try {
    if (!payload || !["instructions", "skills"].includes(payload.section)
      || !["user", "thread"].includes(payload.request?.scope)
      || payload.request.threadId !== payload.context?.threadId
      || typeof payload.path !== "string" || !path.isAbsolute(payload.path)) throw unavailable();
    const eligible = (snapshot) => sameContext(snapshot.context, payload.context)
      && (payload.request.scope === "user" || (!snapshot.context.unavailableReason && snapshot.context.filesystem))
      && !snapshot[payload.section]?.unavailableReason
      && snapshot[payload.section]?.sources?.some((source) => source.path === payload.path);
    const before = await discover(payload.request);
    if (!eligible(before)) throw unavailable();
    const content = await read(payload.path, MAX_RESOURCE_BYTES);
    const after = await discover(payload.request);
    if (!eligible(after)) throw unavailable();
    return { path: payload.path, content };
  } catch {
    throw unavailable();
  }
}

// Text-only branch of the existing local preview owner. Read from one opened
// regular file, bound bytes during the read, and reject symlink/path changes.
async function readBoundedResourceText(filePath, limit = MAX_RESOURCE_BYTES) {
  if (!Number.isInteger(limit) || limit < 1 || limit > MAX_RESOURCE_BYTES) throw unavailable();
  if (!path.isAbsolute(filePath) || typeof constants.O_NOFOLLOW !== "number"
    || typeof constants.O_NONBLOCK !== "number") throw unavailable();
  const absolute = path.resolve(filePath);
  if (await fs.realpath(absolute) !== absolute) throw unavailable();
  const file = await fs.open(absolute, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
  try {
    const before = await file.stat({ bigint: true });
    if (!before.isFile() || before.size > BigInt(limit)) throw unavailable();
    const bytes = Buffer.alloc(limit + 1);
    let length = 0;
    while (length < bytes.length) {
      const result = await file.read(bytes, length, bytes.length - length, null);
      if (!result.bytesRead) break;
      length += result.bytesRead;
    }
    if (length > limit || bytes.subarray(0, length).includes(0)) throw unavailable();
    const after = await file.stat({ bigint: true });
    const current = await fs.lstat(absolute, { bigint: true });
    if (await fs.realpath(absolute) !== absolute || !current.isFile()
      || [after, current].some((stat) => stat.dev !== before.dev || stat.ino !== before.ino
        || stat.size !== before.size || stat.mtimeNs !== before.mtimeNs || stat.ctimeNs !== before.ctimeNs)) throw unavailable();
    return new TextDecoder("utf-8", { fatal: true }).decode(bytes.subarray(0, length));
  } finally {
    await file.close();
  }
}

module.exports = { previewWorkspaceResource, readBoundedResourceText, MAX_RESOURCE_BYTES };
