# Submission channel close 旧记录复核

基线 e9b291fae，owner_dev_3 与 PM 只读检查；无测试/Cargo/源码改动。

旧“submission-loop channel close lacks TurnAborted”已陈旧，不再据此修复：
handlers.rs 关闭队列分支复用 shutdown_session_runtime(Interrupted)，
先 abort_all_tasks，再关 conversation/commands/MCP/guardian，最后 thread-stop。
tasks/mod.rs drain 真实 tasks，经 handle_task_abort 记录/flush marker 后发送
typed TurnAborted；idle 无 task 不伪造事件。既有 idle/active channel-close
测试库存覆盖 extension hook 顺序，但不是本轮实跑结果，也不等于直接
wire/durable DB 断言。channel-close 不等价于 runtime-restart fail-closed barrier。

native Codex 持 tx_sub，后台 loop 只持 Session/rx；所有外部 CodexThread
Arc 释放时 sender exhaustion 可达。delegate 的 tx_ops 关闭不等于 native
关闭，因为 forward_events 仍持 native owner，取消另走 shutdown_delegate。
正常 root cancellation token 唯一 cancel owner 是 handle_task_abort；
任务和 getter 得 child token，未发现 still-active root 已取消的生产来源。
不能以手动 cancel fixture 证明 early-return 会丢事件。

独立候选：abort_all_tasks(Interrupted) 结束时会 maybe_start_turn_for_pending_work，
正常 shutdown/channel-close 调用该函数后还继续 teardown。若有真正 pending
work、idle 且 restart permit 可得，源码可能创建新 task 后关闭依赖 runtime。
目前仅源码疑点，未动态复现，不宣称安装态缺陷已证实。
PM 另派有界验证/修复 brief：先设计/测试 proposal 独立 review，再精确基线
复现；保持非 shutdown 的 queued-work 活性，不换 abort reason 掩盖问题，
不新增持久化 flag/client 状态机，不扩大成 restart 重写。
