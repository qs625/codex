import policy from "../../shared/composerFilePolicy.json";
import type { ComposerFile } from "../types";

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
    throw new Error(`${name}: not valid UTF-8. Remove it or select a UTF-8 text file or supported image.`);
  }
  if (/[\u0000-\u0008\u000b\u000c\u000e-\u001f]/u.test(text)) {
    throw new Error(`${name}: binary content is unsupported. Remove it or select a UTF-8 text file or supported image.`);
  }
}

function checkTextSize(size: number, total: number, name: string) {
  if (size > policy.textFileMaxBytes) {
    throw new Error(`${name}: text files must be 1 MiB or smaller. Remove it or select a smaller file.`);
  }
  if (total + size > policy.textBatchMaxBytes) {
    throw new Error("Attached text files exceed 4 MiB in total. Remove files or select smaller files.");
  }
}

/** Reads only the captured submission's File objects; never updates a draft. */
export async function readComposerFiles(
  files: readonly ComposerFile[],
): Promise<ComposerFilePayload[]> {
  const payload: ComposerFilePayload[] = [];
  let totalTextBytes = 0;
  for (const { file, name } of files) {
    if (!name || name.length > policy.filenameMaxLength) {
      throw new Error("The selected filename is invalid or too long. Remove it and select another file.");
    }
    const readFailure = () => new Error(`${name}: could not read the file. Remove it and select it again.`);
    const header = new Uint8Array(
      await file.slice(0, policy.headerBytes).arrayBuffer().catch(() => { throw readFailure(); }),
    );
    const isImage = imageMime(header) !== undefined;
    if (!isImage) checkTextSize(file.size, totalTextBytes, name);
    const bytes = await file.arrayBuffer().catch(() => { throw readFailure(); });
    if (bytes.byteLength !== file.size) {
      throw new Error(`${name}: the file could not be read completely. Select it again.`);
    }
    // Recheck the actual bytes rather than trusting the metadata or thumbnail.
    if (!imageMime(new Uint8Array(bytes))) {
      checkTextSize(bytes.byteLength, totalTextBytes, name);
      validateText(bytes, name);
      totalTextBytes += bytes.byteLength;
    }
    payload.push({ name, bytes });
  }
  return payload;
}
