import assert from "node:assert/strict";
import test from "node:test";
import { assertCatalogParity, localeStore } from "./index";
import { en as workspaceEn, zhCN as workspaceZh } from "./catalogs/workspace";
import { en as initEn, zhCN as initZh } from "./catalogs/initContext";
import { en as filesEn, zhCN as filesZh } from "./catalogs/files";
import { en as analysisEn, zhCN as analysisZh } from "./catalogs/analysis";
import { appErrorText, en as appEn, zhCN as appZh, type AppProductError } from "./catalogs/app";
import { formatScheduleArgument, formatScheduleRule, buildScheduleOccurrences } from "../lib/scheduleDisplay";
import { buildThreadAnalysis } from "../lib/threadAnalysis";
import { UiError } from "../lib/shared";
import { getTranslator } from "./index";

test("cached App product errors reproject while raw diagnostics stay exact", () => {
  const error: AppProductError = { messageKey: "eventError", error: "RAW_EVENT_DIAGNOSTIC" };
  const validationError = new UiError("RAW_ATTACHMENT_DIAGNOSTIC", () => getTranslator("app")("alreadySending"));
  try {
    localeStore.setPreference("en");
    assert.equal(appErrorText(error), "Failed to render app-server event: RAW_EVENT_DIAGNOSTIC");
    assert.equal(appErrorText(validationError), "Another message is already being sent.");
    localeStore.setPreference("zh-CN");
    assert.equal(appErrorText(error), "渲染 app-server 事件失败：RAW_EVENT_DIAGNOSTIC");
    assert.equal(appErrorText(validationError), "已有另一条消息正在发送。");
    assert.equal(validationError.message, "RAW_ATTACHMENT_DIAGNOSTIC");
    assert.equal(appErrorText({ messageKey: "archiveUnavailable" }), "此构建未提供 archiveThread。请重新加载 Electron。");
    assert.equal(appErrorText("RAW_SERVER_DIAGNOSTIC"), "RAW_SERVER_DIAGNOSTIC");
    assert.deepEqual(error, { messageKey: "eventError", error: "RAW_EVENT_DIAGNOSTIC" });
  } finally { localeStore.setPreference("en"); }
});

test("workspace catalog parity and display language preserve schedule arguments and occurrence facts", () => {
  for (const [en, zh] of [[workspaceEn, workspaceZh], [initEn, initZh], [filesEn, filesZh], [analysisEn, analysisZh], [appEn, appZh]]) {
    assertCatalogParity(en, zh);
  }
  const schedule = { kind: "every_interval", interval_ms: 3_600_000 };
  const options = { now: "2026-11-11T01:00:00Z", limit: 2 };
  try {
    localeStore.setPreference("en");
    const occurrences = buildScheduleOccurrences(schedule, options);
    const argument = formatScheduleArgument(schedule);
    assert.equal(formatScheduleRule(schedule), "Every 1 hour");
    localeStore.setPreference("zh-CN");
    assert.equal(formatScheduleRule(schedule), "每1 小时");
    assert.equal(formatScheduleArgument(schedule), argument);
    assert.deepEqual(buildScheduleOccurrences(schedule, options), occurrences);
    assert.equal(formatScheduleRule("raw cron expression"), "raw cron expression");
    assert.equal(buildThreadAnalysis(null, 0).monitors.sections[0]?.title, "运行中命令");
  } finally { localeStore.setPreference("en"); }
});

test("init context labels describe the role file as an instruction", () => {
  assert.equal(initEn.agentRole, "Instruction");
  assert.equal(initZh.agentRole, "指令");
  assert.equal(initEn.agentRoleEyebrow, "Instruction");
  assert.equal(initZh.agentRoleEyebrow, "指令");
  assert.equal(initEn.agentRoleSummary, "Instruction UI summary");
  assert.equal(initZh.agentRoleSummary, "指令摘要");
  assert.equal(initEn.role, "Name");
  assert.equal(initZh.role, "名称");
  assert.equal(initEn.roleFile, "Instruction file");
  assert.equal(initZh.roleFile, "指令文件");
});

test("context breakdown disclosure copy names only the hidden categories", () => {
  try {
    localeStore.setPreference("en");
    assert.equal(
      getTranslator("workspace")("showAllCategories", { count: 2 }),
      "Show 2 more categories",
    );
    localeStore.setPreference("zh-CN");
    assert.equal(
      getTranslator("workspace")("showAllCategories", { count: 2 }),
      "显示其余 2 类",
    );
  } finally {
    localeStore.setPreference("en");
  }
});
