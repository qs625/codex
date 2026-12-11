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
- 正确模型：**用 agent path 首段作项目 id**。`/self`、`/self/owner_dev`、`/self/owner_dev/reviewer`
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
- PM 负责 canonical 集成（Git merge）、完整 Capsule 构建、安装与 restart。
- 重大改动合并后立即构建完整 Capsule 并做**安装态验收**：manifest、entrypoint、payload、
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
- 每轮流程：采基线 → 选 1 个可独立归因目标 → owner 实现 + 固定 reviewer → 合并 → 安装态复测确认真的变快 → 下一轮。

### 13.1 磁盘与共享 target 的操作禁忌（已踩过）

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
