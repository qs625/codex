const test = require("node:test");
const assert = require("node:assert/strict");

const {
  buildLarkReplyArgv,
  resolveLarkIdentity,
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
