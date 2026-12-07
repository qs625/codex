"use strict";

// Text replies to Feishu/Lark inbound inputs, via the same local `lark-cli`
// the `morpheus-lark-mcp` server uses.
//
// Sending identity is fixed per process from `LARK_AS` (default `bot`), mirroring
// `mcp-servers/lark/src/cli.rs`: tool arguments can never choose an identity.
// The body is always passed as JSON `--content` (never `--text`), so a body
// starting with `@` cannot be reinterpreted as a file path.

const { execFile } = require("node:child_process");
const { promisify } = require("node:util");

const execFileAsync = promisify(execFile);
const REPLY_TIMEOUT_MS = 30_000;
// Keep argv bounded: the same 256KB ceiling publish_artifact uses for inline
// content, measured in UTF-8 bytes.
const MAX_REPLY_TEXT_BYTES = 256 * 1024;

function resolveLarkIdentity(raw = process.env.LARK_AS) {
  return String(raw ?? "").trim() === "user" ? "user" : "bot";
}

function buildLarkReplyArgv({ messageId, text, identity }) {
  return [
    "im",
    "+messages-reply",
    "--as",
    resolveLarkIdentity(identity),
    "--format",
    "json",
    "--message-id",
    messageId,
    "--content",
    JSON.stringify({ text }),
  ];
}

async function sendLarkTextReply({ messageId, text, run = execFileAsync }) {
  if (typeof messageId !== "string" || !messageId) {
    return { ok: false, error: { code: "input_not_found", message: "Missing Lark message id." } };
  }
  if (typeof text !== "string" || !text.trim()) {
    return { ok: false, error: { code: "invalid_arguments", message: "Lark text reply cannot be empty." } };
  }
  if (Buffer.byteLength(text, "utf8") > MAX_REPLY_TEXT_BYTES) {
    return {
      ok: false,
      error: {
        code: "invalid_arguments",
        message: `Lark text reply exceeds ${MAX_REPLY_TEXT_BYTES} bytes.`,
      },
    };
  }
  try {
    await run("lark-cli", buildLarkReplyArgv({ messageId, text }), {
      timeout: REPLY_TIMEOUT_MS,
      maxBuffer: 1024 * 1024,
    });
    return { ok: true };
  } catch (error) {
    const stderr =
      typeof error?.stderr === "string" && error.stderr.trim()
        ? error.stderr.trim()
        : error instanceof Error
          ? error.message
          : String(error);
    return {
      ok: false,
      error: { code: "unavailable", message: `Lark reply failed: ${stderr}` },
    };
  }
}

module.exports = {
  MAX_REPLY_TEXT_BYTES,
  REPLY_TIMEOUT_MS,
  buildLarkReplyArgv,
  resolveLarkIdentity,
  sendLarkTextReply,
};
