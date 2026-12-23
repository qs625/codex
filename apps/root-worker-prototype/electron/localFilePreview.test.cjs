const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const {
  buildPdfPreview,
  createPdfPreviewUrl,
  createPdfPreviewTargetRegistry,
  pdfMimeForExtension,
} = require("./localFilePreview.cjs");

test("pdfMimeForExtension recognizes PDF extensions case-insensitively", () => {
  assert.equal(pdfMimeForExtension(".pdf"), "application/pdf");
  assert.equal(pdfMimeForExtension(".PDF"), "application/pdf");
  assert.equal(pdfMimeForExtension(".txt"), null);
});

test("createPdfPreviewUrl encodes token and file name without exposing a path", () => {
  assert.equal(
    createPdfPreviewUrl("token value", "spec v1.PDF"),
    "morpheus-file-preview://pdf/token%20value/spec%20v1.PDF",
  );
});

test("buildPdfPreview returns bounded metadata and a preview protocol URL", () => {
  assert.deepEqual(
    buildPdfPreview("/tmp/Project Docs/spec v1.PDF", 2048, "token-1"),
    {
      path: "/tmp/Project Docs/spec v1.PDF",
      mimeType: "application/pdf",
      name: "spec v1.PDF",
      byteSize: 2048,
      url: "morpheus-file-preview://pdf/token-1/spec%20v1.PDF",
    },
  );
});

test("pdf preview token registry bounds entries with LRU eviction", () => {
  const registry = createPdfPreviewTargetRegistry({ maxEntries: 2 });
  registry.set("a", { path: "/a.pdf", mimeType: "application/pdf" });
  registry.set("b", { path: "/b.pdf", mimeType: "application/pdf" });
  // Touch `a` so `b` becomes the least recently used entry.
  assert.equal(registry.get("a").path, "/a.pdf");
  registry.set("c", { path: "/c.pdf", mimeType: "application/pdf" });
  assert.equal(registry.size, 2);
  assert.ok(registry.get("a"));
  assert.equal(registry.get("b"), null);
  assert.ok(registry.get("c"));
});

test("HTML read targets use host-issued opaque local document handles", () => {
  const mainSource = fs.readFileSync(
    path.join(__dirname, "main.cjs"),
    "utf8",
  );
  assert.match(
    mainSource,
    /resolveLocalHtmlDocument[\s\S]*localHtmlDocumentRegistry\.register\(document\)[\s\S]*localDocument: registered/,
  );
});

test("the custom preview protocol keeps PDF and local document authorities separate", () => {
  const mainSource = fs.readFileSync(
    path.join(__dirname, "main.cjs"),
    "utf8",
  );
  const resolverSource = mainSource.slice(
    mainSource.indexOf("async function localFilePreviewTargetForUrl("),
    mainSource.indexOf("async function readLocalImageTarget("),
  );
  assert.match(resolverSource, /parsed\.hostname === "pdf"/);
  assert.doesNotMatch(resolverSource, /document/);
});

test("outside-root HTML falls back to a text preview instead of failing", () => {
  const mainSource = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const htmlBranch = mainSource.slice(
    mainSource.indexOf("if (\n    options?.localHtmlContext &&"),
    mainSource.indexOf("const {\n    line,\n    column,\n    path: filePath,\n  } = parseLocalFileTarget"),
  );
  // The outside-root error must be swallowed here so control falls through to
  // the plain-text read below; every other HTML failure still throws.
  assert.match(
    htmlBranch,
    /if \(isOutsideProjectRootError\(error\)\) \{\s*document = null;\s*fallbackBase = threadCwd;\s*\} else if \(/,
  );
  // Falling back must not register a sandboxed document handle: the catch
  // block runs before the `if (document) { register... }` branch, and setting
  // `document = null` is what skips it.
  const catchIndex = htmlBranch.indexOf("isOutsideProjectRootError(error)");
  const registerIndex = htmlBranch.indexOf(
    "localHtmlDocumentRegistry.register(document)",
  );
  assert.ok(catchIndex !== -1);
  assert.ok(registerIndex !== -1);
  assert.ok(catchIndex < registerIndex);
});
