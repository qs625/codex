"use strict";

function trimmed(value) {
  return typeof value === "string" && value.trim() ? value.trim() : "";
}

function nullableTrimmed(value) {
  return typeof value === "string" && value.trim() ? value.trim() : null;
}

function boundedTrimmed(value, maxChars) {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  if (!trimmed || trimmed.length > maxChars) return null;
  return trimmed;
}

function typedError(code, message, extra = {}) {
  return { ok: false, code, message, ...extra };
}

module.exports = {
  boundedTrimmed,
  nullableTrimmed,
  trimmed,
  typedError,
};
