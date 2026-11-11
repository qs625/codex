# 第三十五轮：TOML fingerprint authority

基线d9acfabbc；另外两候选NO-GO与理由见audit-exclusions。
owner_dev四文件：hooks discovery/manifest、Cargo.lock、config-state
fingerprint inline tests。hooks删完整version_for_toml+canonical_json副本，
直接使用既有公开authority，API新增0。直接依赖+config-state/-sha2，
生产闭包新增crate0：已有hooks→thread-service-api→config-state；
无反向hooks生产边/循环，sha2仍由真实owner传递持有。

共享生产算法不改，包括to_value→Null、sorted keys/get条件、array次序、
to_vec→default、SHA256字节及小写hex前缀。normalized hook identity、
env替换前hash时点、trust比较及I/O不动。不删config origins/兼容reexport，
不增缓存/fused traversal。预期是少一份算法，不是少计算次数。

固定review完整Final PASS，最终normalized golden补充Final PASS；
PM已检查最终四文件diff。literal goldens用独立Python sorted compact UTF8
JSON/SHA256核对，日期按真实TOML serde marker对象，hook event按真实
pre_tool_use、matcher覆盖和None省略；不使用共享helper生成expected。
serde failure fallback保持静态原样，不造注入框架，不声称动态触发。

验证全部CARGO_INCREMENTAL=0串行：config-state fingerprint3、hooks
discovery10、精确app-server all target
suite::hooks_list::config_batch_write_updates_hook_trust_for_loaded_session
1 test（--exact，629filtered，12.35s），合计14 tests PASS。真实loaded
session Untrusted→Trusted→Modified，未改原fixture/断言。hooks check及
app-server debug PASS。free58→52GiB，无cache清理。

首轮fingerprint 2pass/1fail，nested-key fixture误用单value FromStr，失败
发生在hash断言前。仅改toml::from_str文档入口，literal expected不变，
固定reviewer增量Final PASS后重跑3/3，不重复计数。原失败日志保留。
focused fmt仅既有test imports排序，HEAD原文件同配置复现baseline，
不称整体fmt绿。git diff --check PASS。
日志 `/tmp/toml-fingerprint-{config-state,config-state-rerun,hooks-discovery,
hooks-check,app-server-build,app-trust}.log`。

提交 `3db3f85e8d7f7aa3118136a617917b3a1dda9f38` 已Git merge。
已完整Capsule安装，source `26b8169d298d12564c3f00d6b053341ac699affd`，
release `sha256:3aa4e711c33e4fdb728cf5591d6179ff89351f6fa4eaa2cd0c9e244054b8462f`。
候选与实际artifacts deep strict codesign PASS；完整Runtime app entrypoint，
manifest与实际app-server SHA256均
`10fde37740a344b5464e0e11494dfeb79bdff1718ecbb8c9f7337e0504c0a731`。

一次request_runtime_restart返回aborted（交接），重启后/self恢复。
control548573，Launcher22263 → payload93060 → app-server93069；
实际进程路径、selected、externalCurrent均3aa4e711，lastDiagnostic null。
六owner/reviewer完整Completed snapshot及task/input/abort计数前后严格相等。
基线在最后receipt结束后采集，无新增owner回合。
证据 `/tmp/morpheus-toml-fingerprint-{capsule,before,after,control}.json`
及processes.txt。无pending产品交付；重启不需重复已通过检查。
