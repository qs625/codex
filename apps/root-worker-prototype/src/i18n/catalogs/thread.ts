import { getTranslator, registerCatalog } from "../index";
export const en = {
  worker: "Worker Agent", defaultAgent: "Default Agent", chat: "Chat",
  systemError: "System Error", active: "Active", waitingTool: "Waiting on Event Tool",
  waitingChild: "Waiting on Subagent", waitingSubscription: "Waiting on Subscription",
  waitingRetrying: "Retrying",
  done: "Done", failed: "Failed", treeChild: "Waiting on subagent",
  treeTool: "Waiting on event tool", treeSubscription: "Waiting on subscription",
  treeApproval: "Waiting on approval", treeInput: "Waiting on input", treeError: "System error",
  approval: "Waiting on Approval", input: "Waiting on Input", running: "Running",
  updated: "Updated {{date}}", yesterday: "Updated Yesterday",
} as const;
export const zhCN = {
  worker: "工作 Agent", defaultAgent: "默认 Agent", chat: "对话",
  systemError: "系统错误", active: "活跃", waitingTool: "等待事件 Tool",
  waitingChild: "等待子 Agent", waitingSubscription: "等待订阅",
  waitingRetrying: "重试中",
  done: "已完成", failed: "失败", treeChild: "等待子 Agent",
  treeTool: "等待事件 Tool", treeSubscription: "等待订阅",
  treeApproval: "等待批准", treeInput: "等待输入", treeError: "系统错误",
  approval: "等待批准", input: "等待输入", running: "运行中",
  updated: "更新于 {{date}}", yesterday: "昨天更新",
} satisfies Record<keyof typeof en, string>;
declare module "../index" { interface MessageNamespaces { thread: typeof en } }
registerCatalog("thread", en, zhCN);
export const threadText = () => getTranslator("thread");
