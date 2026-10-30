"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

const {
  createReviewImageAssetRegistry,
  normalizeReviewImageRequest,
  resolveTrustedReviewImage,
} = require("./reviewImagePreview.cjs");

const PNG = Buffer.from([
  0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00,
]);

test("trusted review images resolve only verified files in the sibling assets directory", async () => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), "review-image-"));
  try {
    const reviewDir = path.join(root, "review");
    const assetsDir = path.join(reviewDir, "assets");
    await fs.mkdir(assetsDir, { recursive: true });
    const html = path.join(reviewDir, "review.html");
    await fs.writeFile(html, "<html></html>");
    await fs.writeFile(path.join(assetsDir, "state.png"), PNG);
    const resolved = await resolveTrustedReviewImage({
      document: { canonicalRoot: root, canonicalTarget: html },
      relativeRef: "assets/state.png",
    });
    assert.equal(resolved.mimeType, "image/png");
    assert.deepEqual(resolved.bytes, PNG);
  } finally {
    await fs.rm(root, { recursive: true, force: true });
  }
});

test("trusted review image resolver rejects escape, URLs, missing, directories, non-images, magic mismatch, and symlink escape", async () => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), "review-image-"));
  try {
    const reviewDir = path.join(root, "review");
    const assetsDir = path.join(reviewDir, "assets");
    await fs.mkdir(assetsDir, { recursive: true });
    const html = path.join(reviewDir, "review.html");
    await fs.writeFile(html, "<html></html>");
    await fs.writeFile(path.join(root, "outside.png"), PNG);
    await fs.writeFile(path.join(assetsDir, "text.txt"), "not image");
    await fs.writeFile(path.join(assetsDir, "wrong.png"), "not png");
    await fs.mkdir(path.join(assetsDir, "folder"));
    await fs.symlink(
      path.join(root, "outside.png"),
      path.join(assetsDir, "link.png"),
    );
    await fs.writeFile(path.join(assetsDir, "inside.png"), PNG);
    await fs.symlink(
      path.join(assetsDir, "inside.png"),
      path.join(assetsDir, "inside-link.png"),
    );
    const document = { canonicalRoot: root, canonicalTarget: html };
    for (const relativeRef of [
      "../outside.png",
      "/tmp/image.png",
      "file:///tmp/image.png",
      "https://example.com/image.png",
      "data:image/png;base64,AAAA",
      "assets/missing.png",
      "assets/folder",
      "assets/text.txt",
      "assets/wrong.png",
      "assets/link.png",
      "assets/inside-link.png",
    ]) {
      await assert.rejects(() =>
        resolveTrustedReviewImage({ document, relativeRef }),
      );
    }
  } finally {
    await fs.rm(root, { recursive: true, force: true });
  }
});

test("trusted review image resolver rejects a symlinked assets root", async () => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), "review-image-"));
  try {
    const reviewDir = path.join(root, "review");
    const realAssets = path.join(root, "real-assets");
    await fs.mkdir(reviewDir, { recursive: true });
    await fs.mkdir(realAssets);
    const html = path.join(reviewDir, "review.html");
    await fs.writeFile(html, "<html></html>");
    await fs.writeFile(path.join(realAssets, "state.png"), PNG);
    await fs.symlink(realAssets, path.join(reviewDir, "assets"));
    await assert.rejects(
      () =>
        resolveTrustedReviewImage({
          document: { canonicalRoot: root, canonicalTarget: html },
          relativeRef: "assets/state.png",
        }),
      { code: "symlink" },
    );
  } finally {
    await fs.rm(root, { recursive: true, force: true });
  }
});

test("trusted review image resolver rejects path replacement after stable FD open", async () => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), "review-image-"));
  try {
    const reviewDir = path.join(root, "review");
    const assetsDir = path.join(reviewDir, "assets");
    await fs.mkdir(assetsDir, { recursive: true });
    const html = path.join(reviewDir, "review.html");
    const image = path.join(assetsDir, "state.png");
    await fs.writeFile(html, "<html></html>");
    await fs.writeFile(image, PNG);
    await assert.rejects(
      () =>
        resolveTrustedReviewImage({
          document: { canonicalRoot: root, canonicalTarget: html },
          relativeRef: "assets/state.png",
          afterOpen: async () => {
            await fs.rename(image, `${image}.old`);
            await fs.writeFile(image, PNG);
          },
        }),
      { code: "file-changed" },
    );
  } finally {
    await fs.rm(root, { recursive: true, force: true });
  }
});

test("trusted review image resolver enforces the verified byte limit", async () => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), "review-image-"));
  try {
    const reviewDir = path.join(root, "review");
    const assetsDir = path.join(reviewDir, "assets");
    await fs.mkdir(assetsDir, { recursive: true });
    const html = path.join(reviewDir, "review.html");
    const image = path.join(assetsDir, "large.png");
    await fs.writeFile(html, "<html></html>");
    await fs.writeFile(image, PNG);
    await fs.truncate(image, 32 * 1024 * 1024 + 1);
    await assert.rejects(
      () =>
        resolveTrustedReviewImage({
          document: { canonicalRoot: root, canonicalTarget: html },
          relativeRef: "assets/large.png",
        }),
      { code: "image-too-large" },
    );
  } finally {
    await fs.rm(root, { recursive: true, force: true });
  }
});

test("trusted review image resolver bounds stable-FD reads when the file grows after fstat", async () => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), "review-image-"));
  try {
    const reviewDir = path.join(root, "review");
    const assetsDir = path.join(reviewDir, "assets");
    await fs.mkdir(assetsDir, { recursive: true });
    const html = path.join(reviewDir, "review.html");
    const image = path.join(assetsDir, "growing.png");
    await fs.writeFile(html, "<html></html>");
    await fs.writeFile(image, PNG);
    let totalBytesRead = 0;
    const fileSystem = {
      lstat: fs.lstat.bind(fs),
      realpath: fs.realpath.bind(fs),
      stat: fs.stat.bind(fs),
      async open(...args) {
        const handle = await fs.open(...args);
        return {
          close: () => handle.close(),
          stat: () => handle.stat(),
          async read(...readArgs) {
            const result = await handle.read(...readArgs);
            totalBytesRead += result.bytesRead;
            return result;
          },
        };
      },
    };
    await assert.rejects(
      () =>
        resolveTrustedReviewImage({
          document: { canonicalRoot: root, canonicalTarget: html },
          relativeRef: "assets/growing.png",
          fileSystem,
          afterStat: () => fs.truncate(image, 64 * 1024 * 1024),
        }),
      { code: "image-too-large" },
    );
    assert.equal(totalBytesRead, 32 * 1024 * 1024 + 1);
  } finally {
    await fs.rm(root, { recursive: true, force: true });
  }
});

test("review asset handles are exact-document and generation bound", () => {
  const registry = createReviewImageAssetRegistry({
    createToken: () => "opaque",
  });
  const binding = {
    documentToken: "document-1",
    generation: 3,
    webContentsId: 17,
  };
  const handle = registry.issue({
    ...binding,
    bytes: PNG,
    mimeType: "image/png",
  });
  assert.deepEqual(registry.read(handle, binding), {
    bytes: PNG,
    mimeType: "image/png",
  });
  for (const invalid of [
    { ...binding, documentToken: "document-2" },
    { ...binding, generation: 4 },
    { ...binding, webContentsId: 18 },
  ]) {
    assert.throws(() => registry.read(handle, invalid));
  }
  registry.revokeForDocument(binding);
  assert.throws(() => registry.read(handle, binding));
});

test("review asset registry requires paired close and rejects the ninth live handle", () => {
  let next = 0;
  const registry = createReviewImageAssetRegistry({
    createToken: () => `opaque-${++next}`,
  });
  const binding = {
    documentToken: "document-1",
    generation: 3,
    webContentsId: 17,
  };
  const handles = Array.from({ length: 8 }, () =>
    registry.issue({
      ...binding,
      bytes: PNG,
      mimeType: "image/png",
    }),
  );
  assert.throws(
    () =>
      registry.issue({
        ...binding,
        bytes: PNG,
        mimeType: "image/png",
      }),
    { code: "handle-limit" },
  );
  assert.equal(
    registry.revoke(handles[0], { ...binding, generation: 4 }),
    false,
  );
  assert.equal(registry.revoke(handles[0], binding), true);
  assert.doesNotThrow(() =>
    registry.issue({
      ...binding,
      bytes: PNG,
      mimeType: "image/png",
    }),
  );
});

test("marker request normalization is bounded and rejects URL-like refs", () => {
  assert.deepEqual(
    normalizeReviewImageRequest({
      version: 1,
      type: "open",
      generation: 2,
      requestId: "request-1",
      relativeRef: "assets/state.png",
      alt: "State",
      caption: "Caption",
      source: "Source",
    }),
    {
      version: 1,
      type: "open",
      generation: 2,
      requestId: "request-1",
      relativeRef: "assets/state.png",
      alt: "State",
      caption: "Caption",
      source: "Source",
      errorCode: null,
    },
  );
  for (const relativeRef of [
    "/tmp/a.png",
    "file:///tmp/a.png",
    "https://example.com/a.png",
    "data:image/png;base64,AAAA",
  ]) {
    assert.deepEqual(
      normalizeReviewImageRequest({
        version: 1,
        type: "open",
        generation: 2,
        requestId: "request-1",
        relativeRef,
      }),
      {
        version: 1,
        type: "open",
        generation: 2,
        requestId: "request-1",
        relativeRef: null,
        alt: "",
        caption: null,
        source: null,
        errorCode: "invalid-ref",
      },
    );
  }
});
