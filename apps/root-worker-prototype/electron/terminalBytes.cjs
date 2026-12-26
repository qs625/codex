// Byte helpers shared by the Electron main process and the browser renderer.
//
// The renderer runs with `nodeIntegration: false` (no `Buffer`), so base64
// encoding/decoding goes through the web-standard `atob`/`btoa`. When Node's
// `Buffer` is present the helpers keep returning Buffers and concatenate via
// `Buffer.concat`, so the main-process behavior (and its tests) stay identical.

function hasBuffer() {
  return typeof Buffer !== "undefined" && typeof Buffer.from === "function";
}

function isBytes(value) {
  // `ArrayBuffer.isView` is realm-safe (a Uint8Array created in another
  // realm still counts), and Node's Buffer is a Uint8Array view too. Exclude
  // the other typed-array views: the helpers only accept byte arrays.
  if (!ArrayBuffer.isView(value)) {
    return false;
  }
  const tag = Object.prototype.toString.call(value);
  return tag === "[object Uint8Array]" || tag === "[object Buffer]";
}

function allocBytes(length = 0) {
  const size = Number.isInteger(length) && length > 0 ? length : 0;
  return hasBuffer() ? Buffer.alloc(size) : new Uint8Array(size);
}

function fromBase64(base64) {
  if (typeof base64 !== "string" || base64.length === 0) {
    return allocBytes(0);
  }
  const binary = atob(base64);
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index);
  }
  return hasBuffer()
    ? Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength)
    : bytes;
}

function toBase64(bytes) {
  if (!isBytes(bytes) || bytes.length === 0) {
    return "";
  }
  if (hasBuffer() && Buffer.isBuffer(bytes)) {
    return bytes.toString("base64");
  }
  let binary = "";
  const chunkSize = 0x8000;
  for (let index = 0; index < bytes.length; index += chunkSize) {
    const chunk = bytes.subarray(index, index + chunkSize);
    binary += String.fromCharCode.apply(null, chunk);
  }
  return btoa(binary);
}

function concatBytes(chunks, totalLength) {
  const list = Array.isArray(chunks) ? chunks : [];
  const length = Number.isInteger(totalLength)
    ? totalLength
    : list.reduce((sum, chunk) => sum + chunk.length, 0);
  if (hasBuffer()) {
    return Buffer.concat(list, length);
  }
  const out = new Uint8Array(length);
  let offset = 0;
  for (const chunk of list) {
    out.set(chunk, offset);
    offset += chunk.length;
  }
  return out;
}

function indexOfByte(bytes, byte) {
  if (!isBytes(bytes) || bytes.length === 0) {
    return -1;
  }
  return bytes.indexOf(byte);
}

function toBytes(value) {
  if (isBytes(value)) {
    return value;
  }
  if (typeof value === "string") {
    const encoded = new TextEncoder().encode(value);
    return hasBuffer()
      ? Buffer.from(encoded.buffer, encoded.byteOffset, encoded.byteLength)
      : encoded;
  }
  if (Array.isArray(value)) {
    return Uint8Array.from(value);
  }
  return allocBytes(0);
}

module.exports = {
  allocBytes,
  concatBytes,
  fromBase64,
  indexOfByte,
  isBytes,
  toBase64,
  toBytes,
};
