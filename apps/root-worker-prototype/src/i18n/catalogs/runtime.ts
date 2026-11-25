import { getTranslator, registerCatalog } from "../index";

export const en = {
  preparing: "Preparing Runtime Capsule", candidateStaged: "Candidate staged",
  shuttingDownAppServer: "Stopping app-server", exiting: "Switching capsule",
  completed: "Completed", directPayloadObservedExited: "Direct Runtime payload exited",
  legacyTakeoverComplete: "Legacy takeover complete", supervisionDegraded: "Supervision degraded",
  failed: "Failed", restarting: "Restarting",
  preparingMessage: "Building or preparing the candidate Runtime Capsule.",
  candidateStagedMessage: "The candidate Runtime Capsule is staged pending old-generation shutdown.",
  shuttingDownAppServerMessage: "Stopping the current app-server before switching capsules.",
  exitingMessage: "The client is exiting so Launcher can start the selected candidate.",
  completedMessage: "Runtime restart completed.", failedMessage: "Runtime restart failed.",
  restartingMessage: "Runtime restart is in progress.",
  appServerRestarting: "The backend stopped unexpectedly. Restarting it now — your conversation will resume automatically.",
  directMessage: "The exact direct Runtime payload identity was observed exited.",
  warnings_one: "{{count}} warning", warnings_other: "{{count}} warnings",
  processes_one: "{{count}} observed process", processes_other: "{{count}} observed processes",
  degradedMessage: "Runtime supervision continued with {{warnings}} and {{processes}}.",
  legacyMessage_one: "Legacy Runtime supervision migration completed with {{count}} exited process identity.",
  legacyMessage_other: "Legacy Runtime supervision migration completed with {{count}} exited process identities.",
} as const;
export const zhCN = {
  preparing: "正在准备 Runtime Capsule", candidateStaged: "候选版本已暂存",
  shuttingDownAppServer: "正在停止 app-server", exiting: "正在切换 Capsule",
  completed: "已完成", directPayloadObservedExited: "直接 Runtime 进程已退出",
  legacyTakeoverComplete: "旧版接管已完成", supervisionDegraded: "进程监管已降级",
  failed: "失败", restarting: "正在重启",
  preparingMessage: "正在构建或准备候选 Runtime Capsule。",
  candidateStagedMessage: "候选 Runtime Capsule 已暂存，正在等待旧代进程关闭。",
  shuttingDownAppServerMessage: "正在停止当前 app-server，以切换 Capsule。",
  exitingMessage: "客户端正在退出，以便 Launcher 启动所选候选版本。",
  completedMessage: "Runtime 重启已完成。", failedMessage: "Runtime 重启失败。",
  restartingMessage: "Runtime 正在重启。",
  appServerRestarting: "后端意外退出，正在自动重启，对话恢复后会自动续接。",
  directMessage: "已观察到具有确切身份的直接 Runtime 进程退出。",
  warnings_one: "{{count}} 条警告", warnings_other: "{{count}} 条警告",
  processes_one: "{{count}} 个已观察进程", processes_other: "{{count}} 个已观察进程",
  degradedMessage: "Runtime 进程监管继续运行，有{{warnings}}和{{processes}}。",
  legacyMessage_one: "旧版 Runtime 进程监管迁移已完成，有 {{count}} 个已退出进程身份。",
  legacyMessage_other: "旧版 Runtime 进程监管迁移已完成，有 {{count}} 个已退出进程身份。",
} satisfies Record<keyof typeof en, string>;
declare module "../index" { interface MessageNamespaces { runtime: typeof en } }
registerCatalog("runtime", en, zhCN);
export const runtimeText = () => getTranslator("runtime");
