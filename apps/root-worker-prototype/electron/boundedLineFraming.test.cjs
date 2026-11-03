"use strict";

const assert = require("node:assert/strict");
const test = require("node:test");
const {
  appendBoundedLineFrames,
} = require("./boundedLineFraming.cjs");

test("bounded framing accepts multiple individually bounded frames in one chunk", () => {
  const first = Buffer.alloc(150 * 1024, "a");
  const second = Buffer.alloc(150 * 1024, "b");
  const chunk = Buffer.concat([first, Buffer.from("\n"), second, Buffer.from("\n")]);
  const result = appendBoundedLineFrames(
    Buffer.alloc(0),
    chunk,
    256 * 1024,
    "oversized",
  );
  assert.equal(result.frames.length, 2);
  assert.equal(result.frames[0].length, first.length);
  assert.equal(result.frames[1].length, second.length);
  assert.equal(result.remainder.length, 0);
});

test("bounded framing rejects a single or unterminated oversized frame", () => {
  assert.throws(
    () =>
      appendBoundedLineFrames(
        Buffer.alloc(0),
        Buffer.concat([Buffer.alloc(256 * 1024 + 1), Buffer.from("\n")]),
        256 * 1024,
        "oversized",
      ),
    /oversized/,
  );
  assert.throws(
    () =>
      appendBoundedLineFrames(
        Buffer.alloc(128 * 1024),
        Buffer.alloc(128 * 1024 + 1),
        256 * 1024,
        "oversized",
      ),
    /oversized/,
  );
});
