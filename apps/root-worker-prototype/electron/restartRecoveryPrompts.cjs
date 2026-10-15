"use strict";

const RESTART_RECOVERY_PROMPTS = Object.freeze({
  projectRootFanout:
    "Morpheus 客户端已完成重启。请检查当前持久化上下文，判断是否需要继续执行、重新运行必要检查、说明中断影响，或停止当前工作。",
});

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
};
