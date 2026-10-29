import test from "node:test";
import assert from "node:assert/strict";

import { normalizeBrowserUrl } from "./browserUrl";

test("normalizeBrowserUrl keeps explicit http and https URLs", () => {
  assert.deepEqual(normalizeBrowserUrl("https://example.com/docs"), {
    ok: true,
    url: "https://example.com/docs",
  });
  assert.deepEqual(normalizeBrowserUrl("http://127.0.0.1:3000"), {
    ok: true,
    url: "http://127.0.0.1:3000/",
  });
});

test("normalizeBrowserUrl adds a default scheme to host-like targets", () => {
  assert.deepEqual(normalizeBrowserUrl("example.com"), {
    ok: true,
    url: "https://example.com/",
  });
  assert.deepEqual(normalizeBrowserUrl("localhost:5173/debug"), {
    ok: true,
    url: "http://localhost:5173/debug",
  });
});

test("normalizeBrowserUrl allows local file URLs", () => {
  assert.deepEqual(normalizeBrowserUrl("file:///tmp/index.html"), {
    ok: true,
    url: "file:///tmp/index.html",
  });
  assert.deepEqual(
    normalizeBrowserUrl(
      "morpheus-file-preview://document/token/docs/index.html",
    ),
    {
      ok: true,
      url: "morpheus-file-preview://document/token/docs/index.html",
    },
  );
});

test("normalizeBrowserUrl rejects protocols outside the Browser allowlist", () => {
  for (const target of ["custom-scheme:foo", "data:text/html,hello"]) {
    assert.deepEqual(normalizeBrowserUrl(target), {
      ok: false,
      reason: "Only HTTP, HTTPS, and approved local documents can be opened.",
    });
  }
});

test("normalizeBrowserUrl rejects empty and invalid targets", () => {
  assert.equal(normalizeBrowserUrl(" ").ok, false);
  assert.equal(normalizeBrowserUrl("http://").ok, false);
});
