# 第五十九轮 unused boundaries

三dev审计基线1b30ea242，实施基线f320eba8f，tracked clean/历史素材保持。
使用refactor-code-health，精确caller/module/alias/group/glob/path/
feature/生成入口核查后，PM授权三个互不冲突的delete-only闭包。
公开Rust入口删除不保证repo外源码兼容，成本已明确接受。

dev1 Stage1JobClaimOutcome：API仅定义+root reexport，MemoryStateRuntime
不返回它；真实concrete inherent算法及测试消费其五variant。
因此删API两文件11行而非仿Phase2共享。concrete详细docs/skip原因/
ownership token及SQL/lease/retry不动，零deps/schema/新桥。

dev2旧spawn-path SQL：两public inherent API（child/descendant）无产品caller，
descendant仅其专属cycle test调用，专用one_thread_id_from_rows仅二者使用。
整方法/helper/test退休；旧all-status递归SQL与产品Open过滤目录查询并不等价，
不声称旧cycle断言已迁移。真实native/external agent路径解析在thread-service
directory，global绝对/relative BFS、archive/visibility/typed ambiguity保持。
现用edge/status/descendants SQL及shared test helpers不动，不改表/migration/
恢复/准入。上轮仅因SQL范围停止，不是重开永久NO-GO。

dev3两隐式Entry::new及各自default_config_folder零consumer，真实caller
均new_with_config_folder传config owner的folder/disabled事实；删两API
便利入口/helper，不合并plugin/skill契约或修改stack排序/active user/merge/
disabled过滤/load/cache/I/O。ToolTelemetryTags一行低收益不连带退休。

独立review先于Rust验证，Cargo窗口串行；结果后续补录。

Stage1 API commitf27f5eed580c7cbf11308bf56a9f84d256794529已Git merge，
两文件纯删除11行。固定review完整PASS，目标fmt首轮PASS；
state-api lib实际13PASS/0filtered，app debug PASS45.48s。
日志/tmp/round59-dev1-{fmt,api-tests,app-debug}.log，df43GiB，
无失败/重跑/CLI/concrete扩测/cache，工具链warnings保留。
无生产consumer API退休不需独立安装验收，不把API测试当SQL/恢复覆盖。

Path查询commitbcaef6bb0005dc8f8b28a0ae92a2503dc7496d76已Git merge，
唯一threads.rs纯删除113行，固定review完整PASS，fmt首轮PASS。
两exact现用edge/status/list测试各1PASS/169filtered，app debug PASS35.23s；
日志/tmp/dev2-state-path-{fmt,edges,children,app-debug}.log。
df43GiB，无失败/重跑/cache/CLI/扩suite；既有warnings保留。
删除旧cycle测试不算PASS，未执行目录恢复/歧义/fault E2E；真路径链未改。

Layer commit2a77676166cc4512ae3054e285bcadda16652325已Git merge，
两文件各纯删除22，共44；固定review完整PASS、目标fmt首轮PASS。
plugin API5PASS、skill API73PASS，app debug PASS41.89s。
日志/tmp/dev3-retire-{plugin-lib,skill-lib,app-debug}.log，
df43GiB，无cache/CLI/loader广域/consumer额外test-target check。
cfg(test)/test_support构造consumer仅静态核，不把API tests称loader I/O覆盖。

合计五源码文件纯删除168行（11+113+44），实际93tests=13+2+5+73，
三owner app debug PASS，无失败/重跑。公开API与退休SQL专属cycle测试
成本明确接受，不承诺repo外源码兼容。稳定ownership规则已写入
project-understanding，无新用户偏好，agent规则无需变动。
本批源码已merge、现用路径无改，低风险列下一完整Capsule批次，
当前installed151d55e1/source7a416d510，不称删除已在安装artifact生效。

## 第60轮完整安装交付（2026-11-07）

上述待交付状态已收口：canonical main source
`7d1f80a173f69a9734dad22f1715ea4f263081ee` 经完整 producer 构建，
release `sha256:e824211ac1634d20acfac157e0125dbd39004578859e140b1316b4a100d717c3`
已 installed-effective。未复用零散旧产物、未修改 signed outer bundle。
候选与实际 artifact 的 deep/strict codesign、entrypoint、capsule.json
严格一致及 app-server SHA256 均 PASS：
`a653a3fcd21d85cec5b30340fe91738e4efe319096cd60292d36880c714b9abd`。

一次完整 restart 后 control revision548600，selected.capsule与
externalCurrent严格相等，directChild release一致；Launcher22263 →
payload85022 → app-server85035，实际进程路径均来自所选 artifact，
lastDiagnostic字段缺席，active /self恢复。
全部owner/reviewer收尾后采六Done基线，重启前后完整snapshot严格相等，
包括final状态、模型与typed task_started/user_message/turn_aborted计数。
六thread task counts依次133/41/151/67/133/54，user counts1/1/1/1/3/1，
abort全0。未唤醒Done线程、未重跑既有93tests。

证据 `/tmp/morpheus-round60-build.log`、`capsule.json`、`before.json`、
`after.json`、`control.json`、`processes.txt` 均使用
`/tmp/morpheus-round60-` 前缀。构建期间可用43GiB，无cache清理/hydrate。
progress已移除本批pending交付项；稳定Launcher诊断仍单独保留，
Capsule不含独立CLI，不把桌面安装称为CLI安装或恢复E2E覆盖。
