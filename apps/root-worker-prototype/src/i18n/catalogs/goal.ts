import { getTranslator, registerCatalog } from "../index";
export const en = {
  set: "No active goal to set.", pause: "No active goal to pause.",
  resume: "No active goal to resume.", cancel: "No active goal to cancel.",
} as const;
export const zhCN = {
  set: "没有可设置的活跃目标。", pause: "没有可暂停的活跃目标。",
  resume: "没有可恢复的活跃目标。", cancel: "没有可取消的活跃目标。",
} satisfies Record<keyof typeof en, string>;
declare module "../index" { interface MessageNamespaces { goal: typeof en } }
registerCatalog("goal", en, zhCN);
export const goalText = () => getTranslator("goal");
