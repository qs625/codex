const test = require("node:test");
const assert = require("node:assert/strict");

const {
  buildLarkReplyArgv,
  normalizeLarkReplyBody,
  resolveLarkIdentity,
  sendLarkReply,
  sendLarkTextReply,
} = require("./larkReply.cjs");

test("lark reply argv passes the body as JSON content, never --text", () => {
  const argv = buildLarkReplyArgv({ messageId: "om_1", text: "@probe.txt", identity: "bot" });
  assert.deepEqual(argv.slice(0, 6), ["im", "+messages-reply", "--as", "bot", "--format", "json"]);
  assert.ok(argv.includes("--message-id"));
  assert.ok(argv.includes("om_1"));
  assert.ok(!argv.includes("--text"));
  assert.equal(argv[argv.indexOf("--content") + 1], JSON.stringify({ text: "@probe.txt" }));
});

test("lark identity is fixed to bot unless LARK_AS is user", () => {
  assert.equal(resolveLarkIdentity(undefined), "bot");
  assert.equal(resolveLarkIdentity("bot"), "bot");
  assert.equal(resolveLarkIdentity("user"), "user");
  assert.equal(resolveLarkIdentity("admin"), "bot");
});

test("sendLarkTextReply returns typed failures instead of throwing", async () => {
  const ok = await sendLarkTextReply({
    messageId: "om_1",
    text: "hi",
    run: async () => ({ stdout: "{}", stderr: "" }),
  });
  assert.deepEqual(ok, { ok: true });

  const failure = await sendLarkTextReply({
    messageId: "om_1",
    text: "hi",
    run: async () => {
      throw Object.assign(new Error("boom"), { stderr: "permission denied" });
    },
  });
  assert.equal(failure.ok, false);
  assert.equal(failure.error.code, "unavailable");
  assert.match(failure.error.message, /permission denied/);

  assert.equal((await sendLarkTextReply({ messageId: "", text: "hi" })).error.code, "input_not_found");
  assert.equal((await sendLarkTextReply({ messageId: "om_1", text: " " })).error.code, "invalid_arguments");
});

test("lark text replies are bounded by UTF-8 byte length", async () => {
  let called = false;
  const result = await sendLarkTextReply({
    messageId: "om_1",
    text: "好".repeat(100_000),
    run: async () => {
      called = true;
      return { stdout: "{}", stderr: "" };
    },
  });
  assert.equal(called, false);
  assert.equal(result.error.code, "invalid_arguments");
});

function argvFor(body, extra = {}) {
  const normalized = normalizeLarkReplyBody(body);
  assert.equal(normalized.ok, true, `body should normalize: ${JSON.stringify(body)}`);
  return buildLarkReplyArgv({ messageId: "om_1", ...normalized.argvFields, ...extra });
}

function flagValue(argv, flag) {
  const index = argv.indexOf(flag);
  return index === -1 ? undefined : argv[index + 1];
}

test("markdown reply uses --markdown and converts a leading @ to post JSON", () => {
  const plain = argvFor({ type: "markdown", markdown: "hello **world**" });
  assert.equal(flagValue(plain, "--markdown"), "hello **world**");
  assert.equal(plain.includes("--content"), false);

  const atBody = argvFor({ type: "markdown", markdown: "@user hi" });
  assert.equal(atBody.includes("--markdown"), false);
  assert.equal(flagValue(atBody, "--msg-type"), "post");
  assert.deepEqual(JSON.parse(flagValue(atBody, "--content")), {
    zh_cn: { content: [[{ tag: "md", text: "@user hi" }]] },
  });
});

test("post reply uses --msg-type post with raw content JSON and attachments", () => {
  const argv = argvFor({
    type: "post",
    content: '{"zh_cn":{"content":[[{"tag":"text","text":"hi"}]]}}',
    attachments: ["file_a", "file_b"],
  });
  assert.equal(flagValue(argv, "--msg-type"), "post");
  assert.equal(
    flagValue(argv, "--content"),
    '{"zh_cn":{"content":[[{"tag":"text","text":"hi"}]]}}',
  );
  assert.deepEqual(
    argv.filter((_, index) => argv[index - 1] === "--attachment"),
    ["file_a", "file_b"],
  );
});

test("media replies map to the dedicated lark flags and reject local paths", () => {
  assert.equal(flagValue(argvFor({ type: "image", image: "img_a" }), "--image"), "img_a");
  assert.equal(flagValue(argvFor({ type: "file", file: "file_a" }), "--file"), "file_a");
  const video = argvFor({ type: "video", video: "file_v", videoCover: "img_c" });
  assert.equal(flagValue(video, "--video"), "file_v");
  assert.equal(flagValue(video, "--video-cover"), "img_c");
  assert.equal(flagValue(argvFor({ type: "audio", audio: "file_a" }), "--audio"), "file_a");
  assert.equal(
    flagValue(argvFor({ type: "image", image: "https://x/y.png" }), "--image"),
    "https://x/y.png",
  );

  const local = normalizeLarkReplyBody({ type: "image", image: "/tmp/a.png" });
  assert.equal(local.ok, false);
  assert.equal(local.error.code, "unsupported_content");
  const dotdot = normalizeLarkReplyBody({ type: "file", file: "../a.pdf" });
  assert.equal(dotdot.ok, false);
});

test("reply_in_thread and idempotency_key are forwarded only when set", () => {
  const plain = argvFor({ type: "text", text: "hi" });
  assert.equal(plain.includes("--reply-in-thread"), false);
  assert.equal(plain.includes("--idempotency-key"), false);

  const threaded = argvFor(
    { type: "text", text: "hi" },
    { replyInThread: true, idempotencyKey: "key-1" },
  );
  assert.ok(threaded.includes("--reply-in-thread"));
  assert.equal(flagValue(threaded, "--idempotency-key"), "key-1");
});

test("text/markdown replies reject attachments (attachments are post-only)", () => {
  // Attachments only ride post content; combining them with text/markdown must
  // fail loudly rather than be silently dropped.
  const text = normalizeLarkReplyBody({ type: "text", text: "hi", attachments: ["file_a"] });
  assert.equal(text.ok, false);
  assert.equal(text.error.code, "invalid_arguments");
  const markdown = normalizeLarkReplyBody({
    type: "markdown",
    markdown: "hi",
    attachments: ["file_a"],
  });
  assert.equal(markdown.ok, false);
  assert.equal(markdown.error.code, "invalid_arguments");
});

test("sendLarkReply enforces the idempotency key length", async () => {
  let called = false;
  const result = await sendLarkReply({
    messageId: "om_1",
    body: { type: "text", text: "hi" },
    idempotencyKey: "x".repeat(51),
    run: async () => {
      called = true;
      return { stdout: "{}", stderr: "" };
    },
  });
  assert.equal(called, false);
  assert.equal(result.error.code, "invalid_arguments");
});

test("sendLarkReply passes the built argv to the runner", async () => {
  let captured;
  const result = await sendLarkReply({
    messageId: "om_1",
    body: { type: "markdown", markdown: "hi" },
    replyInThread: true,
    run: async (_cmd, argv) => {
      captured = argv;
      return { stdout: "{}", stderr: "" };
    },
  });
  assert.deepEqual(result, { ok: true });
  assert.equal(flagValue(captured, "--markdown"), "hi");
  assert.ok(captured.includes("--reply-in-thread"));
});

test("post content is canonicalized so @file/stdin can never be read", () => {
  // A model-supplied `@/path` (or `-`) must never reach `--content` verbatim:
  // parse + re-serialize guarantees the argv starts with `{`.
  const atFile = normalizeLarkReplyBody({
    type: "post",
    content: '@/tmp/secret.json',
  });
  assert.equal(atFile.ok, false);
  assert.equal(atFile.error.code, "invalid_arguments");

  const stdin = normalizeLarkReplyBody({ type: "post", content: "-" });
  assert.equal(stdin.ok, false);

  const canonical = normalizeLarkReplyBody({
    type: "post",
    content: '  {"zh_cn":{"content":[]}}  ',
  });
  assert.equal(canonical.ok, true);
  const argv = buildLarkReplyArgv({ messageId: "om_1", ...canonical.argvFields });
  const contentArg = flagValue(argv, "--content");
  assert.equal(contentArg.startsWith("{"), true);
  assert.equal(contentArg, '{"zh_cn":{"content":[]}}');
});

test("post msgType is whitelisted to lark-cli's supported set", () => {
  const bad = normalizeLarkReplyBody({
    type: "post",
    content: '{"zh_cn":{"content":[]}}',
    msgType: "--as",
  });
  assert.equal(bad.ok, false);
  assert.equal(bad.error.code, "invalid_arguments");

  const ok = normalizeLarkReplyBody({
    type: "post",
    content: '{"zh_cn":{"content":[]}}',
    msgType: "interactive",
  });
  assert.equal(ok.ok, true);
  assert.equal(ok.argvFields.msgType, "interactive");
});

test("bare '-' markdown is rewritten to post JSON, not piped as stdin", () => {
  const argv = argvFor({ type: "markdown", markdown: "-" });
  assert.equal(argv.includes("--markdown"), false);
  assert.equal(flagValue(argv, "--msg-type"), "post");
  assert.deepEqual(JSON.parse(flagValue(argv, "--content")), {
    zh_cn: { content: [[{ tag: "md", text: "-" }]] },
  });
});

test("media replies reject attachments instead of silently dropping them", () => {
  const image = normalizeLarkReplyBody({
    type: "image",
    image: "img_a",
    attachments: ["file_b"],
  });
  assert.equal(image.ok, false);
  assert.equal(image.error.code, "invalid_arguments");
});

test("oversized post content is rejected", () => {
  const big = "x".repeat(300 * 1024);
  const result = normalizeLarkReplyBody({
    type: "post",
    content: JSON.stringify({ zh_cn: { content: [[{ tag: "text", text: big }]] } }),
  });
  assert.equal(result.ok, false);
  assert.equal(result.error.code, "invalid_arguments");
});

test("attachments require msgType post and uploaded file keys", () => {
  const wrongType = normalizeLarkReplyBody({
    type: "post",
    content: '{"zh_cn":{"content":[]}}',
    msgType: "interactive",
    attachments: ["file_a"],
  });
  assert.equal(wrongType.ok, false);
  assert.equal(wrongType.error.code, "invalid_arguments");

  const badKey = normalizeLarkReplyBody({
    type: "post",
    content: '{"zh_cn":{"content":[]}}',
    attachments: ["../etc/passwd"],
  });
  assert.equal(badKey.ok, false);
  assert.equal(badKey.error.code, "invalid_arguments");

  const ok = normalizeLarkReplyBody({
    type: "post",
    content: '{"zh_cn":{"content":[]}}',
    attachments: ["file_a"],
  });
  assert.equal(ok.ok, true);
  assert.deepEqual(ok.argvFields.attachments, ["file_a"]);

  // An empty attachments array is not "has attachments"; it must not force
  // msgType to post.
  const emptyOk = normalizeLarkReplyBody({
    type: "post",
    content: '{"zh_cn":{"content":[]}}',
    msgType: "interactive",
    attachments: [],
  });
  assert.equal(emptyOk.ok, true);
  assert.deepEqual(emptyOk.argvFields.attachments, []);
});
