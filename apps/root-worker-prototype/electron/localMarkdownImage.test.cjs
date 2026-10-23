const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const { readFileSync } = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const {
  imageBytesMatchMime,
  isWindowsAbsolutePath,
  MAX_MARKDOWN_IMAGE_BYTES,
  markdownImageMimeForExtension,
  readMarkdownImage,
  resolveMarkdownImagePath,
} = require("./localMarkdownImage.cjs");

const PNG_BYTES = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10, 0]);

test("resolves relative, parent, absolute, encoded, and file URL image paths", () => {
  const cwd = path.join(path.sep, "tmp", "project");
  assert.equal(
    resolveMarkdownImagePath("images/plot.png", cwd),
    path.join(cwd, "images", "plot.png"),
  );
  assert.equal(
    resolveMarkdownImagePath("./images/../plot.png", cwd),
    path.join(cwd, "plot.png"),
  );
  assert.equal(
    resolveMarkdownImagePath("../plot.png", cwd),
    path.join(path.dirname(cwd), "plot.png"),
  );
  assert.equal(
    resolveMarkdownImagePath("/tmp/My%20Plot.png", cwd),
    "/tmp/My Plot.png",
  );
  assert.equal(
    resolveMarkdownImagePath("file:///tmp/My%20Plot.png", cwd),
    "/tmp/My Plot.png",
  );
  assert.equal(
    resolveMarkdownImagePath("C:\\repo\\plots\\chart.png", cwd),
    "C:\\repo\\plots\\chart.png",
  );
  assert.equal(
    resolveMarkdownImagePath("\\\\server\\share\\chart.png", cwd),
    "\\\\server\\share\\chart.png",
  );
  assert.equal(
    resolveMarkdownImagePath("plots\\chart.png", "C:\\repo"),
    "C:\\repo\\plots\\chart.png",
  );
  assert.equal(isWindowsAbsolutePath("C:/repo/chart.png"), true);
  assert.equal(isWindowsAbsolutePath("\\\\server\\share\\chart.png"), true);
});

test("allows only the explicit Markdown raster extensions and signatures", () => {
  assert.equal(markdownImageMimeForExtension(".PNG"), "image/png");
  assert.equal(markdownImageMimeForExtension(".jpeg"), "image/jpeg");
  assert.equal(markdownImageMimeForExtension(".webp"), "image/webp");
  assert.equal(markdownImageMimeForExtension(".gif"), "image/gif");
  assert.equal(markdownImageMimeForExtension(".svg"), null);
  assert.equal(imageBytesMatchMime(PNG_BYTES, "image/png"), true);
  assert.equal(imageBytesMatchMime(Buffer.from("<svg/>"), "image/png"), false);
});

test("returns bounded typed results for valid and invalid local image targets", async () => {
  const directory = await fs.mkdtemp(path.join(os.tmpdir(), "markdown-images-"));
  try {
    await fs.mkdir(path.join(directory, "folder.png"));
    await fs.writeFile(path.join(directory, "valid image.png"), PNG_BYTES);
    await fs.writeFile(path.join(directory, "spoof.png"), "<script>");
    await fs.writeFile(path.join(directory, "vector.svg"), "<svg/>");
    await fs.writeFile(
      path.join(directory, "large.png"),
      Buffer.alloc(MAX_MARKDOWN_IMAGE_BYTES + 1),
    );

    const valid = await readMarkdownImage({
      cwd: directory,
      target: "valid%20image.png",
    });
    assert.equal(valid.ok, true);
    assert.equal(valid.image?.mimeType, "image/png");
    assert.equal(valid.image?.byteSize, PNG_BYTES.length);

    assert.deepEqual(
      await readMarkdownImage({ cwd: directory, target: "missing.png" }),
      {
        ok: false,
        error: { code: "notFound", message: "The image file was not found." },
      },
    );
    assert.equal(
      (await readMarkdownImage({ cwd: directory, target: "folder.png" })).error
        .code,
      "notFile",
    );
    assert.equal(
      (await readMarkdownImage({ cwd: directory, target: "vector.svg" })).error
        .code,
      "unsupportedType",
    );
    assert.equal(
      (await readMarkdownImage({ cwd: directory, target: "spoof.png" })).error
        .code,
      "contentMismatch",
    );
    assert.equal(
      (await readMarkdownImage({ cwd: directory, target: "large.png" })).error
        .code,
      "tooLarge",
    );
  } finally {
    await fs.rm(directory, { recursive: true, force: true });
  }
});

test("rejects remote schemes and missing absolute base paths", () => {
  assert.throws(
    () => resolveMarkdownImagePath("https://example.com/image.png", "/tmp"),
    /Only local paths/,
  );
  assert.throws(
    () => resolveMarkdownImagePath("plot.png", "relative/workspace"),
    /valid thread workspace/,
  );
  assert.throws(
    () => resolveMarkdownImagePath("%64ata:image/png;base64,cG5n", "/tmp"),
    /Only local paths/,
  );
});

test("rechecks the byte limit after reading to close stat/read races", async () => {
  const result = await readMarkdownImage(
    { cwd: "/tmp", target: "growing.png" },
    {
      stat: async () => ({
        isFile: () => true,
        size: PNG_BYTES.length,
      }),
      readFile: async () => Buffer.alloc(MAX_MARKDOWN_IMAGE_BYTES + 1),
    },
  );
  assert.deepEqual(result, {
    ok: false,
    error: {
      code: "tooLarge",
      message: "The image is larger than the 20 MB display limit.",
    },
  });
});

test("preload and main expose only the dedicated Markdown image IPC", () => {
  const preloadSource = readFileSync(
    path.join(__dirname, "preload.cjs"),
    "utf8",
  );
  const mainSource = readFileSync(path.join(__dirname, "main.cjs"), "utf8");

  assert.match(preloadSource, /\breadMarkdownImage\b/);
  assert.match(
    mainSource,
    /registerIpcHandler\("codex:readMarkdownImage", readMarkdownImage\)/,
  );
});
