import assert from "node:assert/strict";
import test from "node:test";
import { assertCatalogParity, localeStore } from "./index";
import { en as workspaceEn, zhCN as workspaceZh } from "./catalogs/workspace";
import { en as initEn, zhCN as initZh } from "./catalogs/initContext";
import { en as filesEn, zhCN as filesZh } from "./catalogs/files";
import { en as analysisEn, zhCN as analysisZh } from "./catalogs/analysis";
import { formatScheduleArgument, formatScheduleRule, buildScheduleOccurrences } from "../lib/scheduleDisplay";
import { buildWorkflowPanelViewModel } from "../lib/workflowProgress";
import { buildThreadAnalysis } from "../lib/threadAnalysis";

test("workspace catalog parity and display language preserve schedule arguments and occurrence facts", () => {
  for (const [en, zh] of [[workspaceEn, workspaceZh], [initEn, initZh], [filesEn, filesZh], [analysisEn, analysisZh]]) {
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
    assert.deepEqual(buildWorkflowPanelViewModel(null, []).runs, []);
  } finally { localeStore.setPreference("en"); }
});
