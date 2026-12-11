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
