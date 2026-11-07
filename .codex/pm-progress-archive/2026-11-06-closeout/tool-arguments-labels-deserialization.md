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

初审错误地将TUI类型当core同nominal；实际两TUI文件import app-server
wire HookEventName，camelCase serde。protocol1/analytics2 PASS后TUI
编译E0599/0tests，原日志`/tmp/dev2-hook-label-tui-cell.log`保留。PM授权
仅五TUI调用用既有to_core().as_pascal_case()，不改宏/API/serde，重新完整
review后续跑。PM初条说双向From也经源码纠正：宏仅core→wire From，
wire→core是pub to_core。core snake/wire camel/Pascal label三contract独立。
重新完整Final PASS后，TUI cell重跑5/browser24，加原protocol1/analytics2，
共32实际tests PASS；snapshot不更新。CLI debug1m07s与app debug52.68s
PASS，四文件focused fmt/diff check PASS。提交`78cbf01ef`已Git merge。
日志`/tmp/dev2-hook-label-{fmt,fmt-final,protocol,analytics-shape,
analytics-reducer,tui-cell,tui-cell-retry,tui-browser,cli,app}.log`。
df41→27GiB，无cache清理或ENOSPC。CLI未安装；桌面交付不能补此声明。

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
