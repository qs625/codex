// Browser-side `thread/input` request builder.
//
// Mirrors `electron/sendMessageRequest.cjs` + `electron/turnInput.cjs` for the
// web client (which has no main process): the same `thread/input` params shape
// is what the sandbox app-server accepts, so the renderer's composer payload
// can be sent verbatim over the cloud WebSocket.

import policy from "../../shared/composerFilePolicy.json";

export type WebThreadInputPayload = {
  threadId: string;
  model?: string | null;
  modelProvider?: string | null;
  effort?: string | null;
  serviceTier?: string | null;
  text?: string;
  skills?: Array<{ name?: string; path?: string }>;
  files?: Array<{ name: string; bytes: ArrayBuffer }>;
  images?: Array<{ name?: string; mimeType: string; bytes: ArrayBuffer }>;
  annotations?: unknown[];
  expectedTurnId?: string | null;
  queueForNextTurn?: boolean;
};

function bytesOf(value: unknown): Uint8Array | null {
  if (value instanceof ArrayBuffer) return new Uint8Array(value);
  if (ArrayBuffer.isView(value)) {
    return new Uint8Array(value.buffer, value.byteOffset, value.byteLength);
  }
  return null;
}

function base64(bytes: Uint8Array): string {
  let binary = "";
  const chunk = 0x8000;
  for (let index = 0; index < bytes.length; index += chunk) {
    binary += String.fromCharCode(...bytes.subarray(index, index + chunk));
  }
  return btoa(binary);
}

function imageMime(bytes: Uint8Array): string | null {
  const match = policy.imageSignatures.find((signature) =>
    signature.parts.every((part) =>
      part.bytes.every((byte, offset) => bytes[part.offset + offset] === byte),
    ),
  );
  return match ? match.mimeType : null;
}

function textFileInputs(files: WebThreadInputPayload["files"]): unknown[] {
  if (files === undefined) return [];
  if (!Array.isArray(files)) {
    throw new TypeError("Attached files must be an array.");
  }
  let totalTextBytes = 0;
  let imageCount = 0;
  let totalImageBytes = 0;
  const validated = files.map((file) => {
    if (
      !file ||
      typeof file.name !== "string" ||
      !file.name ||
      file.name.length > policy.filenameMaxLength
    ) {
      throw new TypeError("An attached file has an invalid filename or byte payload.");
    }
    const bytes = bytesOf(file.bytes);
    if (!bytes) {
      throw new TypeError("An attached file has an invalid byte payload.");
    }
    const mimeType = imageMime(bytes);
    if (mimeType) {
      imageCount += 1;
      if (imageCount > policy.maxImages) {
        throw new Error("Too many images attached. Remove some images or send them in smaller batches.");
      }
      if (bytes.byteLength > policy.imageFileMaxBytes) {
        throw new Error(`${file.name}: images must be ${policy.imageFileMaxBytes / 1048576} MiB or smaller.`);
      }
      totalImageBytes += bytes.byteLength;
      if (totalImageBytes > policy.imageBatchMaxBytes) {
        throw new Error(`Attached images exceed ${policy.imageBatchMaxBytes / 1048576} MiB in total.`);
      }
      return { name: file.name, bytes, mimeType, text: null };
    }
    if (bytes.byteLength > policy.textFileMaxBytes) {
      throw new Error(`${file.name}: text files must be 1 MiB or smaller.`);
    }
    totalTextBytes += bytes.byteLength;
    if (totalTextBytes > policy.textBatchMaxBytes) {
      throw new Error("Attached text files exceed 4 MiB in total.");
    }
    let text: string;
    try {
      text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
    } catch {
      throw new Error(`${file.name}: not valid UTF-8.`);
    }
    if (/[\u0000-\u0008\u000b\u000c\u000e-\u001f]/u.test(text)) {
      throw new Error(`${file.name}: binary content is unsupported.`);
    }
    return { name: file.name, bytes, mimeType: null, text };
  });
  return validated.map(({ name, bytes, mimeType, text }) => {
    if (mimeType) {
      return {
        type: "image",
        url: `data:${mimeType};base64,${base64(bytes)}`,
      };
    }
    let fenceLength = 3;
    for (const match of (text ?? "").matchAll(/`+/g)) {
      fenceLength = Math.max(fenceLength, match[0].length + 1);
    }
    const fence = "`".repeat(fenceLength);
    return {
      type: "text",
      text: `Attached UTF-8 file: ${JSON.stringify(name)} (${bytes.byteLength} bytes)\n${fence}text\n${text}\n${fence}`,
      text_elements: [],
    };
  });
}

function imageInputs(images: WebThreadInputPayload["images"]): unknown[] {
  if (!Array.isArray(images)) {
    if (images === undefined) return [];
    throw new TypeError("Images must be an array.");
  }
  let imageCount = 0;
  let totalImageBytes = 0;
  const out: unknown[] = [];
  for (const image of images) {
    if (!image || !image.bytes || !image.mimeType) continue;
    const bytes = bytesOf(image.bytes);
    if (!bytes) continue;
    if (typeof image.mimeType !== "string" || image.mimeType.length > 100) {
      throw new TypeError("An attached image has an invalid MIME type.");
    }
    imageCount += 1;
    if (imageCount > policy.maxImages) {
      throw new Error("Too many images attached. Remove some images or send them in smaller batches.");
    }
    if (bytes.byteLength > policy.imageFileMaxBytes) {
      throw new Error(`${image.name || "image"}: images must be ${policy.imageFileMaxBytes / 1048576} MiB or smaller.`);
    }
    totalImageBytes += bytes.byteLength;
    if (totalImageBytes > policy.imageBatchMaxBytes) {
      throw new Error(`Attached images exceed ${policy.imageBatchMaxBytes / 1048576} MiB in total.`);
    }
    out.push({ type: "image", url: `data:${image.mimeType};base64,${base64(bytes)}` });
  }
  return out;
}

/// Builds the `thread/input` JSON-RPC request (method + params) from a
/// renderer composer payload. Returns `null` when there is nothing to send.
export function buildWebThreadInputRequest(
  payload: WebThreadInputPayload,
): { method: "thread/input"; params: Record<string, unknown> } | null {
  const input: unknown[] = [];
  for (const skill of payload.skills ?? []) {
    if (!skill?.name || !skill?.path) continue;
    input.push({ type: "skill", name: skill.name, path: skill.path });
  }
  if (typeof payload.text === "string" && payload.text.trim()) {
    input.push({ type: "text", text: payload.text.trim(), text_elements: [] });
  }
  for (const annotation of payload.annotations ?? []) {
    if (annotation && typeof annotation === "object") {
      input.push({
        type: "conversationAnnotation",
        ...(annotation as Record<string, unknown>),
      });
    }
  }
  input.push(...textFileInputs(payload.files));
  input.push(...imageInputs(payload.images));
  const queueForNextTurn = payload.queueForNextTurn === true;
  if (input.length === 0 && !queueForNextTurn) {
    return null;
  }
  return {
    method: "thread/input",
    params: {
      threadId: payload.threadId,
      input,
      ...(queueForNextTurn ? { queueForNextTurn: true } : {}),
      ...(payload.expectedTurnId ? { expectedTurnId: payload.expectedTurnId } : {}),
      ...(payload.model != null ? { model: payload.model } : {}),
      ...(payload.modelProvider != null ? { modelProvider: payload.modelProvider } : {}),
      ...(payload.effort != null ? { effort: payload.effort } : {}),
      ...(Object.prototype.hasOwnProperty.call(payload, "serviceTier")
        ? { serviceTier: payload.serviceTier }
        : {}),
    },
  };
}
