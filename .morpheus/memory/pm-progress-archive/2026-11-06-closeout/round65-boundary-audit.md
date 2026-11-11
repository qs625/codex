# 第65轮边界审计

基线3849a4e8d，固定三dev只读；不新建checkout。

dev1限定NO-GO：无commandEvent模块，不据字面猜建owner；既往
notification退休、safeJson/schedule不同格式、rightPanel/inspector排除
不重开。clientLifecycleFailureReason仍有App真实consumer，持typed failed
gate、trim及fallback，命中历史完整审计后停止。仅入口与历史筛选，
非全前端字符串/动态bundle库存。无代码/验证/reviewer唤醒，素材保留。

dev2限定NO-GO：ActiveNetworkApproval到DeferredNetworkApproval
有mode/id条件，类型及Clone能力不同，finish持typed async错误；真实
command/thread/approval调用存在。PermissionRequestPayload::bash
持JSON构造，policy check/default options有生产和测试consumer，
删短wrapper只搬默认值，不退休算法。raw TOML requirements解析不与
runtime policy同形，不改变错误时点。历史guardian/共享approval类型
不重开。有限库存无新增identity闭包，不称动态验证PASS。

dev3 GO获PM批准：history compat format_shell_command/shell_escape与
protocol item_builders现有实现逐字相同。保留protocol唯一quote/join
算法，history删完整20行副本，新增root公开formatter路径成本接受，
不因收益行数小保留平行字符策略。零deps/schema/DTO/utility增量。
保empty argv/arg、完整ASCII安全字节名单、其他字节外包单引号及
内部单引号转义、输入顺序single-space join，不trim或执行shell。
guardian Execve program替换/补argv仍属原builder，Command原文透传。
map_notify_on及两边item builder、身份/status/通知/恢复不合并。
唯一owner补表驱动边界测试，真实history begin/end/guardian重建路径
focused回归；不称重建覆盖实际exec。实施/review/验证证据待收。

实现 `ce41dbc8db68493923641581a69b0f6b1119cd00` 已Git merge。
严格3文件+34/-22总净+12，生产净-19/测试+31；原quote/join body及
private escape逐字一致，仅formatter pub可见性加法。
固定reviewer完整及格式后增量Final PASS先于Cargo。
指定三文件rustfmt skip_children；baseline guardian reexport误移已恢复，
最终无旧排序churn。原log `/tmp/round65-dev3-format.log`与
`before-format.diff`保留；git diff --check PASS。

Cargo全CARGO_INCREMENTAL=0，四项exact各1PASS：
protocol quoting（255filtered）、history command_events、
completion replay、guardian execve重建（各138filtered）。
新test覆盖空argv/arg、安全ASCII名单、space/tab/Unicode/newline/
backslash/$/double quote/apostrophe与ordered join精确文本。
app-server debug PASS32.39s；日志
`/tmp/round65-dev3-{quoting,command-events,completion,guardian,app-debug}.log`。
df起止34GiB，无全suite/cache/schema/CLI/release。
history仅重建展示，非真实exec运行覆盖。
稳定规则写project-understanding，无新偏好，agent规则无需变动。
与round64共同进入第66轮完整Capsule交付，安装证据待收。

## 第66轮完整安装交付（2026-11-07）

上述待交付状态已收口。canonical source
`18707674aaf09383e223f716296c10f40283b80e`完整producer成功，
release `sha256:7e6abe0cb38511f634db3456c1890900576755798072471a50061784374a3685`
已installed-effective，包含round64/65，生产净减62/测试新增114行。
候选及实际artifact deep/strict codesign、manifest与entrypoint均PASS，
actual capsule.json严格等候选manifest，app-server SHA256匹配：
`cadbe90f6784faf3aa236911c4c328e4e6397f1d30cb9b66c69657e96f1bbea9`。

一次完整restart后control548606，selected.capsule==externalCurrent，
directChild release一致；Launcher22263→payload97487→app-server97498，
实际进程路径来自所选artifact，lastDiagnostic字段缺席，active /self恢复。
全部收尾回合后采六Done基线，前后完整snapshot严格相等，包括final、
model与typed事件计数。task_started依次140/41/163/69/145/59，
user_message1/1/1/1/3/1，turn_aborted全0；基线后未唤醒六线程。
未重跑既有8tests，无恢复中断遗留工作。

证据均为`/tmp/morpheus-round66-`前缀：build.log、capsule.json、
before.json、after.json、control.json、processes.txt。
构建期间df约34GiB，无cache清理/hydrate，signed outer bundle未改。
progress已移除两批待交付项；稳定Launcher历史诊断仍独立阻塞，
不称此次解决；Capsule无独立CLI，不把展示重建测试称exec运行覆盖。
