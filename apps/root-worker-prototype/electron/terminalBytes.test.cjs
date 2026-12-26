const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const bytes = require("./terminalBytes.cjs");

function browserBytesModule() {
  const source = readFileSync(join(__dirname, "terminalBytes.cjs"), "utf8");
  const sandbox = {
    module: { exports: {} },
    exports: {},
    atob: (value) => Buffer.from(value, "base64").toString("binary"),
    btoa: (value) => Buffer.from(value, "binary").toString("base64"),
    TextEncoder,
  };
  vm.createContext(sandbox);
  vm.runInContext(source, sandbox);
  return sandbox.module.exports;
}

test("base64 round trips binary bytes including split UTF-8 sequences", () => {
  const raw = Uint8Array.from([0xf0, 0x9f, 0x92, 0xa9, 0x00, 0xff]);
  const encoded = bytes.toBase64(raw);
  assert.equal(encoded, Buffer.from(raw).toString("base64"));
  assert.deepEqual(Array.from(bytes.fromBase64(encoded)), Array.from(raw));
  assert.equal(bytes.fromBase64("").length, 0);
  assert.equal(bytes.fromBase64(null).length, 0);
});

test("concatBytes materializes chunks and honors an explicit total length", () => {
  const a = Uint8Array.from([1, 2]);
  const b = Uint8Array.from([3, 4, 5]);
  assert.deepEqual(Array.from(bytes.concatBytes([a, b])), [1, 2, 3, 4, 5]);
  assert.deepEqual(Array.from(bytes.concatBytes([a, b], 4)), [1, 2, 3, 4]);
  assert.equal(bytes.concatBytes([], 0).length, 0);
});

test("indexOfByte and toBytes handle byte and string inputs", () => {
  const data = Uint8Array.from([0x41, 0x0d, 0x0a, 0x42]);
  assert.equal(bytes.indexOfByte(data, 0x0d), 1);
  assert.equal(bytes.indexOfByte(data, 0x7a), -1);
  assert.equal(bytes.indexOfByte(Uint8Array.from([]), 0x0d), -1);
  assert.deepEqual(Array.from(bytes.toBytes("hi")), Array.from(Buffer.from("hi")));
  assert.deepEqual(Array.from(bytes.toBytes(data)), [0x41, 0x0d, 0x0a, 0x42]);
  assert.equal(bytes.toBytes(null).length, 0);
});

test("the browser build has no Buffer dependency and still encodes/decodes", () => {
  const browserBytes = browserBytesModule();
  const raw = Uint8Array.from([0xf0, 0x9f, 0x92, 0xa9, 0x00, 0xff]);
  const encoded = browserBytes.toBase64(raw);
  assert.equal(encoded, Buffer.from(raw).toString("base64"));
  const decoded = browserBytes.fromBase64(encoded);
  assert.equal(ArrayBuffer.isView(decoded), true);
  assert.equal(Buffer.isBuffer(decoded), false);
  assert.deepEqual(Array.from(decoded), Array.from(raw));
  const joined = browserBytes.concatBytes([decoded, decoded]);
  assert.equal(joined.length, raw.length * 2);
  assert.equal(Buffer.isBuffer(joined), false);
  assert.equal(browserBytes.indexOfByte(joined, 0x00), 4);
});
