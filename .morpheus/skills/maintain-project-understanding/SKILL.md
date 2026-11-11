---
name: maintain-project-understanding
description: 维护证据支持的稳定项目事实与架构约束。用于实现、审查、合并、安装验收或调查产生长期有效的新事实，以及发现旧理解过期或冲突时，定点整理 project-understanding；不将临时进度、假设或用户偏好当作已证实事实。
---

# Maintain Project Understanding

- 数据源为项目根目录的 `.morpheus/memory/project-understanding.md`。由本 skill 按需读取维护，不注册为 instruction_files，不放入 instructions 目录，也不另造注入 authority。
- 先核本次相关的源码、commit、review、测试或安装证据。区分事实、设计要求、假设及未知项；源码实现、Git merge、普通构建、真实安装和用户验收分别记录，不互相冒充。
- 按主题、符号、路径或轮次用 `rg -n` 定位，只读相关段落；必要时按 progress 归档索引查原证据。不因普通 turn 全读、全写或重述整个项目历史。
- 将可复用的结论合并到现有主题，保留关键不变量、适用条件和证据定位。临时任务状态交由 `maintain-progress`，用户偏好交由 `maintain-user-preferences`，不在此复制完整队列或验证日志。
- 新证据推翻旧结论时修正或清理过期/冲突内容；需要保留的历史先归档到既有 `.codex/pm-progress-archive/` 并更新索引，不把互斥事实持续堆叠。保留失败、未知与验证范围，不改真实 rollout/audit 或无关数据。
- 仅在稳定事实影响执行约束时定点核对相关 agent 规则，避免重复维护流程。检查局部 diff，报告事实变化、证据与未解决的不确定项；没有新事实就不写。
