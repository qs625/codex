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
实现、review与验证证据待收。

dev3限定NO-GO，固定reviewer独立判断核验通过，零运行测试。
ThreadContextCapability两个hook方法/Outcome虽仅声明和Session实现，
完整链仍含invalid-turn阻断、pre Blocked/updated_input、post stop/feedback
fallback、hooks runtime真实执行与started/completed events和context发布。
尚未证明上游断链应退休还是需接线；不能仅删adapter留下执行壳，
也不能用共享型identity测试或context投影单测证明整链可退休。
emit_tool_read_metric另有真实metric分类与exec resolver职责，本轮不扩。
无源码/API改动，不修hook接线；未来重开先确定产品contract，再要求
pre/post/direct/nested dispatch及事件/context端到端证据。
