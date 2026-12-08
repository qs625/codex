"use strict";

// Text replies to Feishu/Lark inbound inputs, via the same local `lark-cli`
// the `morpheus-lark-mcp` server uses.
//
// Sending identity is fixed per process from `LARK_AS` (default `bot`), mirroring
// `mcp-servers/lark/src/cli.rs`: tool arguments can never choose an identity.
// Text bodies go through JSON `--content` (never `--text`). Post bodies are
// re-serialized from parsed JSON, and markdown bodies that would collide with
// lark-cli's `@file`/`-` (stdin) semantics are rewritten to post JSON, so a
// model-supplied body can never be reinterpreted as a local file read.

const { execFile } = require("node:child_process");
const { promisify } = require("node:util");

const execFileAsync = promisify(execFile);
const REPLY_TIMEOUT_MS = 30_000;
// Keep argv bounded: the same 256KB ceiling publish_artifact uses for inline
// content, measured in UTF-8 bytes.
const MAX_REPLY_TEXT_BYTES = 256 * 1024;
// Feishu caps idempotency keys at 50 characters.
const MAX_IDEMPOTENCY_KEY_CHARS = 50;
// lark-cli's `--msg-type` accepts exactly these values; anything else is a bug
// (or an attempt to smuggle a flag) and is rejected at the tool boundary.
const LARK_MSG_TYPES = new Set([
  "text",
  "post",
  "image",
  "file",
  "audio",
  "media",
  "interactive",
  "share_chat",
  "share_user",
]);

function resolveLarkIdentity(raw = process.env.LARK_AS) {
  return String(raw ?? "").trim() === "user" ? "user" : "bot";
}

/// Build the `lark-cli im +messages-reply` argv for one reply content shape.
///
/// The body always rides a dedicated lark-cli flag (`--content` JSON for text,
/// `--markdown`, `--msg-type post --content`, or a media flag); we never build
/// a shell string. Identity is fixed to `LARK_AS` and cannot be overridden by
/// tool arguments.
function buildLarkReplyArgv({
  messageId,
  text,
  markdown,
  content,
  msgType,
  attachments,
  image,
  file,
  video,
  videoCover,
  audio,
  replyInThread,
  idempotencyKey,
  identity,
}) {
  const argv = [
    "im",
    "+messages-reply",
    "--as",
    resolveLarkIdentity(identity),
    "--format",
    "json",
    "--message-id",
    messageId,
  ];
  if (typeof markdown === "string") {
    // `--markdown` treats a leading `@` as a file path and a bare `-` as stdin.
    // Rather than let a body be reinterpreted as a file read, convert those to
    // the equivalent post JSON (`{zh_cn:{content:[[{tag:"md",text}]]}}`) that
    // lark-cli itself emits for markdown, keeping the body inside `--content`.
    if (markdown.startsWith("@") || markdown === "-") {
      argv.push(
        "--msg-type",
        "post",
        "--content",
        JSON.stringify({ zh_cn: { content: [[{ tag: "md", text: markdown }]] } }),
      );
    } else {
      argv.push("--markdown", markdown);
    }
  } else if (typeof content === "string") {
    // `content` is already canonical JSON (see `normalizeLarkReplyBody`), so it
    // always begins with `{` and can never be read as `@file`/stdin.
    argv.push("--msg-type", msgType || "post", "--content", content);
  } else if (typeof image === "string") {
    argv.push("--image", image);
  } else if (typeof file === "string") {
    argv.push("--file", file);
  } else if (typeof video === "string") {
    argv.push("--video", video, "--video-cover", videoCover);
  } else if (typeof audio === "string") {
    argv.push("--audio", audio);
  } else {
    // Default to the JSON text body; never `--text`, so a leading `@` cannot be
    // reinterpreted as a file path.
    argv.push("--content", JSON.stringify({ text }));
  }
  if (Array.isArray(attachments)) {
    for (const key of attachments) {
      if (typeof key === "string" && key) {
        argv.push("--attachment", key);
      }
    }
  }
  if (replyInThread === true) {
    argv.push("--reply-in-thread");
  }
  if (typeof idempotencyKey === "string" && idempotencyKey) {
    argv.push("--idempotency-key", idempotencyKey);
  }
  return argv;
}

/// Send one Lark reply. `body` is the normalized reply content (see
/// `normalizeLarkReplyBody`); `run` is injectable for tests.
async function sendLarkReply({ messageId, body, replyInThread, idempotencyKey, run = execFileAsync }) {
  if (typeof messageId !== "string" || !messageId) {
    return { ok: false, error: { code: "input_not_found", message: "Missing Lark message id." } };
  }
  const normalized = normalizeLarkReplyBody(body);
  if (!normalized.ok) {
    return normalized;
  }
  if (
    typeof idempotencyKey === "string" &&
    idempotencyKey.length > MAX_IDEMPOTENCY_KEY_CHARS
  ) {
    return {
      ok: false,
      error: {
        code: "invalid_arguments",
        message: `Lark idempotency key exceeds ${MAX_IDEMPOTENCY_KEY_CHARS} characters.`,
      },
    };
  }
  try {
    await run("lark-cli", buildLarkReplyArgv({
      messageId,
      ...normalized.argvFields,
      replyInThread,
      idempotencyKey,
    }), {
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

/// Validate and flatten a reply body into the flag fields `buildLarkReplyArgv`
/// consumes. Mirrors the tool's discriminated union; returns a typed error for
/// missing/oversized fields and unsupported local media paths.
function normalizeLarkReplyBody(body) {
  if (!body || typeof body !== "object") {
    return typedError("invalid_arguments", "Lark reply body is required.");
  }
  switch (body.type) {
    case "text": {
      if (typeof body.text !== "string" || !body.text.trim()) {
        return typedError("invalid_arguments", "Lark text reply cannot be empty.");
      }
      if (hasAttachments(body)) {
        return typedError(
          "invalid_arguments",
          "Lark attachments are only valid on post content; text replies cannot carry attachments.",
        );
      }
      return boundedText({ text: body.text });
    }
    case "markdown": {
      if (typeof body.markdown !== "string" || !body.markdown.trim()) {
        return typedError("invalid_arguments", "Lark markdown reply cannot be empty.");
      }
      if (hasAttachments(body)) {
        return typedError(
          "invalid_arguments",
          "Lark attachments are only valid on post content; markdown replies cannot carry attachments.",
        );
      }
      return boundedText({ markdown: body.markdown });
    }
    case "post": {
      if (typeof body.content !== "string" || !body.content.trim()) {
        return typedError("invalid_arguments", "Lark post reply requires content JSON.");
      }
      // Never pass the model's raw string to `--content`: lark-cli interprets a
      // leading `@` as a local file read and `-` as stdin, which would let a
      // prompt-injected post exfiltrate local files. Parse and re-serialize so
      // the argv always carries canonical JSON beginning with `{`.
      let parsed;
      try {
        parsed = JSON.parse(body.content);
      } catch {
        return typedError("invalid_arguments", "Lark post content must be valid JSON.");
      }
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
        return typedError("invalid_arguments", "Lark post content must be a JSON object.");
      }
      const canonical = JSON.stringify(parsed);
      if (Buffer.byteLength(canonical, "utf8") > MAX_REPLY_TEXT_BYTES) {
        return typedError(
          "invalid_arguments",
          `Lark post content exceeds ${MAX_REPLY_TEXT_BYTES} bytes.`,
        );
      }
      const msgType =
        typeof body.msgType === "string" && body.msgType ? body.msgType : "post";
      if (!LARK_MSG_TYPES.has(msgType)) {
        return typedError(
          "invalid_arguments",
          `Lark post msgType must be one of ${[...LARK_MSG_TYPES].join(", ")}.`,
        );
      }
      const attachmentResult = normalizeAttachmentKeys(body.attachments);
      if (!attachmentResult.ok) {
        return attachmentResult;
      }
      const attachments = attachmentResult.keys;
      if (attachments && attachments.length > 0 && msgType !== "post") {
        // `--attachment` only populates a post's attachment zone; pairing it with
        // another msgType would be rejected by lark-cli as a generic "unavailable".
        return typedError(
          "invalid_arguments",
          "Lark attachments require msgType 'post'.",
        );
      }
      return {
        ok: true,
        argvFields: {
          content: canonical,
          msgType,
          attachments,
        },
      };
    }
    case "image":
      return mediaField("image", body.image, body);
    case "file":
      return mediaField("file", body.file, body);
    case "video": {
      if (typeof body.videoCover !== "string" || !body.videoCover.trim()) {
        return typedError("invalid_arguments", "Lark video reply requires a video cover.");
      }
      const video = mediaField("video", body.video, body);
      if (!video.ok) return video;
      const cover = mediaField("videoCover", body.videoCover, body);
      if (!cover.ok) return cover;
      return {
        ok: true,
        argvFields: { video: body.video, videoCover: body.videoCover },
      };
    }
    case "audio":
      return mediaField("audio", body.audio, body);
    default:
      return typedError("invalid_arguments", "Unsupported Lark reply content type.");
  }
}

function boundedText(fields) {
  const value = fields.text ?? fields.markdown ?? "";
  if (Buffer.byteLength(value, "utf8") > MAX_REPLY_TEXT_BYTES) {
    return typedError(
      "invalid_arguments",
      `Lark reply exceeds ${MAX_REPLY_TEXT_BYTES} bytes.`,
    );
  }
  return { ok: true, argvFields: fields };
}

/// Media flags accept an uploaded key (`img_`/`file_`) or an http(s) URL. Local
/// paths are rejected with a typed `unsupported_content`: lark-cli only reads
/// paths relative to its own cwd (or the `/tmp`, `~/files` roots), and the
/// Electron process cwd is not the user's directory, so a renderer path would
/// silently resolve to the wrong place. Upload first and pass the key instead.
function mediaField(field, value, body) {
  if (typeof value !== "string" || !value.trim()) {
    return typedError("invalid_arguments", `Lark ${field} reply requires a value.`);
  }
  if (hasAttachments(body)) {
    return typedError(
      "invalid_arguments",
      "Lark attachments are only valid on post content; media replies cannot carry attachments.",
    );
  }
  if (value.startsWith("img_") || value.startsWith("file_") || isHttpUrl(value)) {
    return { ok: true, argvFields: { [field]: value } };
  }
  return typedError(
    "unsupported_content",
    `Lark ${field} accepts an uploaded key (img_/file_) or an http(s) URL; local file paths are not supported. Upload the file first and pass its key.`,
  );
}

function isHttpUrl(value) {
  try {
    const url = new URL(value);
    return url.protocol === "http:" || url.protocol === "https:";
  } catch {
    return false;
  }
}

function normalizeAttachmentKeys(attachments) {
  if (!Array.isArray(attachments)) {
    return { ok: true, keys: undefined };
  }
  const keys = [];
  for (const key of attachments) {
    if (typeof key !== "string" || !key) {
      return typedError("invalid_arguments", "Lark attachment keys must be non-empty strings.");
    }
    // lark-cli only accepts uploaded file keys here; anything else (path, @file,
    // flag-looking token) is rejected up front instead of after a spawn.
    if (!key.startsWith("file_")) {
      return typedError(
        "invalid_arguments",
        "Lark attachment keys must be uploaded file keys (file_xxx).",
      );
    }
    keys.push(key);
  }
  return { ok: true, keys };
}

function hasAttachments(body) {
  return Array.isArray(body.attachments) && body.attachments.length > 0;
}

function typedError(code, message) {
  return { ok: false, error: { code, message } };
}

/// Back-compat shim: plain text reply. Kept because the reply card's resend path
/// and older callers use it.
async function sendLarkTextReply({ messageId, text, run = execFileAsync }) {
  return sendLarkReply({ messageId, body: { type: "text", text }, run });
}

module.exports = {
  MAX_IDEMPOTENCY_KEY_CHARS,
  MAX_REPLY_TEXT_BYTES,
  REPLY_TIMEOUT_MS,
  buildLarkReplyArgv,
  normalizeLarkReplyBody,
  resolveLarkIdentity,
  sendLarkReply,
  sendLarkTextReply,
};
