# 第三十六轮：首次 sandbox selection 与 login adapter

基线b0b262f13；两GO、一Windows NO-GO详见audit-exclusions。
两实现固定reviewer Final PASS，PM已读最终生产diff和新增tests。

## 首次sandbox选择

owner_dev，五文件，sandboxing-api持唯一SandboxOverride与纯helper；
完整删tool/command两enum/helper，caller直接import。新增2 public item，
零依赖/schema/trait。不扩wants/managed_network helper。
保Skip true→denied-read guard→RequireEscalated顺序；测试是1项24组合，
含Forbidden纯helper输出但真实caller提前拒绝Forbidden，不能把纯选择
当执行授权。原审批/首次执行/select_initial/managed-network/retry不动。
API矩阵1test/24inputs、codex-tool-service/command-service checks及app-server
debug全部CARGO_INCREMENTAL=0串行PASS。五文件focused fmt含baseline
imports/exports排序，HEAD原文件同check复现；本轮两use移位后复审Final
PASS再Cargo，该文件focused fmt PASS，不称整体fmt绿。日志
`/tmp/sandbox-first-attempt-{fmt,fmt-corrected,api-test,tool-check,command-check,
debug-build}.log`及baseline目录。df45→44GiB，无cache清理。
提交`8e99065004fd4dc7df0283f541e6f4bf9c447227`已Git merge。

## Login provider auth

owner_dev_2，四文件：三个model consumer与login inline tests。
model删除完整本地manager/recovery adapter及两个mapper，使用login现有
Option入口；API/deps/schema新增0。model_client改动实际位于test consumer。
provider-scoped选择/custom bearer/auth snapshot不动，保None/refresh
suppression/typed error payload/source/has_next-next时点。
自然fixture覆盖Chatgpt/AuthTokens及metadata Unknown/缺email，错误分支
保transient kind/detail与permanent值；AgentIdentity/refresh suppression/
next未新增prod注入，仅静态同文保证，不声称恢复E2E。

dev2前轮debug缓存回收后，PM明确授权review后按build skill clean所属target，
cargo cow hydrate canonical codex-rs，禁止overlay，仅后续debug；这不是因
Git sync而hydrate，也不把cache缺失当源码故障。验证窗口当前dev2独占。
计划login targeted、model auth support/runtime/custom prepared key、
app-server debug；失败保日志、不自行清其他cache。

cache clean所属target成功（3 files/4.1KiB）。首次hydrate缺destination，
工具在外层根找Cargo.toml失败且无overlay；显式source/destination均codex-rs
后成功。原日志保留，build skill及长期规则已修正。

login4 tests PASS；model auth support首跑编译exit101/0tests：
既有login入口受model-provider-auth feature gate，原审计/review漏核。
PM核该feature=[]只开放模块/reexport，model-service-api已无条件依赖；
明确扩scope到第5文件model-service/Cargo.toml生产依赖开启既有feature，
不改default、不用临时CLI flag掩盖。须最终复审后重跑失败阶段。原日志
`/tmp/dev2-login-provider-auth-provider.log`保留，失败不计PASS。
第五文件修正经固定reviewer全diff Final PASS；standalone model-service
--lib check不带临时feature参数PASS。失败focused filter重跑1/1、
runtime24/24、prepared external key1/1，连同login4合计30 tests PASS；
零匹配附带targets不计数。login测试feature来自devdep core-test-support→
thread-service test-support→login既有feature，不能替代production显式接线。
Cargo.lock无变化，最终app-server debug PASS（50.55s），df45GiB。
四Rust文件focused fmt与diff check PASS。提交`fe0d2ffb6`已Git merge。
日志 `/tmp/dev2-login-provider-auth-{clean,hydrate,hydrate-explicit,fmt,
fmt-final,login,provider,standalone,provider-retry,runtime,prepared,build}.log`。

## 交付

两项已merge并installed-effective，31tests及两debug通过。完整canonical
producer source `3dd00467552dd0b7afc0bf3fcff4c4e50a83f2ad`，release
`sha256:e054475345abd02b3bd63614839ef3e0feffab34b213011aede7e72f90fe5f23`。
候选及实际artifacts deep strict codesign PASS，完整Runtime entrypoint；
manifest/实际app-server SHA256均
`f4373b03ec81c284d8a9e1c7d6c91c481071b651ac23dfbf1a852444fb6287bd`。

一次request_runtime_restart返回aborted（交接），重启后/self恢复。
control548576，Launcher22263 → payload2750 → app-server2761；
actual路径、selected/externalCurrent均e0544753，lastDiagnostic null。
六owner/reviewer完整Completed snapshot及task/input/abort counts严格相等，
基线在最后owner receipt结束后采集，无后续owner回合。
证据 `/tmp/morpheus-sandbox-login-{capsule,before,after,control}.json`
及processes.txt。无pending产品交付；无需因重启重跑已通过检查。
