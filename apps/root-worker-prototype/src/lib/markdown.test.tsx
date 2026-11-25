import test from "node:test";
import assert from "node:assert/strict";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import {
  MarkdownContent,
  markdownImageTargetKind,
  releaseMarkdownImageObjectUrl,
} from "./markdown";

test("source preview preserves Markdown text without activating links, images or HTML", () => {
  const markup = renderToStaticMarkup(<MarkdownContent readOnlySource text={
    "# Source\n\n[local](file:///private/file) [remote](https://example.test)\n\n![image description](https://example.test/image.png)\n\n<script>run()</script>\n\n`literal command`\n\n| A | B |\n| - | - |\n| one | two |"
  } />);
  assert.match(markup, /Source/);
  assert.match(markup, /literal command/);
  assert.match(markup, /image description/);
  assert.match(markup, /<table>/);
  assert.doesNotMatch(markup, /<a\b|<img\b|<script\b|href=|src=/);
});

test("restricted rendering drops HTML, images and task checkboxes but keeps Markdown structure", () => {
  const markup = renderToStaticMarkup(
    <MarkdownContent
      readOnlySource
      restrictImagesToAltText
      text={[
        "**bold** *italic* ~~gone~~ `inline`",
        "",
        "- item",
        "",
        "> quote",
        "",
        "```ts",
        "const ok = true;",
        "```",
        "",
        "| A | B |",
        "| - | - |",
        "| 1 | 2 |",
        "",
        "![only alt](https://example.test/x.png)",
        "",
        "<script>alert(1)</script>",
        "",
        "- [ ] pending item",
      ].join("\n")}
    />,
  );
  assert.match(markup, /<strong>bold<\/strong>/);
  assert.match(markup, /<em>italic<\/em>/);
  assert.match(markup, /<del>gone<\/del>/);
  assert.match(markup, /<blockquote>/);
  assert.match(markup, /<table>/);
  assert.match(markup, /markdown-code-block/);
  assert.match(markup, /markdown-image-alt-text[^>]*>only alt/);
  assert.match(markup, /pending item/);
  assert.doesNotMatch(markup, /<img/);
  assert.doesNotMatch(markup, /<script/);
  assert.doesNotMatch(markup, /<input/);
});

test("inline mode emits phrasing markup only, for use inside a heading", () => {
  const markup = renderToStaticMarkup(
    <MarkdownContent
      readOnlySource
      restrictImagesToAltText
      inline
      text={"**Bold** and `code` and [link](https://example.test)"}
    />,
  );
  assert.match(markup, /<strong>Bold<\/strong>/);
  assert.match(markup, /<code>code<\/code>/);
  // No block-level wrapper: a <p> inside <h3> would be invalid HTML.
  assert.doesNotMatch(markup, /<p>|<div/);
});

test("classifies remote, local, and unsupported Markdown image targets", () => {
  assert.equal(markdownImageTargetKind("https://example.com/plot.png"), "remote");
  assert.equal(markdownImageTargetKind("http://example.com/plot.png"), "remote");
  assert.equal(markdownImageTargetKind("plot.png"), "local");
  assert.equal(markdownImageTargetKind("./plot.png"), "local");
  assert.equal(markdownImageTargetKind("../plot.png"), "local");
  assert.equal(markdownImageTargetKind("/tmp/plot.png"), "local");
  assert.equal(markdownImageTargetKind("file:///tmp/plot.png"), "local");
  assert.equal(markdownImageTargetKind("C:\\repo\\plot.png"), "local");
  assert.equal(markdownImageTargetKind("\\\\server\\share\\plot.png"), "local");
  assert.equal(markdownImageTargetKind("data:image/png;base64,cG5n"), "unsupported");
  assert.equal(markdownImageTargetKind("javascript:alert(1)"), "unsupported");
});

test("releases local Markdown image object URLs idempotently on failure cleanup", () => {
  const revoked: string[] = [];
  let objectUrl: string | null = "blob:markdown-image";
  objectUrl = releaseMarkdownImageObjectUrl(objectUrl, (url) =>
    revoked.push(url),
  );
  objectUrl = releaseMarkdownImageObjectUrl(objectUrl, (url) =>
    revoked.push(url),
  );
  assert.equal(objectUrl, null);
  assert.deepEqual(revoked, ["blob:markdown-image"]);
});

test("renders remote Markdown images directly without changing links or code blocks", () => {
  const markup = renderToStaticMarkup(
    <MarkdownContent
      text={
        "![Remote plot](https://example.com/plot.png)\n\n[Docs](https://example.com)\n\n```ts\nconst ok = true;\n```"
      }
    />,
  );

  assert.match(markup, /class="markdown-image image-zoom-trigger"/);
  assert.match(markup, /image-zoom-trigger/);
  assert.match(markup, /src="https:\/\/example\.com\/plot\.png"/);
  assert.match(markup, /alt="Remote plot"/);
  assert.match(markup, /role="button"/);
  assert.match(markup, /tabindex="0"/);
  assert.match(markup, /href="https:\/\/example\.com"/);
  assert.match(markup, /class="markdown-code-block"/);
});

test("renders linked Markdown images as one image lightbox control", () => {
  const markup = renderToStaticMarkup(
    <MarkdownContent
      text={
        "[![Linked plot](https://example.com/plot.png)](https://example.com/docs)"
      }
    />,
  );

  assert.match(markup, /class="markdown-image-link"/);
  assert.match(markup, /class="markdown-image image-zoom-trigger"/);
  assert.match(markup, /role="button"/);
  assert.doesNotMatch(markup, /<a\b/);
});

test("renders a bounded accessible loading state for local Markdown images", () => {
  const markup = renderToStaticMarkup(
    <MarkdownContent
      imageBasePath="/tmp/project"
      text={"![Project chart](images/chart%20final.png)"}
    />,
  );

  assert.match(markup, /class="markdown-image-loading"/);
  assert.match(markup, /aria-label="Loading Project chart"/);
  assert.match(markup, />Project chart<\/span>/);
  assert.doesNotMatch(markup, /app\.asar/);
});

test("a blanked unsafe protocol degrades to text instead of an empty anchor", () => {
  const markup = renderToStaticMarkup(
    <MarkdownContent
      text={[
        "[script](javascript:alert(1))",
        "",
        "[data](data:text/html,<b>x</b>)",
        "",
        "[file](file:///etc/passwd)",
        "",
        "[empty]()",
        "",
        "[ok](https://example.test)",
      ].join("\n")}
    />,
  );

  // react-markdown blanks unsafe protocols; an <a href=""> would still be
  // navigable by middle click, so those links must render as plain text.
  assert.doesNotMatch(markup, /href=""/);
  assert.match(markup, /<span>script<\/span>/);
  assert.match(markup, /<span>data<\/span>/);
  assert.match(markup, /<span>file<\/span>/);
  assert.match(markup, /<span>empty<\/span>/);
  // Safe links keep working.
  assert.match(markup, /<a href="https:\/\/example\.test">ok<\/a>/);
});
