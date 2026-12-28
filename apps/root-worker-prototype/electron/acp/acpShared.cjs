"use strict";

const DEFAULT_PROMPT_IDLE_MS = 600_000;

function nowMs(now = Date.now) {
  return typeof now === "function" ? now() : Date.now();
}

function nowSeconds(now = Date.now) {
  return Math.floor(nowMs(now) / 1000);
}

module.exports = {
  DEFAULT_PROMPT_IDLE_MS,
  nowMs,
  nowSeconds,
};
