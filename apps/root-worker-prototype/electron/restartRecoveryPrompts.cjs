"use strict";

const RESTART_RECOVERY_PROMPTS = Object.freeze({
  projectRootFanout:
    "Morpheus 客户端已完成重启。请检查当前持久化上下文，判断是否需要继续执行、重新运行必要检查、说明中断影响，或停止当前工作。",
});

function formatRuntimeRestartRequesterPrompt({
  phase,
  requestId,
  reason,
  outcomeProof,
} = {}) {
  const id = nonEmptyString(requestId) ?? "未知请求";
  if (phase !== "completed") {
    const detail = nonEmptyString(reason)
      ? `失败原因：${reason}。`
      : "未提供进一步失败原因。";
    return `你请求的 Runtime 重启（${id}）未成功完成。${detail} 请检查当前持久化上下文和运行状态，并决定如何继续。`;
  }
  const proof = nonEmptyString(outcomeProof?.kind);
  const proofDetail = proof ? `Launcher 结果证明：${proof}。` : "";
  return `你请求的 Runtime 重启（${id}）已完成。${proofDetail} 请检查当前持久化上下文和运行状态，并继续处理重启前的任务。`;
}

function formatPayloadRuntimeRecoveryPrompt({
  failedReleaseId,
  reason,
  failureType,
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
  const compatibility =
    failureType === "launcher_protocol_incompatible"
      ? "外层 Launcher 与该 Runtime 的 renderer-readiness 协议不兼容，必须先通过 Desktop installer 更新 Launcher。"
      : "";
  return `Morpheus 已从失败的 Runtime Capsule ${releaseId} 回退。${compatibility}${detail} 请检查持久化上下文与运行日志后继续处理。`;
}

function nonEmptyString(value) {
  return typeof value === "string" && value.trim() ? value.trim() : null;
}

module.exports = {
  formatPayloadRuntimeRecoveryPrompt,
  formatRuntimeRestartRequesterPrompt,
  RESTART_RECOVERY_PROMPTS,
};
