import test from "node:test";
import assert from "node:assert/strict";

import { buildWebThreadInputRequest } from "./webTurnInput";

test("buildWebThreadInputRequest builds a plain text thread/input request", () => {
  const request = buildWebThreadInputRequest({
    threadId: "thread-1",
    text: "  hello  ",
    model: "gpt-5",
    modelProvider: "openai",
    effort: "high",
    serviceTier: "fast",
    expectedTurnId: "turn-0",
    queueForNextTurn: true,
  });
  assert.ok(request);
  assert.equal(request.method, "thread/input");
  assert.deepEqual(request.params, {
    threadId: "thread-1",
    input: [{ type: "text", text: "hello", text_elements: [] }],
    queueForNextTurn: true,
    expectedTurnId: "turn-0",
    model: "gpt-5",
    modelProvider: "openai",
    effort: "high",
    serviceTier: "fast",
  });
});

test("buildWebThreadInputRequest returns null for empty input without queueing", () => {
  assert.equal(buildWebThreadInputRequest({ threadId: "t", text: "   " }), null);
  const queued = buildWebThreadInputRequest({
    threadId: "t",
    text: "",
    queueForNextTurn: true,
  });
  assert.ok(queued);
  assert.deepEqual(queued.params.input, []);
});

test("buildWebThreadInputRequest maps skills, images, and text files", () => {
  const png = new Uint8Array([137, 80, 78, 71, 13, 10, 26, 10, 1, 2]);
  const textBytes = new TextEncoder().encode("file body").buffer as ArrayBuffer;
  const request = buildWebThreadInputRequest({
    threadId: "t",
    text: "see",
    skills: [{ name: "skill-a", path: "/skills/a" }, { name: "", path: "" }],
    files: [{ name: "notes.txt", bytes: textBytes }],
    images: [{ name: "shot.png", mimeType: "image/png", bytes: png.buffer as ArrayBuffer }],
  });
  assert.ok(request);
  const input = request.params.input as Array<Record<string, unknown>>;
  assert.equal(input[0].type, "skill");
  assert.equal(input[1].type, "text");
  assert.equal(input[2].type, "text");
  assert.match(String(input[2].text), /Attached UTF-8 file: "notes\.txt" \(9 bytes\)/);
  assert.equal(input[3].type, "image");
  assert.match(String(input[3].url), /^data:image\/png;base64,/);
});

test("buildWebThreadInputRequest rejects oversized or invalid text files", () => {
  const tooBig = new ArrayBuffer(2 * 1024 * 1024);
  assert.throws(
    () => buildWebThreadInputRequest({ threadId: "t", files: [{ name: "big.txt", bytes: tooBig }] }),
    /text files must be 1 MiB or smaller/,
  );
  const binary = new Uint8Array([0, 1, 2, 3]).buffer as ArrayBuffer;
  assert.throws(
    () => buildWebThreadInputRequest({ threadId: "t", files: [{ name: "bin.dat", bytes: binary }] }),
    /binary content is unsupported/,
  );
});
