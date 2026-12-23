const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

const {
  createLocalHtmlDocumentRegistry,
  isOutsideProjectRootError,
  localHtmlDocumentKind,
  persistedProjectRoot,
  resolveLocalHtmlDocument,
  sameLocalHtmlDocumentTarget,
} = require("./localHtmlDocument.cjs");

test("derives project root from persisted spawn and fork ancestry", () => {
  const root = { id: "root", cwd: "/project", forkedFromId: null, source: "cli" };
  const child = {
    id: "child",
    cwd: "/project/packages/app",
    forkedFromId: null,
    source: {
      subAgent: {
        thread_spawn: { parent_thread_id: "root" },
      },
    },
  };
  const fork = {
    id: "fork",
    cwd: "/project/tmp",
    forkedFromId: "child",
    source: "cli",
  };
  assert.deepEqual(persistedProjectRoot([root, child, fork], "fork"), {
    threadCwd: "/project/tmp",
    projectRoot: "/project",
  });
});

test("rejects missing and cyclic persisted parent metadata", () => {
  assert.throws(
    () =>
      persistedProjectRoot(
        [
          {
            id: "child",
            cwd: "/project/app",
            forkedFromId: null,
            source: {
              subAgent: {
                thread_spawn: { parent_thread_id: "missing" },
              },
            },
          },
        ],
        "child",
      ),
    /project root is unavailable/,
  );
  assert.throws(
    () =>
      persistedProjectRoot(
        [
          { id: "a", cwd: "/a", forkedFromId: "b", source: "cli" },
          { id: "b", cwd: "/b", forkedFromId: "a", source: "cli" },
        ],
        "a",
      ),
    /project root is unavailable/,
  );
});

async function withTempTree(run) {
  const directory = await fs.mkdtemp(path.join(os.tmpdir(), "morpheus-html-"));
  try {
    await run(directory);
  } finally {
    await fs.rm(directory, { recursive: true, force: true });
  }
}

test("resolves readable HTML relative to the persisted thread cwd", async () => {
  await withTempTree(async (root) => {
    const nested = path.join(root, "docs");
    const target = path.join(nested, "Review.HTML");
    await fs.mkdir(nested);
    await fs.writeFile(target, "<h1>Review</h1>");

    const document = await resolveLocalHtmlDocument({
      targetPath: "./Review.HTML",
      threadCwd: nested,
      projectRoot: root,
    });

    assert.equal(document.canonicalTarget, await fs.realpath(target));
    assert.equal(document.canonicalRoot, await fs.realpath(root));
  });
});

test("returns null for a canonical non-HTML file", async () => {
  await withTempTree(async (root) => {
    const target = path.join(root, "notes.md");
    await fs.writeFile(target, "# Notes");
    assert.equal(
      await resolveLocalHtmlDocument({
        targetPath: target,
        threadCwd: root,
        projectRoot: root,
      }),
      null,
    );
  });
});

test("classifies only the case-sensitive canonical review document shape as trusted", () => {
  const root = path.resolve("/project");
  assert.equal(
    localHtmlDocumentKind(
      root,
      path.join(root, ".morpheus", "design", "flow", "review.html"),
    ),
    "trusted-local-review",
  );
  for (const target of [
    path.join(root, ".morpheus", "design", "flow", "REVIEW.HTML"),
    path.join(root, ".morpheus", "design", "flow", "nested", "review.html"),
    path.join(root, ".morpheus", "other", "flow", "review.html"),
  ]) {
    assert.equal(localHtmlDocumentKind(root, target), "local-html");
  }
});

test("document target binding accepts query/hash changes but rejects same-token siblings", () => {
  const entry =
    "morpheus-file-preview://document/opaque/.morpheus/design/flow/review.html";
  assert.equal(
    sameLocalHtmlDocumentTarget(`${entry}?step=2#image`, entry),
    true,
  );
  assert.equal(
    sameLocalHtmlDocumentTarget(
      "morpheus-file-preview://document/opaque/.morpheus/design/flow/sibling.html",
      entry,
    ),
    false,
  );
  assert.equal(
    sameLocalHtmlDocumentTarget(
      "morpheus-file-preview://document/other/.morpheus/design/flow/review.html",
      entry,
    ),
    false,
  );
});

test("rejects symlink escape outside the canonical project root", async () => {
  await withTempTree(async (parent) => {
    const root = path.join(parent, "project");
    const outside = path.join(parent, "outside.html");
    await fs.mkdir(root);
    await fs.writeFile(outside, "<h1>Outside</h1>");
    await fs.symlink(outside, path.join(root, "escape.html"));

    await assert.rejects(
      resolveLocalHtmlDocument({
        targetPath: "./escape.html",
        threadCwd: root,
        projectRoot: root,
      }),
      /outside the active project root/,
    );
  });
});

test("opaque document URLs serve only canonical files inside their root", async () => {
  await withTempTree(async (parent) => {
    const root = path.join(parent, "project");
    const docs = path.join(root, "docs");
    await fs.mkdir(docs, { recursive: true });
    const entry = path.join(docs, "index.html");
    const asset = path.join(docs, "style.css");
    await fs.writeFile(entry, '<link rel="stylesheet" href="./style.css">');
    await fs.writeFile(asset, "body{}");
    const canonicalRoot = await fs.realpath(root);
    const canonicalEntry = await fs.realpath(entry);
    const registry = createLocalHtmlDocumentRegistry({
      protocolName: "morpheus-file-preview",
      createToken: () => "opaque-token",
    });
    const registered = registry.register({
      canonicalRoot,
      canonicalTarget: canonicalEntry,
    });

    assert.equal(
      registered.url,
      "morpheus-file-preview://document/opaque-token/docs/index.html",
    );
    assert.equal(
      (
        await registry.targetForUrl(
          "morpheus-file-preview://document/opaque-token/docs/style.css",
        )
      ).path,
      await fs.realpath(asset),
    );
    assert.equal(
      await registry.targetForUrl(
        "morpheus-file-preview://document/unknown/docs/index.html",
      ),
      null,
    );
  });
});

test("outside-root HTML is classified so callers can fall back to text", async () => {
  await withTempTree(async (parent) => {
    const root = path.join(parent, "project");
    const outside = path.join(parent, "notes.html");
    await fs.mkdir(root);
    await fs.writeFile(outside, "<h1>Outside</h1>");

    await assert.rejects(
      resolveLocalHtmlDocument({
        targetPath: outside,
        threadCwd: root,
        projectRoot: root,
      }),
      (error) => {
        assert.equal(isOutsideProjectRootError(error), true);
        return true;
      },
    );

    // An ordinary failure (missing file) must not be mistaken for the
    // outside-root case, otherwise the caller would swallow real errors.
    await assert.rejects(
      resolveLocalHtmlDocument({
        targetPath: path.join(root, "missing.html"),
        threadCwd: root,
        projectRoot: root,
      }),
      (error) => {
        assert.equal(isOutsideProjectRootError(error), false);
        return true;
      },
    );
  });
});

test("document registry evicts least-recently-used entries past its bound", async () => {
  await withTempTree(async (root) => {
    const files = [];
    for (const name of ["a.html", "b.html", "c.html"]) {
      const target = path.join(root, name);
      await fs.writeFile(target, `<h1>${name}</h1>`);
      files.push({ target, canonical: await fs.realpath(target) });
    }
    const canonicalRoot = await fs.realpath(root);
    let counter = 0;
    const registry = createLocalHtmlDocumentRegistry({
      protocolName: "morpheus-file-preview",
      createToken: () => `token-${++counter}`,
      maxEntries: 2,
    });
    const first = registry.register({ canonicalRoot, canonicalTarget: files[0].canonical });
    const second = registry.register({ canonicalRoot, canonicalTarget: files[1].canonical });
    assert.ok(registry.documentForToken(first.handle));
    // Touch the first so the second becomes the least recently used.
    assert.ok(registry.documentForToken(first.handle));
    registry.register({ canonicalRoot, canonicalTarget: files[2].canonical });

    assert.ok(registry.documentForToken(first.handle), "recently used entry survives");
    assert.equal(registry.documentForToken(second.handle), null, "LRU entry evicted");
    // Re-registering an evicted file mints a fresh token instead of reusing a
    // dangling one from the reverse index.
    const again = registry.register({ canonicalRoot, canonicalTarget: files[1].canonical });
    assert.notEqual(again.handle, second.handle);
    assert.ok(registry.documentForToken(again.handle));
  });
});

test("temporary document entries can be released by their owner", async () => {
  await withTempTree(async (root) => {
    const target = path.join(root, "temp.html");
    await fs.writeFile(target, "<h1>temp</h1>");
    const canonicalRoot = await fs.realpath(root);
    const canonicalTarget = await fs.realpath(target);
    const registry = createLocalHtmlDocumentRegistry({
      protocolName: "morpheus-file-preview",
      createToken: () => "temp-token",
      maxEntries: 1,
    });
    const temporary = registry.register(
      { canonicalRoot, canonicalTarget },
      { temporary: true },
    );
    assert.ok(registry.documentForToken("temp-token"));
    temporary.release();
    assert.equal(registry.documentForToken("temp-token"), null);
  });
});
