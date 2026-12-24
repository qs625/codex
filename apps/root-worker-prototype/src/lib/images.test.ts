import test from "node:test";
import assert from "node:assert/strict";
import policy from "../../shared/composerFilePolicy.json";
import { checkComposerImageBatch, readImageBlob, revokeComposerImage } from "./images";
import type { ComposerImage } from "../types";
import { localeStore } from "../i18n";
import { displayUiError, UiError } from "./shared";

function image(name: string, byteSize: number): ComposerImage {
  return {
    id: name,
    name,
    mimeType: "image/png",
    byteSize,
    bytes: new ArrayBuffer(0),
    previewUrl: "blob:test",
  };
}

test("pasted images reject oversize blobs before reading them", async () => {
  let reads = 0;
  const blob = {
    size: policy.imageFileMaxBytes + 1,
    type: "image/png",
    arrayBuffer: async () => { reads += 1; return new ArrayBuffer(0); },
  } as unknown as Blob;
  await assert.rejects(readImageBlob(blob, "huge.png"), (error: unknown) => {
    assert.ok(error instanceof UiError);
    assert.match(error.message, /16 MiB/);
    return true;
  });
  assert.equal(reads, 0);
  const ok = await readImageBlob(new Blob([new Uint8Array([1, 2, 3])], { type: "image/png" }), "ok.png");
  assert.equal(ok.byteSize, 3);
  revokeComposerImage(ok);
});

test("pasting more images cannot exceed the count or batch byte budget", () => {
  const previousLocale = localeStore.getSnapshot().preference;
  try {
    localeStore.setPreference("en");
    const full = Array.from({ length: policy.maxImages }, (_, i) => image(`${i}.png`, 1));
    assert.throws(
      () => checkComposerImageBatch(full, [image("extra.png", 1)]),
      (error: unknown) => {
        assert.ok(error instanceof UiError);
        assert.match(displayUiError(error), /Too many images/);
        return true;
      },
    );
    localeStore.setPreference("zh-CN");
    assert.match(
      displayUiError(capture(() => checkComposerImageBatch(full, [image("extra.png", 1)]))),
      /附加图片过多/,
    );
    assert.throws(
      () => checkComposerImageBatch([image("a.png", policy.imageBatchMaxBytes)], [image("b.png", 1)]),
      /32 MiB/,
    );
    checkComposerImageBatch([image("a.png", 1)], [image("b.png", 1)]);
  } finally {
    localeStore.setPreference(previousLocale);
  }
});

function capture(run: () => void): unknown {
  try {
    run();
  } catch (error) {
    return error;
  }
  assert.fail("expected a thrown error");
}
