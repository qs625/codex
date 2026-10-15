const assert = require("node:assert/strict");
const test = require("node:test");

const {
  formatPayloadRuntimeRecoveryPrompt,
  RESTART_RECOVERY_PROMPTS,
} = require("./restartRecoveryPrompts.cjs");

test("generic restart recovery prompt is model-visible Chinese input", () => {
  assert.match(RESTART_RECOVERY_PROMPTS.projectRootFanout, /\p{Script=Han}/u);
  assert.match(
    RESTART_RECOVERY_PROMPTS.projectRootFanout,
    /检查当前持久化上下文/,
  );
});

test("payload recovery formatter prefers payload-written reason", () => {
  const prompt = formatPayloadRuntimeRecoveryPrompt({
    failedReleaseId: "release-bad",
    reason: "app-server 启动失败",
    exitCode: 1,
  });

  assert.match(prompt, /\p{Script=Han}/u);
  assert.match(prompt, /release-bad/);
  assert.match(prompt, /app-server 启动失败/);
  assert.doesNotMatch(prompt, /exit code 1/);
});

test("payload recovery formatter falls back to Launcher exit evidence", () => {
  const prompt = formatPayloadRuntimeRecoveryPrompt({
    failedReleaseId: "release-bad",
    exitCode: 9,
    signal: "SIGTERM",
  });

  assert.match(prompt, /release-bad/);
  assert.match(prompt, /exit code 9/);
  assert.match(prompt, /signal SIGTERM/);
});
