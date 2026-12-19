"use strict";

function okResult(payload) {
  return {
    isError: false,
    content: [{ type: "text", text: JSON.stringify({ ok: true, ...payload }) }],
    structuredContent: { ok: true, ...payload },
  };
}

function errorResult(code, message) {
  return {
    isError: true,
    content: [{ type: "text", text: JSON.stringify({ ok: false, error: { code, message } }) }],
    structuredContent: { ok: false, error: { code, message } },
  };
}

module.exports = { errorResult, okResult };
