import { getTranslator, registerCatalog } from "../index";
export const en = {
  rendererError: "Renderer error", needsRefresh: "Root Worker needs a refresh", reload: "Reload",
  unexpectedError: "The renderer hit an unexpected error.",
  selfTitle: "Morpheus self command", selfClose: "Close self command", selfInput: "Self command input",
  selfPlaceholder: "Ask /self to change Morpheus...", cancel: "Cancel", sending: "Sending...", sendSelf: "Send to /self",
  desktopOnly: "Self command is only available in the desktop app.",
  packagedOnly: "Self command is available after installing the packaged app.",
  selfUnavailable: "Self command is unavailable.",
  threadCompleted: "Project thread completed", auto: "Auto",
} as const;
export const zhCN = {
  rendererError: "Renderer 错误", needsRefresh: "Root Worker 需要刷新", reload: "重新加载",
  unexpectedError: "Renderer 遇到了意外错误。",
  selfTitle: "Morpheus self 命令", selfClose: "关闭 self 命令", selfInput: "Self 命令输入",
  selfPlaceholder: "请 /self 修改 Morpheus…", cancel: "取消", sending: "发送中…", sendSelf: "发送到 /self",
  desktopOnly: "Self 命令仅在桌面应用中可用。",
  packagedOnly: "安装打包应用后即可使用 self 命令。",
  selfUnavailable: "Self 命令不可用。",
  threadCompleted: "项目 Thread 已完成", auto: "自动",
} satisfies Record<keyof typeof en, string>;
declare module "../index" { interface MessageNamespaces { shell: typeof en } }
registerCatalog("shell", en, zhCN);
export const shellText = () => getTranslator("shell");
