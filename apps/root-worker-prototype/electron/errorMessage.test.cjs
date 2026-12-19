const { test } = require("node:test");
const assert = require("node:assert/strict");

const { errorMessage } = require("./errorMessage.cjs");

test("returns the message of an Error", () => {
  assert.equal(errorMessage(new Error("boom")), "boom");
});

test("preserves an empty Error message", () => {
  assert.equal(errorMessage(new Error("")), "");
});

test("falls back to String for non-Error values", () => {
  assert.equal(errorMessage("plain"), "plain");
  assert.equal(errorMessage(42), "42");
  assert.equal(errorMessage(null), "null");
  assert.equal(errorMessage(undefined), "undefined");
});

test("uses String instead of an arbitrary message property for non-Errors", () => {
  const value = { message: "not-an-error", toString: () => "custom" };
  assert.equal(errorMessage(value), "custom");
});

test("supports subclasses of Error", () => {
  class CustomError extends Error {}
  assert.equal(errorMessage(new CustomError("custom")), "custom");
});
