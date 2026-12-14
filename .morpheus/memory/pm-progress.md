# PM Progress

## History

Earlier records are archived verbatim and do not override the active queue:

- [2026-11-19/20 goal narrative and early batches](pm-progress-archive/2026-11-19-20-goal-narrative-and-early-batches.md)
- [2026-11-21/22 pre-byte-guard narrative](pm-progress-archive/2026-11-22-goal-narrative-pre-byte-guard.md)
- [2026-11-22/23 throughput, cold spawn and resume attribution](pm-progress-archive/2026-11-22-23-throughput-and-resume.md)
  — 87 entries covering the byte guard, parallel skill scan, request-body guard,
  display-store slimming and the resume config de-duplication.
- [2026-11-24 early attribution and corrections](pm-progress-archive/2026-11-24-early-attribution.md)
  — 16 entries including the cross-process aggregation errors, the retracted
  projection-cache claim, and the 1.7GB MCP V8-heap finding.

## Active queue — 2026-12-10

### 当前安装态

- Capsule `sha256:11cef604f28d…`，sourceCommit `d1374fb61a`，安装生效（Launcher
  select-candidate + runtime restart），含 T24 重试待发送、T25 list_agents 投影、
  T26 模型 stale cache、T27 两条 flaky 测试、T28 8 crate reexport 清理、T29
  thread/input 直接发送+冷加载。previous 保留 `ad3f4da6`。安装态实测：签名校验
  exit 0、pid 82399 健康、list_agents 投影正常、对 idle 卸载 owner 线程 followup
  冷加载成功并回复。
- 2026-12-14 本批收口（T24/T25/T26/T27/T28/T29 全部 done 并合并入 main；
  T30 analytics 3 条 lib 测试修复 `7f532e1e34` 已 review PASS 并合并为 `bef7b0b805`，
  canonical main 复跑 `cargo test -p analytics --lib` 76/0；仅测试改动无需重出 Capsule）。
  磁盘维护：清理 `~/.morpheus/capsule-downloads`（956M）与 dev-3 target（17G），可用 26G→43G。
- 待决策：`turn/steer` RPC 已无自有客户端调用（普通发送 turn/start、排队 thread/input），
  但删 RPC 是破坏性变更；已在面板登记 `d3d3ab1d` 决策项，等用户确认 A/B/C。
- Capsule `sha256:97a5b19818ed…`，sourceCommit `1b18f91da3`，安装生效（Launcher select-candidate + runtime restart），
  含云端 Agent 管理页前端（20 文件 +6298/-2）。此前为 `2ae66e52a6d8…` / `accb7750a0`。
- 2026-12-07 活跃队列快照已归档：[2026-12-07-active-queue.md](pm-progress-archive/2026-12-07-active-queue.md)。

### 云部署 v1（主线）

- 中心服务 `sia/morpheus-control` main = `4a7e92d`，已上线 SCM `1.0.0.9` / image `1.0.0.11`，pod Running
  （port 10078），`/healthz` = `ok store=memory`，**9 个 MCP 工具**（含 `list_instances` / `stop_instance`）。
- 已收口：`fc2d606e` DB 降级不致命（`52e47aa`）、`3ce5e40e` list/stop 工具（`4a7e92d`）。
- 沙箱：用户 2026-12-10 22:56 决策「先不管沙箱了」，`db8dda4b` 置为不阻塞；模板权限仍缺
  `service_center.psm.create`。另发现 `8f8c1e4a`：沙箱未写 `mcp_servers` config，实例内拿不到中心工具。
- 域名：`a8991a75` **用户 2026-12-11 13:23 决策「有封禁就先算了」→ 暂停**。根因已查清：`internal_rd_lb`
  只覆盖 lf/lq/hl、hj/jj/yz/zjg、xh/gl2/zb，而我们 pod 在 TJDT（Kaiser），故 TLB 永远解析不到后端
  （按 pod 机房分组 100% 吻合，`sd_type` 只是相关不是原因）。A 路（TCE 加集群）被「1666-prod-基础设施26年12月
  封禁策略」拦 `tce.cluster.create`；B 路（换 control_panel_ag_v3，该集群覆盖 tjdt/pddt 且已有 servername 65264）
  技术可行但用户选择不继续。TLB service `116841` 保留为无害闲置（删除需 owner 权限）。
- 当前可用入口：pod IPv6 直连 `http://[2605:340:cd51:5400:e375:e5e2:7809:e362]:10078`，`/healthz` = 200
  `ok store=memory`，`/mcp` 无 key 401；`~/.morpheus/cloud-control.json` 已指向该地址并验证。pod 重调度后需重同步。
- **云侧行为统一（2026-12-11 15:0x 已合入 main）**：`sia/cloud-deploy` 的 3 个提交已 merge 进 main
  （merge commit `19d1ee7b67`，已推 `sia/main`）：`cloud_config.rs`（298 行，`MORPHEUS_CLOUD_INSTANCE=1` 时写
  `[features] collab = false`，配置加载后再强制关闭防各层级重新开启，写失败则 fail closed）+ `bin/start.sh`
  （60 行，TCE 入口）。验证：`cargo check -p app-server --all-targets` 通过、`cloud_config` 9/9 测试通过。
  注意 `thread/input` 仍不在 main（属被 revert 的另一条线），由 T1 在 `feat/thread-input-rpc` 落地。
- **T2 客户端 inter-agent 工具已合入 main（2026-12-11 15:3x）**：merge commit `601ba7d4df`，7 文件 +1561/-1。
  新增 `electron/interAgentStore.cjs`（SQLite 身份树，`BEGIN IMMEDIATE` 原子占位防并发同名，agent_path 不可变）
  与 `electron/interAgentTool.cjs`（5 工具 spec + 执行器），接线 `browserMcpTools.cjs`/`main.cjs`。
  main 上验证：tsc 0 error、interAgentTool 19/19、browserMcpServer 30/30、build 通过。
  **遗留必做**：`followup_task` 现用 `turn/start`（服务端走 `steer_input`，目标 active turn 会被注入而非排队），
  T1 `thread/input` 落地后必须替换并补「active 排队不打断」测试。代码内已加 TEMPORARY 注释。
- 审批催办规则：**不要主动私聊/建群联系审批人**，先等审批流转（2026-12-11 用户明确要求，已入 Stable Preferences）。
- 待审批 RDS DDL：`120776625`（lark 两列）、`120782357`（instances 补 4 列，线上只有 2 列）。
- `18d79ad6` / `fc2d606e` 已派 `owner_dev_2_cloudfix`（分支 `fix/db-degrade-not-fatal`）：DB 失败降级 MemoryStore +
  `MORPHEUS_CONTROL_DB_REQUIRED` + `/healthz` 标注 store 后端。
- 未派：`3ce5e40e` list_instances/stop_instance、`b48d6575` 客户端远端 thread 连接。

### UI / 前端

- `6239e9c0` 云端 Agent 管理页**已合入 main 并安装生效**。只摘取 2 个 commit（`d3d9bbbe06` 主体 + `1b18f91da3`
  LOW 修复），**未整体 merge `cloud-deploy`**（实测会带回已从 main 撤下的 Rust 云部署改动，冲突在 `bin/start.sh`
  与 `codex-rs`）。main 上独立复跑：tsc 0 error / cloudAgent+locale 6 / IPC 14 / Panels+workspaceTabs 62 /
  浏览器回归 11 / build 通过。
- 安装态实测：侧栏第三分组「云端 AGENT」正常、`+` 打开三步向导、向导文案与禁用态正确。
- **安装态缺陷（已派 owner 修）**：列表页显示 `control service is not configured`。根因是
  `resolveControlConfig()` 只读 `process.env.MORPHEUS_CONTROL_URL/API_KEY`，而 Launcher 启动的进程没有这些变量。
  修法：env → `$MORPHEUS_HOME/cloud-control.json` 两级读取 + 错误码本地化。

### 账号体系 / BYOK（新，`6d009ae6`）

- 用户 2026-12-11 00:47 追问「登录账号系统 + 用户提供 provider」，已建任务 `6d009ae6` 并 request_decision。
- 已钉死：公司内身份 = ByteCloud JWT（`/auth/api/v1/jwt` + `/auth/api/v1/jwks`，payload 含 sub/username/
  email/employee_id/organization）；中心服务当前**无用户概念**（单共享 Bearer key、`morpheus_instances` 无 owner 列）；
  已有 AES-256-GCM（`MORPHEUS_LARK_SECRET_KEY`）可复用。
- BYOK 调研结论（`/self/byok_research`）：默认**代理托管**——真实 AK 只存平台凭据服务，沙箱只拿
  `credential_id` + 短时效 scoped token，模型流量走中心服务代理；只写不读、掩码/指纹回显、KMS 信封加密、
  per-credential DEK、审计不记 secret、provider URL 做 SSRF 防护。内部佐证：LLMBox 与 ModelHub 都是此模式。
- 待用户拍板 4 条：代理 vs 直连、归属层级、主密钥用 env 还是 KMS、失败是否回退平台 key。

- `6239e9c0` 云端 Agent 管理页：设计 reviewer 第三轮 PASS（`c98d4d1c`，`review.html` sha `ed58c35f…`，24 张图）；
  用户 22:57 说「先把 CP 前端开发一下」即批准。已派 `owner_cp_frontend` 在 `source_workspace-dev-3` 的
  `cloud-deploy` 分支实现（严格按 B 节 + C 节 15 条验收；list 缺失时显示空态）。
- `9ecd14d7` 输入/reply 展示改版、`247288b7` 审计视图：仍 `design_complete_awaiting_user_approval`。

### 常驻

- `ce7013e7` 持续性能优化。
- 观察类（偶发失败，未定位）：`5879fbc8`、`6d9af363`、`7af4ef30`。
- 其他 queued：`03676966` CI 不跑测试、`4a796365` lark pending_inputs 残留、`0f8ae2b1` push-only MCP 评估、
  `0238965e` lark 绑定已有 app 入口。

## 2026-11-26 历史活跃队列（已归档）

原文归档：[2026-11-26-historical-queue.md](pm-progress-archive/2026-11-26-historical-queue.md)

## 2026-12-03/04 代码健康与 Capsule 交付（已归档）

原文归档：[2026-12-03-04-code-health-and-capsules.md](pm-progress-archive/2026-12-03-04-code-health-and-capsules.md)
— 覆盖 MCP Servers section、close_agent 归档、15 批代码健康 tranche、死 API 批量清理与多次 Capsule 交付。

### 2026-12-10 TAE Sandbox 接入：从调研到端到端跑通（任务 e664dcd7）

- 结论转向：TAE Agent-in-Sandbox（aio）要求镜像内嵌 gem 运行时骨架，纯 run_cmd 5–9s 必 `function_exited`，不可行；改用 **Sandbox（terminal 类型）**。
- 动态创建：`POST /v1/sandboxes`（bytedcli `tae sandbox request --target controlplane`）可用自有镜像创建 terminal sandbox，必填链 business_type → psm → psm_parent_id → type → owner；POST 后须 `faas release create --service-id <id>` 并等 ticket success 才 deployed。资源只有 4c8g 规格包可用（8c16g 被拒）；cn-north IDC 为 yg，max=1 易被占满，建议 max≥2。
- 接入通道：`port expose` 虽成功但对外路由未确认（`https://<session>.<suffix>` 只走 sandboxd `/api/*`，`/readyz` 404）。真正可用的是 `process start --stream`（SSE/NDJSON）+ `process stdin` 承载 stdio JSON-RPC，`process connect` 可重连续用。
- 端到端实测（sandbox eremhhzr）：`initialize` → `thread/start`（agentPath=/probe6, cwd=/tmp/ws）→ `turn/start` 真实调用模型成功，回复 `SANDBOX_OK` 与 `Hi! 👋`，rollout 有 task_complete + token_count(11505/6)。
- 关键坑：沙箱内默认走 api.openai.com 被 403；必须用 `MORPHEUS_HOME`（不是 CODEX_HOME）注入 config.toml，指向 ark 端点（base_url=https://ark-cn-beijing.bytedance.net/api/v3, wire_api=responses）。非白名单域名（github.com/chatgpt.com/api.github.com）被 Agent Gateway policy_engine 403，插件/git 同步在沙箱内不可用。容器无 bubblewrap 系统包，回落 bundled。
- 生命周期：session TTL 1h 地板 / 24h 上限，硬截止不续期；持久化需挂载。
- 记录位置：`project-understanding.md §14`；面板任务 `e664dcd7` 记有完整实测链路。

### 2026-12-10 纠正：端口暴露可直接用 WebSocket（用户提醒）

- 我上一轮结论「port expose 对外路由未确认」是错的，错因是拿 `<session_id>.<sandboxd_suffix>` 当入口；该域名只服务 sandboxd 的 `/api/*`。
- 真正入口来自 bytedcli `aiosandboxDataPlaneUrl`：`https://port-8080-<session_id>.<region>.ai-sandbox.byted.org`。
- 实测（sandbox r38y4o69，镜像 8bab98eb）：`/readyz` 200；WS 升级 101（带 `X-Sandboxd-Revision`、`server-timing: inner; dur=32`）；完整 JSON-RPC `initialize`（codexHome=/root/.morpheus, platformOs=linux）与 `thread/start`（cwd=/tmp/ws, agentPath=/wsprobe）均成功。
- 鉴权两层：网关 `X-Jwt-Token`（或 `?jwt_token=`）+ app-server `Authorization: Bearer <capability token>`（需镜像带 `--ws-auth capability-token --ws-token-file`）。
- 结论：现有 `app-server-client` 的 `RemoteAppServerEndpoint::WebSocket` 可直接消费，不需要 tae-sandbox-bridge。上一轮派发的桥接 crate 已按用户指示撤销。
- 测试资源 r38y4o69 与其 session 已删除；eremhhzr 也已删除。

### 2026-12-10 云部署 v1 上线：中心服务 1.0.0.8（安装态生效）

- 代码：独立仓库 `sia/morpheus-control` main = `44c6f29`（含 `9e87a60` 真实 TAE session 生命周期、`e51a16a` 幂等删除修复、`1e83c53`..`37924ec` lark 加密持久化 6 个 commit）。本地 69 单测 + 2 e2e + 13 HTTP 全绿。
- 已上线：SCM `1.0.0.8` → image `1.0.0.10` → cluster `default` running / pod `dp-a39ecf76ae-6546b5b645-fq5jm` Running / access port **9346**。
- 安装态核验：`/healthz` 200；MCP initialize + tools/list 正常（`spawn_instance`、`send_input` + 5 个 lark 工具）；无 key 请求 401；`lark_whoami` 返回结构化 bot-ready（证明 pod 内 lark-cli 可执行）。
- **TAE 真实 API（推翻旧实现）**：`POST /v1/sandboxes` 是建**长期模板**（business_type / psm / psm_parent_id(int64) / name / type / owner），每次 spawn 走 `POST|GET|DELETE /v1/sandboxes/{sandbox_id}/sessions`；报文 `ttl` / `expose_ports.port[]` / `envs`；响应包在 `{code,data}` 信封；网关还要求 `x-bc-region-id` / `x-bcgw-tenant-id` / `x-resource-account` / `x-bcgw-vregion` / `origin` / `referer`。已用真实网关逐条验证 create/get/delete 与幂等 404。
- **网关错误形状坑**：上游 `error_code` 会被网关塞进 `error` 字符串（如 `{"code":404,"error":"... \"error_code\":\"NotFound.SessionNotFound\" ..."}`），只看顶层 `error_code` 会误判。
- **byted_sqlx 坑**：`Endpoint::new_tce_endpoint` 会自动拼 `_read` / `_write`，PSM 必须传基名 `toutiao.mysql.sia`。我误传 `toutiao.mysql.sia_write`，导致 pod 服务启动失败、控制面 5+ 分钟不可用，已回滚并用 1.0.0.8 恢复；可靠性改造见任务 `fc2d606e`。
- 未生效的部分：`MORPHEUS_CONTROL_DB_PSM` 仍未配置 → 目前落 MemoryStore，绑定与实例行重启即丢；RDS DDL 工单 `120776625`（lark 两列）与 `120782357`（instances 补 4 列，线上表只有 2 列）均停在 DB owner 审批。
- 沙箱模板创建被策略拦截：`service_center.psm.create` 权限不足；现有模板 `deend56b` 是 SIA perf 镜像且 terminal 类型不允许动态注入镜像。任务 `db8dda4b` 待用户选路。
- 前端：云端 Agent 管理页设计稿 reviewer 第三轮 PASS（`c98d4d1c`，`review.html` sha `ed58c35f…`，24 张图），
  用户 22:57 批准实现，已派 `owner_cp_frontend` 在 dev-3 的 `cloud-deploy` 分支开发（任务 `6239e9c0`）。

### 2026-12-10 中心服务 1.0.0.9：list/stop 工具 + DB 降级（安装态生效）

- `52e47aa`：DB 连接失败默认降级 MemoryStore 并打 ERROR（含 PSM 与原因）；`MORPHEUS_CONTROL_DB_REQUIRED=1` 才 fail-closed；
  `/healthz` body 改为 `ok store=memory|mysql`；`StoreSettings` + 可注入 connector（测试不联网）；`Store::backend()`。
- `4a7e92d`：新增 `list_instances` / `stop_instance`。列表用 `morpheus_instances LEFT JOIN morpheus_lark_profiles`，
  9 字段对齐设计稿，`identity` 固定 `bot`（user 授权未实现，字段预留），绝不返回 secret。stop 先 `release(DB session_id)`
  成功再摘 live client 并置 `stopped`，失败保持 `running`，已 stopped 幂等。
- 上线：SCM `1.0.0.9` → image `1.0.0.11`，工单 `432827188` finished，cluster running / pod Running（port 10078）。
  实机：`tools/list` 9 个工具；`list_instances` 返回 `{"instances":[]}`；`/healthz` = `ok store=memory`。
- 仍缺：`MORPHEUS_CONTROL_DB_PSM` 未配置（RDS DDL 工单 `120776625` / `120782357` 仍在 DB owner 审批），
  配置时 PSM 必须用基名 `toutiao.mysql.sia`（byted_sqlx 自拼 `_read`/`_write`）。
- 域名：TLB service 已建成（`116841`，工单 `3751348` 全阶段通过），但 `sd_type=custom` 需改 `consul`；
  reviewer 已按用户指令取最近工单实际审批人 `shenyuji`。TCE 自带 `*.tce.byted.org` 入口 80/443 超时不可用。

### 2026-12-11 01:2x 云端 Agent 管理页安装态收口

- 三轮安装态验收修掉两个真实缺陷（均由 PM 实测发现，非单测可覆盖）：
  1. `cloud-control.json` 配置源（`8f7c83ac4b`）：Launcher 启动的进程没有 env，页面必然 `not_configured`。
  2. MCP session 失效误判（`a55f1501d2`）：pod 重建后旧 `Mcp-Session-Id` 返回 `401 Session not found`，
     旧实现把任何 401 判成 key 无效。现按响应体区分并自动重建会话重试一次（reconnect/connect 单飞 +
     `usedSession` 防迟到 401 重复重连）。
- 当前 Capsule `sha256:047f2d6c1881…` / sourceCommit `a55f1501d2`，安装态实测：列表正常空态、
  「+」三步向导 `steps3=true`、无横向溢出、中文错误文案生效。
- **基础设施抖动（待观察）**：TCE pod 在 01:00–01:2x 之间重建 4 次（container id
  `9852a77→54ceea6→1c9a5caf→04d49d70`），每次重建都会清空服务端内存 session 并短暂 NotReady（1–3 分钟）。
  `/healthz` 恢复后连续 6 次探测均 200。TCE 侧无对应 deployment 工单，怀疑是调度/节点侧重建；
  若继续频繁发生需查 TCE 重调度原因（memory store 也会因此丢全部实例与 lark 绑定）。

### 2026-12-11 11:37 DB PSM 配置停止（用户决策）

- 两个 DDL 工单全部完成：`120782357`（instances 补 4 列，10:20）与 `120776625`（lark_profiles 补 2 列，经马诗麒审批后我执行，11:32 end）。
  线上 `SHOW CREATE TABLE` 已核实两表结构齐备。
- 配 `MORPHEUS_CONTROL_DB_PSM` 三条路全部失败：`tce cluster update` → 477 缺 `tce.cluster.update`；
  `tce service update` → 工单 433380211 / 433381981 只有 ConfirmStep 无实际部署；`env service upgrade-tce` → PPE 泳道工具不适用 prod。
- **用户 11:37 决策「算了 封禁就不要做了」→ 停止推进权限申请与 DB PSM 配置**。服务保持 MemoryStore
  （`/healthz = ok store=memory`）。两个 service update 工单对集群零改动，无需回滚。
- 代码侧与 DDL 侧均已就绪，只缺集群 env 两个变量；将来拿到 `tce.cluster.update` 后可一次性补齐。

## Active queue — 2026-12-13（代码清理第二阶段）

- main HEAD `29935189e6`；安装态 Capsule `d8b3b0fd` / sourceCommit `f3b46ec199`（不含 T14，纯删死代码无行为变化，攒批出包）。
- 已 done 并合并：T4/T6/T7/T8/T9/T10/T11/T12/T14（T12 ReasoningEffort 透传修复模型列表解码，安装态确认 13 个模型含 gpt-6.3-astra + persistent 档位）。
- 在途：T15（面板 `32744214`）清理 workflow 未用 import + unused deps，并追加 6240f283d3 半截废弃遗留：
  `app-server/request_processors/workflow_processor.rs`（776 行）、`tool-service/planning/tool_specs/workflow.rs`、`tool-service/domains/workflow.rs`（孤儿文件）、
  `ToolService.workflow_api` 死字段，以及一批机械 unused import / 重复 `#[test]`。owner `owner_dev_4`（Gauss，`source_workspace-dev`，分支 `chore/workflow-unused-deps`）。
- 约束：workflow crate 本体（runner_bridge/workflow_runs/service）保留；仅测试使用的 dead_code 保留（thread/manager.rs、turn_context.rs、pending_input.rs、agent/control.rs、agent/mod.rs 的 child_completion_*）。
- 清理批次攒够后在 main 出 capsule → 解双层 tar → select-candidate → request_runtime_restart，安装态回归确认。
- 2026-12-14 00:54 出包 seq17（run 1271209169922，632s）→ release `sha256:07235ee3` / sourceCommit `bba57ec1e3`，
  已 select-candidate + request_runtime_restart，directChild 生效，previous 保留 d8b3b0fd。安装态实测正常（模型选择器、流式输出、缓存命中）。
- 清理累计：T14 -309、T15 -1171、T16 -5885，共约 -7.3k 行；protocol Workflow* 类型/schema 与 method_not_found 行为保留。
- T17（面板 `211d94bc`）：修 thread-service 4 个 C 类真实缺陷（live resume persisted metadata、close/resume 竞态、冷 resume winner、ephemeral root role）。
- T18（面板 `3309c8d8`）：清 30 个 B 类过期测试（spawn edge / child-status 通知 / MULTIAGENT_CONTEXT 快照）+ 评估 lib 套件入 CI，待 T17 合并后开工。
- 失败用例分类（main 29935189e6）：thread-service lib 31 失败 = 27 B + 4 C；app-server 3 全 B；context-manager 1 为 macOS /tmp 符号链接（A）。
- T17 合并 `f6ea4e6954`（4 文件 +127/-80）：修 live-resume 元数据、冷 resume 持久化 cwd、ephemeral root role、archived rollout resume 可见性；close/resume 竞态按 client-owned hierarchy 改为「父关闭不级联子线程」，同线程 close 仍拒绝 resume。thread-service lib 31→27。
- T18 合并 `51853961c0`（4 文件 +535/-1311）：30 个 B 类全部改为否定/真实语义断言，guardian 两个 .snap 由真实渲染更新。main 上 thread-service lib 1058 passed/0 failed，app-server lib 823/0。
- 在途：`03676966`（owner_ci，`ci/thread-service-lib-tests`）把 `RUST_MIN_STACK=8388608 cargo test -p thread-service --lib` 纳入 rust-check job，含失败注入验证门禁有效。
- `03676966` 完成并合并 `e112ee76e4`：改为独立并行 job `rust-thread-service-tests`（+94 行，独立 target 缓存前缀 `rust-target-ts-`，RUST_MIN_STACK=16MiB）。失败注入已验证门禁会红；三 job 全绿，墙钟 529s（含 192s 冷 codegen）。
- T19 合并 `e1749ebbe0`（26 文件 +76/-295）：删 CloseAgentArchiveDeps.state_db、turn_context 7 个真死方法、thread_spawn_edge_persist_attempts、agent_roles shim、StubAgentToolRuntime、过期 timing 基线；child_completion_* 等仅测试用改 `#[cfg(test)]` 保留。unused 变量/import/mut 60→0，never-used 17→3。
- T20 合并 `f86cde4137`（4 文件 +27/-20）：20 个真实 backoff 重试测试改 `#[tokio::test(start_paused=true)]`，dev-dep 只加 tokio test-util。lib 套件 192s→35.4s，1058/0/7，断言零改动。
- 2026-12-14 05:0x 出包 seq18（run 1271174782978，680s）→ release `sha256:ad3f4da6` / sourceCommit `f86cde4137`，
  已 select-candidate + restart，directChild 生效，previous `07235ee3`。安装态：UI 正常、无 RENDERER 错误。
  累计待交付项已清空；任务 `02993316`（安装态落后）已 done。
- T21 合并 `a171d2ce65`（9 文件 +9/-1411）：删 agent-runtime 34 个零消费 pub use（tool_session_api.rs 254 行整删、goal_mutation.rs 282 行整删、control_plan 列表/子树计划族 576 行、goal_lifecycle 事件宿主 162 行），lib.rs pub use 82→43，清 3 个未用依赖。main 复跑 agent-runtime 72/0、thread-service 1058/0。
- 磁盘维护：清理 2 个废弃 `~/.morpheus/incoming-capsule`（各 ~945M）与两个空闲 dev checkout 的 `codex-rs/target`，可用空间 44Gi→97Gi。
- T22 合并 `db4e5be06d`（7 文件 -118）：mcp-service / git-info / sandboxing-api 的外部零引用 re-export + 孤儿 `shell_escalation_policy.rs`；memory-service 经严格核验无真正零引用项。
- 在途：T23（面板 `cb4436e5`，owner_dev_3_5，`chore/crate-reexport-prune-2`）清 mcp-types / permissions-service / plugin-service 的零引用 re-export（注意 JSON key 常量需查字符串消费者）。
- T23 合并 `a68be4024a`（7 文件 +3/-421）：mcp-types 删 28 个 re-export + 整删 auth_elicitation.rs（344 行），permissions-service 删 14、plugin-service 删 14 并删孤儿定义；pub use 96→68 / 49→35 / 69→55。CI 三 job 全绿。
- 在途：T24（面板 `2bd94489`，owner_dev_2_4）修「重试结束后待发送队列不消费」；T25（面板 `a60aa9a8`，owner_dev_3_5）修 list_agents/read_agent/close_agent 经 mcpToolCall 路径仍生成 interAgent 卡片的问题（只让 spawn_agent/followup_task 生成）。
- 教训（用户 2026-12-14 纠正）：不要反复 spawn 带后缀的临时 owner。固定映射：dev→owner_dev、dev-2→owner_dev_2_4、dev-3→owner_dev_3_5、CI→owner_ci；已关闭 7 个历史临时 owner 及其 reviewer。
- T23 合并 `a68be4024a`（mcp-types/permissions-service/plugin-service 零引用 re-export，-404 行）。
- 在途：T24 待发送队列不消费（dev-2）、T25 list_agents/read_agent/close_agent 误投影为 interAgent（dev-3，已提交 1c733d6238）、T26 模型缓存过期无 stale fallback 导致 gpt-6.3-astra 消失（dev-2）。
- T26 根因：models_cache.json 有 13 条含 gpt-6.3-astra 但 fetched_at 过期，TTL 300s 过期即 miss，回退内置 models.json 10 条；后台刷新 ChatGPT /models 每次 2s 超时。修法 stale-while-revalidate。
