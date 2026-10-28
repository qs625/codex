const assert = require("node:assert/strict");
const test = require("node:test");

const {
  formatPayloadRuntimeRecoveryPrompt,
  formatRuntimeRestartRequesterPrompt,
  RESTART_RECOVERY_PROMPTS,
} = require("./restartRecoveryPrompts.cjs");

test("generic restart recovery prompt is model-visible Chinese input", () => {
  assert.match(RESTART_RECOVERY_PROMPTS.projectRootFanout, /\p{Script=Han}/u);
  assert.match(
    RESTART_RECOVERY_PROMPTS.projectRootFanout,
    /检查当前持久化上下文/,
  );
});

test("requester recovery prompt distinguishes completed and failed outcomes", () => {
  const completed = formatRuntimeRestartRequesterPrompt({
    phase: "completed",
    requestId: "restart-1",
    outcomeProof: { kind: "committed_active" },
  });
  const failed = formatRuntimeRestartRequesterPrompt({
    phase: "failed",
    requestId: "restart-2",
    reason: "candidate did not become ready",
  });
  const fallback = formatRuntimeRestartRequesterPrompt({
    phase: "fallback",
    requestId: "restart-3",
    reason: "candidate rolled back",
    outcomeProof: { kind: "fallback" },
  });

  assert.match(completed, /restart-1/);
  assert.match(completed, /已完成/);
  assert.match(completed, /committed_active/);
  assert.match(failed, /restart-2/);
  assert.match(failed, /未成功完成/);
  assert.match(failed, /candidate did not become ready/);
  assert.match(fallback, /未成功完成/);
  assert.match(fallback, /candidate rolled back/);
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

test("payload recovery formatter identifies launcher protocol incompatibility", () => {
  const prompt = formatPayloadRuntimeRecoveryPrompt({
    failedReleaseId: "release-new",
    failureType: "launcher_protocol_incompatible",
    reason: "renderer readiness capability missing",
  });

  assert.match(prompt, /Desktop installer/);
  assert.match(prompt, /Launcher/);
  assert.match(prompt, /renderer-readiness/);
});
