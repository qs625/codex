import { getTranslator, registerCatalog } from "../index";

export const en = {
  appServerRestarting: "The backend stopped unexpectedly. Restarting it now — your conversation will resume automatically.",
} as const;
export const zhCN = {
  appServerRestarting: "后端意外退出，正在自动重启，对话恢复后会自动续接。",
} satisfies Record<keyof typeof en, string>;
declare module "../index" { interface MessageNamespaces { runtime: typeof en } }
registerCatalog("runtime", en, zhCN);
export const runtimeText = () => getTranslator("runtime");
