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
等待auth窗口结束后验证API矩阵、两consumer check及app-server debug。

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

## 交付

尚未验证完成/提交/merge/安装；当前installed3aa4e711/source26b8169d2。
