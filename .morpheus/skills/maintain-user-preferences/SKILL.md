---
name: maintain-user-preferences
description: 维护用户明确表达的稳定偏好。用于用户提出或纠正跨任务长期工作方式、交互习惯或产品偏好时，定点更新既有 user-preferences；不将临时任务要求、助手猜测或项目实现状态写成偏好。
---

# Maintain User Preferences

- 数据源为项目根目录的 `.morpheus/memory/user-preferences.md`。由本 skill 按需读取维护，不注册为 instruction_files，不放入 instructions 目录，也不创建新注入或平行副本。
- 先确定用户原话的适用范围与是否长期稳定。一次任务的参数、尚待确认的提议、助手推断和测试结论留在任务记录，不推广为长期偏好；用户明确撤回或改口时更新对应偏好。
- 用关键词 `rg -n` 查重并只读匹配条目和必要上下文。用户没有新偏好且没有待解决冲突时不读写，不要求每 turn 扫全文件。
- 在原条目位置合并或替换，写简洁、可执行且保留范围/例外的规则；同一主题不叠加多轮历史。冲突以用户最新明确表达为准，证据不足就保留不确定性，不擅自扩大授权。
- 只在偏好确实影响角色执行流程时，检查并定点调整对应 agent 说明，优先引用已有 skill，不在多个角色复制维护流程。项目事实交由 `maintain-project-understanding`，任务状态交由 `maintain-progress`。
- 检查局部 diff，报告新增/修正/撤回的偏好及其用户来源；保留无关内容和真实历史，不把偏好更新当作功能已实现。
