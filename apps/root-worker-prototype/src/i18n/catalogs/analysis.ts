import { getTranslator, registerCatalog } from "../index";
export const en = {
  completed: "Completed", failed: "Failed",
  unknown: "Unknown", unavailable: "Unavailable",
  commands: "Live Commands", noCommands: "No live commands.", schedules: "Schedules", noSchedules: "No scheduled listeners.",
  listening: "Listening", running: "Running", scheduleUnavailable: "schedule unavailable",
  today: "Today", tomorrow: "Tomorrow", every: "Every {{duration}}", interval: "Every interval",
  after: "Once after {{duration}}", delay: "Once after delay", daily: "Daily", weekly: "Weekly", once: "Once",
  milliseconds_one: "{{count}} millisecond", milliseconds_other: "{{count}} milliseconds",
  seconds_one: "{{count}} second", seconds_other: "{{count}} seconds",
  minutes_one: "{{count}} minute", minutes_other: "{{count}} minutes",
  hours_one: "{{count}} hour", hours_other: "{{count}} hours",
  days_one: "{{count}} day", days_other: "{{count}} days",
} as const;
export const zhCN = {
  completed: "已完成", failed: "失败",
  unknown: "未知", unavailable: "不可用",
  commands: "运行中命令", noCommands: "没有运行中命令。", schedules: "定时任务", noSchedules: "没有定时监听。",
  listening: "正在监听", running: "运行中", scheduleUnavailable: "定时任务不可用",
  today: "今天", tomorrow: "明天", every: "每{{duration}}", interval: "按间隔重复",
  after: "{{duration}}后执行一次", delay: "延迟后执行一次", daily: "每天", weekly: "每周", once: "一次",
  milliseconds_one: "{{count}} 毫秒", milliseconds_other: "{{count}} 毫秒",
  seconds_one: "{{count}} 秒", seconds_other: "{{count}} 秒",
  minutes_one: "{{count}} 分钟", minutes_other: "{{count}} 分钟",
  hours_one: "{{count}} 小时", hours_other: "{{count}} 小时",
  days_one: "{{count}} 天", days_other: "{{count}} 天",
} satisfies Record<keyof typeof en, string>;
declare module "../index" { interface MessageNamespaces { analysis: typeof en } }
registerCatalog("analysis", en, zhCN);
export const analysisText = () => getTranslator("analysis");
