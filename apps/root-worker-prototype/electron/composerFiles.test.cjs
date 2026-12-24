const test = require("node:test");
const assert = require("node:assert/strict");
const policy = require("../shared/composerFilePolicy.json");
const { composerFileInputs } = require("./composerFiles.cjs");
const { buildTurnInput } = require("./turnInput.cjs");
const { buildThreadInputRequest } = require("./sendMessageRequest.cjs");

const bytes = (text) => new TextEncoder().encode(text).buffer;
const file = (text, name = "notes.md") => ({ name, bytes: bytes(text) });

test("attached text is independent from trimmed user text and keeps original bytes", () => {
  for (const text of ["\ufeff \r\nλ🙂\t ", "", "no final newline", "\n\n", "```text\nx\n````"]) {
    const inputs = buildTurnInput({ text: "  body  ", files: [file(text, 'a"\n.md')] });
    assert.equal(inputs[0].text, "body");
    const longest = Math.max(2, ...(text.match(/`+/g) ?? []).map((run) => run.length));
    const fence = "`".repeat(longest + 1);
    assert.equal(
      inputs[1].text,
      `Attached UTF-8 file: ${JSON.stringify('a"\n.md')} (${bytes(text).byteLength} bytes)\n${fence}text\n${text}\n${fence}`,
    );
    assert.equal(inputs[1].type, "text");
  }
});

test("IPC rejects illegal byte payloads and names rather than silently skipping files", () => {
  for (const bad of [null, { name: "x", bytes: "/path" }, { name: "", bytes: bytes("") },
    { name: "x", bytes: new Uint8Array(1) }, file("", "x".repeat(policy.filenameMaxLength + 1))]) {
    assert.throws(() => composerFileInputs([file("good"), bad]), /invalid/);
  }
  assert.throws(() => composerFileInputs({}), /array/);
});

test("large backtick runs use a shorter safe fence with bounded wrapper overhead", () => {
  const text = "`".repeat(4096);
  const [input] = composerFileInputs([file(text)]);
  assert.match(input.text, /\n~~~text\n/);
  assert.ok(input.text.includes(text));
  assert.ok(input.text.length < text.length + 128);
});

test("IPC revalidates actual text limits and cannot be bypassed by image kind or MIME", () => {
  assert.equal(composerFileInputs([file("x".repeat(policy.textFileMaxBytes))]).length, 1);
  assert.throws(() => composerFileInputs([{
    ...file("x".repeat(policy.textFileMaxBytes + 1), "pretend.png"),
    kind: "image", mimeType: "image/png",
  }]), /1 MiB/);
  const batch = Array.from({ length: 4 }, () => file("x".repeat(policy.textFileMaxBytes)));
  assert.equal(composerFileInputs(batch).length, 4);
  assert.throws(() => composerFileInputs([...batch, file("x")]), /4 MiB/);
});

test("IPC validates malformed UTF8 and binary content before returning any batch", () => {
  for (const badBytes of [Uint8Array.from([0xff]).buffer, bytes("a\0b"), bytes("\u001b")]) {
    assert.throws(() => composerFileInputs([file("valid"), { name: "bad.bin", bytes: badBytes }]), /bad.bin/);
  }
});

test("File-selected image emits once and pasted image path stays unchanged", () => {
  const png = Uint8Array.from(policy.imageSignatures[0].parts[0].bytes).buffer;
  const inputs = buildTurnInput({
    text: "",
    files: [{ name: "image.txt", bytes: png }],
    images: [{ name: "paste.png", mimeType: "image/png", bytes: png }],
  });
  assert.equal(inputs.length, 2);
  assert.deepEqual(inputs.map((input) => input.type), ["image", "image"]);
  assert.equal(inputs[0].url, inputs[1].url);
});

function pngBytes(size) {
  const bytes = new Uint8Array(size);
  const signature = policy.imageSignatures[0].parts[0].bytes;
  bytes.set(signature, 0);
  return bytes.buffer;
}

test("IPC bounds image attachments instead of letting them bypass the text limits", () => {
  const png = Uint8Array.from(policy.imageSignatures[0].parts[0].bytes).buffer;
  assert.equal(composerFileInputs([{ name: "ok.png", bytes: png }]).length, 1);
  assert.throws(
    () => composerFileInputs([{ name: "huge.png", bytes: pngBytes(policy.imageFileMaxBytes + 1) }]),
    /16 MiB/,
  );
  assert.throws(
    () => composerFileInputs(Array.from({ length: policy.maxImages + 1 }, (_, i) => ({
      name: `${i}.png`, bytes: png,
    }))),
    /Too many images/,
  );
  const half = pngBytes(policy.imageFileMaxBytes);
  const batch = Array.from({ length: Math.ceil(policy.imageBatchMaxBytes / policy.imageFileMaxBytes) }, (_, i) => ({
    name: `${i}.png`, bytes: half,
  }));
  assert.equal(composerFileInputs(batch).length, batch.length);
  assert.throws(() => composerFileInputs([...batch, { name: "one-more.png", bytes: png }]), /32 MiB/);
});

test("turnInput bounds pasted images and rejects oversized ones before base64 encoding", () => {
  const png = Uint8Array.from(policy.imageSignatures[0].parts[0].bytes).buffer;
  assert.throws(
    () => buildTurnInput({
      text: "",
      images: [{ name: "huge.png", mimeType: "image/png", bytes: pngBytes(policy.imageFileMaxBytes + 1) }],
    }),
    /16 MiB/,
  );
  assert.throws(
    () => buildTurnInput({
      text: "",
      images: Array.from({ length: policy.maxImages + 1 }, (_, i) => ({
        name: `${i}.png`, mimeType: "image/png", bytes: png,
      })),
    }),
    /Too many images/,
  );
  let encoded = 0;
  const originalFrom = Buffer.from;
  Buffer.from = function (...args) {
    encoded += 1;
    return originalFrom.apply(this, args);
  };
  try {
    assert.throws(
      () => buildTurnInput({
        text: "",
        images: [{ name: "huge.png", mimeType: "image/png", bytes: pngBytes(policy.imageFileMaxBytes + 1) }],
      }),
      /16 MiB/,
    );
  } finally {
    Buffer.from = originalFrom;
  }
  assert.equal(encoded, 0);
});

test("turn start input and steer input share actual file projection and whole-batch rejection", () => {
  const payload = { threadId: "a", expectedTurnId: "turn-1", text: "", files: [file("")] };
  assert.deepEqual(buildThreadInputRequest(payload).params.input, buildTurnInput(payload));
  assert.equal(buildTurnInput(payload).length, 1);
  const bad = { ...payload, files: [file("good"), { name: "bad", bytes: null }] };
  assert.throws(() => buildTurnInput(bad), /invalid/);
  assert.throws(() => buildThreadInputRequest(bad), /invalid/);
  assert.deepEqual(buildTurnInput({ text: " body ", files: [] }), [
    { type: "text", text: "body", text_elements: [] },
  ]);
});
