const test = require("node:test");
const assert = require("node:assert/strict");
const path = require("node:path");

const {
  buildHtmlPreview,
  buildPdfPreview,
  createHtmlPreviewUrl,
  createPdfPreviewUrl,
  htmlMimeForExtension,
  pdfMimeForExtension,
  resolveHtmlPreviewPath,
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

test("HTML previews use a tokenized protocol URL without exposing the local path", () => {
  assert.equal(htmlMimeForExtension(".HTML"), "text/html");
  assert.equal(htmlMimeForExtension(".txt"), null);
  assert.equal(
    createHtmlPreviewUrl("token value", "index page.html"),
    "morpheus-file-preview://html/token%20value/index%20page.html",
  );
  assert.deepEqual(
    buildHtmlPreview("/tmp/Private Project/index page.html", 512, "token-1"),
    {
      path: "/tmp/Private Project/index page.html",
      mimeType: "text/html",
      name: "index page.html",
      byteSize: 512,
      url: "morpheus-file-preview://html/token-1/index%20page.html",
    },
  );
});

test("HTML preview paths stay inside the token root after realpath resolution", async () => {
  const root = path.resolve("safe", "root");
  const identityRealpath = async (candidate) => candidate;

  assert.equal(
    await resolveHtmlPreviewPath(
      root,
      ["assets", "site.css"],
      identityRealpath,
    ),
    path.join(root, "assets", "site.css"),
  );
  for (const segments of [
    ["..", "secret.txt"],
    ["assets/secret.txt"],
    ["assets\\secret.txt"],
    [],
  ]) {
    assert.equal(
      await resolveHtmlPreviewPath(root, segments, identityRealpath),
      null,
    );
  }
  assert.equal(
    await resolveHtmlPreviewPath(
      root,
      ["linked.css"],
      async () => path.resolve(root, "..", "outside", "linked.css"),
    ),
    null,
  );
  assert.equal(
    await resolveHtmlPreviewPath(
      root,
      ["sibling.css"],
      async () => path.join(`${root}-other`, "sibling.css"),
    ),
    null,
  );
});
