# 第69轮有限重复库存

基线8e6de46b1，PM对七个API/history目录做启发式函数体匹配，
结果`/tmp/morpheus-round69-heuristic-clones.json`。首版把trait签名后
下一个函数体误认作body，已加分号终止筛选后重算54组；仍是简单
brace/whitespace启发式，非Rust parser、可达性或语义证明。
只取三条线索交固定owner逐处核验，无机器结果直接授权删除。

dev1 raw TOML merge限定NO-GO：精确命中第三十一轮历史已审线索。
plugin/skill private raw overlay同文，config-state同名实现含path/
alias normalization，不能直接替换。仅为15行新增跨域public helper或
依赖不形成更好authority；不同stack过滤/folder/disabled不合并。
本轮只核两body/四direct caller/root/manifest，非新完整caller库存。

dev2 protocol旧history子树限定NO-GO：真实pub mod thread_history
及七child进入生产Rust模块树，root glob公开build_turns/Builder。
protocol/tests/thread_and_turn真实接线并直接消费，多处legacy/
compaction/schedule断言；不是Bazel glob或未接线旧harness。
不删子树，不比较合并两assembler；tests子目录是否另有orphan
需另立完整证据，不能顺带退休。静态接线不代表运行PASS。

dev3 guardian GO：两处build_item_from_guardian_event除可见性外
62行同文，同GuardianAssessmentEvent/CommandExecutionStatus输入、
ThreadItem输出，无I/O/async/权限决策。PM实读helper与history/app
caller，status/turn/upsert/通知阶段仍归原caller。
批准protocol既有owner共享，history以pub use保原compat/root路径，
接受新增protocol root helper公开路径；不加wrapper/DTO/deps/schema。
保target_item_id而非assessment id、Command原文clone、Execve空argv
补program/非空替换argv0、四非command action None及各空字段。
原产品body逐字不动；唯一owner增边界测试与两个history回归。
dev2无实施，protocol mod冲突解除。实现/review/运行证据待收。

dev1/2均无编辑/Rust验证/reviewer唤醒，素材保持。非全workspace审计。
