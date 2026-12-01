import { getTranslator, registerCatalog } from "../index";
import { displayUiError, UiError } from "../../lib/shared";
export const en = {
  resizeSidebar: "Resize sidebar", workspace: "Workspace", workspaceTabs: "Workspace object tabs",
  addTab: "Add workspace tab", closeTab: "Close {{title}}", resizeRight: "Resize right panel", chat: "Chat",
  openFile: "Open file…", openFileDescription: "Open any file on disk",
  refreshConflict: "Could not refresh the thread while live updates were arriving. Reactivate the tab to try again.",
  workspaceRequired: "Project chat needs a workspace path from the app server.",
  projectRequired: "Project chat needs a project path.",
  turnChanged: "The running turn changed. Refreshed the thread status.",
  historicalContext: "This historical Init Context is no longer current. Open the current context from the right panel.",
  eventError: "Failed to render app-server event: {{error}}",
  rootDelete: "Project chat cannot be deleted from the subagent menu.",
  deleteUnavailable: "This build does not expose deleteAgent. Please reload Electron.",
  chatDelete: "Only chat conversations can be deleted from Chat.",
  projectDelete: "Only project chats can be deleted from Projects.",
  archiveUnavailable: "This build does not expose archiveThread. Please reload Electron.",
  relatedThread: "Related thread is unavailable.", configUpdating: "Thread configuration is still updating.",
  alreadySending: "Another message is already being sent.",
  browserUnavailable: "A safe browser preview is unavailable for this HTML file.",
  runtimeFailed: "Runtime Capsule restart failed.",
  authExpiredTitle: "Sign-in expired",
  authExpiredDetail: "Your credentials can no longer be refreshed: {{detail}} Sign in again to keep using connected apps and plugins.",
  authExpiredDetailNoReason: "Your credentials can no longer be refreshed. Sign in again to keep using connected apps and plugins.",
  authExpiredSignIn: "Sign in again",
  authExpiredDismiss: "Dismiss",
} as const;
export const zhCN = {
  resizeSidebar: "调整侧栏大小", workspace: "工作区", workspaceTabs: "工作区对象标签页",
  addTab: "添加工作区标签页", closeTab: "关闭 {{title}}", resizeRight: "调整右侧面板大小", chat: "对话",
  openFile: "打开文件…", openFileDescription: "打开磁盘上任意位置的文件",
  refreshConflict: "实时更新到达时无法刷新 Thread。请重新激活标签页以重试。",
  workspaceRequired: "项目对话需要 app-server 提供工作区路径。",
  projectRequired: "项目对话需要项目路径。",
  turnChanged: "运行中的 turn 已更改。已刷新 Thread 状态。",
  historicalContext: "此历史 Init 上下文已不是当前上下文。请从右侧面板打开当前上下文。",
  eventError: "渲染 app-server 事件失败：{{error}}",
  rootDelete: "无法从子 Agent 菜单删除项目对话。",
  deleteUnavailable: "此构建未提供 deleteAgent。请重新加载 Electron。",
  chatDelete: "只能从对话列表中删除普通对话。",
  projectDelete: "只能从项目列表中删除项目对话。",
  archiveUnavailable: "此构建未提供 archiveThread。请重新加载 Electron。",
  relatedThread: "关联的 Thread 不可用。", configUpdating: "Thread 配置仍在更新。",
  alreadySending: "已有另一条消息正在发送。",
  browserUnavailable: "此 HTML 文件的安全浏览器预览不可用。",
  runtimeFailed: "Runtime Capsule 重启失败。",
  authExpiredTitle: "登录已失效",
  authExpiredDetail: "凭据已无法刷新：{{detail}} 请重新登录，以继续使用已连接的 apps 与插件。",
  authExpiredDetailNoReason: "凭据已无法刷新。请重新登录，以继续使用已连接的 apps 与插件。",
  authExpiredSignIn: "重新登录",
  authExpiredDismiss: "关闭提示",
} satisfies Record<keyof typeof en, string>;
declare module "../index" { interface MessageNamespaces { app: typeof en } }
registerCatalog("app", en, zhCN);
export const appText = () => getTranslator("app");
export type AppProductError =
  | { messageKey: "refreshConflict" | "workspaceRequired" | "projectRequired" | "turnChanged" | "historicalContext"
      | "rootDelete" | "deleteUnavailable" | "chatDelete" | "projectDelete" | "archiveUnavailable"
      | "browserUnavailable" | "runtimeFailed" }
  | { messageKey: "eventError"; error: string };

export function appErrorText(value: string | AppProductError | UiError | null) {
  if (value === null || typeof value === "string") return value;
  if (value instanceof UiError) return displayUiError(value);
  const t = appText();
  return value.messageKey === "eventError"
    ? t("eventError", { error: value.error })
    : t(value.messageKey);
}
