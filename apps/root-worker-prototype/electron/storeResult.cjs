"use strict";

function storeError(code, message) {
  return { ok: false, error: { code, message } };
}

function defaultGenerateId() {
  return require("node:crypto").randomUUID();
}

module.exports = { defaultGenerateId, storeError };
