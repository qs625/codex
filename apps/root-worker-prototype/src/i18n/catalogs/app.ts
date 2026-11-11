import { registerCatalog } from "../index";
export const en = {
  resizeSidebar: "Resize sidebar", workspace: "Workspace", workspaceTabs: "Workspace object tabs",
  addTab: "Add workspace tab", closeTab: "Close {{title}}", resizeRight: "Resize right panel", chat: "Chat",
} as const;
export const zhCN = {
  resizeSidebar: "调整侧栏大小", workspace: "工作区", workspaceTabs: "工作区对象标签页",
  addTab: "添加工作区标签页", closeTab: "关闭 {{title}}", resizeRight: "调整右侧面板大小", chat: "对话",
} satisfies Record<keyof typeof en, string>;
declare module "../index" { interface MessageNamespaces { app: typeof en } }
registerCatalog("app", en, zhCN);
