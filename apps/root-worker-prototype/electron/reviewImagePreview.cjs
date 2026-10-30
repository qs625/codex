"use strict";

const fs = require("node:fs/promises");
const path = require("node:path");
const { constants } = require("node:fs");
const { randomUUID } = require("node:crypto");

const REVIEW_IMAGE_VERSION = 1;
const REVIEW_IMAGE_MARKER = "data-morpheus-review-image";
const REVIEW_IMAGE_GUEST_COMMAND_CHANNEL =
  "codex:browser-page:review-image-command";
const REVIEW_IMAGE_GUEST_EVENT_CHANNEL =
  "codex:browser-page:review-image-event";
const REVIEW_IMAGE_HOST_EVENT_CHANNEL = "codex:browser:review-image";
const SUPPORTED_IMAGES = new Map([
  [".png", { mimeType: "image/png", matches: isPng }],
  [".jpg", { mimeType: "image/jpeg", matches: isJpeg }],
  [".jpeg", { mimeType: "image/jpeg", matches: isJpeg }],
  [".gif", { mimeType: "image/gif", matches: isGif }],
  [".webp", { mimeType: "image/webp", matches: isWebp }],
]);
const URL_SCHEME = /^[A-Za-z][A-Za-z0-9+.-]*:/;
const MAX_REF_LENGTH = 1_024;
const MAX_DISPLAY_TEXT_LENGTH = 1_200;
const MAX_IMAGE_BYTES = 32 * 1024 * 1024;
const MAX_HANDLES_PER_DOCUMENT = 8;

class ReviewImageError extends Error {
  constructor(code, message = "Review image request was rejected") {
    super(message);
    this.name = "ReviewImageError";
    this.code = code;
  }
}

async function resolveTrustedReviewImage({
  document,
  relativeRef,
  fileSystem = fs,
  afterOpen,
  afterStat,
}) {
  if (!document?.canonicalTarget || !document?.canonicalRoot) {
    throw new ReviewImageError("untrusted-document");
  }
  const ref = normalizeRelativeRef(relativeRef);
  const documentDirectory = path.dirname(document.canonicalTarget);
  const declaredAssetsRoot = path.join(documentDirectory, "assets");
  await assertNoSymlink(declaredAssetsRoot, fileSystem);
  const assetsRoot = await canonicalDirectory(
    declaredAssetsRoot,
    "missing-assets-root",
    fileSystem,
  );
  const candidate = path.resolve(documentDirectory, ref);
  if (!pathIsWithin(declaredAssetsRoot, candidate)) {
    throw new ReviewImageError("outside-assets-root");
  }
  let file;
  try {
    file = await fileSystem.open(
      candidate,
      constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0),
    );
  } catch {
    throw new ReviewImageError("missing");
  }
  try {
    await afterOpen?.({ candidate, file });
    const openedStat = await file.stat();
    if (!openedStat.isFile()) {
      throw new ReviewImageError("not-regular-file");
    }
    if (openedStat.size > MAX_IMAGE_BYTES) {
      throw new ReviewImageError("image-too-large");
    }
    await afterStat?.({ candidate, file, openedStat });
    let canonicalTarget;
    try {
      canonicalTarget = await fileSystem.realpath(candidate);
    } catch {
      throw new ReviewImageError("missing");
    }
    if (!pathIsWithin(assetsRoot, canonicalTarget)) {
      throw new ReviewImageError("outside-assets-root");
    }
    await assertPathChainHasNoSymlinks(
      declaredAssetsRoot,
      candidate,
      fileSystem,
    );
    const currentStat = await fileSystem.stat(candidate);
    if (
      currentStat.dev !== openedStat.dev ||
      currentStat.ino !== openedStat.ino ||
      !currentStat.isFile()
    ) {
      throw new ReviewImageError("file-changed");
    }
    const imageType = SUPPORTED_IMAGES.get(
      path.extname(canonicalTarget).toLowerCase(),
    );
    if (!imageType) {
      throw new ReviewImageError("unsupported-extension");
    }
    const bytes = await readBoundedFile(file, MAX_IMAGE_BYTES);
    const finalStat = await file.stat();
    if (
      bytes.length > MAX_IMAGE_BYTES ||
      finalStat.dev !== openedStat.dev ||
      finalStat.ino !== openedStat.ino ||
      finalStat.size !== bytes.length ||
      finalStat.size !== openedStat.size ||
      finalStat.mtimeMs !== openedStat.mtimeMs
    ) {
      throw new ReviewImageError("file-changed");
    }
    if (!imageType.matches(bytes)) {
      throw new ReviewImageError("mime-magic-mismatch");
    }
    return {
      bytes,
      mimeType: imageType.mimeType,
    };
  } finally {
    await file.close();
  }
}

function normalizeRelativeRef(value) {
  if (typeof value !== "string" || !value.trim()) {
    throw new ReviewImageError("invalid-ref");
  }
  const ref = value.trim();
  if (
    ref.length > MAX_REF_LENGTH ||
    path.isAbsolute(ref) ||
    URL_SCHEME.test(ref) ||
    ref.startsWith("\\\\")
  ) {
    throw new ReviewImageError("invalid-ref");
  }
  return ref;
}

function normalizeReviewImageRequest(payload) {
  if (
    !payload ||
    payload.version !== REVIEW_IMAGE_VERSION ||
    payload.type !== "open" ||
    !Number.isSafeInteger(payload.generation) ||
    payload.generation <= 0
  ) {
    return null;
  }
  const requestId = bounded(payload.requestId, 128);
  if (!requestId) {
    return null;
  }
  const request = {
    version: REVIEW_IMAGE_VERSION,
    type: "open",
    generation: payload.generation,
    requestId,
    relativeRef: null,
    alt: bounded(payload.alt, MAX_DISPLAY_TEXT_LENGTH),
    caption: optionalBounded(payload.caption, MAX_DISPLAY_TEXT_LENGTH),
    source: optionalBounded(payload.source, MAX_DISPLAY_TEXT_LENGTH),
    errorCode: null,
  };
  try {
    request.relativeRef = normalizeRelativeRef(payload.relativeRef);
  } catch (error) {
    request.errorCode =
      error instanceof ReviewImageError ? error.code : "invalid-ref";
  }
  return request;
}

function createReviewImageAssetRegistry({ createToken = randomUUID } = {}) {
  const assets = new Map();

  function issue(asset) {
    const matching = Array.from(assets.values()).filter(
      (current) =>
        current.documentToken === asset.documentToken &&
        current.generation === asset.generation &&
        current.webContentsId === asset.webContentsId,
    );
    if (matching.length >= MAX_HANDLES_PER_DOCUMENT) {
      throw new ReviewImageError("handle-limit");
    }
    const handle = createToken();
    assets.set(handle, { ...asset, issuedAt: Date.now() });
    return handle;
  }

  function read(handle, binding) {
    const asset = assets.get(handle);
    if (
      !asset ||
      asset.documentToken !== binding.documentToken ||
      asset.generation !== binding.generation ||
      asset.webContentsId !== binding.webContentsId
    ) {
      throw new ReviewImageError("stale-handle");
    }
    return {
      bytes: asset.bytes,
      mimeType: asset.mimeType,
    };
  }

  function revokeForDocument(binding) {
    for (const [handle, asset] of assets) {
      if (
        asset.webContentsId === binding.webContentsId &&
        (binding.generation == null ||
          asset.generation === binding.generation)
      ) {
        assets.delete(handle);
      }
    }
  }

  function revoke(handle, binding) {
    const asset = assets.get(handle);
    if (
      !asset ||
      (binding &&
        (asset.documentToken !== binding.documentToken ||
          asset.generation !== binding.generation ||
          asset.webContentsId !== binding.webContentsId))
    ) {
      return false;
    }
    return assets.delete(handle);
  }

  return { issue, read, revoke, revokeForDocument };
}

async function canonicalDirectory(target, errorCode, fileSystem) {
  let canonical;
  try {
    canonical = await fileSystem.realpath(target);
  } catch {
    throw new ReviewImageError(errorCode);
  }
  const stat = await fileSystem.stat(canonical);
  if (!stat.isDirectory()) {
    throw new ReviewImageError(errorCode);
  }
  return canonical;
}

async function assertNoSymlink(target, fileSystem) {
  let stat;
  try {
    stat = await fileSystem.lstat(target);
  } catch {
    throw new ReviewImageError("missing-assets-root");
  }
  if (stat.isSymbolicLink()) {
    throw new ReviewImageError("symlink");
  }
}

async function assertPathChainHasNoSymlinks(root, target, fileSystem) {
  const relative = path.relative(root, target);
  if (
    relative === ".." ||
    relative.startsWith(`..${path.sep}`) ||
    path.isAbsolute(relative)
  ) {
    throw new ReviewImageError("outside-assets-root");
  }
  let current = root;
  await assertNoSymlink(current, fileSystem);
  for (const segment of relative.split(path.sep).filter(Boolean)) {
    current = path.join(current, segment);
    const stat = await fileSystem.lstat(current);
    if (stat.isSymbolicLink()) {
      throw new ReviewImageError("symlink");
    }
  }
}

async function readBoundedFile(file, maxBytes) {
  const chunks = [];
  let total = 0;
  while (total <= maxBytes) {
    const remaining = maxBytes + 1 - total;
    const chunk = Buffer.allocUnsafe(Math.min(1024 * 1024, remaining));
    const { bytesRead } = await file.read(chunk, 0, chunk.length, null);
    if (bytesRead === 0) {
      return Buffer.concat(chunks, total);
    }
    chunks.push(
      bytesRead === chunk.length ? chunk : chunk.subarray(0, bytesRead),
    );
    total += bytesRead;
  }
  throw new ReviewImageError("image-too-large");
}

function pathIsWithin(root, target) {
  const relative = path.relative(root, target);
  return (
    relative === "" ||
    (relative !== ".." &&
      !relative.startsWith(`..${path.sep}`) &&
      !path.isAbsolute(relative))
  );
}

function bounded(value, limit) {
  return typeof value === "string" ? value.slice(0, limit) : "";
}

function optionalBounded(value, limit) {
  const result = bounded(value, limit);
  return result || null;
}

function isPng(bytes) {
  return (
    bytes.length >= 8 &&
    bytes.subarray(0, 8).equals(
      Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    )
  );
}

function isJpeg(bytes) {
  return bytes.length >= 3 && bytes[0] === 0xff && bytes[1] === 0xd8 && bytes[2] === 0xff;
}

function isGif(bytes) {
  return (
    bytes.length >= 6 &&
    (bytes.subarray(0, 6).toString("ascii") === "GIF87a" ||
      bytes.subarray(0, 6).toString("ascii") === "GIF89a")
  );
}

function isWebp(bytes) {
  return (
    bytes.length >= 12 &&
    bytes.subarray(0, 4).toString("ascii") === "RIFF" &&
    bytes.subarray(8, 12).toString("ascii") === "WEBP"
  );
}

module.exports = {
  createReviewImageAssetRegistry,
  normalizeReviewImageRequest,
  resolveTrustedReviewImage,
  ReviewImageError,
  REVIEW_IMAGE_GUEST_COMMAND_CHANNEL,
  REVIEW_IMAGE_GUEST_EVENT_CHANNEL,
  REVIEW_IMAGE_HOST_EVENT_CHANNEL,
  REVIEW_IMAGE_MARKER,
  REVIEW_IMAGE_VERSION,
};
