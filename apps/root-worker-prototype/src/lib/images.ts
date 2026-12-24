import type { ComposerImage } from "../types";
import policy from "../../shared/composerFilePolicy.json";
import { getTranslator } from "../i18n";
import { UiError } from "./shared";
import "../i18n/catalogs/composer";

export async function readImageBlob(blob: Blob, name: string): Promise<ComposerImage> {
  if (blob.size > policy.imageFileMaxBytes) {
    throw new UiError(`${name}: images must be ${policy.imageFileMaxBytes / 1048576} MiB or smaller. Remove it or select a smaller image.`,
      () => getTranslator("composer")("imageTooLarge", { name }));
  }
  const bytes = await blob.arrayBuffer();
  return {
    id: `${name}:${blob.size}:${Date.now()}:${Math.random().toString(36).slice(2, 8)}`,
    name,
    mimeType: blob.type || "application/octet-stream",
    byteSize: blob.size,
    bytes,
    previewUrl: URL.createObjectURL(blob),
  };
}


export function revokeComposerImage(image: ComposerImage) {
  URL.revokeObjectURL(image.previewUrl);
}

/** Reject a paste that would push the draft over the image count or batch byte budget. */
export function checkComposerImageBatch(
  existing: readonly ComposerImage[],
  added: readonly ComposerImage[],
) {
  if (existing.length + added.length > policy.maxImages) {
    throw new UiError(
      "Too many images attached. Remove some images or send them in smaller batches.",
      () => getTranslator("composer")("imageCountTooMany"),
    );
  }
  let totalBytes = existing.reduce((sum, image) => sum + image.byteSize, 0);
  for (const image of added) {
    totalBytes += image.byteSize;
    if (totalBytes > policy.imageBatchMaxBytes) {
      throw new UiError(
        `Attached images exceed ${policy.imageBatchMaxBytes / 1048576} MiB in total. Remove images or select smaller images.`,
        () => getTranslator("composer")("imageBatchTooLarge"),
      );
    }
  }
}
