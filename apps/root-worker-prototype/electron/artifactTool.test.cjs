const test = require("node:test");
const assert = require("node:assert/strict");

const {
  ARTIFACT_TOOL_NAME,
  buildArtifactDynamicTool,
  buildArtifactErrorResponse,
  buildArtifactSuccessResponse,
  isArtifactToolCall,
  normalizeArtifactArguments,
} = require("./artifactTool.cjs");

test("declares a publish_artifact dynamic tool with a required title and source", () => {
  const tool = buildArtifactDynamicTool();
  assert.equal(tool.name, ARTIFACT_TOOL_NAME);
  assert.equal(tool.name, "publish_artifact");
  assert.equal(tool.inputSchema.type, "object");
  assert.deepEqual(tool.inputSchema.required, ["title", "source"]);
  assert.equal(tool.inputSchema.properties.source.anyOf.length, 2);
});

test("recognizes only unnamespaced item/tool/call requests for publish_artifact", () => {
  assert.equal(
    isArtifactToolCall({
      method: "item/tool/call",
      params: { tool: "publish_artifact", namespace: null },
    }),
    true,
  );
  assert.equal(
    isArtifactToolCall({
      method: "item/tool/call",
      params: { tool: "publish_artifact" },
    }),
    true,
  );
  assert.equal(
    isArtifactToolCall({
      method: "item/tool/call",
      params: { tool: "publish_artifact", namespace: "other" },
    }),
    false,
  );
  assert.equal(
    isArtifactToolCall({
      method: "item/commandExecution/requestApproval",
      params: { tool: "publish_artifact" },
    }),
    false,
  );
});

test("normalizes an inline artifact", () => {
  const result = normalizeArtifactArguments({
    title: "  Chart  ",
    source: { type: "inline", content: "<h1>hi</h1>", mimeType: "text/html" },
  });
  assert.deepEqual(result.artifact, {
    title: "Chart",
    source: { type: "inline", content: "<h1>hi</h1>", mimeType: "text/html" },
    mimeType: "text/html",
    content: "<h1>hi</h1>",
  });
});

test("normalizes a url artifact and defaults its mime type", () => {
  const result = normalizeArtifactArguments({
    title: "Docs",
    source: { type: "url", url: "https://example.com/x" },
  });
  assert.equal(result.artifact.mimeType, "text/uri-list");
  assert.equal(result.artifact.source.url, "https://example.com/x");
});

test("rejects malformed artifact arguments with typed errors", () => {
  assert.match(normalizeArtifactArguments(null).error, /expects an object/);
  assert.match(
    normalizeArtifactArguments({
      source: { type: "inline", content: "x", mimeType: "text/html" },
    }).error,
    /non-empty title/,
  );
  assert.match(
    normalizeArtifactArguments({
      title: "t",
      source: { type: "url", url: "ftp://x" },
    }).error,
    /http\(s\) url/,
  );
  assert.match(
    normalizeArtifactArguments({ title: "t", source: { type: "bogus" } }).error,
    /inline.*or.*url/,
  );
});

test("failure responses stay typed so a turn cannot stall on a silent error", () => {
  const response = buildArtifactErrorResponse("bad input");
  assert.equal(response.success, false);
  assert.deepEqual(response.contentItems, [
    { type: "inputText", text: "bad input" },
  ]);
  assert.equal(buildArtifactSuccessResponse().success, true);
});

test("inline content is capped at 256KB and marked truncated", () => {
  const oversized = "a".repeat(256 * 1024 + 1024);
  const result = normalizeArtifactArguments({
    title: "big",
    source: { type: "inline", content: oversized, mimeType: "text/html" },
  });
  assert.equal(result.artifact.truncated, true);
  assert.equal(result.artifact.source.truncated, true);
  assert.ok(Buffer.byteLength(result.artifact.content, "utf8") <= 256 * 1024);
  assert.equal(result.artifact.content.length, 256 * 1024);
});

test("inline truncation never splits a multi-byte character", () => {
  // Each CJK glyph below is 3 UTF-8 bytes, so the byte cap is not a char boundary.
  const oversized = "\u597d".repeat(100_000);
  const result = normalizeArtifactArguments({
    title: "cjk",
    source: { type: "inline", content: oversized, mimeType: "text/plain" },
  });
  assert.ok(Buffer.byteLength(result.artifact.content, "utf8") <= 256 * 1024);
  assert.equal(result.artifact.truncated, true);
  assert.equal(
    Buffer.from(result.artifact.content, "utf8").toString("utf8"),
    result.artifact.content,
  );
});

test("content under the cap is passed through untouched", () => {
  const content = "small content";
  const result = normalizeArtifactArguments({
    title: "small",
    source: { type: "inline", content, mimeType: "text/plain" },
  });
  assert.equal(result.artifact.content, content);
  assert.equal(result.artifact.truncated, undefined);
  assert.equal(result.artifact.source.truncated, undefined);
});

test("truncation stays O(n) on large non-ASCII input", () => {
  // 900KB of 3-byte CJK: a per-character re-encode loop would take ~18s here
  // and freeze the Electron main process.
  const oversized = "\u597d".repeat(300_000);
  const started = Date.now();
  const result = normalizeArtifactArguments({
    title: "perf",
    source: { type: "inline", content: oversized, mimeType: "text/html" },
  });
  const elapsed = Date.now() - started;
  assert.ok(elapsed < 500, `truncation took ${elapsed}ms`);
  assert.ok(Buffer.byteLength(result.artifact.content, "utf8") <= 256 * 1024);
});

test("truncation never leaves a lone surrogate when cutting a 4-byte character", () => {
  // The cut lands inside the emoji's 4-byte sequence.
  const content = "a".repeat(262_141) + "\u{1F600}" + "tail";
  const result = normalizeArtifactArguments({
    title: "emoji",
    source: { type: "inline", content, mimeType: "text/plain" },
  });
  const out = result.artifact.content;
  assert.ok(Buffer.byteLength(out, "utf8") <= 256 * 1024);
  assert.equal(Buffer.from(out, "utf8").toString("utf8"), out);
  assert.ok(
    !/[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/.test(
      out,
    ),
  );
});

test("url fallback content is bounded and marked truncated", () => {
  const result = normalizeArtifactArguments({
    title: "big url",
    source: {
      type: "url",
      url: "https://example.com/x",
      fallbackContent: "b".repeat(300_000),
    },
  });
  assert.equal(result.artifact.truncated, true);
  assert.equal(result.artifact.source.truncated, true);
  assert.ok(Buffer.byteLength(result.artifact.content, "utf8") <= 256 * 1024);
});

// The renderer imports this module with `nodeIntegration: false`, so the page
// world has no `Buffer` global. UTF-8 truncation must therefore rely on the
// web-standard TextEncoder/TextDecoder, not Node's Buffer.
test("normalization works without a Buffer global (renderer page world)", () => {
  const modulePath = require.resolve("./artifactTool.cjs");
  delete require.cache[modulePath];
  const savedBuffer = globalThis.Buffer;
  try {
    globalThis.Buffer = undefined;
    const {
      normalizeArtifactArguments: normalizeWithoutBuffer,
    } = require("./artifactTool.cjs");
    const result = normalizeWithoutBuffer({
      title: "no buffer",
      source: {
        type: "inline",
        content: "\u597d".repeat(100_000),
        mimeType: "text/plain",
      },
    });
    assert.equal(result.artifact.truncated, true);
    assert.ok(
      savedBuffer.byteLength(result.artifact.content, "utf8") <= 256 * 1024,
    );
  } finally {
    globalThis.Buffer = savedBuffer;
    delete require.cache[modulePath];
  }
});

test("truncation preserves a leading BOM byte-for-byte prefix", () => {
  // A leading U+FEFF must survive truncation, matching Buffer#toString.
  const content = "\uFEFF" + "a".repeat(300_000);
  const result = normalizeArtifactArguments({
    title: "bom",
    source: { type: "inline", content, mimeType: "text/plain" },
  });
  assert.equal(result.artifact.truncated, true);
  assert.equal(result.artifact.content.charCodeAt(0), 0xfeff);
  assert.ok(result.artifact.content.startsWith("\uFEFF"));
  assert.ok(content.startsWith(result.artifact.content));
});
