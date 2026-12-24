const policy = require("../shared/composerFilePolicy.json");
const { TextDecoder } = require("node:util");

const IMAGE_FILE_LIMIT_MIB = policy.imageFileMaxBytes / 1048576;
const IMAGE_BATCH_LIMIT_MIB = policy.imageBatchMaxBytes / 1048576;

function imageMime(bytes) {
  return policy.imageSignatures.find((signature) =>
    signature.parts.every((part) =>
      part.bytes.every((byte, index) => bytes[part.offset + index] === byte),
    ),
  )?.mimeType;
}

/** Validate the entire batch before the caller can start or steer a turn. */
function composerFileInputs(files) {
  if (files === undefined) return [];
  if (!Array.isArray(files)) throw new TypeError("Attached files must be an array.");
  let totalTextBytes = 0;
  let imageCount = 0;
  let totalImageBytes = 0;
  const validated = files.map((file) => {
    if (
      !file || typeof file.name !== "string" || !file.name ||
      file.name.length > policy.filenameMaxLength ||
      !(file.bytes instanceof ArrayBuffer)
    ) {
      throw new TypeError("An attached file has an invalid filename or byte payload. Remove it and select it again.");
    }
    const { name } = file;
    const bytes = new Uint8Array(file.bytes);
    const mimeType = imageMime(bytes);
    if (mimeType) {
      imageCount += 1;
      if (imageCount > policy.maxImages) {
        throw new Error("Too many images attached. Remove some images or send them in smaller batches.");
      }
      if (bytes.byteLength > policy.imageFileMaxBytes) {
        throw new Error(`${name}: images must be ${IMAGE_FILE_LIMIT_MIB} MiB or smaller. Remove it or select a smaller image.`);
      }
      totalImageBytes += bytes.byteLength;
      if (totalImageBytes > policy.imageBatchMaxBytes) {
        throw new Error(`Attached images exceed ${IMAGE_BATCH_LIMIT_MIB} MiB in total. Remove images or select smaller images.`);
      }
      return { name, bytes, mimeType };
    }
    if (bytes.byteLength > policy.textFileMaxBytes) {
      throw new Error(`${name}: text files must be 1 MiB or smaller. Remove it or select a smaller file.`);
    }
    totalTextBytes += bytes.byteLength;
    if (totalTextBytes > policy.textBatchMaxBytes) {
      throw new Error("Attached text files exceed 4 MiB in total. Remove files or select smaller files.");
    }
    let text;
    try {
      text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
    } catch {
      throw new Error(`${name}: not valid UTF-8. Remove it or select a UTF-8 text file or supported image.`);
    }
    if (/[\u0000-\u0008\u000b\u000c\u000e-\u001f]/u.test(text)) {
      throw new Error(`${name}: binary content is unsupported. Remove it or select a UTF-8 text file or supported image.`);
    }
    return { name, bytes, text };
  });
  return validated.map(({ name, bytes, mimeType, text }) => {
    if (mimeType) {
      return {
        type: "image",
        url: `data:${mimeType};base64,${Buffer.from(bytes).toString("base64")}`,
      };
    }
    let fenceLength = 3;
    let tildeFenceLength = 3;
    for (const match of text.matchAll(/`+|~+/g)) {
      if (match[0][0] === "`") {
        fenceLength = Math.max(fenceLength, match[0].length + 1);
      } else {
        tildeFenceLength = Math.max(tildeFenceLength, match[0].length + 1);
      }
    }
    // Avoid copying an enormous backtick run into both wrapper fences.
    const fence = fenceLength > 128 && tildeFenceLength < fenceLength
      ? "~".repeat(tildeFenceLength)
      : "`".repeat(fenceLength);
    return {
      type: "text",
      text: `Attached UTF-8 file: ${JSON.stringify(name)} (${bytes.byteLength} bytes)\n${fence}text\n${text}\n${fence}`,
      text_elements: [],
    };
  });
}

module.exports = { composerFileInputs };
