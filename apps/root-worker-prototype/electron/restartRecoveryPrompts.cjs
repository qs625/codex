"use strict";

const RESTART_RECOVERY_PROMPTS = Object.freeze({
  projectRootFanout:
    "Morpheus 客户端已完成重启。请检查当前持久化上下文，判断是否需要继续执行、重新运行必要检查、说明中断影响，或停止当前工作。",
  expectedRestart: Object.freeze({
    completed: (requestId, proof, sourceThreadId) =>
      `Morpheus 已恢复预期的 Runtime Capsule 重启请求 ${requestId}；Launcher durable committed-selection receipt（control revision ${proof.commitRevision ?? "未知"}）证明 activation ${proof.expectedActivationId} 从 source generation ${proof.sourceLaunchInstanceId ?? "未知"} commit 到 release ${proof.expectedReleaseId}，当前由新 generation ${proof.launchInstanceId} 运行。原始 thread id：${sourceThreadId}。`,
    fallback: (requestId, proof, sourceThreadId) =>
      `Morpheus 已恢复预期的 Runtime Capsule 重启请求 ${requestId}；预期 release ${proof.expectedReleaseId} 未成为 active generation，Launcher 已回退到 ${proof.fallbackKind ?? "unknown"} release ${proof.fallbackReleaseId ?? "未知"}。原始 thread id：${sourceThreadId}。`,
    proofUnavailable: (requestId, proof, sourceThreadId) =>
      `Morpheus 已恢复预期的 Runtime Capsule 重启请求 ${requestId}，但不能证明对应 activation 已 commit 且新 Capsule 已启动：${proof?.reason ?? "缺少 Launcher committed-selection receipt"}。原始 thread id：${sourceThreadId}。`,
    failed: (requestId, error, sourceThreadId) =>
      `Morpheus 已恢复预期的 Runtime Capsule 重启请求 ${requestId}；该请求在重启完成前失败：${error ?? "未知错误"}。原始 thread id：${sourceThreadId}。`,
    interrupted: (requestId, sourceThreadId) =>
      `Morpheus 已恢复预期的 Runtime Capsule 重启请求 ${requestId}；未找到 Host 退出前的正常交接完成记录。原始 thread id：${sourceThreadId}。`,
    followUp:
      "这是预期的重启恢复，不是通用崩溃。该重启请求已恢复，请勿为了同一个请求连续调用 request_runtime_restart；如果后续完成了新的代码修改或需要交付新的 Runtime Capsule，请按正常流程构建并重启。",
  }),
});

function expectedRuntimeRestartRecoveryPrompt(record) {
  const prompt = RESTART_RECOVERY_PROMPTS.expectedRestart;
  const sourceThreadId = record?.requestedByThreadId ?? "未知";
  const proof = record?.outcomeProof ?? {};
  const outcome =
    record?.phase === "failed"
      ? prompt.failed(record.requestId, record.error, sourceThreadId)
      : record?.phase === "fallback"
        ? prompt.fallback(record.requestId, proof, sourceThreadId)
        : record?.phase === "completed"
          ? proof.kind === "committed_active"
            ? prompt.completed(record.requestId, proof, sourceThreadId)
            : prompt.proofUnavailable(record.requestId, proof, sourceThreadId)
          : record?.phase === "proof_unavailable"
            ? prompt.proofUnavailable(record.requestId, proof, sourceThreadId)
            : prompt.interrupted(record?.requestId, sourceThreadId);
  return `${outcome} ${prompt.followUp}`;
}

function shouldNotifyRuntimeRestartRecoveryOnSelf(record) {
  return Boolean(record?.requestId && record?.requestedByThreadId);
}

function formatPayloadRuntimeRecoveryPrompt({
  failedReleaseId,
  reason,
  exitCode,
  signal,
} = {}) {
  const releaseId = nonEmptyString(failedReleaseId) ?? "未知 release";
  const writtenReason = nonEmptyString(reason);
  const exitDetail = [
    Number.isInteger(exitCode) ? `exit code ${exitCode}` : null,
    nonEmptyString(signal) ? `signal ${signal}` : null,
  ]
    .filter(Boolean)
    .join("，");
  const detail = writtenReason
    ? `payload 记录的故障原因：${writtenReason}。`
    : exitDetail
      ? `未找到 payload 写入的故障原因；Launcher 观察到 ${exitDetail}。`
      : "未找到 payload 写入的故障原因，也没有可用的退出信息。";
  return `Morpheus 已从失败的 Runtime Capsule ${releaseId} 回退。${detail} 请检查持久化上下文与运行日志后继续处理。`;
}

function nonEmptyString(value) {
  return typeof value === "string" && value.trim() ? value.trim() : null;
}

module.exports = {
  formatPayloadRuntimeRecoveryPrompt,
  RESTART_RECOVERY_PROMPTS,
  expectedRuntimeRestartRecoveryPrompt,
  shouldNotifyRuntimeRestartErrorOnSelf:
    shouldNotifyRuntimeRestartRecoveryOnSelf,
  shouldNotifyRuntimeRestartRecoveryOnSelf,
};
