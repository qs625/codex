const path = require("node:path");

const FILE_PREVIEW_PROTOCOL = "morpheus-file-preview";

function pdfMimeForExtension(extension) {
  return extension.toLowerCase() === ".pdf" ? "application/pdf" : null;
}

function createPdfPreviewUrl(token, name) {
  return `${FILE_PREVIEW_PROTOCOL}://pdf/${encodeURIComponent(token)}/${encodeURIComponent(name)}`;
}

function createHtmlPreviewUrl(token, name) {
  return `${FILE_PREVIEW_PROTOCOL}://html/${encodeURIComponent(token)}/${encodeURIComponent(name)}`;
}

function htmlMimeForExtension(extension) {
  return [".html", ".htm"].includes(extension.toLowerCase())
    ? "text/html"
    : null;
}

function buildHtmlPreview(filePath, byteSize, token) {
  const mimeType = htmlMimeForExtension(path.extname(filePath));
  if (!mimeType) {
    return null;
  }

  return {
    path: filePath,
    mimeType,
    name: path.basename(filePath),
    byteSize,
    url: createHtmlPreviewUrl(token, path.basename(filePath)),
  };
}

async function resolveHtmlPreviewPath(
  rootPath,
  segments,
  realpath = require("node:fs/promises").realpath,
) {
  if (
    !Array.isArray(segments) ||
    segments.length === 0 ||
    segments.some(
      (segment) =>
        typeof segment !== "string" ||
        !segment ||
        segment === "." ||
        segment === ".." ||
        segment.includes("/") ||
        segment.includes("\\"),
    )
  ) {
    return null;
  }
  const requestedPath = await realpath(path.resolve(rootPath, ...segments)).catch(
    () => null,
  );
  if (
    !requestedPath ||
    (requestedPath !== rootPath &&
      !requestedPath.startsWith(`${rootPath}${path.sep}`))
  ) {
    return null;
  }
  return requestedPath;
}

function buildPdfPreview(filePath, byteSize, token) {
  const mimeType = pdfMimeForExtension(path.extname(filePath));
  if (!mimeType) {
    return null;
  }

  return {
    path: filePath,
    mimeType,
    name: path.basename(filePath),
    byteSize,
    url: createPdfPreviewUrl(token, path.basename(filePath)),
  };
}

module.exports = {
  buildHtmlPreview,
  buildPdfPreview,
  createHtmlPreviewUrl,
  createPdfPreviewUrl,
  FILE_PREVIEW_PROTOCOL,
  htmlMimeForExtension,
  pdfMimeForExtension,
  resolveHtmlPreviewPath,
};
