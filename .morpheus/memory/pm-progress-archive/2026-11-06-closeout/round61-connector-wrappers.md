# 第61轮：connector discovery 旧包装闭包

基线8910dea72，三个固定owner并行只读审计，无新增checkout。
dev1 model/telemetry限定NO-GO：原SSE/WS同型clone桥已退休，
现summary由session-telemetry-api唯一定义，client借用直传。
DisabledSessionTelemetryFactory有真实service_api child及thread manager
consumer；root private import不能按表面引用数删除。bundled_models_response
有生产catalog caller。transport telemetry的SSE/WS投影负责不同输入域的
解析、错误、None、EOF/Ping/Pong事实，不是identity；logical scope默认
实现与retry/恢复相邻，本轮不扩搜。此为局部排除，不是全API死项审计。
无改动，无Cargo/fmt/tests/build，不把NO-GO称运行验证PASS。

dev2提出并获PM代码核实批准：严格mcp-service的connectors.rs/lib.rs，
退休无consumer的with_options便利分支与with_options_and_status纯异步
转发层及两public reexport；正常list入口原位直调现有
with_environment_provider，保false/await?/connectors投影。
现有environment owner负责auth/cache/ready/permission/filter/shutdown，
不移动其实现。真实app-server/TUI直接环境入口保持。
接受两个仓外Rust源码API路径删除成本，不承诺future布局或栈帧不变。
6项inline connector测试不等于OAuth/HTTP/ready故障E2E。
实现commit `3c22561122f0ca423c8bb0b471050a5dec04c801` 已Git merge。
严格两文件+1/-48净减47；真实environment函数定义至文件末尾与base
逐字节不变。固定reviewer完整静态Final PASS先于Rust验证，PM复核diff。
无新测试/抽象/deps/schema；无新用户偏好，agent规则无需修改。

初次fmt check失败，原log `/tmp/round61-dev2-fmt.log` 保留；
base stdin check同样imports排序Diff，与首轮所有+/-行完全一致。
stdin exit0仍有Diff，不算baseline PASS。base lib无Diff。
经PM明确授权reorder_imports=false/skip_children两文件check PASS，
无格式写入；未改baseline排序，不称首轮fmt通过。
对应日志`fmt-base-connectors.log`、`fmt-base-lib.log`、
`fmt-no-import-reorder.log`均使用`/tmp/round61-dev2-`前缀。

Cargo CARGO_INCREMENTAL=0，`mcp-service --lib connectors::tests`实际
6PASS/0failed/143filtered（compile43.74s/test0.32s），app-server debug
PASS47.14s；日志同前缀`connectors-tests.log`、`app-debug.log`。
git diff --check PASS，磁盘43→42GiB；无Cargo失败/重跑/扩suite/cache/CLI。
stable imports_granularity、既有linker compact unwind与proc-macro-error2
future-incompat warnings保留。窗口已释放。
本项低风险待下一完整Capsule；当前installed e824211a/source7d1f80a17，
不称当前artifact已含本轮删除。稳定ownership规则已写project-understanding。

dev3限定NO-GO，固定reviewer独立判断核验通过，零运行测试。
ThreadContextCapability两个hook方法/Outcome虽仅声明和Session实现，
完整链仍含invalid-turn阻断、pre Blocked/updated_input、post stop/feedback
fallback、hooks runtime真实执行与started/completed events和context发布。
尚未证明上游断链应退休还是需接线；不能仅删adapter留下执行壳，
也不能用共享型identity测试或context投影单测证明整链可退休。
emit_tool_read_metric另有真实metric分类与exec resolver职责，本轮不扩。
无源码/API改动，不修hook接线；未来重开先确定产品contract，再要求
pre/post/direct/nested dispatch及事件/context端到端证据。

第63轮已随round62完成完整Capsule安装289a3401/source8a894f964；
本项pending_capsule_delivery已解除。签名/hash/manifest/进程链及
六Done严格不变证据见同目录round62-boundary-audit.md第63轮交付段。
