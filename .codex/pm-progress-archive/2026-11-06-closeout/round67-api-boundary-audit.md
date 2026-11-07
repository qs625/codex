# 第67轮 API边界审计

基线044817f7e，固定三个dev只读，tracked clean，历史素材保持。

dev1限定NO-GO：feedback request snapshot持Option文本化/默认值，
非同型DTO；既有auth-env emit差异与上传诊断历史门禁不重开。
MetricsSink/global OnceLock及timer持不同安装/采样/drop职责。
bounded originator已由metrics-api唯一持有，OTEL仅reexport，真实
process与sqlite metrics消费，不存在名单副本。仅入口/少量adapter与
历史筛选，不称全域caller/test库存，无代码/验证/reviewer唤醒。

dev2限定NO-GO：RolloutConfigView→owned Config做Path/str拥有化，
有真实state_db入口消费；删桥只搬职责。fork/reconstruction/truncation
已是API authority，按历史恢复边界停止。concrete trace仅API reexport，
Invocation/Requester/Payload/Result持不同source/input/output事实；
borrowed request/response序列化避免clone，不合一owned类型。
MCP metadata/disabled context及protocol raw event含真实转换语义。
只核直接定义/consumer/test接线，未运行测试，不声称全图或恢复覆盖。
写盘/append/barrier、runtime source采样与serde时点均保持。

dev3 GO：extension-api AgentSpawner泛型便利契约、专属future与Fn
blanket adapter无host注入/实现/trait object/bound/caller/test消费者。
PM实读agent/mod/root与Cargo核实；完整三文件闭包纯删45行，
两文件退休，root接线及两reexport删除。接受两公开Rust API收窄，
不承诺仓外源码兼容，不迁移spawn语义；真实thread spawning仍属原owner。
registry/contributors/tools与protocol依赖保持，零deps/schema增量。
Cargo lib test=false/doctest=false，不能跑lib tests冒称覆盖；
现enabled_extensions example仅注册/贡献者消费，不涉及旧spawn能力。
code-mode WaitOutcome/provenance/UUID/error/async dispatch及真实empty
registry consumers保留，旧marker/PromptFragment排除不重开。
批准独立review后all-targets check及app debug，不造镜像测试或运行spawn。
实现 `88b40f689345bb521dee40880b7c27009495bce7` 已Git merge，
严格三文件纯删45行；无测试/deps/schema增量。
固定reviewer完整Final PASS先于Rust，独立核例子、Bazel与
hidden/path/include/alias/group/glob/crate rename消费闭包无悬空接线。

剩余lib.rs定点rustfmt check edition2024/skip_children PASS，无格式写入。
Cargo均CARGO_INCREMENTAL=0；codex-extension-api --all-targets check
PASS42.25s，实际覆盖lib codex_extension_api与唯一example target
enabled_extensions，其#[path] child shared_state_extension随之编译，
不能计为第二个example target。test=false/doctest=false，无测试target；
未运行测试、example或spawn，不称运行验证PASS。
app-server debug PASS27.58s；git diff --check PASS，df起止34GiB。
日志 `/tmp/round67-dev3-{format,check,app-debug}.log`。
无cache/release/schema/CLI或广域扩测。稳定规则写project-understanding，
无新用户偏好，agent规则无需修改。
低风险pending_capsule_delivery，当前installed7e6abe0c/source18707674a，
不称安装artifact已含本次删除。无数据迁移/新增监控必要。
