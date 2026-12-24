import test from "node:test";
import assert from "node:assert/strict";
import policy from "../../shared/composerFilePolicy.json";
import { readComposerFiles } from "./composerFiles";
import type { ComposerFile } from "../types";
import { localeStore } from "../i18n";
import { displayUiError, UiError } from "./shared";

test("cached attachment validation errors reproject without changing diagnostics, bytes or draft files", async () => {
  const previousLocale = localeStore.getSnapshot().preference;
  const file = attachment(Uint8Array.from([0xff]), "原始.bin");
  try {
    localeStore.setPreference("en");
    let captured: unknown;
    try { await readComposerFiles([file]); } catch (error) { captured = error; }
    assert.ok(captured instanceof UiError);
    const diagnostic = captured.message;
    for (const locale of ["zh-CN", "en"] as const) {
      localeStore.setPreference(locale);
      assert.match(displayUiError(captured), locale === "en" ? /not valid UTF-8/ : /不是有效的 UTF-8/);
      assert.ok(displayUiError(captured).includes("原始.bin"));
      assert.equal(captured.message, diagnostic);
      assert.deepEqual([...new Uint8Array(await file.file.arrayBuffer())], [0xff]);
      assert.equal(file.name, "原始.bin");
    }
  } finally { localeStore.setPreference(previousLocale); }
});

function attachment(content: BlobPart, name = "notes.txt", id = name): ComposerFile {
  const file = new File([content], name);
  return { id, name, file, byteSize: file.size };
}

test("file bytes preserve BOM, whitespace, Unicode, CRLF and empty content", async () => {
  const contents = ["\ufeff \r\nλ🙂\t ", "", "no final newline", "\n\n"];
  for (const text of contents) {
    const [result] = await readComposerFiles([attachment(text)]);
    assert.equal(
      new TextDecoder("utf-8", { ignoreBOM: true }).decode(result.bytes),
      text,
    );
  }
});

test("unsupported content rejects the whole read without returning a partial payload", async () => {
  const invalid = [
    Uint8Array.from([0xff]),
    new TextEncoder().encode("a\0b"),
    new TextEncoder().encode("a\u001bb"),
  ];
  for (const bytes of invalid) {
    await assert.rejects(readComposerFiles([attachment("valid"), attachment(bytes, "bad.bin")]), /bad.bin/);
  }
  await assert.rejects(
    readComposerFiles([attachment("a".repeat(policy.textFileMaxBytes + 1))]),
    /1 MiB/,
  );
});

test("oversized text is rejected before its full File read", async () => {
  let fullReads = 0;
  const file = {
    size: policy.textFileMaxBytes + 1,
    slice: () => new Blob(["not an image"]),
    arrayBuffer: async () => { fullReads++; return new ArrayBuffer(0); },
  } as unknown as File;
  await assert.rejects(
    readComposerFiles([{ id: "large", name: "large.txt", byteSize: 0, file }]),
    /1 MiB/,
  );
  assert.equal(fullReads, 0);
});

test("exact text quotas pass and the next byte exceeds the batch quota", async () => {
  const oneMiB = "a".repeat(policy.textFileMaxBytes);
  const files = Array.from({ length: 4 }, (_, i) => attachment(oneMiB, `${i}.txt`));
  assert.equal((await readComposerFiles(files)).length, 4);
  await assert.rejects(readComposerFiles([...files, attachment("x")]), /4 MiB/);
});

test("actual byte mismatch and read failures are actionable, with no draft mutation", async () => {
  const file = {
    size: 1,
    slice: () => new Blob(["x"]),
    arrayBuffer: async () => new ArrayBuffer(2),
  } as unknown as File;
  const selected = { id: "x", name: "changed.txt", byteSize: 1, file };
  await assert.rejects(readComposerFiles([selected]), /read completely/);
  assert.equal(selected.file, file);
  const broken = { ...file, arrayBuffer: async () => { throw new Error("I/O"); } } as unknown as File;
  await assert.rejects(readComposerFiles([{ ...selected, file: broken }]), /changed.txt: could not read/);
});

test("real image signature, not declared MIME, chooses the existing image route", async () => {
  const png = Uint8Array.from(policy.imageSignatures[0].parts[0].bytes);
  const image = attachment(png, "not-a-png.txt");
  assert.equal((await readComposerFiles([image]))[0].bytes.byteLength, png.length);
  const fakeImage = attachment("x".repeat(policy.textFileMaxBytes + 1), "fake.png");
  await assert.rejects(readComposerFiles([fakeImage]), /1 MiB/);
});

function pngBytes(size: number) {
  const bytes = new Uint8Array(size);
  bytes.set(policy.imageSignatures[0].parts[0].bytes, 0);
  return bytes;
}

test("image attachments enforce their own count and byte budgets before any payload is returned", async () => {
  const png = pngBytes(policy.imageSignatures[0].parts[0].bytes.length);
  assert.equal((await readComposerFiles([attachment(png, "ok.png")])).length, 1);
  await assert.rejects(
    readComposerFiles([attachment(pngBytes(policy.imageFileMaxBytes + 1), "huge.png")]),
    /16 MiB/,
  );
  await assert.rejects(
    readComposerFiles(Array.from({ length: policy.maxImages + 1 }, (_, i) =>
      attachment(png, `${i}.png`))),
    /Too many images/,
  );
  const half = policy.imageFileMaxBytes;
  const batch = Array.from(
    { length: Math.ceil(policy.imageBatchMaxBytes / half) },
    (_, i) => attachment(pngBytes(half), `${i}.png`),
  );
  assert.equal((await readComposerFiles(batch)).length, batch.length);
  await assert.rejects(
    readComposerFiles([...batch, attachment(png, "one-more.png")]),
    /32 MiB/,
  );
});
