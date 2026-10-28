const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { pathToFileURL } = require("node:url");

const {
  buildPdfPreview,
  createPdfPreviewUrl,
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

test("HTML read targets use encoded file URLs with standard relative resource resolution", () => {
  const mainSource = fs.readFileSync(
    path.join(__dirname, "main.cjs"),
    "utf8",
  );
  assert.match(
    mainSource,
    /const extension = path\.extname\(filePath\)\.toLowerCase\(\);[\s\S]*browserUrl:[\s\S]*extension === "\.html" \|\| extension === "\.htm"[\s\S]*pathToFileURL\(filePath\)\.href[\s\S]*: null/,
  );

  const htmlPath = path.resolve("Project 空间", "index page.html");
  const htmlUrl = pathToFileURL(htmlPath).href;
  assert.match(htmlUrl, /Project%20%E7%A9%BA%E9%97%B4\/index%20page\.html$/);
  assert.equal(
    new URL("./assets/site image.png", htmlUrl).href,
    pathToFileURL(
      path.join(path.dirname(htmlPath), "assets", "site image.png"),
    ).href,
  );
});

test("the custom preview protocol remains PDF-only", () => {
  const mainSource = fs.readFileSync(
    path.join(__dirname, "main.cjs"),
    "utf8",
  );
  const resolverSource = mainSource.slice(
    mainSource.indexOf("async function localFilePreviewTargetForUrl("),
    mainSource.indexOf("async function readLocalImageTarget("),
  );
  assert.match(resolverSource, /parsed\.hostname === "pdf"/);
  assert.doesNotMatch(resolverSource, /html|resolveHtmlPreviewPath|rootPath/);
});
