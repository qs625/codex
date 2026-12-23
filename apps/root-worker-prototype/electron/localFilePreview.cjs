const path = require("node:path");

const FILE_PREVIEW_PROTOCOL = "morpheus-file-preview";

function pdfMimeForExtension(extension) {
  return extension.toLowerCase() === ".pdf" ? "application/pdf" : null;
}

function createPdfPreviewUrl(token, name) {
  return `${FILE_PREVIEW_PROTOCOL}://pdf/${encodeURIComponent(token)}/${encodeURIComponent(name)}`;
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

// Host-issued preview tokens for PDFs. The protocol handler looks a token up
// on every request; keep a bounded LRU so long sessions that open many PDFs do
// not grow the table forever.
function createPdfPreviewTargetRegistry({ maxEntries = 64 } = {}) {
  const targets = new Map();

  function set(token, target) {
    targets.delete(token);
    targets.set(token, target);
    while (targets.size > maxEntries) {
      const oldest = targets.keys().next().value;
      targets.delete(oldest);
    }
  }

  function get(token) {
    const target = targets.get(token);
    if (target === undefined) {
      return null;
    }
    targets.delete(token);
    targets.set(token, target);
    return target;
  }

  return {
    get,
    set,
    get size() {
      return targets.size;
    },
  };
}

module.exports = {
  buildPdfPreview,
  createPdfPreviewUrl,
  createPdfPreviewTargetRegistry,
  FILE_PREVIEW_PROTOCOL,
  pdfMimeForExtension,
};
