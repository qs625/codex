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

## 第68轮完整构建与同内容安装验收（2026-11-07）

上述pending已收口为source-validated / installed-content-equivalent。
完整producer source `7eff83458cbe98342192c7efcbb5f3901a390684`
成功，但内容release仍为
`sha256:7e6abe0cb38511f634db3456c1890900576755798072471a50061784374a3685`，
与当前完全一致；未实例化API删除未改变运行内容。
候选签名/入口/hash PASS。一次完整restart后实际与候选manifest
严格全对象比较首先失败，保留该差异；后续逐key核唯一不同为metadata，
actual source仍`18707674aaf09383e223f716296c10f40283b80e`，
candidate source为7eff83458；entries/launch/target/processSupervision一致。
不声称逐字manifest相等、实际artifact来源更新或新payload identity。

实际deep/strict codesign、entrypoint、app-server SHA256均PASS：
`cadbe90f6784faf3aa236911c4c328e4e6397f1d30cb9b66c69657e96f1bbea9`。
selected.capsule==externalCurrent，directChild release一致。
control548611，Launcher22263→payload2541→app-server2549，
进程路径来自selected artifact。稳定Launcher已知same-release分类问题
再次发生：lastDiagnostic supervisor_retry，exit status0，
2026-11-07T10:28:31.103Z；随后自动恢复，active /self续行。
该诊断未修复，仍独立blocked_stable_shell_delivery，不覆盖signed外壳。

全部收尾后采六Done基线，重启前后完整snapshot严格相等，含final、
model及typed计数。task_started144/41/167/69/151/60，
user_message1/1/1/1/3/1，turn_aborted全0。基线后未唤醒六线程，
未重跑check/debug，未虚构runtime tests。
证据`/tmp/morpheus-round68-`前缀：build.log、capsule.json、before.json、
after.json、control.json、processes.txt、verification.json。
df约34GiB，无cache/hydrate；Capsule不含独立CLI。
稳定content/source区分规则写入project-understanding，无新偏好或
agent规则变更。progress移除本项pending，历史Launcher问题保留。
