import policy from "../../shared/composerFilePolicy.json";
import type { ComposerFile } from "../types";
import { getTranslator } from "../i18n";
import { UiError } from "./shared";
import "../i18n/catalogs/composer";

export type ComposerFilePayload = { name: string; bytes: ArrayBuffer };

export function selectedComposerFile(file: File): ComposerFile {
  return {
    id: crypto.randomUUID(),
    name: file.name,
    byteSize: file.size,
    file,
    ...(file.type.startsWith("image/")
      ? { previewUrl: URL.createObjectURL(file) }
      : {}),
  };
}

export function revokeComposerFile(file: ComposerFile) {
  if (file.previewUrl) URL.revokeObjectURL(file.previewUrl);
}

function imageMime(bytes: Uint8Array): string | undefined {
  return policy.imageSignatures.find((signature) =>
    signature.parts.every((part) =>
      part.bytes.every((byte, index) => bytes[part.offset + index] === byte),
    ),
  )?.mimeType;
}

function validateText(bytes: ArrayBuffer, name: string) {
  let text: string;
  try {
    text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
  } catch {
    throw new UiError(`${name}: not valid UTF-8. Remove it or select a UTF-8 text file or supported image.`,
      () => getTranslator("composer")("fileInvalidUtf8", { name }));
  }
  if (/[\u0000-\u0008\u000b\u000c\u000e-\u001f]/u.test(text)) {
    throw new UiError(`${name}: binary content is unsupported. Remove it or select a UTF-8 text file or supported image.`,
      () => getTranslator("composer")("fileBinary", { name }));
  }
}

function checkTextSize(size: number, total: number, name: string) {
  if (size > policy.textFileMaxBytes) {
    throw new UiError(`${name}: text files must be 1 MiB or smaller. Remove it or select a smaller file.`,
      () => getTranslator("composer")("fileTooLarge", { name }));
  }
  if (total + size > policy.textBatchMaxBytes) {
    throw new UiError("Attached text files exceed 4 MiB in total. Remove files or select smaller files.",
      () => getTranslator("composer")("fileBatchTooLarge"));
  }
}

function checkImageSize(size: number, count: number, total: number, name: string) {
  const fileLimitMiB = policy.imageFileMaxBytes / 1048576;
  const batchLimitMiB = policy.imageBatchMaxBytes / 1048576;
  if (count + 1 > policy.maxImages) {
    throw new UiError("Too many images attached. Remove some images or send them in smaller batches.",
      () => getTranslator("composer")("imageCountTooMany"));
  }
  if (size > policy.imageFileMaxBytes) {
    throw new UiError(`${name}: images must be ${fileLimitMiB} MiB or smaller. Remove it or select a smaller image.`,
      () => getTranslator("composer")("imageTooLarge", { name }));
  }
  if (total + size > policy.imageBatchMaxBytes) {
    throw new UiError(`Attached images exceed ${batchLimitMiB} MiB in total. Remove images or select smaller images.`,
      () => getTranslator("composer")("imageBatchTooLarge"));
  }
}

/** Reads only the captured submission's File objects; never updates a draft. */
export async function readComposerFiles(
  files: readonly ComposerFile[],
): Promise<ComposerFilePayload[]> {
  const payload: ComposerFilePayload[] = [];
  let totalTextBytes = 0;
  let totalImageBytes = 0;
  let imageCount = 0;
  for (const { file, name } of files) {
    if (!name || name.length > policy.filenameMaxLength) {
      throw new UiError("The selected filename is invalid or too long. Remove it and select another file.",
        () => getTranslator("composer")("fileInvalidName"));
    }
    const readFailure = () => new UiError(`${name}: could not read the file. Remove it and select it again.`,
      () => getTranslator("composer")("fileReadFailed", { name }));
    const header = new Uint8Array(
      await file.slice(0, policy.headerBytes).arrayBuffer().catch(() => { throw readFailure(); }),
    );
    const isImage = imageMime(header) !== undefined;
    if (isImage) {
      checkImageSize(file.size, imageCount, totalImageBytes, name);
    } else {
      checkTextSize(file.size, totalTextBytes, name);
    }
    const bytes = await file.arrayBuffer().catch(() => { throw readFailure(); });
    if (bytes.byteLength !== file.size) {
      throw new UiError(`${name}: the file could not be read completely. Select it again.`,
        () => getTranslator("composer")("fileIncomplete", { name }));
    }
    // Recheck the actual bytes rather than trusting the metadata or thumbnail.
    if (imageMime(new Uint8Array(bytes))) {
      checkImageSize(bytes.byteLength, imageCount, totalImageBytes, name);
      imageCount += 1;
      totalImageBytes += bytes.byteLength;
    } else {
      checkTextSize(bytes.byteLength, totalTextBytes, name);
      validateText(bytes, name);
      totalTextBytes += bytes.byteLength;
    }
    payload.push({ name, bytes });
  }
  return payload;
}
