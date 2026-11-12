# R311 token 速率覆盖调查

2026-11-12，只读完成，无产品修改或重启。

安装后20线程相邻同epoch checkpoint：564 completed attempts均有TTFT，199有Out，365无Out。其中349与正reasoning tokens关联并按已批准设计排除；另16不能从legacy默认0恢复raw Missing/opaque/完整性细分。timing缺失0，UI独立显示TTFT/Out，未复现整个footer消失。

当前Out仅raw reasoning显式0且完整/timing有效的输出相位。增加reasoning/Missing覆盖需定义新指标，不能冒充同义bugfix放宽。证据：`~/.morpheus/analysis-artifacts/r311-generation-coverage/RESULT.md`。
