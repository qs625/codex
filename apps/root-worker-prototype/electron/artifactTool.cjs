// Client-side `publish_artifact` dynamic tool.
//
// Artifact publishing is no longer a server tool: the client declares this
// tool on `thread/start`, the model calls it, and the renderer displays the
// result. Durability is owned by the app-server: the
// `dynamic_tool_call_response` event is persisted in limited history mode, and
// the renderer rebuilds the artifact card from that `dynamicToolCall` item, so
// artifacts survive a restart without any client-side store.

// This module is imported by both the Electron main process and the renderer
// bundle, so it must not depend on Node-only globals. In particular the
// renderer runs with `nodeIntegration: false`, so `Buffer` is unavailable:
// UTF-8 work below uses the web-standard `TextEncoder`/`TextDecoder`, which
// both Node and Chromium provide.
//
// Durability note: the renderer rebuilds the artifact card from
// `item.arguments`, so a persisted `dynamic_tool_call_response` MUST retain the
// original call arguments. If upstream trimming ever strips `arguments`, the
// artifact card silently disappears after a restart.

const ARTIFACT_TOOL_NAME = "publish_artifact";

const ARTIFACT_TOOL_DESCRIPTION =
  "Publish a declarative conversation artifact as a typed UI item. This is for artifact/UI publishing, not runtime inspection or runtime control.";

const ARTIFACT_INPUT_SCHEMA = {
  type: "object",
  additionalProperties: false,
  required: ["title", "source"],
  properties: {
    title: {
      type: "string",
      description: "Short artifact title shown in the conversation.",
    },
    source: {
      description:
        "Artifact source. Use inline for small content and url for browser-backed artifacts.",
      anyOf: [
        {
          type: "object",
          additionalProperties: false,
          required: ["type", "content", "mimeType"],
          properties: {
            type: { type: "string", enum: ["inline"] },
            content: {
              type: "string",
              description: "Inline artifact content.",
            },
            mimeType: {
              type: "string",
              description:
                "Artifact MIME type, such as text/html or image/svg+xml.",
            },
            language: {
              type: "string",
              description:
                "Optional source language label for code-like artifacts.",
            },
          },
        },
        {
          type: "object",
          additionalProperties: false,
          required: ["type", "url"],
          properties: {
            type: { type: "string", enum: ["url"] },
            url: {
              type: "string",
              description:
                "HTTP or HTTPS URL to display as the artifact target.",
            },
            mimeType: {
              type: "string",
              description: "Optional MIME type for the URL-backed artifact.",
            },
            fallbackContent: {
              type: "string",
              description:
                "Optional bounded fallback text shown when the URL cannot be previewed.",
            },
          },
        },
      ],
    },
  },
};

function buildArtifactDynamicTool() {
  return {
    name: ARTIFACT_TOOL_NAME,
    description: ARTIFACT_TOOL_DESCRIPTION,
    inputSchema: ARTIFACT_INPUT_SCHEMA,
  };
}

function isArtifactToolCall(request) {
  return (
    request?.method === "item/tool/call" &&
    request?.params?.tool === ARTIFACT_TOOL_NAME &&
    (request?.params?.namespace ?? null) === null
  );
}

function boundedString(value, maxChars) {
  if (typeof value !== "string") return "";
  return value.length > maxChars ? value.slice(0, maxChars) : value;
}

function nonEmptyString(value, maxChars) {
  const text = boundedString(value, maxChars).trim();
  return text.length > 0 ? text : null;
}

const MAX_TITLE_CHARS = 120;
const MAX_MIME_TYPE_CHARS = 100;
const MAX_LANGUAGE_CHARS = 40;
const MAX_URL_CHARS = 2048;
// Matches the server-side tool this replaced: inline content is bounded so a
// model cannot push an unbounded payload through IPC into renderer state.
const MAX_INLINE_CONTENT_BYTES = 256 * 1024;

/**
 * Truncate to at most `maxBytes` UTF-8 bytes without splitting a character.
 *
 * Encodes once and walks back at most 3 bytes to drop a partial trailing
 * code point, so this stays O(n) on the Electron main thread. A per-character
 * re-encode loop would be O(n^2) and freeze the app on large non-ASCII input.
 */
function truncateUtf8(value, maxBytes) {
  if (typeof value !== "string") return { text: "", truncated: false };
  const bytes = new TextEncoder().encode(value);
  if (bytes.length <= maxBytes) {
    return { text: value, truncated: false };
  }
  let end = maxBytes;
  // If the byte at the cut is a continuation byte (0b10xxxxxx), the code point
  // it belongs to started before the cut and is incomplete. Back up to that
  // code point's lead byte and exclude it, so the result is whole characters.
  if ((bytes[end] & 0xc0) === 0x80) {
    while (end > 0 && (bytes[end] & 0xc0) === 0x80) {
      end -= 1;
    }
  }
  // `ignoreBOM: true` keeps a leading U+FEFF instead of stripping it, matching
  // the previous `Buffer#toString("utf8")` behavior so the truncated text
  // stays an exact prefix of the input.
  return {
    text: new TextDecoder("utf-8", { ignoreBOM: true }).decode(
      bytes.subarray(0, end),
    ),
    truncated: true,
  };
}

/**
 * Normalize a raw `publish_artifact` argument object into the shape the
 * renderer renders. Returns `{ artifact }` on success or `{ error }` with a
 * short, user-safe message.
 */
function normalizeArtifactArguments(args) {
  if (!args || typeof args !== "object" || Array.isArray(args)) {
    return { error: "publish_artifact expects an object argument" };
  }

  const title = nonEmptyString(args.title, MAX_TITLE_CHARS);
  if (!title) {
    return { error: "publish_artifact requires a non-empty title" };
  }

  const source = args.source;
  if (!source || typeof source !== "object" || Array.isArray(source)) {
    return { error: "publish_artifact requires a source object" };
  }

  if (source.type === "inline") {
    if (typeof source.content !== "string") {
      return { error: "inline artifact requires string content" };
    }
    const mimeType = nonEmptyString(source.mimeType, MAX_MIME_TYPE_CHARS);
    if (!mimeType) {
      return { error: "inline artifact requires a mimeType" };
    }
    const { text: content, truncated } = truncateUtf8(
      source.content,
      MAX_INLINE_CONTENT_BYTES,
    );
    return {
      artifact: {
        title,
        source: {
          type: "inline",
          content,
          mimeType,
          ...(typeof source.language === "string" && source.language.trim()
            ? { language: boundedString(source.language, MAX_LANGUAGE_CHARS) }
            : {}),
          ...(truncated ? { truncated: true } : {}),
        },
        mimeType,
        content,
        ...(truncated ? { truncated: true } : {}),
      },
    };
  }

  if (source.type === "url") {
    const url = nonEmptyString(source.url, MAX_URL_CHARS);
    if (!url || !/^https?:\/\//i.test(url)) {
      return { error: "url artifact requires an http(s) url" };
    }
    const mimeType =
      nonEmptyString(source.mimeType, MAX_MIME_TYPE_CHARS) ?? "text/uri-list";
    // Fallback text travels over the same IPC path as inline content, so it
    // needs the same bound; the removed server tool capped it as well.
    const fallback = truncateUtf8(
      typeof source.fallbackContent === "string" ? source.fallbackContent : "",
      MAX_INLINE_CONTENT_BYTES,
    );
    const fallbackContent =
      typeof source.fallbackContent === "string" ? fallback.text : undefined;
    const truncated = fallbackContent !== undefined && fallback.truncated;
    return {
      artifact: {
        title,
        source: {
          type: "url",
          url,
          mimeType,
          ...(fallbackContent !== undefined ? { fallbackContent } : {}),
          ...(truncated ? { truncated: true } : {}),
        },
        mimeType,
        content: fallbackContent ?? "",
        ...(truncated ? { truncated: true } : {}),
      },
    };
  }

  return { error: "publish_artifact source.type must be 'inline' or 'url'" };
}

/**
 * Build the DynamicToolResponse body for a failed artifact call. The model
 * gets a typed, non-empty failure so the turn cannot stall on a silent error.
 */
function buildArtifactErrorResponse(message) {
  return {
    success: false,
    contentItems: [{ type: "inputText", text: message }],
  };
}

function buildArtifactSuccessResponse() {
  return {
    success: true,
    contentItems: [
      {
        type: "inputText",
        text: "Artifact displayed to the user.",
      },
    ],
  };
}

module.exports = {
  ARTIFACT_TOOL_NAME,
  buildArtifactDynamicTool,
  buildArtifactErrorResponse,
  buildArtifactSuccessResponse,
  isArtifactToolCall,
  normalizeArtifactArguments,
};
