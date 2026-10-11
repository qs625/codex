const assert = require("node:assert/strict");
const test = require("node:test");

const {
  formatPayloadRuntimeRecoveryPrompt,
  RESTART_RECOVERY_PROMPTS,
  expectedRuntimeRestartRecoveryPrompt,
  shouldNotifyRuntimeRestartErrorOnSelf,
  shouldNotifyRuntimeRestartRecoveryOnSelf,
} = require("./restartRecoveryPrompts.cjs");

test("restart recovery prompts are centralized and Chinese", () => {
  assert.match(RESTART_RECOVERY_PROMPTS.projectRootFanout, /\p{Script=Han}/u);
  const completed = expectedRuntimeRestartRecoveryPrompt({
    requestId: "restart-1",
    phase: "completed",
    outcomeProof: {
      kind: "committed_active",
      expectedActivationId: "activation-1",
      expectedReleaseId: "release-1",
      launchInstanceId: "launch-1",
      sourceLaunchInstanceId: "launch-source",
      commitRevision: 42,
    },
  });
  assert.match(completed, /\p{Script=Han}/u);
  assert.match(completed, /restart-1/);
  assert.match(completed, /release-1/);
  assert.match(completed, /launch-1/);
  assert.match(completed, /launch-source/);
  assert.match(completed, /revision 42/);
  assert.match(completed, /请勿为了同一个请求连续调用/);
  assert.match(completed, /新的代码修改/);
});

test("restart recovery prompts distinguish fallback and unavailable proof", () => {
  const fallback = expectedRuntimeRestartRecoveryPrompt({
    requestId: "restart-fallback",
    requestedByThreadId: "thread-1",
    phase: "fallback",
    outcomeProof: {
      kind: "fallback",
      expectedReleaseId: "release-new",
      fallbackKind: "seed",
      fallbackReleaseId: "release-seed",
    },
  });
  const unavailable = expectedRuntimeRestartRecoveryPrompt({
    requestId: "restart-legacy",
    requestedByThreadId: "thread-1",
    phase: "proof_unavailable",
    outcomeProof: {
      kind: "proof_unavailable",
      reason: "missing identity",
    },
  });

  assert.match(fallback, /release-new/);
  assert.match(fallback, /release-seed/);
  assert.match(unavailable, /不能证明对应 activation 已 commit/);
  assert.match(unavailable, /missing identity/);
});

test("restart recovery prompts preserve failed and interrupted evidence", () => {
  const failed = expectedRuntimeRestartRecoveryPrompt({
    requestId: "restart-failed",
    phase: "failed",
    error: "构建失败",
    requestedByThreadId: "origin-failed",
  });
  const interrupted = expectedRuntimeRestartRecoveryPrompt({
    requestId: "restart-interrupted",
    phase: "executing",
    requestedByThreadId: "origin-interrupted",
  });

  assert.match(failed, /\p{Script=Han}/u);
  assert.match(failed, /restart-failed/);
  assert.match(failed, /构建失败/);
  assert.match(failed, /origin-failed/);
  assert.match(interrupted, /\p{Script=Han}/u);
  assert.match(interrupted, /restart-interrupted/);
  assert.match(interrupted, /origin-interrupted/);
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

test("expected restart records notify /self with completed or failure details", () => {
  assert.equal(
    shouldNotifyRuntimeRestartRecoveryOnSelf({
      requestId: "restart-completed",
      requestedByThreadId: "thread-1",
      phase: "completed",
    }),
    true,
  );
  assert.equal(
    shouldNotifyRuntimeRestartRecoveryOnSelf({
      requestId: "restart-failed",
      requestedByThreadId: "thread-1",
      phase: "failed",
    }),
    true,
  );
  assert.equal(
    shouldNotifyRuntimeRestartRecoveryOnSelf({
      requestId: "restart-interrupted",
      requestedByThreadId: "thread-1",
      phase: "executing",
    }),
    true,
  );
  assert.equal(
    shouldNotifyRuntimeRestartRecoveryOnSelf({
      requestId: "restart-missing-thread",
      phase: "completed",
    }),
    false,
  );
  assert.equal(
    shouldNotifyRuntimeRestartErrorOnSelf({
      requestId: "restart-alias",
      requestedByThreadId: "thread-1",
      phase: "completed",
    }),
    true,
  );
});
