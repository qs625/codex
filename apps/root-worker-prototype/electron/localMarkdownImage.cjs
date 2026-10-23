const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");
const { fileURLToPath } = require("node:url");

const MAX_MARKDOWN_IMAGE_BYTES = 20 * 1024 * 1024;

const MARKDOWN_IMAGE_MIME_BY_EXTENSION = new Map([
  [".png", "image/png"],
  [".jpg", "image/jpeg"],
  [".jpeg", "image/jpeg"],
  [".webp", "image/webp"],
  [".gif", "image/gif"],
]);

function markdownImageMimeForExtension(extension) {
  return MARKDOWN_IMAGE_MIME_BY_EXTENSION.get(extension.toLowerCase()) ?? null;
}

function resolveMarkdownImagePath(target, cwd) {
  if (typeof target !== "string" || !target.trim()) {
    throw markdownImageError("invalidTarget", "Image path is empty.");
  }
  if (
    typeof cwd !== "string" ||
    (!path.isAbsolute(cwd) && !isWindowsAbsolutePath(cwd))
  ) {
    throw markdownImageError(
      "invalidBasePath",
      "A valid thread workspace is required for local images.",
    );
  }

  const trimmed = target.trim();
  let decoded;
  try {
    decoded = decodeURIComponent(trimmed);
  } catch {
    throw markdownImageError(
      "invalidTarget",
      "Image path contains invalid URL encoding.",
    );
  }
  if (/^file:/i.test(decoded)) {
    try {
      return fileURLToPath(decoded);
    } catch {
      throw markdownImageError("invalidTarget", "Image file URL is invalid.");
    }
  }
  if (isWindowsAbsolutePath(decoded)) {
    return path.win32.normalize(decoded);
  }
  if (/^[A-Za-z][A-Za-z\d+.-]*:/.test(decoded)) {
    throw markdownImageError(
      "unsupportedTarget",
      "Only local paths and HTTP(S) image URLs are supported.",
    );
  }

  if (decoded.startsWith("~/")) {
    return path.resolve(os.homedir(), decoded.slice(2));
  }
  if (path.isAbsolute(decoded)) {
    return path.normalize(decoded);
  }
  return isWindowsAbsolutePath(cwd)
    ? path.win32.resolve(cwd, decoded)
    : path.resolve(cwd, decoded);
}

function isWindowsAbsolutePath(value) {
  return /^[A-Za-z]:[\\/]/.test(value) || /^\\\\[^\\]+\\[^\\]+/.test(value);
}

async function readMarkdownImage(payload, io = fs) {
  let filePath;
  try {
    filePath = resolveMarkdownImagePath(payload?.target, payload?.cwd);
  } catch (error) {
    return markdownImageFailure(error);
  }

  const mimeType = markdownImageMimeForExtension(path.extname(filePath));
  if (!mimeType) {
    return {
      ok: false,
      error: {
        code: "unsupportedType",
        message: "Only PNG, JPEG, WebP, and GIF images can be displayed.",
      },
    };
  }

  try {
    const stat = await io.stat(filePath);
    if (!stat.isFile()) {
      return {
        ok: false,
        error: {
          code: "notFile",
          message: "The image target is not a file.",
        },
      };
    }
    if (stat.size > MAX_MARKDOWN_IMAGE_BYTES) {
      return {
        ok: false,
        error: {
          code: "tooLarge",
          message: "The image is larger than the 20 MB display limit.",
        },
      };
    }

    const data = await io.readFile(filePath);
    if (data.length > MAX_MARKDOWN_IMAGE_BYTES) {
      return {
        ok: false,
        error: {
          code: "tooLarge",
          message: "The image is larger than the 20 MB display limit.",
        },
      };
    }
    if (!imageBytesMatchMime(data, mimeType)) {
      return {
        ok: false,
        error: {
          code: "contentMismatch",
          message: "The file content does not match its image type.",
        },
      };
    }
    return {
      ok: true,
      image: {
        path: filePath,
        name: path.basename(filePath),
        mimeType,
        byteSize: data.length,
        bytes: Uint8Array.from(data).buffer,
      },
    };
  } catch (error) {
    if (error?.code === "ENOENT") {
      return {
        ok: false,
        error: { code: "notFound", message: "The image file was not found." },
      };
    }
    return {
      ok: false,
      error: { code: "readFailed", message: "The image could not be read." },
    };
  }
}

function imageBytesMatchMime(data, mimeType) {
  switch (mimeType) {
    case "image/png":
      return (
        data.length >= 8 &&
        data.subarray(0, 8).equals(Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]))
      );
    case "image/jpeg":
      return data.length >= 3 && data[0] === 0xff && data[1] === 0xd8 && data[2] === 0xff;
    case "image/gif":
      return (
        data.length >= 6 &&
        (data.subarray(0, 6).toString("ascii") === "GIF87a" ||
          data.subarray(0, 6).toString("ascii") === "GIF89a")
      );
    case "image/webp":
      return (
        data.length >= 12 &&
        data.subarray(0, 4).toString("ascii") === "RIFF" &&
        data.subarray(8, 12).toString("ascii") === "WEBP"
      );
    default:
      return false;
  }
}

function markdownImageError(code, message) {
  return Object.assign(new Error(message), { markdownImageCode: code });
}

function markdownImageFailure(error) {
  return {
    ok: false,
    error: {
      code: error?.markdownImageCode ?? "invalidTarget",
      message:
        error instanceof Error ? error.message : "The image path is invalid.",
    },
  };
}

module.exports = {
  imageBytesMatchMime,
  isWindowsAbsolutePath,
  MAX_MARKDOWN_IMAGE_BYTES,
  markdownImageMimeForExtension,
  readMarkdownImage,
  resolveMarkdownImagePath,
};
