---
name: maintain-progress
description: 维护项目活跃任务与交付队列。用于任务入队、派发、阻塞变化、owner 完成、review 返工、merge、Capsule 交付、installed-effective 收尾或队列刷新时更新 progress 并归档已收口记录；不用于保存稳定偏好或项目知识。
---

# Maintain Progress

- 数据源为项目根目录的 `.codex/pm-progress.md`；历史在 `.codex/pm-progress-archive/`，索引为其 `index.md`。保留原路径，不另建平行台账。
- 从本次变化的任务 ID、owner、文件或 commit 开始，用 `rg -n` 定位并只读相关段落；仅跨队列调度或刷新时读取活跃队列所需范围。不在每 turn 全读历史。
- 根据真实完成通知、review、Git 和安装证据合并状态。每个活跃项保留 `id, owner, checkout, branch, task_type, depends_on, files, base_commit, status, next_action, validation, commit`，必要时记 `pending_sync_from_main`、`pending_capsule_delivery`；未知项明确写未知。
- 区分实现、review、验证、提交、merge、待安装与 installed-effective；保留 queued、blocked 和尚有后续动作的任务，不把源码或 debug PASS 写成安装生效。
- installed-effective 收尾或队列刷新时，移除无后续动作的完成项，合并重复/冲突条目；有历史价值的证据先归档并更新索引，再从活跃文档移除。保留原始失败和证据边界，不改 rollout/audit，不覆盖他人并发改动。
- `update_plan` 仅展示当前工作板；有状态变化才更新，无变化不重写。完成后检查局部 diff，简要报告队列变化、归档位置及仍待推进的事项。
