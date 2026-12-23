# Project Understanding

本文件描述**架构与所有权模型**，不是事件流水账。历史事实与逐条证据见
[2026-11-25 重写前原文](pm-progress-archive/project-understanding-before-architecture-rewrite-2026-11-25.md)
及 `pm-progress-archive/` 各主题文档。

## 1. 产品形态

Morpheus 是自有 runtime 产品，不是 Codex 的壳。`codex_cli` / `claude_cli` / `opencode` 是**外部 provider**，
与 native provider 平级；代码用语义名，不滥加产品名前缀。

- 交付物是 **Runtime Capsule**：signed App Bundle 内是只读 Launcher + Seed；新版本作为 external artifact
  落到 `~/.morpheus/runtime-launcher/artifacts/<releaseId>`，current/previous 两代 + Seed fallback。
- 源码仓 `~/.morpheus/source_workspace` 是**候选生产能力**，不是启动依赖；无源码仍能跑 Seed/external。
- 桌面客户端 `apps/root-worker-prototype`（Electron）是 Host；Rust 侧 app-server 是后端。

## 2. 进程与分层

```
Launcher (只读, 监督进程树)
  └─ Capsule payload: Root Worker Runtime.app
       ├─ Electron main  ← Host：窗口、IPC、客户端自有能力
       ├─ renderer       ← 只消费 typed snapshot
       └─ Resources/bin/app-server (Rust)
            ├─ app-server     请求/协议装配边界
            ├─ thread-service runtime / session / control
            ├─ rollout        持久化策略
            └─ thread-history / app-server-protocol  replay
```

分层职责不可互换：

- **app-server** 是请求与协议装配边界，不持业务状态。
- **thread-service** 持 runtime/session/control，是 turn、tool、approval、compaction 的执行 owner。
- **rollout** 持持久化策略；**thread-history / app-server-protocol** 持 replay 投影。
- **renderer** 只把 typed 事件投影成 UI；不从 raw JSON 反解状态，不补后端缺失事实。

## 3. 状态所有权矩阵

判断任何设计先问：**这个状态的真实 owner 是谁？**

| 状态 | Owner | 客户端职责 |
| --- | --- | --- |
| thread/turn 生命周期、durable history | thread-service + rollout | 消费 typed snapshot |
| 模型可见 context | thread-service | 不复制 |
| 进程存活、重启、版本选择 | Launcher | 不推导 |
| 产物展示（artifact） | app-server 持久化事件 | 只渲染 |
| 浏览器 tab、页面状态 | Electron main | 自有 |
| 项目任务 | Electron main（自有 SQLite） | 自有 |

原则：

- 有状态语义的能力必须由真实状态 owner 承担 durability、状态转换、重试、幂等、提交结果与故障恢复。
- 客户端只提交**用户意图**，消费启动快照，展示 typed facts。
- 一次正常 input 已能驱动状态转换时，客户端发送后即结束职责——不加 readback、consume/claim/retry ledger
  或平行 authority。
- 协议只带最小充分事实。已有 durable thread/turn state 能表达的结果，不再加 PID、start identity、
  generation、重复 participant 名单或 UI 推导状态。

## 4. 客户端自有能力的两种暴露方式

客户端有两类能力，**暴露机制不同，不能混用**。

### 4.1 Dynamic tool（冻结快照）

`thread/start` 时下发 `dynamicTools`，**持久化进 state DB**，之后没有更新通道：
`TurnStartParams`、`ThreadResumeParams` 都没有 `dynamic_tools` 字段。

- 适用：能力稳定、schema 几乎不变。
- 现状：只剩 `publish_artifact`。
- 后果：改 schema 后**老线程永远看不到**，必须新开线程。

### 4.2 In-process MCP server（可刷新）

Electron main 起本地 HTTP listener（`browserMcpServer.cjs`，路径 `/mcp`），通过环境变量
`MORPHEUS_BROWSER_MCP_URL` 把地址交给 app-server；app-server 在
`effective_mcp_servers_from_configured` 里注册为 `morpheus_browser`，并**主动删除同名用户配置**防伪造。

- app-server 每个 session 重新 `initialize` + `tools/list`；另有 `config/mcpServer/reload`
  → `queue_strict_refresh` → 遍历所有 live thread 重建 manager。
- 所以：**改 schema 后 app-server 重启即对老线程生效**。
- 调用方向是后端 → 客户端：`tools/call` 带 `_meta.threadId`（Core 自动注入），客户端据此定位线程。
- 工具错误必须转成 typed tool result，**不能 throw 到 transport**（会中断调用）。
- 现状：`browser` + `manage_project_tasks` 同属这一个 server；`serverInfo.name` 为 `morpheus-client`。

**选型结论**：需要随版本演进的客户端能力走 MCP；不需要的才用 dynamic tool。

**模型工具归属（2026-12-20 用户明确）**：`list_models` / `set_model` 不再属于客户端 MCP，而是后端内置工具（tool-service model domain / `model_visible_specs` + builtin display），只作用于当前 agent 自己的 thread，不提供 `threadId` 去改其它 subagent；跨 agent 由父 agent 用 `followup_task` 让子 agent 自己查询/修改（TAE 沙箱各自模型不同）。`model/list` 以远端 provider `/models` 为准：远端存在且本地 `model_options` 有参数配置时合并本地覆盖；远端成功且非空时删除该 provider 中远端已不存在的本地 `model_options` 记录（失败/离线/空不删，不动其它 provider/顶层格式，active model 保留兜底）。
### 4.3 init context 的 section 模型

init context 的 `sections` **不是独立数据**，它是实际发送内容的投影：
`push_init_context_section` 一次同时写 `developer_sections`（真发给模型）与
`display_section_drafts`（UI 审计），两者同源。因此「加一个 section」与「加一段 developer 文本」是同一件事，
不存在「只改展示」的变体。唯一例外是 `push_display_only_init_context_section`（agentRole 用），
它只进 UI 审计、模型看不到，不能用于让模型获得新能力。

- 段由 `build_initial_context_with_overrides`（`thread-service/src/session/events_history.rs`）按固定顺序组装；
  该函数执行时 MCP 子进程**尚未启动**，任何在这里读取 MCP 信息的改动都会把子进程启动塞进 thread 创建，
  属性能回归。
- `kind: "tools"` 段由 `persist_initial_tools_before_dispatch` 在首轮 dispatch 前追加，记录 provider 面向的
  完整工具定义（审计用途）；它出现时 MCP 已启动。
- MCP server 的 initialize instructions 权威来源是 `ManagedClient.server_instructions`。历史实现把它塞进
  每个 `ToolInfo.namespace_description`，因而在 `namespace mcp__X__` 描述、`tool_search` 的 server 列表、
  code-mode exec 的 `## mcp__X__` 三处重复出现；正在改为独立的 `MCP Servers` 段（任务 `10c39fe0`）。

## 5. 项目任务面板（专题）

### 5.1 形态

客户端自有的 project 级看板，与 app-server 完全解耦：独立 SQLite（`app.getPath("userData")/project-tasks.sqlite`），
不写 `state_5.sqlite`，无后端协议改动。

- 三态 `todo → doing → done`，只能前进；同态为 no-op。
- 决策是叠加标记 `needs_decision` + `decision_prompt`，**不是第四种状态**。
- 进展 append-only，按 `seq` 倒序；每项目单调递增 `version`。
- 渲染层只读整份快照，不做乐观写入，不持本地任务账本。

### 5.2 分区键（关键，且曾出错）

任务按**项目**分区，不是按线程、也不是按 cwd。

- 历史错误：早期用 cwd 分区，导致子 agent（cwd 是各自 dev checkout）看到另一个空板，
  PM 建的任务子 agent 看不见、无法更新进度。
- 正确模型：**用 agent path 首段作项目 id**。`/self`、`/self/owner_dev`、`/self/owner_dev/explorer`
  同属 `/self`；`/psm_analysis/...` 属 `/psm_analysis`。
- 语义：cwd 是「代码在哪」，agentPath 是「归属哪个项目」。面板表达后者。

### 5.3 写入者

- 模型经 MCP `manage_project_tasks` 写：`list` / `create` / `set_status` / `append_progress` /
  `request_decision` / `resolve_decision`。
- `list` 是纯读：不写库、不 bump 版本、不广播。
- 写入成功后由 main 广播 `codex:projectTasks:changed`（只带 projectPath + version），渲染层重取整份快照。
- **子 agent 负责更新自己承接的任务进度**；`append_progress` 必须带 `author`（agent 名），
  UI 用最新一条进展的 author 显示「当前处理者」。这是约定，不是 schema 强制。

### 5.4 UI 约定

- 只呈现必要信息与可操作控件；**不放说明性/解释性文案**（不解释系统如何工作）。
- 状态图标仅作装饰（`aria-hidden`），语义由文字承担，不靠颜色单独表意。
- 错误/失败/重试提示属必要反馈，保留。

## 6. 持久化与恢复

- rollout 容器：`sessions/YYYY/MM/DD/rollout-<ts>-<thread_id>/rollout.jsonl` + `head` + `segments.json`；
  兼容旧 flat/segmented。by-id 只读 manifest head。
- `threads.subscriptions` 的 nullable JSON 是 current-state authority：`Some([])` 覆盖历史，
  `None` 才 fallback SessionMeta；compact 不能丢 active subscription。
- 严格区分 **live runtime / persisted event / model-visible context**；先定位故障属于哪条链。
- loaded/running 读单一致性 live snapshot，不与 persisted 合并；unloaded/cold 才读 persisted。
- reload 排查顺序：事件发出 → Limited 持久化 → replay → runtime registration → renderer。
- restart 只把真正 active turn 写为 typed interrupted；恢复 gate 与替代恢复必须同切片交付，
  不能安装半迁移。

## 7. 可靠性与重试

- 模型持续运行是活性目标：retryable 失败应可取消、可观察、durable 自动恢复；次数只控制
  backoff/fallback/telemetry。
- 只有取消、typed non-retryable（auth/policy/protocol/input）、或无幂等证据的 ambiguous side effect
  才能阻断，后者须有 blocked 与继续/接管路径。
- 生产 `ModelRequestError` 必须进程内直接传递，保原 `CodexErr` 与唯一 `is_retryable` 判定；
  字符串往返会把 InvalidRequest 误转 Stream 并触发连续 400 重试。

## 8. Compact

- 独立 phase，支持 workspace/home `COMPACT.md` 与内置 fallback；复用普通 `build_prompt` 链，
  仅 compact 调用点传空 `TurnToolInputs`（因此**compact turn 无 tool schema**）。
- 已知失败模式：模型在该 turn 输出工具调用文本（DSML 等），被守卫拒绝后落占位符，交接上下文全丢。
  上下文里历史工具调用痕迹会强化这种模仿。
- 处理原则：**只改 prompt 说清契约**，不加历史清洗、reasoning 兜底、失败重试等输出端补丁。
- replacement 只含 initial context、近期真实 user、当前 compact 最后 assistant；不复制 memory checkpoint。

## 9. 交付与验证

- 固定 checkout 独立开发；owner 本人实现、自测、提交，child 只做只读探索或独立 review。
- PM 负责 canonical 集成（Git merge）、触发 CI `morpheus capsule` pipeline 构建 Capsule、下载制品安装激活（select-candidate + request_runtime_restart）与验收。
- 重大改动合并后立即触发 CI `morpheus capsule` pipeline 构建完整 Capsule、下载安装并做**安装态验收**：manifest、entrypoint、payload、
  app-server、control state；低风险可标 `pending_capsule_delivery`。
- 验证分级：源码实现 ≠ 合并 ≠ 构建 ≠ 安装生效 ≠ 用户验收。不可混称。
- 桌面 manifest 不含独立 CLI 时，不能说 TUI/CLI 已安装。

## 10. 工作方式

- 任务面板是唯一对外账本；`pm-progress.md` 只做归档与细节补充。
- 派发 brief 必须含：目标、范围、非目标、依赖、约束、验收矩阵、交付格式；复杂任务另加设计意图、
  不变量、禁止路径、实现轮廓。
- review 绑定具体字节；同字节提交无需重复 review。
- 用户偏好与稳定事实分别落到 `user-preferences.md` 与本文；不在 conversation 里口头约定。

## 11. 关键不变量（违反即返工）

1. 不复制后端状态到客户端，不造平行 authority。
2. 不用 cwd 表达项目身份；项目身份取 agentPath 首段。
3. 需要演进的客户端能力走 MCP，不走冻结的 dynamic tool。
4. MCP 工具错误必须是 typed result，不能 throw 到 transport。
5. compact 只改 prompt 契约，不加输出端兜底。
6. UI 不加说明性文案。
7. 任务三态只前进；决策是叠加标记，不是第四态。
8. `list` 纯读：不写库、不 bump、不广播。

## 12. 下一代产品方向（不是当前架构）

以下内容是本轮讨论得出的方向性结论，**不描述当前实现，也不构成近期改造计划**。
现行架构以本文第 1–11 节为准。

### 12.1 Agent 隔离：每个 agent 拥有自己完整的一台机器

- 信任 agent 的行为，也接受 agent 造成的错误；不为限制 agent 自身权限而设计。
- 隔离的唯一目的是 **agent 之间互不影响**，不是最小权限。
- agent 在自己环境内拥有全部权限是允许的；边界由平台保证，不能由任何单个 agent 自己维护。
- 跨 agent 的隔离性质定义上不属于某个 agent 的职责，必须由外部机制保证。
- 现状差距：单 app-server 承载全部 agent，共享 `codex-rs/target`、`node_modules`、客户端 SQLite，`sandbox_mode = danger-full-access`。

### 12.2 客户端定位：作为 agent 的工具，而非传统 client

- 目标形态：整个 Electron 应用作为一个 MCP server 对外暴露能力，而不是「客户端把 app-server 当子进程」。
- 只由 **main 进程** 暴露唯一 MCP endpoint；renderer 不对外暴露。
- 不需要能力注册表：main 自己 spawn renderer、注入 preload、定义 IPC channel，天然知道 renderer 的能力。
- 大多数能力可复用已有 `ipcMain.handle` 逻辑（换入口而非重写）；少数纯 UI 状态查询才需 IPC 转 renderer。
- 现状差距：preload 暴露约 70 个能力，仅 `browser` + `manage_project_tasks` 已 MCP 化；app-server 由桌面端以 `--listen stdio://` 子进程方式启动。
- 已知硬约束：高频流式（终端输出、turn 事件）不适合 MCP request/response；stateless streamable HTTP 不支持服务端推送；对外暴露 `writeLocalFile` 等能力必须先做鉴权。

### 12.3 Item 类型：保持为协议，由 agent 侧主导

- `ThreadItem` 已是事实上的跨进程协议（283 个导出 schema，31 个变体），owner 是 agent 运行时。
- 客户端是协议的消费者，只负责渲染，不定义「发生了什么」。
- 保持封闭枚举：破坏性变更能被编译器抓到，避免开放 schema 带来的静默错渲染。
- 演进压力不在 item 协议本身，而在工具调用 item 的展示粒度；届时最小改动是给 `McpToolCall` 增加 display hint，而非重构 item 协议。

## 13. 常驻任务：性能优化

任务面板任务 `ce7013e7`（「持续性能优化」）是**常驻任务**，永远停在 `doing`，不置 `done`。

- 每轮只 append 本轮基线与结论，不关闭、不新建替代任务。
- 新的性能方向一律并入该任务，不单开。
- 原则：先测量再改；只做有证据的高杠杆项；不做无测量依据的优化。
- 每轮流程：采基线 → 选 1 个可独立归因目标 → owner 实现 + PM 简单 review → 合并 → 安装态复测确认真的变快 → 下一轮。

### 13.1 磁盘与共享 target 的操作禁忌（已踩过）

- 本地 Capsule/cargo 构建已改为 CI `morpheus capsule`（bitscloud-onesite-mac arm64）后通常不再需要本地 target；以下禁忌仅在确需本地 release 构建（CI 不可用且用户同意）时适用。
- `~/.cargo/targets/shared-deps` 是**跨项目共享**的依赖产物，删除其中 `release/build/*` 会让后续 release 构建报
  `extern location for libc does not exist` 或 `No such file or directory (os error 2)`（写 fingerprint 时）。
  `~/.morpheus/bin/disk-cleanup.sh` 会清理它，因此**不要在 Capsule release 构建前后跑该脚本**，也不要手工 prune shared-deps。
- 需要腾空间时只处理 workspace 自有 target（`~/.cargo/targets/source_workspace-*`）与可再生的
  `dist-seed-capsule` / `dist-capsule-payload` / 已安装候选，绝不动 `shared-deps`。
- 多个 cargo 同时抢 `codex-rs/target/release/.cargo-lock` 会互相阻塞成死等；构建前先确认
  `pgrep -f 'cargo build'` 为空，串行执行 Capsule 构建。
- 构建被中途 kill 后若已产生 `Blocking waiting for file lock`，需确认无残留 cargo/rustc 与清理脚本进程再重跑。

## 14. 云上部署（TAE Sandbox / TCE）

详细调研与实测结论已归档：[project-understanding-cloud-deploy-2026-12-10.md](pm-progress-archive/project-understanding-cloud-deploy-2026-12-10.md)（§14 沙箱形态与 §15 云部署目标架构原样保留）。

主文件保留当前生效的关键事实：

- **TAE Agent-in-Sandbox（aio）不可行**：镜像必须内嵌 gem 运行时骨架，纯 run_cmd 5–9s 必 `function_exited`。
- **Sandbox（terminal 类型）可行**：`POST /v1/sandboxes` 建长期模板 → `POST|GET|DELETE /v1/sandboxes/{sandbox_id}/sessions` 起停实例；报文 `ttl` / `expose_ports.port[]` / `envs`，响应包 `{code,data}`；网关要求 `x-bc-region-id` / `x-bcgw-tenant-id` / `x-resource-account` / `x-bcgw-vregion` / `origin` / `referer`。网关会把上游 `error_code` 塞进 `error` 字符串，幂等删除判定需匹配子串。
- **数据面入口**：`https://port-8080-<session_id>.cn-east.ai-sandbox.byted.org`（region 用连字符）；两层鉴权 = 网关 `X-Jwt-Token` + app-server `Authorization: Bearer <capability token>`。
- **模板创建需要 `service_center.psm.create`**：当前权限不足，且 terminal 类型不允许 session 级动态注入镜像，所以「跑我们自己的 app-server 镜像」仍缺一个模板。
- **架构决策**：一个 thread 一个沙箱；层级关系与 `thread_id → instance` 路由由中心服务维护；实例内不注册 spawn/followup/list/read/close 五个 inter-agent 工具（保留 `poll_event`）；v1 RPC 只有 `initialize` / `thread/start` / `thread/input` / `thread/read`。
- **通道划分**：agent→中心走 MCP；中心→agent 走 `thread/input`（复用 queue 分支，空闲立即起 turn）；app-server notification 是连接作用域 best-effort，不能当控制面协议。
- **byted_sqlx**：`Endpoint::new_tce_endpoint` 自动拼 `_read`/`_write`，PSM 必须传基名（如 `toutiao.mysql.sia`）。
- **沙箱调用控制面 MCP 的调用者身份只能用 `_meta.threadId`，不能用 HTTP header**（2026-12-16 owner_dev 纠正 PM 的错误 brief）：一个沙箱内所有 thread 共用一个长生命周期的 HTTP MCP client，header 是连接级的、无法区分 thread；而 thread id 在 `thread/start` 之后才产生，进程启动时根本不存在。app-server 每次 MCP 工具调用都会在 `_meta.threadId` 注入调用线程（`mcp-types` 的 `MCP_TOOL_THREAD_ID_META_KEY`），控制面 handler 从 `context.meta` 读它。凡「按调用线程区分身份/权限」的需求都走这条通道。
- **控制面 MCP 必须同时挂在 base path 下**：TLB 只转发 `/morpheus/*`，根 `/mcp` 到不了。若只 nest 在根，`/morpheus/mcp` 会被控制台 web_router 的 session 保护兜住，返回 SSO 401 而不是 MCP 401，沙箱永远调不到。`src/http.rs` 现已在 base_path 非空时额外 `nest_service("<base><mcp_path>")`，与根挂载共用同一 `require_bearer`。
### 14.0 沙箱模型 provider = dev 机器上的 traex-responses（用户指定，勿再质疑）

- 沙箱 app-server 的模型网关固定为 `http://10.37.63.25:8766/v1`，provider `traex`，wire_api `responses`，默认模型 `GPT-6.1-Sol`，**不配 token**（该代理无鉴权或已内置）。
- `10.37.63.25` 是 **dev 机器**，其上运行着 `traex-responses`（协议转换代理，源码 `~/traex-responses`，本机也有一份监听 127.0.0.1:8766）。这是**用户 2026-12-08 明确要求**的部署方案：proxy 放 dev 机器、TAE/TCE 沙箱通过内网访问，镜像里只放 app-server（任务 3298e3bb）。
- 因此「沙箱连不上 10.37.63.25」不是配置错误，而是 dev 机器上进程挂了/端口没监听/网络策略变了；排查方向是去 dev 机器看进程与监听，而不是改 base_url 或质疑地址来源。PM 2026-12-16 曾误判为「来历不明的第三方网关」，被用户当场纠正。
- **2026-12-17 更正「已知历史抖动」的归因**：那 30–50% 的 502 **不是**代理/上游抖动。沙箱内直连 `10.37.63.25:8766` 24 次实测：200 全部来自 agent gateway pod 组 `dp-60fd541246-64c84678dc-*`，502 全部来自 `dp-8c0abb0359-*` / `dp-dfab2368cc-*` / `dp-7d37617aa1-*` / `dp-2f0aba7947-*`；502 响应体是纯文本 `Bad Gateway`（0.14–0.21s 立即拒绝），不是 traex 的 JSON 错误体。交叉验证：沙箱发 6 次（4×200、2×502），dev 机 traex 日志只增加 4 条 —— 两个 502 从未到达 traex。这三组 pod 访问 `example.com` / `sia-workflow.byted.org` 均正常，故为**部分 gateway 副本到该内网 IP 的定向不可达**。架构含义：把某台 dev 机器的内网 IP 当生产模型出口，可靠性取决于每个 gateway 出口副本都能路由到该机器，这本身就是不可靠的架构。
- **dev 机上没有 traex CLI**：`command -v traex` 为空，`TRAEX_BIN=/tmp/traex-shim` 是 285 字节 bash 脚本只实现 `traex models`（cat 静态 `/tmp/traex-models.json`）。`~/.trae/cli/auth.json` 是 2026-12-08 16:05 从别处拷来的副本：`last_refresh=2026-12-07T06:39:21Z`、JWT `exp=2026-12-21T06:39:21Z`，**再未刷新且无法自动刷新**（traex-responses 仅在 401 时调 TRAEX_BIN 刷新，而 shim 不支持）。2026-12-21 之后必然全线失败。本机（Mac）才有真 traex（`~/.local/bin/traex`）+ launchd 常驻 `127.0.0.1:8766`。
- **2026-12-17 13:53 决定性对照实验（结论升级）**：把目标换成另一台 dev 机 `dev_gpu = 10.37.108.140:8799`（临时 python http.server，本机 200 确认在听），12 次探测 8×200 / 4×502，**pod 分布与 10.37.63.25 完全一致**（200 全在 `dp-60fd541246-64c84678dc-*`，502 全在 `dp-8c0abb0359-*` / `dp-dfab2368cc-*` / `dp-7d37617aa1-*` / `dp-2f0aba7947-*`）；域名形式 `n37-108-140.byted.org:8799` 结果相同。对照组 `ark-cn-beijing.bytedance.net` 打 20 次，**13 个 pod 组全部 401（都能连通），零 502**。结论：不是单机/单端口问题，而是**整个 10.37.x.x dev 网段只有一组 gateway pod 能路由到**。因此「traex-responses 放 dev 机」在任何 dev 机上都会 2/3 失败；可行方向只有把 traex-responses 部署到 TCE（沙箱已验证可访问 `sia-workflow.byted.org`）或改用全 pod 可达端点（ark 已验证）。
- **TAE 出网白名单当前并未拦截**：2026-12-17 沙箱内 `example.com` / `github.com` / `cloud.bytedance.net` 全部 200（12-16 记录里前两个是 403 `no matching resource for GET <host>`）。白名单拦截特征是 403 + 该文案，与 502 无关。
- **PM 可直接进沙箱取证**：`bytedcli tae sandbox bash --session-id <v1-cs5qpgd1-...> --region cn_east --auth-site cn --command '<cmd>'`；沙箱内 `/opt/morpheus-volume/morpheus-home/logs_2.sqlite` 表 `logs`（`id/ts/level/target/feedback_log_body`），有 python3、无 sqlite3 CLI。

### 14.1 TLB 域名接入与对话回显的实测硬约束（2026-12-15）

- **域名 `sia-workflow.byted.org` 解析落 pddt（China-East/Kaiser）**：`*` 与 `hj_pddt` 两条 CNAME 都指向 `inner-rd.control-panel-ag-v3.pddt.byted.org`；TLB 集群 = `control_panel_ag_v3`（pddt）。
- **TLB 服务发现按「自身机房」拉后端**：在 `control_panel_ag_v3` 上建 TLB 服务时，表单的 pddt、tjdt 两行「后端集群」都显示「暂无数据」，因为后端 PSM 必须在该 TLB 集群可达的机房（pddt）有实例。跨 region（tjdt 在 China-North）拉不到。
- **对照 `sia.cp.http_api`（能建 TLB）**：有两个同名 `default` 集群——China-North/Kaiser/tjdt + China-East/Kaiser/pddt，ByteSD 里 tjdt 3 个、pddt 6 个 endpoint。这印证「域名通 = 后端必须在 pddt 有实例」。
- **`morpheus_control` 现状**：只有 TJDT(China-North/Kaiser) 的 `default` 集群 + `east`(China-East/Federation/hj) 集群；**pddt 无实例**。给 pddt 建 `default` 集群被配额拒：`China-East | Kaiser/default | PDDT: CPU need 2.0 cores while only 0.0 available`（pddt CPU 配额=0）。配额申请走 `https://cloud.bytedance.net/quota/ticket-manage/apply?cluster=China-East%2FKaiser%2Fdefault&...&dcs.PDDT.cpu=2`。
- **TLB 服务创建必须带 PSM**：表单 `* PSM` 为空时「后端集群」下拉为空、机房比例永远报「请填写完整机房比例」——PSM 是服务发现的前提，不是填表顺序问题。
- **ByteSD 注册格式**：`bytedcli sd lookup --psm <psm> --vdc <vdc>`；endpoint 为 `{host: node_ipv6, port: mesh_access_port, tags:{cluster,env,kind:pod,mesh:1,...}}`（与 http_api 一致）。
- **对话回显卡点=沙箱模板镜像过旧**：模板 `deend56b`（run_cmd=`/opt/tiger/run.sh`，source=`faas/bytedance.sandbox.terminal_faas:...:1.0.0.5`）镜像里的 `/opt/morpheus/run.sh` 是 107 行旧版，**不消费 `MORPHEUS_CONFIG_TOML_B64` / `MORPHEUS_MODEL_TOKEN`**，故沙箱 app-server 用默认 provider → turn `task_complete` 但 `last_agent_message=null`、`reportedRequests=0/proven_unproven_transport`。控制面代码（`sandbox_config_toml` + `process_start_envs` + `launch_via_bash` 写新脚本到 `/opt/morpheus/run.sh`）逻辑正确，但模板镜像启动链覆盖/绕过新脚本。修复=重建模板镜像把新 `deploy/sandbox-image/run.sh` 烤进去，或改模板 run_cmd。
- **已端到端验证（本机控制面 + 真实 TAE 沙箱 deend56b/cn-east）**：`spawn_instance` 成功（拿到 endpoint + threadId、session Ready）、`send_input` 成功投递、`stop_instance` 成功（released=true, status=stopped）；唯「对话回显」卡模板镜像。
- **沙箱 JWT 短期性**：模板 `auth_enabled + check_session_auth`，必须带 ByteCloud JWT（`X-Jwt-Token`）；`bytedcli auth get-bytecloud-jwt-token` 可现取但仅约 2h 有效。静态注入 TCE env 只能撑 2h，长期需控制面 JWT 刷新机制或服务账号鉴权。
- **TCE env 改动用 `bytedcli tce cluster update --update-info-file <json>`**（`update_info.runtime.env_list` 替换整个数组，必须带全量 env）；`MORPHEUS_CONTROL_LISTEN` 默认 `[::]:8080`（双栈，sidecar 按 pod IP 探测）；坏镜像 1.0.0.16 进程 exit 1（与 LISTEN 无关），回滚到 1.0.0.15 恢复。

### 15 沙箱 plugin 关闭、agent 身份注入与 per-agent provider（2026-12-16）

- **plugin 是 feature flag，不是独立配置字段**：`codex-rs/features/src/lib.rs` 里 `Feature::Plugins`（key `plugins`）、`PluginHooks`（key `plugin_hooks`）默认 true，`RemotePlugin`（key `remote_plugin`）默认 false。`config/src/runtime/builder.rs` 把 `features.enabled(Feature::Plugins)` 直接喂给 `PluginsConfigInput.plugins_enabled`，plugin-service 内部所有发现/加载路径第一行都是 `if !config.plugins_enabled { return default }`。所以运行期关掉就等价于不加载，无需编译期裁剪（后者要跨 app-server 60+ 处、thread-service 21 处做 cfg 分支，代价不成比例）。
- **沙箱关 plugin 的落点是 run.sh 合并 `[features]`**，不是改 config.toml 渲染：`sandbox_config_toml()` 在无 model provider 时返回 `None`（不写文件），若在那里塞 `[features]` 会破坏「无 provider 不写文件」的既有契约。正确做法是 run.sh 在写完 config.toml 之后用「临时文件 + 原子换入 + 校验」合并 `[features]`（plugins=false、plugin_hooks=false），文件不存在就创建一个只含该段的；已有 `[features]` 整表替换（TOML 不允许两个同名表），其它表逐字节保留。
- **agent role 现状与方向（2026-12-17 用户明确）**：当前 role 从 `$MORPHEUS_HOME/agents` 与 `<cwd>/.morpheus/agents` 扫描，每 turn 由 `refresh_agent_roles_for_turn_config` 重扫（`thread-service/src/session/turn_context.rs`）；`agent_role_load` 工具把命名 role 应用到 live session 并写 thread metadata 的 `agent_role`；role 文本经 `base_instructions_for_turn` 折进顶层 `instructions`，compact 由 `build_fresh_compact_initial_context` 重建。**用户已否定「控制面维护/下发 role 文件」方案**：role 是 runtime 内置一等能力，直接后端持久化（thread metadata / state DB），模型用 `update_role` 工具改自己的 role，compact 后必须保留；任务 `f84b9ddb`。frontmatter 只接受 `name` / `description` / `model` / `effort` / `model_reasoning_effort` / `tools` / `skills`。
- **2026-12-23 用户明确「把 agent.md 文件都删掉吧，用你的 role 维护」**：仓库内 `.morpheus/agents/*.agent.md`（feature-owner / project-pm / ui-design / code-review）已删除并提交 main 2527df0bcb；PM、owner、designer 的规则分别通过各自 thread 的 `update_role` 持久化维护（PM 已更新自身、owner、designer 角色；各 owner thread 下次接到任务时需自检 role 是否仍指向旧 agent.md 文本并 update_role）。不再依赖 `$MORPHEUS_HOME/agents` 或 cwd `.morpheus/agents` 扫描；代码里 role 扫描机制保留但仓库不再放 role 文件。

- **内嵌系统 skill 的安装机制**：`codex-rs/skills/src/lib.rs` 用 `include_dir!` 把 `src/assets/samples` 编进二进制，`SkillManager::new` 调 `install_system_skills` 写到 `$MORPHEUS_HOME/skills/.system`，并用指纹 marker 判断是否需要重写。新增系统 skill 只需放进 `src/assets/samples/`。当前 7 个：imagegen / init / openai-docs / plugin-creator / skill-creator / skill-installer / agent-role。
- **spawn 不再自动发身份 prompt（2026-12-17 b87fcca 已合并）**：`spawn_instance` 不发任何 input；注册页显式填写的「启动后发送的初始指令」由 web handler 在 spawn 后单独发一条 input，失败保留 `stage=input` 语义。
- **per-agent provider 的三态语义**：`Option<ModelOverride>` 外层表达「有没有用户 provider」，内层 `context_window: Option<i64>` 表达「provider 报没报」。`None` → 走部署 env；`Some{context_window: None}` → 沙箱**不写** `model_context_window`，绝不回落 env（这正是用户否掉「写死 500K」的原因）；`Some{context_window: Some(n)}` → 写 n。空覆盖时 `sandbox_config_toml` 输出必须逐字节不变，因此覆盖是在 launch 时 clone 一份 config 临时改，不污染渲染函数。
- **模型 context window 不再由部署 env 写死**：生产集群已删除 `MORPHEUS_SANDBOX_MODEL_CONTEXT_WINDOW`（工单 437045038），窗口改由 provider `/models` 返回或用户手填。
- **飞书事件 scope**：bot 只有 `im:message.group_at_msg:readonly` 时，群里**必须 @ 它**才会推送事件；普通群消息永不投递。要收全部群消息需加 `im:message.group_msg`，或走私聊（`im:message.p2p_msg:readonly`）。
- **读 CI 结果的正确命令**：`bytedcli codebase pipeline status --repo <repo> --branch <branch> --pipeline ci.yaml`。`bytedcli bits pipeline <id>` 查的是 pipeline 定义而非 run，永远返回 count 0。
- **runConfig 热更新缺口（2026-12-20 定位）**：当前 `thread/runConfig/set` 只更新后端 runConfig，没有向订阅连接广播；Electron main 的 `setThreadRunConfig` 只改内存 `threadRuntimeById`，renderer 不刷新；非 live/未加载线程调用会 `ThreadNotFound`；state DB 的 `model`/`model_provider` 投影列也可能与 `run_config` 不同步。整体热更新需 typed 通知广播 + 非 live 持久化 + renderer 同步 + subagent 批量切换走持久化。
