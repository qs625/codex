"use strict";

function okResult(payload) {
  // Spread first so a payload's own `ok` key cannot flip the success flag.
  const merged = { ...payload, ok: true };
  return {
    isError: false,
    content: [{ type: "text", text: JSON.stringify(merged) }],
    structuredContent: merged,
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
