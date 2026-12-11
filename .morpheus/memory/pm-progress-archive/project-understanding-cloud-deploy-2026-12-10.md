# 云上部署专题（project-understanding §14/§15 归档）

归档日期：2026-12-10。原样保留，不覆盖主文件结论。

## 14. 云上部署（TAE Sandbox / TCE）

结论来源：2026-12-07 至 2026-12-10 的 TAE 调研与实测（`~/.morpheus/analysis/tae-agent-research/RESEARCH.md`、面板任务 `e664dcd7`）。

### 14.1 Agent-in-Sandbox（aio）不可行

TAE 的 `agent_in_sandbox` 要求镜像内嵌 gem 运行时骨架：`/opt/tiger/scripts/entrypoint.sh` → `bash` → `/opt/application/run.sh` → `/opt/gem/gem_init.sh`（环境准备 + Chromium supervisor）→ `/opt/gem/gem.sh`（supervisord）。只给纯 `run_cmd`（哪怕是 `while true`）都会在 5–9s 内 `function_exited`。不要在这条路上继续投入。

### 14.2 Sandbox（terminal 类型）可行，且已端到端跑通

动态创建（不需要预建 Agent）：

```
bytedcli --json tae sandbox request --target controlplane --method POST --path /v1/sandboxes \
  --body '{"business_type":"tod","name":"...","psm":"bytedance.agent.sia_morpheus_probe2",
           "psm_parent_id":12052555,"region":"cn-north","type":"terminal","owner":"qushuo.625",
           "source_type":"image","source":"hub.byted.org/faas/morpheus-app-server:<tag>",
           "run_cmd":"/opt/application/run.sh","pod_replica_limit":{"max":2,"min":0},
           "replica_limit":{"yg":{"max":2,"min":0,"pause_and_resume_max":0,"cloud_volume_quota_gib":0}},
           "resource_limit":{"mem_mb":8192,"cpu_milli":4000,"disk_mb":20000,"socket":0}}'
```

- 必填字段链（后端逐个报错）：`business_type` → `psm` → `psm_parent_id` → `type` → `owner`。
- POST 后 FaaS 服务是 `pending`、无 revision，必须再跑
  `bytedcli --json faas release create --service-id <sandbox_id> --region cn-north --cluster faas-cn-north`，
  再轮询 `faas release status --service-id <id>` 到 success，sandbox 才 `deployed`。
- 资源规格**只有 4c8g**（`cpu_milli 4000 / mem_mb 8192 / disk_mb 20000`）能匹配规格包；8c16g 被拒（`invalid resource limit, not match any package`）。
- cn-north 有效 IDC 是 `yg`；`pod_replica_limit.max=1` 会被旧实例/预启动占满（`QuotaExceeded.ReplicaLimit`），建议 max≥2。
- `session create` 冷启动约 5–9s 返回 `status=Ready`。
- 容器内进程是 `dumb-init -c -- /bin/sh -c exec /opt/tiger/bytefaas/binary/runtime-agent /opt/application/run.sh`，即 `run_cmd` 作为参数交给 runtime-agent 执行。
- 容器内没有 `ps`/`curl`/`python3`/`strings`，用 `/proc/<pid>/cmdline`、`/dev/tcp`、`tr`、`od` 替代。

### 14.3 接入通道：端口暴露 + WebSocket（已实测，首选）

`tae sandbox port expose --port 8080` 之后，端口对外域名是：

```
https://port-<port>-<session_id>.<region>.ai-sandbox.byted.org
```

来自 bytedcli `aiosandboxDataPlaneUrl`（`https://port-8080-${sessionId}.${region}.${gatewayHost}`，`gatewayHost = ai-sandbox.byted.org`）。**不是** `<session_id>.<sandboxd_suffix>`——那个域名只走 sandboxd 的 `/api/*` 管理接口，`/readyz` 会 404。

鉴权是两层：

1. 网关层：`X-Jwt-Token: <ByteCloud JWT>`（或 `?jwt_token=` 查询参数），缺失返回 401。
2. app-server 层：非 loopback 监听必须带 `--ws-auth capability-token --ws-token-file <绝对路径>`，客户端用 `Authorization: Bearer <token>`。

2026-12-10 实测（sandbox `r38y4o69`，镜像 `morpheus-app-server:8bab98eb…`）：

- `GET https://port-8080-<sid>.cn-north.ai-sandbox.byted.org/readyz` → 200
- WS 升级 → `101 Switching Protocols`，响应头带 `X-Sandboxd-Revision` 与 `server-timing: inner; dur=32`（sandboxd 内层代理）
- 完整 JSON-RPC：`initialize` 返回 `codexHome=/root/.morpheus, platformOs=linux`；`thread/start`（cwd=/tmp/ws, agentPath=/wsprobe）成功
- 结论：现有 `app-server-client` 的 `RemoteAppServerEndpoint::WebSocket { websocket_url, auth_token }` 可直接消费，**不需要桥接程序**。

### 14.3.1 备选通道：sandboxd 进程原语（stdio）

不想暴露端口时可用：`process start --stream`（SSE/NDJSON）读、`process stdin` 写、`process connect` 重连续用。

实测：`initialize` → `thread/start` → `turn/start` 全通；turn 返回 `SANDBOX_OK` / `Hi! 👋`，rollout 内 `task_complete` + `token_count` 齐全。

注意：stdio 模式下 app-server 不会因缺 WS 鉴权而退出；`--ws-auth` 只在需要非 loopback WS 监听时才必须（`app-server-transport/src/transport/websocket.rs` 拒绝无鉴权非 loopback 监听）。长期 agent 会话优先用 14.3 的 WS 端口。

### 14.4 模型与出网

- 沙箱默认配置会走 `api.openai.com`，返回 403；**必须**注入 `MORPHEUS_HOME`（注意：不是 `CODEX_HOME`，`CODEX_HOME` 是旧名/不生效）指向含 `config.toml` 的目录。
- 可用配置：`model_provider = "ark"`、`base_url = "https://ark-cn-beijing.bytedance.net/api/v3"`、`wire_api = "responses"`、`model = "ep-20261105152702-dhzxm"`、`experimental_bearer_token`（密钥不得写入仓库或日志）。
- 出网：`ark-cn-beijing.bytedance.net` / `api.openai.com` / `code.byted.org` / `hub.byted.org` 的 443 可达；但非白名单域名会被 Agent Gateway 的 `policy_engine` 以 403 拒绝（`github.com`、`chatgpt.com`、`api.github.com` 实测被拒）。因此插件市场同步、git 远程拉取等在沙箱内不可用，需预置到镜像或关闭。
- 容器内缺 `bubblewrap` 系统包，app-server 回落 bundled 版本并打印 `configWarning`，不阻塞。

### 14.5 生命周期与限制

- session 级 TTL：最小 1h（静默抬升）、最大 24h（静默截断），从实例启动算起，是硬截止，**不因活动续期**；`session update --ttl` 可在运行中改期但同样受 24h 上限约束。
- 持久化必须靠挂载（`--tos-mount` / `--fuse-mount` / `--patch-mount`）；否则 session 销毁即丢 `MORPHEUS_HOME` 下的 `state_5.sqlite` 与 rollout。
- `bytedcli tae sandbox request --target sandboxd --method GET --path /api/process/list` 返回 405（sandboxd 该路径只接受 POST）；容器内命令统一走 `sandbox bash`。
- `agent update --section runtime` 不接受 `pod_replica_limit`/`latency_sec`/`ports` 等字段（payload invalid）；沙箱资源应走 `POST /v1/sandboxes` 或对 sandbox 直接 PATCH。

### 14.6 备选：TCE

TCE 可作为容器化部署备选（`bytedance-tce` skill / `bytedcli tce`），但长驻 app-server 的会话 TTL、端口暴露与持久卷语义尚未实测，优先级低于 TAE Sandbox。

### 14.7 git remote 约定

`sia` = `git@code.byted.org:sia/sia-code-agent.git`，canonical 分支名是 **`main`**；`origin` 是个人 GitHub 镜像。统一用 `git push sia HEAD:main` / `git push sia HEAD:<branch>`。

## 15. 云部署目标架构（用户 2026-12-10 提出，待拍板细节）

用户提出的形态：一个中心化 TCE 服务负责创建 agent 实例，每个实例跑 agent，并对外提供 spawn_agent / followup_task 这类 MCP tool。

已确认的关键事实（决定设计自由度）：

- `ThreadId` 是 UUIDv7，thread 一创建就有；线上 `id`/`threadId` 同值，`sessionId`/`runtimeSessionId` 是遗留别名（实际填 thread id）。
- `agentPath` 是逻辑地址、**全局唯一**，同一 path 只能属于一个 persisted thread（`ensure_persisted_agent_path_materialization` 会报 `already belongs to persisted thread`）。因此 agent path 是天然的分布式唯一性仲裁点，不能当实例标识。
- `TurnEnvironmentSelection { environment_id, cwd }` 是 thread 级 sticky、turn 级可覆盖，但**不写 rollout**；`thread/resume` 会重算成 `default_thread_environment_selections`（`thread-service/src/thread/manager.rs:2509`），远程环境绑定会丢。
- 现成扩展点：`ThreadProviderCatalogRuntime` / `RootThreadProviderRoute`（当前仅 `Native`，注释明确 external provider 需先在 `threadProvider/list` 广告）、`SpawnAgentProvider`（当前仅 `Native`）、`EnvironmentManager::upsert_environment(id, url)`、`RemoteAppServerEndpoint::WebSocket { url, auth_token }`。
- spawn/followup/poll_event 当前是**同进程内存调用**（`Op::InterAgentCommunication` → `submit_live_thread_op`），跨实例化会把这些变成网络 RPC。

PM 建议（待用户确认）：

1. 实例粒度取「一棵 agent 树」而非单个 thread，父子交互保持进程内。
2. 短任务实例走 TAE Sandbox（API 直建、5–9s、自带 per-instance 域名），TCE 只承载中心控制面。
3. 只把跨实例能力（实例生命周期、agent path 全局注册表、跨树消息投递、模型网关、持久化 rehydrate）放中心；树内工具留在实例内。
4. 必须新增：agent path → (实例地址, thread id) 全局注册表；环境绑定持久化；实例寿命与 thread 寿命解耦的恢复语义；模型凭证集中代理（沙箱内只有 ark 端点可达，openai/github 被 policy_engine 403）。

### 15.1 ThreadId 唯一性 vs 有序性（2026-12-10 澄清）

`ThreadId::new()` = `Uuid::now_v7()`（`codex-rs/protocol/src/thread_id.rs:19`）。UUIDv7 布局：48 bit 毫秒时间戳 | 4 bit 版本 | 12 bit rand_a | 2 bit variant | 62 bit rand_b，**随机熵只有 74 位**。

- **唯一性跨机器可靠**：同毫秒碰撞概率 ≈ N²/(2×2^74)，1000 并发为 2.6e-17，十亿并发才 2.6e-5。等价 UUIDv4，无需中心分配。
- **有序性只在单进程内**：`uuid` crate 的 v7 计数器是进程内 `SharedContextV7`，不跨进程共享；跨机器只有毫秒级「大致递增」，时钟漂移会让前缀乱序。
- **不能当全局排序键**：需要按创建时间全局排序时另存 `created_at`，不要依赖 ThreadId 前缀。
- 随机源是 `getrandom`（本仓 uuid 开 `v7`/`v4`/`serde`，未开 `fast-rng`），走 OS CSPRNG。

因此：ThreadId 可直接跨沙箱使用，不需要中心协调；需要中心仲裁的是 **AgentPath 的命名唯一性**（以及 worker-id 租约类的语义），不是 ID 生成。

### 15.2 云部署决策：一个实例 = 一个 thread，层级关系外置（2026-12-10 用户确认）

用户明确的三条决策：

1. **一个 thread 一个沙箱**（独立执行环境，避免多 agent 互相影响）。资源、冷启动、TTL 均不作为约束考虑。
2. **agent 的层级关系由外部（通信）服务维护**，server/实例不持有 parent 概念。
3. **实例内部不需要 inter-agent 工具**（spawn_agent / followup_task / poll_event / list_agents / read_agent / close_agent）。

由此推导的边界：

- 实例保留：`ThreadId`、rollout 持久化、单 thread 的 turn 执行、`InterAgentCommunication` 作为**入站输入**（外部服务投递即成为下一 turn 的用户消息，不需要工具）。
- 实例移除：`SessionSource::SubAgent { parent_thread_id, depth, agent_path }`、`MultiagentContext`（current_thread_path + direct_subagents 注入）、depth 限制、子树关闭、`ensure_persisted_agent_path_materialization` 的全局唯一仲裁、`agent_path` 参数。
- **`poll_event` 保留**（用户 2026-12-10 明确纠正）：它不是 inter-agent 工具，而是「等待到达本 thread 邮箱的任何事件」。`ThreadPollEvent` 只有两种：`InterAgentCommunication` 与 `CommandExecutionNotification`（`thread-service-api/src/session_contracts.rs:271`），实例侧必须能观察入站消息和命令通知。云端只删 spawn/followup/list_agents/read_agent/close_agent 这五个「创建或寻址别的 agent」的工具。

### 15.3 中心 → 实例的消息注入 RPC（已存在，无需新增）

`turn/steer`（`app-server-protocol/src/protocol/turn.rs`）带 `queueForNextTurn: true`：

- 语义（schema 原文）："append the input to the thread's next-turn queue instead of steering the active turn. The input stays unconsumed until the next turn starts (**and starts one immediately when the thread is idle**)"。
- `expectedTurnId` 在 `queueForNextTurn=true` 时可省略（`turn_processor.rs:1021` 的校验只在两者都为假时报错）。
- 因此中心投递消息 = 调 `turn/steer { threadId, input, queueForNextTurn: true }`，无需新协议、无需实例内工具。
- 与之配套：`poll_event` 在实例内等待同一个 mailbox（`thread-service/src/mailbox.rs` 的 `Mailbox::send` → `thread_wait` 的 watch 通道），所以「中心注入 + 实例 poll」是同一条队列的两端。

### 15.4 三条通道的协议划分（2026-12-10 用户定调）

不要用一条通道承载所有方向。三条通道、两种协议：

| 方向 | 用途 | 协议 | 发起方 |
| --- | --- | --- | --- |
| agent → 中心 | 调工具（spawn/followup/poll…） | MCP（streamable HTTP / stdio） | agent 拉取 |
| 中心 → agent | 注入消息 | app-server JSON-RPC `turn/steer`（`queueForNextTurn: true`） | 中心推送（RPC 调用） |
| agent → 中心 | 事件/完成通知 | **v1 不做**；靠 agent 调 `followup_task` 或中心 `thread/read` 轮询 | — |

关键事实（决定「不能用 app-server 推送做协议」）：

- `ThreadScopedOutgoingMessageSender::send_server_notification`（`app-server/src/outgoing_message.rs:216-226`）在 `connection_ids.is_empty()` 时**直接 return，通知被丢弃**。
- 通知只发给「订阅了该 thread 的连接」（`try_add_connection_to_thread` / `ensure_conversation_listener`），连接断开即失去投递目标。
- 因此 app-server → 外部的 notification 是 **best-effort、连接作用域、无持久队列**，不能当控制面协议用。
- 反方向 `turn/steer` 走 `enqueue_async_input` → 持久 rollout，且 thread 空闲时立即起 turn（schema 原文），是**可靠的入站通道**。

MCP 侧已有的 `notifications/mcp-input`（`rmcp-client/src/elicitation_client_service.rs:28`，配合 `mcp-service/src/push_channel.rs` 的进程级长连接）是 MCP server → agent 的推送，属工具面；不要拿它当控制面通道，否则要额外实现一个只用来推送的 MCP server。

### 15.5 中心 → 实例的输入面：合并为单一 `thread/input`（2026-12-10 用户定调）

用户要求忽略 turn 概念：所有外部输入都自动开启 turn，因此不需要 `turn/start` 与 `turn/steer` 两条，只要一条 `thread/input`。

现有可复用的实现是 `turn/steer` 的 queue 分支（`thread-service/src/session/pending_input.rs:123` `queue_user_input_for_next_turn`）：

- 入队到 `idle_pending_input`，**从不注入 active turn**。
- 结尾循环调用 `maybe_start_turn_for_pending_work()`（`pending_input.rs:157-168`），注释原文："With no active turn the queued input starts a new turn before this call returns."
- 即「空闲自动起 turn、忙时排队」，正好是用户要的语义。
- `expectedTurnId` 可省略（`turn_processor.rs:1021` 仅在 `expectedTurnId` 为空且 `queueForNextTurn=false` 时报错）。

缺口（实现 `thread/input` 必须处理）：

1. `TurnSteerParams` 只有 `threadId` / `input` / `expectedTurnId` / `queueForNextTurn`，**没有 turn context 覆盖**（model / cwd / approvalPolicy / sandboxPolicy / effort / serviceTier / personality），而这些只有 `TurnStartParams` 有。统一接口需带上这些可选覆盖。
2. 返回值：忙时返回的是**当前 active turn id**，不是新输入的身份；队列项 `queue_id` 由服务端 `Uuid::new_v4()` 生成（`pending_input.rs:146`），**没有客户端幂等键**。控制面重试会造成重复投递，需要新增 client-supplied idempotency key。
3. 状态查询仍需 `thread/read`（notification 不可靠，见 15.4）。

### 15.6 v1 RPC 最终清单（2026-12-10 用户拍板）

只有 4 条：`initialize`、`thread/start`、`thread/input`、`thread/read`。

用户明确削减的范围：

- **不要 `turn/interrupt`**：停止 agent 靠中心投递一条「请停止」的输入（走同一 `thread/input` 通道）。即取消也是普通输入，不是控制面原语。
- **不要 `inputId` 幂等键**：v1 不考虑重复投递与失败重试。
- **不考虑失败情况**：不做重试、不做去重、不做投递确认。

由此 `thread/input` 的 v1 形状可以极简：`{ threadId, input }` → 返回接收确认即可。`overrides` 也可后置。

补充（用户 2026-12-10 纠正 PM 的误判）：本设计**没有同步长命令**。`exec_command` 起命令后立即返回，turn 不等其完成；命令后续输出以 pending input 入队（`session_capability.rs:863` 的 `enqueue_async_input`），在下一个 turn 开始时随其它输入一起进模型请求。因此：

- turn 天然很短，不存在「长命令把 turn 卡住」的场景；
- 「停止」= 投一条输入，与后续输入同批在下一轮生效；
- `turn/interrupt` 在 v1 确无必要，不是妥协。
- 中心承担：实例生命周期、`thread_id → instance` 路由、消息投递、child completion 的**合成**（实例只上报「turn 结束 + 状态」，由中心转成发给父的消息）、别名软映射（可冲突、自动改名）。
- 协议不变：`InterAgentCommunication` 的 payload（含 `sender_thread_id` / `recipient_thread_id` / `operation` / `status`）仍是跨层契约，只是**投递机制**从进程内 `submit_live_thread_op` 变成中心转发。

代码现状（实现前必须知道）：

- `tool-service/src/domains/agent.rs:258` 的 `specs()` **无条件**注册全部 7 个 agent 工具；`ToolConfig.collab_tools` / `multi_agent_v2` 在 `tool-service` 内**零引用**（`rg collab_tools codex-rs/tool-service/src` 为空），即开关已存在但未接线。
- 因此「实例无 inter-agent 工具」不是删代码，而是**把已有 flag 接进 `domains::agent::specs()`**，桌面/本地模式仍保留全量工具。属模式切换，不是能力删除。
- `thread-service/src/agent/multi_agent.rs:620` 的 `spawn_agent_with_metadata` 是本地多 agent 的唯一入口，云端模式下不走该路径。
