const test = require("node:test");
const assert = require("node:assert/strict");

const {
  browserTargetCandidate,
  isAllowedBrowserProtocol,
} = require("./browserUrlTarget.cjs");

test("browserTargetCandidate adds a scheme and defaults local hosts to http", () => {
  assert.equal(browserTargetCandidate("example.com"), "https://example.com");
  assert.equal(
    browserTargetCandidate("localhost:5173/debug"),
    "http://localhost:5173/debug",
  );
  assert.equal(
    browserTargetCandidate("127.0.0.1:3000"),
    "http://127.0.0.1:3000",
  );
  assert.equal(
    browserTargetCandidate("[::1]:5173"),
    "http://[::1]:5173",
  );
  assert.equal(
    browserTargetCandidate("app.localhost:5173"),
    "http://app.localhost:5173",
  );
  assert.equal(
    browserTargetCandidate("user@localhost:5173"),
    "http://user@localhost:5173",
  );
});

test("browserTargetCandidate keeps explicit schemes and repairs scheme-like host:port", () => {
  assert.equal(
    browserTargetCandidate("https://example.com/docs"),
    "https://example.com/docs",
  );
  assert.equal(
    browserTargetCandidate("file:///tmp/index.html"),
    "file:///tmp/index.html",
  );
  assert.equal(
    browserTargetCandidate("localhost:5173"),
    "http://localhost:5173",
  );
});

test("isAllowedBrowserProtocol allows only the Browser protocol set", () => {
  for (const protocol of [
    "http:",
    "https:",
    "file:",
    "morpheus-file-preview:",
  ]) {
    assert.equal(isAllowedBrowserProtocol(protocol), true);
  }
  for (const protocol of ["data:", "custom-scheme:", "about:", "javascript:"]) {
    assert.equal(isAllowedBrowserProtocol(protocol), false);
  }
});
