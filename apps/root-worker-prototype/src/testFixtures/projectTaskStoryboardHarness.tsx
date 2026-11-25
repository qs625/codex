import React, { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";

import { ProjectTaskBoardPanel } from "../components/ProjectTaskBoardPanel";
import type { ProjectTask } from "../types";
import "../styles.css";

// Real component, real snapshot shape: only the IPC bridge is faked so the
// board renders the same code paths as the app. Used to replay the design
// storyboard and capture screenshots; never shipped in the app bundle.

const progress = (
  seq: number,
  text: string,
  author: string | null,
  at: number,
) => ({ seq, text, author, at });

const tasks: ProjectTask[] = [
  {
    id: "T-101",
    title: "接入项目任务只读快照",
    description: "客户端只消费后端快照，不维护本地任务账本。",
    status: "todo",
    needsDecision: false,
    decisionPrompt: null,
    createdAt: 1_764_000_000_000,
    updatedAt: 1_764_000_000_000,
    progress: [],
  },
  {
    id: "T-102",
    title: "检查任务卡片的窄面板可读性",
    description: "右栏最小宽度下保持列宽与横向滚动，不压缩文字。",
    status: "todo",
    needsDecision: false,
    decisionPrompt: null,
    createdAt: 1_764_000_100_000,
    updatedAt: 1_764_000_100_000,
    progress: [progress(1, "已确认 271px 内容区列宽 210px。", "owner_dev", 1_764_000_200_000)],
  },
  {
    id: "T-103",
    title: "补任务快照的订阅与重连测试",
    description: [
      "覆盖断线重连后不重复插入、不丢失最终状态；用 `snapshot.version` 丢弃旧响应。",
      "",
      "**背景**",
      "",
      "- 快照订阅目前只在面板重新激活时刷新",
      "  - 断开 Host 连接 10 秒",
      "  - 重新连接后切换回任务板",
      "- 期望：整份快照替换，不重复、不回退",
      "",
      "> 不要做客户端增量 merge；旧版本响应直接丢弃。",
      "",
      "| 场景 | 期望 |",
      "| - | - |",
      "| 重连 | 整份替换 |",
      "| 旧响应 | 丢弃 |",
      "",
      "```ts",
      "if (next.version < current.version) return current;",
      "```",
      "",
      "参考 [设计稿](https://example.test/design)。",
    ].join("\n"),
    status: "doing",
    needsDecision: true,
    decisionPrompt: "先补订阅重连测试，还是先做卡片移动反馈？",
    createdAt: 1_764_000_300_000,
    updatedAt: 1_764_001_800_000,
    progress: [
      progress(3, "列出 3 个断线与重连用例，等待确认优先级。", "reviewer", 1_764_001_800_000),
      progress(2, "已定位旧快照未丢弃的问题，准备补测试。", "owner_dev", 1_764_001_600_000),
      progress(1, "任务创建，归属 /self/ui_design。", "PM", 1_764_000_400_000),
    ],
  },
  {
    id: "T-104",
    title: "设计卡片移动后的轻量反馈",
    description: "短促高亮 + 文本状态，尊重减少动态效果偏好。",
    status: "doing",
    needsDecision: false,
    decisionPrompt: null,
    createdAt: 1_764_000_500_000,
    updatedAt: 1_764_000_500_000,
    progress: [],
  },
  {
    id: "T-100",
    title: "确认第 8 个右侧面板入口",
    description: "沿用现有 rail 图标尺寸、激活条与折叠规则。",
    status: "done",
    needsDecision: false,
    decisionPrompt: null,
    createdAt: 1_764_000_600_000,
    updatedAt: 1_764_000_700_000,
    progress: [progress(1, "入口已确认。", "owner_dev", 1_764_000_700_000)],
  },
];

type Mode =
  | "board"
  | "board-sparse"
  | "detail-long"
  | "detail-single"
  | "detail-empty"
  | "empty";

function readMode(): Mode {
  const value = new URLSearchParams(window.location.search).get("mode");
  if (
    value === "board-sparse" ||
    value === "detail-long" ||
    value === "detail-single" ||
    value === "detail-empty" ||
    value === "empty"
  ) {
    return value;
  }
  return "board";
}

function fixtureTasks(mode: Mode): ProjectTask[] {
  if (mode === "empty") return [];
  // Only todo tasks: the doing/done columns are empty, which exercises the
  // per-column empty copy.
  if (mode === "board-sparse") {
    return tasks.filter((task) => task.status === "todo");
  }
  return tasks;
}

(window as unknown as { codexDesktop: unknown }).codexDesktop = {
  snapshot: async ({ cwd }: { cwd: string }) => ({
    ok: true,
    version: 7,
    projectPath: cwd,
    tasks: fixtureTasks(readMode()),
  }),
  create: async () => ({
    ok: false,
    error: { code: "fixture", message: "read-only harness" },
  }),
  subscribeProjectTasksChanged: () => () => {},
};

function Harness() {
  const mode = readMode();
  const widthParam = Number(
    new URLSearchParams(window.location.search).get("width"),
  );
  const width = Number.isFinite(widthParam) && widthParam > 0 ? widthParam : null;
  const [createFormOpen, setCreateFormOpen] = useState(false);
  useEffect(() => {
    document.body.dataset.mode = mode;
    if (mode === "detail-long") {
      // Open the long-description task by clicking its card once rendered.
      const timer = window.setTimeout(() => {
        const card = document.querySelector<HTMLButtonElement>(
          '[data-task-id="T-103"]',
        );
        card?.click();
      }, 120);
      return () => window.clearTimeout(timer);
    }
    return undefined;
  }, [mode]);
  return (
    <div
      id="panel-frame"
      style={{ height: "100vh", width: width ? `${width}px` : "100%" }}
    >
      <div className="project-task-panel" style={{ height: "100%" }}>
        <ProjectTaskBoardPanel
          cwd={mode === "empty" ? "/self/design_sandbox" : "/self/ui_design"}
          active
          createFormOpen={createFormOpen}
          onRequestCreate={() => setCreateFormOpen(true)}
          onCloseCreate={() => setCreateFormOpen(false)}
          onTaskCreated={() => setCreateFormOpen(false)}
          onTaskCountChange={() => {}}
          onSendTaskMessage={async () => {}}
        />
      </div>
    </div>
  );
}

createRoot(document.getElementById("root")!).render(<Harness />);
