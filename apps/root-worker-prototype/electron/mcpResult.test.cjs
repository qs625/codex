"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");

const { errorResult, okResult } = require("./mcpResult.cjs");

test("okResult always reports ok true even when the payload carries ok: false", () => {
  const result = okResult({ ok: false, value: 1 });
  assert.equal(result.isError, false);
  assert.deepEqual(result.structuredContent, { ok: true, value: 1 });
  assert.deepEqual(JSON.parse(result.content[0].text), { ok: true, value: 1 });
});

test("errorResult carries the typed error and ok false", () => {
  const result = errorResult("bad_input", "nope");
  assert.equal(result.isError, true);
  assert.deepEqual(result.structuredContent, {
    ok: false,
    error: { code: "bad_input", message: "nope" },
  });
});
