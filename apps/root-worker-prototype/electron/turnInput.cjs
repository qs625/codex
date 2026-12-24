const { composerFileInputs } = require("./composerFiles.cjs");
const policy = require("../shared/composerFilePolicy.json");

const IMAGE_FILE_LIMIT_MIB = policy.imageFileMaxBytes / 1048576;
const IMAGE_BATCH_LIMIT_MIB = policy.imageBatchMaxBytes / 1048576;

function buildTurnInput(payload) {
  const files = composerFileInputs(payload.files);
  const input = [];

  for (const skill of payload.skills ?? []) {
    if (!skill?.name || !skill?.path) {
      continue;
    }
    input.push({
      type: "skill",
      name: skill.name,
      path: skill.path,
    });
  }

  if (payload.text.trim()) {
    input.push({
      type: "text",
      text: payload.text.trim(),
      text_elements: [],
    });
  }

  for (const annotation of payload.annotations ?? []) {
    input.push(normalizeConversationAnnotation(annotation, payload.threadId));
  }

  input.push(...files);

  const images = payload.images ?? [];
  if (!Array.isArray(images)) {
    throw new TypeError("Images must be an array.");
  }
  let imageCount = 0;
  let totalImageBytes = 0;
  for (const item of files) {
    if (item.type !== "image") continue;
    imageCount += 1;
    totalImageBytes += dataUrlByteLength(item.url);
  }
  for (const image of images) {
    if (!image?.bytes || !image?.mimeType) {
      continue;
    }
    const byteLength = imageByteLength(image.bytes);
    if (typeof image.mimeType !== "string" || image.mimeType.length > 100) {
      throw new TypeError("An attached image has an invalid MIME type.");
    }
    imageCount += 1;
    if (imageCount > policy.maxImages) {
      throw new Error(
        `Too many images attached. Remove some images or send them in smaller batches.`,
      );
    }
    if (byteLength > policy.imageFileMaxBytes) {
      throw new Error(
        `${image.name || "image"}: images must be ${IMAGE_FILE_LIMIT_MIB} MiB or smaller. Remove it or select a smaller image.`,
      );
    }
    totalImageBytes += byteLength;
    if (totalImageBytes > policy.imageBatchMaxBytes) {
      throw new Error(
        `Attached images exceed ${IMAGE_BATCH_LIMIT_MIB} MiB in total. Remove images or select smaller images.`,
      );
    }
    input.push({
      type: "image",
      url: `data:${image.mimeType};base64,${Buffer.from(image.bytes).toString("base64")}`,
    });
  }

  return input;
}

function imageByteLength(bytes) {
  if (bytes instanceof ArrayBuffer) return bytes.byteLength;
  if (ArrayBuffer.isView(bytes)) return bytes.byteLength;
  throw new TypeError("An attached image has an invalid byte payload.");
}

function dataUrlByteLength(url) {
  const marker = ";base64,";
  const index = typeof url === "string" ? url.indexOf(marker) : -1;
  if (index === -1) return 0;
  const payload = url.slice(index + marker.length);
  const padding = payload.endsWith("==") ? 2 : payload.endsWith("=") ? 1 : 0;
  return Math.max(0, Math.floor((payload.length * 3) / 4) - padding);
}

function normalizeConversationAnnotation(annotation, threadId) {
  if (
    !annotation ||
    annotation.version !== 1 ||
    annotation.destinationThreadId !== threadId ||
    !["browser_dom", "app_dom"].includes(annotation.source?.type) ||
    !Array.isArray(annotation.selections)
  ) {
    throw new TypeError("Annotation does not match the destination thread");
  }
  const selections = annotation.selections
    .slice(0, 8)
    .map((selection) =>
      annotation.source.type === "browser_dom"
        ? {
            type: "browser_dom",
            id: boundedString(selection?.id, 256),
            summary: boundedString(selection?.summary, 160),
            selectorHint: boundedString(selection?.selectorHint, 300),
            role:
              typeof selection?.role === "string"
                ? boundedString(selection.role, 100)
                : null,
          }
        : {
            type: "app_dom",
            id: boundedString(selection?.id, 256),
            ordinal:
              Number.isSafeInteger(selection?.ordinal) &&
              selection.ordinal > 0 &&
              selection.ordinal <= 0xffff_ffff
                ? selection.ordinal
                : 0,
            summary: boundedString(selection?.summary, 160),
            comment: boundedString(selection?.comment, 1_200),
            descriptor: {
              surface: "morpheus_app",
              region: boundedString(selection?.descriptor?.region, 100),
              tag: boundedString(selection?.descriptor?.tag, 64),
              role: selection?.descriptor?.role ?? null,
              label: selection?.descriptor?.label ?? null,
              textExcerpt: selection?.descriptor?.textExcerpt ?? null,
              ancestryHints: boundedStringList(
                selection?.descriptor?.ancestryHints,
                5,
                320,
              ),
            },
          },
    )
    .filter((selection) => selection.id && selection.summary);
  if (
    !selections.length ||
    (annotation.source.type === "browser_dom" &&
      (!annotation.source.browserTabId ||
        !annotation.source.annotationSessionId))
  ) {
    throw new TypeError("Annotation must include a bounded selection");
  }
  return {
    type: "conversationAnnotation",
    id: boundedString(annotation.id, 256),
    destinationThreadId: boundedString(
      annotation.destinationThreadId,
      256,
    ),
    source:
      annotation.source.type === "browser_dom"
        ? {
            type: "browser_dom",
            annotationSessionId: boundedString(
              annotation.source.annotationSessionId,
              256,
            ),
            browserTabId: boundedString(annotation.source.browserTabId, 256),
            pageUrl: boundedString(annotation.source.page.url, 2_048),
            pageTitle: boundedString(annotation.source.page.title, 256),
          }
        : { type: "app_dom", surface: "morpheus_app" },
    comment: boundedString(annotation.comment, 1_200),
    selections,
  };
}

function boundedString(value, maxLength) {
  return typeof value === "string" ? value.slice(0, maxLength) : "";
}

function boundedStringList(value, maxItems, maxLength) {
  return Array.isArray(value)
    ? value.slice(0, maxItems).map((item) => boundedString(item, maxLength))
    : [];
}

// Inter-agent envelope operations, serialized snake_case to match the
// `thread/input` `UserInput` tag style (server contract: `type: "inter_agent"`).
const INTER_AGENT_OPERATIONS = new Set([
  "spawn_agent",
  "followup_task",
  "send_message",
  "child_completion",
  "unknown",
]);

/// Builds the inter-agent `UserInput` item that travels in `thread/input`.
///
/// spawn_agent/followup_task used to send bare text, which the server stored as
/// an ordinary user message: the model lost the `Inter-agent communication
/// received. / Author / Recipient / Operation / Content` envelope and the UI
/// lost its @agent card. This constructs the typed envelope instead; the server
/// persists it verbatim and projects it back to `collabAgentMessage`.
///
/// Shape (snake_case fields, matching the server's `UserInput::InterAgent`):
///   { type: "inter_agent", author, recipient, operation, content }
function buildInterAgentInput({ authorPath, recipientPath, operation, content }) {
  const author = typeof authorPath === "string" ? authorPath.trim() : "";
  const recipient =
    typeof recipientPath === "string" ? recipientPath.trim() : "";
  const text = typeof content === "string" ? content.trim() : "";
  // The server only accepts absolute paths (leading `/`). Refuse to build a
  // malformed envelope rather than letting the server reject the whole input.
  if (!author.startsWith("/") || !recipient.startsWith("/")) {
    throw new TypeError("inter-agent input needs absolute author/recipient paths");
  }
  if (!text) {
    throw new TypeError("inter-agent input needs non-empty content");
  }
  const normalizedOperation = INTER_AGENT_OPERATIONS.has(operation)
    ? operation
    : "unknown";
  return {
    type: "inter_agent",
    author,
    recipient,
    operation: normalizedOperation,
    content: text,
  };
}

module.exports = {
  buildInterAgentInput,
  buildTurnInput,
};
