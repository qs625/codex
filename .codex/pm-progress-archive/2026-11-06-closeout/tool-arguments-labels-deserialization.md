# 第三十七轮：tool arguments、hook labels 与 DynamicToolSpec input

基线ff12d264d，三具体审计及DTO合一NO-GO见audit-exclusions。
三个owner固定checkout并行实施，review先于Cargo，验证串行。

## Tool arguments

owner_dev，八文件闭包：tool-types ToolCall、memory extension、file tools
mod及五callsite（其中三event-command文件未接线，只机械迁移，不算真实
执行consumer，不恢复mod）。新pub inherent parse_json_arguments一个，
零deps；两完整private parser退休。保Fatal payload gate先于JSON，
全空白→{}、非空原串→Value→DTO及精确错误；domain-specific parser独立。

## Hook labels

owner_dev_2，四文件：protocol event_types、TUI两个consumer、analytics。
一pub const as_pascal_case；八型Pascal字面表与snake serde双向矩阵，
删三private matches。analytics Option/String、TUI render/description/
trust不动。固定review Final PASS。等待第二验证窗口，CLI仅debug验证，
不能把桌面Capsule含源码称为独立CLI安装。

## DynamicToolSpec

owner_dev_3，两文件：app protocol thread.rs及既有plugin_and_dynamic_tools
tests。app委托core Deserialize后move五字段，删private De/legacy算法，
零API/deps；app独立Serialize/schema/TS/父experimental和生产validate/
converter时点不动。16兼容组合、namespace/unknown、exact errors与
独立输出literal矩阵。固定review Final PASS，第一独占验证窗口。
schema-export重复同测试只作feature路径验证，不重复计独立tests。
全部CARGO_INCREMENTAL=0串行：protocol2、app protocol6、consumer
validate_dynamic_tools14，共22独立tests PASS；schema-export同6复跑PASS。
debug app-server40.00s PASS，focused fmt PASS，schema/TypeScript产物无diff，
未再生成。提交`7427a7ee93be975f250633d7b35038eded4608cf`已Git merge。
日志`/tmp/dynamic-tool-spec-validation/{protocol,app-protocol,schema-export,
consumer,debug}.log`。df43→40GiB，无cache清理或失败；非provider/recovery E2E。

## 交付

尚在review/验证；当前installed e0544753/source3dd004675，无本轮安装声明。
