import catalog from "../../../shared/nativeUiCatalog.json";
import { registerCatalog } from "../index";
export const en = catalog.en;
export const zhCN = catalog["zh-CN"];
declare module "../index" { interface MessageNamespaces { native: typeof en } }
registerCatalog("native", en, zhCN);
