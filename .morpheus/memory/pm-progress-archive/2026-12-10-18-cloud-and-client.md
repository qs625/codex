# 2026-12-10 至 2026-12-18 云端控制面、客户端 UI 与 Capsule 交付（原样归档）

归档日期：2026-12-22。原文自 pm-progress.md 原样移出，旧状态与旧授权不作为当前依据。

## Active queue — 2026-12-10

### 当前安装态

- 2026-12-16 本批 Capsule `sha256:6026eb2128f6…`，sourceCommit `6823396167`，安装生效
  （Launcher select-candidate `capsule-1797374711807-8db0ba07299dc161` + runtime restart）。
  **流程缺口（已实测）**：`pnpm package:mac:capsule` 只把产物写进
  `~/.morpheus/runtime-launcher/incoming/<activationId>/`，**不会自动激活**；
  首次重启后仍跑旧 Capsule `b9666fc4`。必须用
  `/Applications/Root Worker Prototype.app/Contents/MacOS/MorpheusLauncher
  --state-root ~/.morpheus/runtime-launcher select-candidate --request <json>`
  （schemaVersion 1 + activationId + target{os,arch}）显式选中，**再**重启一次才生效。
  生效判据：`status` 的 `selected`/`externalCurrent`/`directChild` 三者一致且 `lastDiagnostic: null`。
- 沙箱 app-server 制品与 TCE 服务制品是两套：沙箱来自 SCM `sia/cp/morpheus_control`
  （当前 1.0.0.3 / cloud-deploy@956042808b，12-10），TCE 用 `sia/cp/morpheus_control_svc`。
  版本由服务级 `new_env_vars.MORPHEUS_APP_SERVER_VERSION` 控制（两集群共享）。
  `main` 缺 `build.sh`（被 5fe8868fe5 revert），`cloud-deploy` 缺 `thread_status_probe.rs`，
  所以 retry 修复只能从 main 出制品，不能 cherry-pick 到旧基线（已两次验证冲突）。

- **2026-12-16 沙箱 app-server 已升级到 1.0.0.4 并真机验证**：`build.sh` 从 20ad6c374a
  恢复后合入 main（merge `8979441c12`），SCM 出 `1.0.0.4`（commit 73f3ab2933，
  83.595MB，sha256 b5c7516e…，tar 内 `bin/app-server` 223MB ELF x86-64 stripped 含
  retrying 变体、`bin/start.sh` 与 main 逐字节一致）。
  **环境变量落点纠正**：`bytedcli tce service update --update-info-file` 即使工单 finished
  也不下发；真正生效的是**集群级** `env_list`（`tce cluster update`，每集群一张工单）。
  default 436905266 / east 436905283 均 finished 后，两集群读回 `1.0.0.4`，pod 滚动重建。
  真机端到端（控制台 PM V1004）：spawn → running + identity=user → input → agent 回
  `V1004PONG`、turn completed → stop 200 `status=stopped`（`released:false` 是
  `stop_renewal` 分支语义，另一实例拿到 `released:true`）。
- **2026-12-16 东区 DB 根因修正（重要）**：`rds db query sia_cp 'SHOW TABLES' -r tjdt`
  成功、`-r cn` 直接 not found —— `sia_cp` 只在 **China-North / TJDT（PDDT 池）** 可解析，
  表 `morpheus_instances` / `morpheus_lark_profiles` / `morpheus_threads` / `morpheus_user_tokens`
  都在该库。东区集群在 **China-East / Federation(HJ)**，跨机房不可达 → `/healthz` 返回
  `store=memory`。**不是 PDDT 配额问题**，配额批下来也不解决；只有 A 路（HJ 新建专用库）
  或把东区集群迁到 TJDT 才可行。
- **2026-12-16 东区版本对齐已完成**：east 原为 image 1.0.0.28 / repo 1.0.0.27（diverged），
  已用 `tce cluster upgrade --service-id 212187630 --cluster-id 221257203 --image-version 1.0.0.29`
  升级（工单 436897914，人工确认 step 1345729259 手动放行），现 image/repo 均 1.0.0.29、
  `has_diff=false`，pod `fed-dp-4b8a84daa9-…` Running、diagnose 五项全 passed。
  注意 `--env east` 解析不到服务，必须用 `--service-id + --cluster-id`。

- **2026-12-16 控制台表格列塌陷修复（1.0.0.31）**：`web/index.html` 里 `.rowsub{display:block}`
  本意是 span 副标题，却被同时套在三个 `<td>` 上（`col-owner rowsub` 等），td 变块级 →
  行高 127px、Owner/创建/最近活动 纵向堆叠。owner_control_web 修 a577344：`.rowsub` 收窄为
  `span.rowsub`，新增 `.tree-table td.col-owner/col-created/col-activity` muted 规则，td 去
  `rowsub`，并加回归测试 `instance_rows_keep_the_plain_cells_as_table_cells`。合并 `8b1c046`
  → SCM 1.0.0.31（**必须 `--type online`**；offline 版本生产升级会被拒
  "is an offline repo"）→ 工单 436919500 全步骤 finished → image 1.0.0.30/repo 1.0.0.31。
  生产实测：`tr.row` 64px，六个 td 全部 `table-cell`、同一 top、left 递增横排。
- **生产升级工单的固定套路**：`cluster upgrade --repo-info-file`（SCM 模式）+ 手动放行
  「人工确认」step（`deployment execute-step --step-id <id> --action start --yes`），
  然后等 180s 上线检测。`--image-version` 只接受 TCE image 命名空间，不接受 SCM 版本号。

- **2026-12-16 首 turn 卡死根因（重要，进行中）**：生产 1.0.0.31 + 沙箱 app-server 1.0.0.4，
  新建实例后**立刻** send_input，turn 可停在 `inProgress` 130–160s 不回显，
  `cacheUsage.reportedRequests=0`、`tokenUsage=null`、无 retry 子态，沙箱 app-server 存活。
  对照：同环境新建实例**空闲约 2 分钟**再发输入 → 3–7s 回显，第二条 2s 回显，stop 200
  `released:true`。本机直连网关非流式 1.5s / 流式 2.0s / 40KB payload 1.7s 全 200。
  结论方向：首个 turn 与 `run.sh` 注册的 `sandbox_browser` MCP（playwright-mcp，
  `startup_timeout_sec=60`）启动竞争。已建单 `9df93d2b` 派 owner_dev_3 定位并修复
  （不牺牲 MCP 能力、不引入 watchdog、不改 turn/status TTL 语义）。
- **排障经验**：`MORPHEUS_APP_SERVER_VERSION` 的 1.0.0.4↔1.0.0.3 对照做过一次，
  两者都会出现首 turn 卡，说明不是制品回归；env 已恢复 1.0.0.4。另外 `tce service update`
  不下发 env，必须用**集群级** `tce cluster update`（每集群一张工单 + 放行人工确认）。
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

## 2026-12-15 TTL 续期合并 + 目标全链路盘点
- task 1267cdb5（TTL 续期）已合并 canonical main 38f40fd（3 commits 568f85a/f0a2ed3/efa91e6），reviewer 两轮 PASS，8 文件 hash 与审查一致，cargo test --all-targets 全绿（151+3+13+18）。已 push，0 ahead。面板置 done。
- 新登记 follow-up：控制面重启后为 running session 重新 arm 续期（启动扫描），面板新建。
- task de302aa5（快照恢复 rebuild）已派 owner_control_web，分支 feat/snapshot-restore（基于 38f40fd）。已告知：快照 API 可用、标准 session-create 快照字段全静默忽略、仅 UI 能恢复；要求先核实官方恢复接口，否则降级。
- ByteSD east：sd lookup --vdc hj 返回 1 endpoint（cluster=east），注册生效。
- 目标全链路盘点：控制面 east Running+ByteSD 已注册 ✅；TLB /morpheus 仍 403（路由到 http_api，需 /morpheus location+先建 TLB service，卡 business 10042351 review 权限）；生产 env 只有 RDS/DB 9 项、零 sandbox 配置，spawn 跑不起来；缺 ByteCloud App AK/SK 换 JWT。三项均卡外部依赖/用户决策。

## 2026-12-15 快照降级实现合并 + SCM 构建
- task de302aa5（快照恢复 rebuild）已合并 canonical main 6baa801（ab3527e+2b814c6，reviewer 两轮 PASS，5 文件 hash 一致，cargo test 全绿 158+3+13+18）。面板置 done。
- 结论：TAE 标准 API 无法程序化从快照恢复（恢复端点全 404），降级实现：rebuild 查快照→warn 标注+保留快照+持久 home 兜底，不写 snapshot 字段。
- 真实平台 wire 验证（live TAE o9tww74i）：合并后 create-session body 建 session Ready（cloud_volume 80G/resumable/auto_snapshot）；合并后 update_session_ttl PATCH merge-patch 把 expires 21:11→21:21 且 Ready。已 DELETE 清理。
- 合并后 release 二进制本地 HTTP 启动正常：healthz=ok、/morpheus/→302、/morpheus/api/instances→401。
- SCM：1.0.0.16 offline build_ok(6baa801)；生产升级要求 online → 重建 1.0.0.17 online（6baa801）排队中。生产当前 SCM 1.0.0.15(5a95b20) 早于今日全部合并。

## 2026-12-15 生产部署 1.0.0.17（含 TTL/持久盘/快照报告）
- 构建 SCM 1.0.0.17 online（commit 6baa801）build_ok。
- TCE 升级工单 436429216：default(221149752)+east(221212657) 均升到 1.0.0.17，status finished；两集群 pod 运行中（dp-a39ecf76ae-78479dffc4-cg8t9 / fed-dp-a386273387-6864476dfb-zrnqn）。中途 east 单机房 pod 短暂 "等待服务启动" 抖动（换 pod），最终 Ready。
- ByteSD east 复核：新 pod 注册 lag 后恢复，lookup hj = fdbd:dc06:8:40e::30:11551 east（1 endpoint）。
- 生产 SCM/Image Version 均显示 1.0.0.17。仍 403：/morpheus/healthz 经 TLB 落到 http_api（TLB /morpheus location 未加）。
- 仍缺：生产 sandbox env（零配置，spawn 跑不起来）+ ByteCloud App AK/SK；RDS 授权（仅 http_api 有 read/write）。

## 2026-12-15 TLB 根因 + ByteSD 复核
- TLB /morpheus：dry-run 全通过（cluster=east/upstream=sia.cp.morpheus_control/path=/morpheus//index=4），正式提交报 qushuo.625 无 business 10042351 review 权限。bytetree owner list --node-id 10042351 的 owner/reviewer 均空，biz_domain.review/owner check 全 false → 该业务域无人有 review 权限，需 IAM workorder 申请（apply_link 已知）。属外部审批，无 CLI 自助。
- ByteSD 复核：east(hj) --addr-family v6 稳定 1 endpoint fdbd:dc06:8:40e::30（cluster=east）；--addr-family dual-stack 短参偶发返回 0 是 CLI 间歇，非真实掉注册。default(TJDT yz/jj) 0（objective 只要求 China-East，不阻塞）。
- 两集群 pod 均运行中 1.0.0.17；east pod ready_time 05:46:50，未再重启。
- 目标 5 项状态：①east 稳定运行 ✅ ②注册 ByteSD ✅ ③TLB /morpheus 403（Kitex review 权限外部阻塞）❌ ④控制台登录（依赖 ③）❌ ⑤生产 spawn→echo→stop（生产零 sandbox env + 缺 ByteCloud App AK/SK）❌。

## 2026-12-15 本地真实 TAE 端到端尝试（merged binary）
- 用合并后二进制（stdio 模式）对 live TAE 模板 o9tww74i 真实 spawn：create-session 成功、session Ready、launch script 真实启动（pid 1111）。证明合并后的 create+launch 代码路径在真实平台可用。
- 但 /readyz 经 data-plane 网关返回 401（Unauthenticated），control 的 process_ready 用 ?jwt_token= 查询参数探测，网关不认 → readiness 超时，spawn 未完成 connect。这是 data-plane 网关鉴权问题（可能需 header 而非 query），属 pre-existing 基础设施细节，非本次 merge。
- 2 个泄漏 session 已 DELETE 清理（0 残留）。
- IAM：已提 biz_domain.owner 工单 7719279536780706825 + viewer 7719281061586322459，均 InProcess，approvers huyuxian/wangwenfu.cmx/wangyangyang.wyy。

## 2026-12-15 echo 失败根因：sandbox 内 SCM 下载 403
- 本地 merged binary 对 live TAE o9tww74i 真实 spawn：session Ready、launch script pid 真实启动（1112），但 run.sh 在沙箱内拉取 app-server sha256 报 HTTP 403（5 次重试全 403）→ app-server 从未下载 → /readyz 不 ready → spawn 超时。进程真实退出 exit_code=1。
- 同一 JWT 从我本机 curl sha256 返回 200；沙箱内却 403 → 个人 JWT 在 TAE 沙箱网络/audience 下不被 luban-source 接受。这正是需要 ByteCloud App AK/SK（服务身份）换 JWT 的原因，与「生产 spawn 凭证」是同一类问题。
- 所有测试 session 已清理（0 残留）。
- 结论：spawn 的 create+launch 代码路径在真实平台可用；echo 链断在「沙箱内 app-server 制品下载鉴权 403」，需服务身份凭证，属外部依赖。

## 2026-12-15 全链路真实 TAE 验证（merged binary, deend56b, cn-east）
- 关键突破：o9tww74i(morpheus-sandbox-base) 沙箱内拉 SCM 制品 403（镜像 egress 策略）；deend56b(terminal_faas) 沙箱内拉 SCM sha256+tarball 均 200。改用 deend56b + launch_via_bash=1（控制面下发 embedded run.sh 从 SCM 拉 app-server）。
- 单进程完整链路实测成功：spawn_instance → 真实 session Ready、app-server /readyz=200、thread 创建；send_input → turn 运行（lifecycle active→final，userMessage 被接受，isError:false）；stop_instance → closedLiveClient:true/released:true/status:stopped。即 spawn→send_input→stop 全链路在真实 TAE 打通。
- 唯一缺口：对话回显（assistantMessage）需要 MORPHEUS_SANDBOX_MODEL_TOKEN（模型 provider bearer），当前无 token → turn 完成但无 assistant 回复（NO ASSISTANT MESSAGE，仅 userMessage）。
- 所有测试 session 已清理。
- 结论：控制面代码的 spawn/connect/input/stop 在真实 TAE 完全可用；echo 只差 model token（外部凭证）。

## 2026-12-15 生产稳定性复核
- east pod fed-dp-a386273387-6864476dfb-zrnqn 连续 5 次检查稳定 运行中 + bytesd=1（fdbd:dc06:8:40e::30）。之前瞬时「等待服务启动」+bytesd 0 是 TCE readiness 重算的短暂抖动，非真实故障。
- default(TJDT) pod 状态标签「等待服务启动」但 readiness ready_time=05:50:07（已 ready）；非 objective 目标集群。
- 结论：China-East 生产稳定运行 + 注册 ByteSD ✅ 持续成立。

## 2026-12-15 echo model token 尝试穷尽
- ARK 端点 https://ark-cn-beijing.bytedance.net 从沙箱可达（401 需 auth）。
- 尝试用 ByteCloud JWT 作 Bearer：ARK 报 "token is expired"，但 JWT exp 是未来(~2h)，实际是 audience 不匹配（iss=paas.passport.auth_oauth2，非 ARK key）→ JWT 不能当 ARK key。
- ARK key 创建：bytedcli ark auth apikey create 被 CLI 禁用（maintenance command not supported）；ark api 需交互 project 选择，非交互失败。
- trae 网关 copilot-cn 用自定义协议 /api/ide/v2/llm_raw_chat + x-app-id 等 header，app-server 说 OpenAI 协议，无法直连。
- 结论：echo 回显必须一个真正的 ARK API Key（MORPHEUS_SANDBOX_MODEL_TOKEN），当前环境无此凭证，需用户提供。

## 2026-12-15 三阻塞最终穷尽确认
- TLB：sia.cp.morpheus_control 在 internal_rd_lb/control_panel_ag_v3 均无 TLB service 注册（list-services routers=0），location 全指向 http_api:105517。upstream update 需 target-service-id（不存在），创建 TLB service 仅 web 表单。CLI 无法。IAM owner/viewer 工单仍 InProcess。
- RDS：sia.cp.morpheus_control 仍缺 read/write（只有 http_api）；rds auth apply 仅 ChinaSinf-North，sia 在 China-North → CLI 不可。
- ARK key：apikey create CLI 禁用；employee-plan login 也禁用；ByteCloud JWT audience 不匹配 ARK。
- 生产 pod mesh-only IPv6，本机不可直连 healthz。
- 结论：三阻塞全为外部（web 表单/人工审批/凭证），CLI 侧已穷尽。控制面代码 spawn/input/stop 已在真实 TAE(deend56b) 验证；east 生产稳定运行+bytesd 注册。
## 2026-12-15 China-East vs China-North 状态厘清（重要）
- China-East (Federation/east, 221212657) = Running 稳定（6 次读全 Running），ByteSD v6 稳定 1 endpoint fdbd:dc06:8:40e::30（5 次读全 1）。→ 目标 China-East 稳定运行 + 注册 ByteSD ✅ 稳。
- China-North (Kaiser/default, 221149752) = 反复 NotReady/等待服务启动（cpu/mem 0）。这是 China-North 集群，非 objective 目标；但需注意它不稳。
- 之前误把 default 集群 NotReady 当作 east 抖动。实测 east 一直 Running。
- 结论：objective 要求的 China-East 集群稳定 + ByteSD 注册已确证；China-North NotReady 是独立问题（同 1.0.0.17 镜像）。
## 2026-12-15 生产稳定性量化确认
- China-East (east/Federation) pod: Running 20/20 采样（3s 间隔），稳定。
- ByteSD east (vdc hj, v6): 1 endpoint 6/6 采样，稳定 fdbd:dc06:8:40e::30。
- 之前 NotReady/bytesd 0 的瞬时读数是 TCE readiness 重算 + ByteSD 查询的瞬态快照，非真实抖动（container_id 稳定 e1b1f3a8903e 未重启）。
- 结论：objective 的 China-East 稳定运行 + 注册 ByteSD 已量化确证（20/20 + 6/6）。
## 2026-12-15 控制台 artifact 生产 env 验证（1.0.0.17 release binary）
- 用 prod env（BASE_PATH=/morpheus, PUBLIC_BASE_URL=https://sia-workflow.byted.org）跑 1.0.0.17 release 二进制：
  - /healthz → ok
  - /morpheus/ (无session) → 302 → /morpheus/login
  - /morpheus/login → 302 → ByteDance SSO CAS (service=https://sia-workflow.byted.org/morpheus/api/auth/cas/callback) ✅ SSO 登录链正确
  - /morpheus/api/instances (无session) → 401 ✅ 鉴权正确
- 结论：控制台 + SSO 登录 + API 鉴权在 1.0.0.17 产物里全部正确；唯一缺的是 TLB /morpheus 路由指向该 pod（当前指 http_api）。
## 2026-12-15 生产 pod 重启事件（TCE 触发）
- ~06:41 两集群 pod 均被 TCE 重启（container id 变化 b10b8b08→3340e9 east / 259c41 kaiser），非代码 crash（此前 1.0.0.17 已稳定运行数小时）。
- China-East (Federation) 重启后自愈：Running 6/6 + bytesd 1 endpoint 5/5，ready_time 06:41:37。✅ objective 目标集群恢复稳定。
- Kaiser (China-North/default) 重启后仍 NotReady（ready_time 06:41:37），非 objective 目标。
- 结论：east 是 TCE 平台重启后自愈，非 1.0.0.17 回归；objective 的 China-East 稳定+bytesd 恢复成立。

## 2026-12-15 控制台登录：CAS → ByteCloud OAuth（决定性突破）
- SSO 侧结论（owner_control_web 实测，已接受）：CAS 机制正常，303→/error/404 的根因是 sia-workflow.byted.org 未在 SSO 注册应用；bytedcli 无注册入口；TLB sso_client_id 同样是 SSO client_id，B 方案不比 A 少一步；且内网 internal_rd_lb / control_panel_ag_v3 无统一身份头注入约定，应用侧信任 X-* 头等于鉴权后门。
- Kaboo 机制（实测 bundle + 接口）：纯前端 SPA，登录调 cloud.bytedance.net/auth/api/v1/jwt 拿用户 JWT，再 POST 自己后端 /api/auth/exchange 换会话；/api/auth/sso/login 302 到 cloud.bytedance.net/auth/api/v1/login?next=... 再 302 到 SSO CAS（cloud.bytedance.net 已注册 app_id gtn5j2ccxbt7ctmldn9w）。
- 正确解法：ByteCloud 公共应用标准 OAuth 授权码流程。已注册 morpheus_console_web（BPM 工单 121375470 自动完成），client_id sa_g_ab08a0a19a2d72bc，回调 https://sia-workflow.byted.org/morpheus/api/auth/oauth/callback 已登记，服务账号 AK/SK 已生成。
- 端到端实测全通：AK/SK→service_account JWT(200) → GET paas-gw-tjdt.byted.org/api/v1/ai_auth/ai/auth/oauth/authorize（X-Jwt-Token + User-Agent=app_key）302 → 授权页「Morpheus Console Web 请求你的授权」→ 点授权 → 回跳带 code/state/username → POST /oauth/token（Basic client_id:secret）200 拿到 person_account JWT。
- 关键坑：authorize 的 source 取自 User-Agent = 公共应用 app_key，不是 client_id；service_account_app/create 建的 app_key 为空，不能用于 OAuth，必须走 public_application/create（生成 BPM 工单，自动完成）。
- 已派 owner_control_web 实现 feat/oauth-login：MORPHEUS_CONTROL_AUTH_MODE=cas|oauth（默认 cas 兼容）、oauth 路由 + state 校验 + 复用 SessionSigner、AK/SK 换 JWT 带缓存、CAS 保留回退。
- 部署链路已合并：feat/console-bundle-deploy@7101a4e → main 73669c7；ci.yaml 加 web/** trigger（c028631）。SCM 1.0.0.20 已按 c028631 构建中。

## 2026-12-15 控制台画布树：数据源调研结论（tos_research 只读报告）
- thread/list 给不出父子边：Thread 无 parent_thread_id/depth/agent_path，反序列化显式丢弃（session_history.rs:365-379）；默认还会过滤 subagent 线程，需显式传 source_kinds。
- thread/read?includeTurns 权威：父 thread turns 里 CollabAgentToolCall{tool:SpawnAgent} 带 sender_path + receiver_paths + receiver_thread_ids → path↔thread_id 映射；真实 rollout 已验证 spawn 事件落盘。
- 推荐混合方案：每 sandbox 做一次 thread/list（含 SubAgent 变体）拿名字/updated_at + 对根做一次 thread/read(includeTurns) 拿全部 spawn 边（同一 sandbox 的 spawn 都记在根 rollout）。成本每 sandbox 2 次 RPC。
- last_activity 真信号 = thread/list.updated_at；建议只对当前页可见/live 实例 + 15-30s TTL 缓存，避免 N 实例全量扇出。
- 对设计的影响：冷/stopped/沙箱已销毁的实例拿不到 turns → parent_path 只能为空 → 画布必须支持扁平降级。
+
## 2026-12-15 沙箱身份与浏览器能力（关键机制实测）
- TAE 沙箱调用权限根因：不是 IAM RBAC，而是沙箱自带 ACL。接口 GET/POST /api/v1/faas/v2/sandboxes/cs5qpgd1/acl；授权入口在 TAE 页面「角色与权限 → Sandbox 调用者 → 管理授权 → 授权他人」，搜索框认的是 principal 名（服务账号 sa_g_ab08a0a19a2d72bc），不是 PSM。已给该服务账号永久授权，session 可正常创建。IAM faas.function.invoke 校验对服务账号仍为 false，说明 TAE ACL 与 IAM 是两套。
- SCM 制品拉取 403 根因：sia.cp.morpheus_control_1.0.0.3.tar.gz 用个人 JWT 拉 200，用服务账号 JWT 拉 403（pull is forbidden）。SCM 制品鉴权走 Codebase 仓库成员权限，而 Codebase 不认 IAM 服务账号（codebase repo member create --user sa_... 返回 Codebase user not found；project_members 邀请搜索服务账号「没有匹配的用户」）。Codebase App 身份只能装 App 发 webhook，官方明确 app identity is rejected by the server。IAM 侧无 repo:download 权限码。SCM 仓库「权限配置 → 下载」门槛可选 all/master/developer，但仓库 L3 秘级设为 all 有泄露风险，已放弃。
- 用户身份注入机制（决定性）：TAE API POST /v1/sandboxes/{id}/sessions 支持 context.tae_token = {user_id, idp:bytedance, user_token, user_token_type:bytecloud_jwt}（bytedcli --with-user-credentials 即填此字段）。实测带该字段创建 session 后 metadata USER_NAME=qushuo.625。但该 token 不会落到容器 env 或文件：容器内 /etc/tce_dynamic/identity.token 是沙箱 PSM 的 ZTI 身份（aud=zti、primaryAuthType=psm、user 为空）。因此用户 JWT 必须由控制面在 process start 时通过 env 下发（BYTECLOUD_CLI_API_JWT_TOKEN），run.sh 透传给 app-server 及子进程。
- bytedcli 身份切换（实测）：用户身份用 BYTECLOUD_CLI_API_JWT_TOKEN=<用户 JWT>（或 bytedcli auth set-bytecloud-jwt-token）；服务身份用 BYTECLOUD_AUTH_ACCESS_KEY_ID + BYTECLOUD_AUTH_SECRET_ACCESS_KEY 配 --as app，bytedcli 自动换 JWT 并按 exp 提前刷新。bytedcli auth login（device code / QR / password）都是个人交互身份，不适合沙箱。
- OAuth refresh 不可用：POST /oauth/token grant_type=refresh_token 返回 400 invalid_grant / refresh_token is invalid；当前 TokenResponse 只反序列化 access_token，也没申请 offline_access。用户 JWT 本身有 exp（约 1~2h），refresh 也只能延长会话不能变成永久身份。结论：不做「帮用户无限续期」，改为「用户会话有效期内由控制面下发，过期则用户重新登录控制台」。
- 沙箱镜像现状：hub.byted.org/faas/morpheus-sandbox-base（ICM id 3419187 / namespace FAAS / DockerfileImage，creator qushuo.625，Dockerfile 在仓库 deploy/sandbox-image/）。实测沙箱内 node/npm/npx/python3/git/rg/jq/unzip 全部缺失，无任何浏览器；bytedcli 是 Node 包，因此镜像里也装不了直接可用的 bytedcli。内网 npm bnpm.byted.org 可达。
- 当前派发：9c794bc0（owner_control_web，feat/sandbox-user-token）做用户 JWT 透传 + process start env 下发；b30c20fe（owner_dev，feat/sandbox-browser）做镜像加 node + bytedcli + headless chromium + 本地 browser MCP server（经 config.toml mcp_servers 注入 app-server）。

## 2026-12-15 更正：ByteCloud OAuth refresh_token 可用（推翻此前判断）
- 此前误判：用 bogus refresh_token 测试得到 invalid_grant，就断言「refresh 不可用」；并错误套用了我们客户端 OpenAI OAuth 的 refresh token 作废案例（task ed9e6c63），两者机制不同。
- 实测真相：完整 OAuth 授权码换 token 的响应包含 access_token / token_type / expires_in(7200) / refresh_token / refresh_token_expires_in(2592000=30天) / scope / site_tokens。我们代码的 TokenResponse 只反序列化 access_token，把 refresh_token 丢掉了。
- refresh 实测：POST /oauth/token {grant_type:refresh_token} → 200，返回新 access_token + 新 refresh_token；旧 refresh_token 连续复用 3 次也均 200，服务端不强制一次性消费。
- 结论：用户 token 可长期无感续期（30 天窗口）。用户 2026-12-15 明确批准「加密保存用户 token」。
- 新方案（task 9c794bc0 已按此重派）：登录时加密保存 refresh_token；spawn 前 refresh 出新鲜 access_token，放进 context.tae_token 且以 BYTECLOUD_CLI_API_JWT_TOKEN 随 process start env 下发；运行期临近过期自动 refresh 并送进沙箱；平台重建 session 时同样先 refresh；refresh_token 过期（30 天）才提示重新登录。
## 2026-12-16 线上事故复盘：env 变更 + diverged 集群导致 502（约 8 分钟）
- 事故：23:10 给 TCE 集群 221149752 加 `MORPHEUS_USER_TOKEN_KEY` env（工单 436789057），触发 pod 重建后进程 exit 1，`https://sia-workflow.byted.org/morpheus` 502 约 8 分钟（23:10–23:18）。
- 根因一（真因）：集群早已 diverged——`image_version=1.0.0.22` 但 `repo_info` 是 `1.0.0.23`。更早的升级工单 436761568 留下的不一致，旧 pod（22:51 创建）跑老容器所以未暴露。env 变更强制重建 pod，镜像与产物布局对不上，start.sh 找不到 binary 直接 die。
- 根因二（我的操作失误）：env 工单 canary 阶段结束时 pod 已 NotReady，我没核实 canary 健康就点了「人工确认」推进全量。
- 恢复：暂停+取消 env 工单 → 取消残留重建工单 436790362 → `tce cluster upgrade` 对齐到 1.0.0.23（工单 436791300，构建/canary/单机房 finished，上线检测 skip）→ pod Running，login=302 正常跳 OAuth，me=401 符合未登录预期。
- 教训（必须执行）：①任何 rollout 前先查 `tce cluster list` 的 `meta.status` 是否 diverged、`image_version` 与 `repo_info[0].version` 是否一致；②env 变更必须单独验证 canary（pod Ready + 服务可用）后才推进全量，不 Ready 就暂停/取消；③加新 env 变量必须在「认识该变量的镜像」上线时一起加，不要提前加；④env 更新 payload 用完整 env_list。
- 现状：线上 1.0.0.23 running，`MORPHEUS_USER_TOKEN_KEY` 暂未注入，等 user-token 代码合入构建新版本后按 canary 流程一次性带上。

## 2026-12-16 关键实测：TAE 沙箱改镜像/建沙箱的正确路径 + browser MCP 真机缺陷
- **建沙箱**：`POST /api/v1/faas/v2/sandboxes` 必填顺序 business_type(toc|tod) → psm → psm_parent_id → name → type → owner。`psm_parent_id` 是 **int64 ByteTree 父节点 id**，不是 tenant_id（用 25333 报 `no node found`）。可用父节点 `12052555`（`|架构|字节云|服务框架|Rust|Sia`）；`28527231`（…sia_morpheus_east）会报 409 `owner or PSM parent ID differs from the existing CP resource creation`。
- 新建沙箱默认 `replica_limit` 全 0、无云盘 → 建 session 报 `no zone with positive max session capacity and a supported cloud volume provider`。必须 PATCH `replica_limit`（hj/yz max 5）+ `cloud_volume_per_session` + `storage_config`，然后 `release_config{enable:true, enable_gray:false}` 发 release ticket，成功后 `service_status=deployed` 才能起 session。
- **改镜像的正确入口是服务级 `PATCH /api/v1/faas/v2/services/{id}`**（带 `source` + `source_type`），生效后 `faas release create --use-latest` 才成功。`PATCH /v1/sandboxes/{id}` 带 `source` 会「写进去但不生效」：生成一个 source 仍是旧值的 revision，`ReleaseRegion` 步骤必失败（我因此在 cs5qpgd1 上连挂两个 ticket）。修复 cs5qpgd1 脏 source 就是走服务级 PATCH，之后 release ticket `y0n4eo5u6tfpsfik` 全步骤 success、revision V5。
- **CLI 建 session 必须带 `--expose-port 8080`**。漏了会 health check 失败并报 `internal cold start error ... context deadline exceeded`（看起来像镜像坏了，其实是探针端口没暴露）。控制面代码 `CreateSessionRequest` 本来就带 `expose_ports: [8080]`，所以这是 CLI 用法陷阱。
- 沙箱 egress 由 **Agent Gateway** 按 policy_engine 白名单拦截：`example.com` / `cloud.bytedance.net` 均 403 `no matching resource for GET <host>`，`bnpm.byted.org` 200。TLS 也由它拦截（容器内 `/etc/agentshell-tls/ca-bundle.pem`，env 有 `CURL_CA_BUNDLE`/`SSL_CERT_FILE`/`NODE_EXTRA_CA_CERTS`），**Chromium 不读这些变量**。
- **browser MCP 真机缺陷（P0，已派 owner_dev 返工）**：`playwright-mcp` 默认走 `chrome` channel，镜像只有 Playwright headless shell → `browser_navigate` 报 `Chromium distribution 'chrome' is not found at /opt/google/chrome/chrome`。实测正确 args = `--executable-path /opt/ms-playwright/chromium_headless_shell-<ver>/chrome-headless-shell-linux64/chrome-headless-shell` + `--ignore-https-errors`（不加则 `ERR_CERT_AUTHORITY_INVALID`）；`--browser chromium` 反而要完整 chromium，不可用。加这两项后 25 tools / navigate / snapshot 命中 H1 / screenshot 21KB PNG 全部通过。
- **`run_ephemeral` stdin 契约已验证**：真实 sandboxd 上 `POST /api/process/start` 拿 pid 后 `POST /api/process/stdin {pid,data}` 返回 `{ok:true}`，`cat > file` 收到内容。运行期 user token 续期写入路径成立。
- 独立验证沙箱：`6k8gcjjw`（psm `bytedance.sandbox.sia_morpheus_bverify`，probe9 镜像 `morpheus-sandbox-probe9:83ab69c1…`，8C/8G/20G）。实测镜像内容正确：node v22.24.0、npm 10.9.9、bytedcli 0.217.0、`/opt/ms-playwright/chromium_headless_shell-1259`、`/opt/morpheus/run.sh` 可执行、`playwright-mcp` 在 PATH。

## 2026-12-16 P0：user-token 上线但 SCM 403 未解（run.sh 没用用户 JWT 下载）
- 现象：控制面 1.0.0.25 上线 + `MORPHEUS_USER_TOKEN_KEY` 注入 + 重新登录后 `canRunAsUser=true`（`morpheus_user_tokens` 里 qushuo.625 refresh_token 密文 80B、exp 1799951947），但 spawn 出的 session `metadata.USER_NAME` 仍是 `sa_g_ab08a0a19a2d72bc`。
- 真机取证（cs5qpgd1）：`/opt/morpheus/app/bin` 为空、`/tmp/sha.txt` 有值但无 tarball、`/proc/*/environ` 无 `BYTECLOUD_CLI_API_JWT_TOKEN` → app-server 从未启动；`morpheus_instances` / `morpheus_threads` 均 0 行（持久化前就失败）。
- **决定性证据**：同一制品 `sia.cp.morpheus_control_1.0.0.3.tar.gz`，在真实沙箱里用服务账号 JWT 拉 → **403**；用用户 JWT（qushuo.625）拉 → **200 / 89,521,243 字节**。
- 根因：`deploy/sandbox-image/run.sh` 下载 sha256/tarball 时只用 `$MORPHEUS_SCM_JWT`；用户 JWT 仅被 export 成 `BYTECLOUD_CLI_API_JWT_TOKEN` 给 bytedcli，从未参与 SCM 下载。所以 user-token 上线并不解决 403。
- 教训：`canRunAsUser: true` 只证明 refresh_token 可用，**不证明 run.sh 用了它**。凡「token 注入」类改动必须真机验证最终消费者（这里是 curl 的 x-jwt-token），不能只看 API 层状态。
- 已派 owner_dev（fix/sandbox-scm-user-jwt，基线 main e1a268a）：下载凭证优先 `BYTECLOUD_CLI_API_JWT_TOKEN` → `/tmp/morpheus/user_jwt` → 退回 `MORPHEUS_SCM_JWT`；`MORPHEUS_SCM_JWT` 由必填改为二选一；日志只打来源不打内容；heredoc 同步；补 5 类回归测试。

## 2026-12-16 沙箱内模型网关可达（排除下一个潜在阻塞）
- 从真实沙箱（cs5qpgd1，镜像 1.0.0.2）内实测模型网关 `http://10.37.63.25:8766/v1`：
  - `GET /v1/models` → 200，返回 16 个模型（含 `GPT-6.1-Sol` config_name `gpt-6.1-sol`，context 475000）。
  - `POST /v1/responses`（model=GPT-6.1-Sol, input=hi）→ 200，正常返回 `Hi! How can I help?`，usage input 7 / output 11。
- 结论：沙箱 egress 对模型网关放行，无需 token（未带 Authorization 也 200）。所以「对话回显」不会卡在模型连通性，剩下的阻塞就是 SCM 制品下载（run.sh 未用用户 JWT）。
- 注意：`GET /v1/models` 带 `-w %{http_code}` 时曾出现 502（瞬时），重试即 200，属网关抖动。

## 2026-12-16 全链路打通（生产 1.0.0.27 / 镜像 1.0.0.26）——目标达成
- 三个 P0 全部修复上线：①SCM 下载用用户 JWT（d8b2c41）；②无 model token 也渲染 provider（9446adc）；③数据面 gateway JWT 按 session 身份现取 + spawn 失败必回收（f5fcf7c，5 文件 +526/-32）。
- **第三个 P0 的决定性证据（PM 真机对照）**：同一用户身份 session 对 `<sid>.cn-east.ai-sandbox.byted.org/readyz` —— 无 token **401** / 服务账号 JWT（线上 AK/SK 走 BC1 换出，type=service_account）**403** / 用户 JWT（type=person_account）**404（鉴权已放行）**。证明网关按 session 创建者鉴权，服务账号 JWT 不能用于用户 session。
- 因此修复必须覆盖三条路径而不只是 spawn：spawn 用显式 user；reconnect 与 read_thread 按 `record.identity` 重新 mint 该 owner 的 access_token；rebuild 用服务账号。取不到用户 token 时 warn + 降级（不硬失败，避免历史读不到）。`InstanceEndpoint` 改手写 Debug 脱敏（用户 OAuth token 现在会进该结构）。
- 合并：reviewer PASS（逐条核 5 项）+ CI run 1272573665282 succeeded；PM 独立核 diff、wt2 与 main 双跑 cargo test 252+0+3+13+34 全绿；`--no-ff` 合并 main = **9c51ba3**。
- 交付：SCM `sia/cp/morpheus_control_svc` **1.0.0.27**（22.139MB / 2m23s）→ TCE 升级工单 **436854496** 全步骤 finished（canary→人工确认手动放行→单机房→上线检测 180s 通过）；`cluster list` repo_info=1.0.0.27、image_version=1.0.0.26、未 diverged；pod `dp-a39ecf76ae-846df86698-8f5ww` Running 1/1。
- **真机端到端验收（生产域名 + SSO 已登录 qushuo.625）**：POST /api/instances → 200 + threadId；`morpheus_instances` 有行、`identity=user`、running；GET /api/instances 可见；POST input `Reply with exactly: PONG` → 200；GET /turns → items=[user 'Reply with exactly: PONG', agent 'PONG']、status=completed；POST stop → `released:true`、status=stopped；`aiosandbox session list` 归零无泄漏。重复 spawn/stop 两轮均通过。
- 澄清一个曾误判的点：session `metadata.USER_NAME` 是**沙箱创建者**（服务账号），与运行时用户身份无关；用户身份由 create_session 的 `context.tae_token` 表达，落库为 `identity=user`。
- 残余风险（非阻塞）：沙箱内访问模型网关 `http://10.37.63.25:8766/v1/responses` 有约 30–50% 瞬时 502（TCP 可通、重试即 200），属网关侧抖动；首个 turn 若恰好撞上 502 会停在 inProgress 并阻塞后续输入，需要用户重发或重建。已记录待跟进。
- 未满足项：objective 要求「控制面在 **China-East** 集群」，实际仍只有 China-North（`cluster list` 仅 221149752 default/Kaiser/TJDT）。但 PM 已用预检证明东区可建（China-East/Federation/default，HJ 可用 13.3 核、YZ 19.2、JJ 623.5，shared/reserved），cluster_info（meta.name=east + resource{vregion=China-East, zone=China-East, physical_cluster=Federation, logical_cluster=default, 2C4G} + runtime{三仓 repo_info + 35 项 env_list + HJ/hj replicas}）预检 `can_submit=true`、constraints 空、preview 正确。注意 zone 必须填 `China-East`，填 idc 缩写（HJ/JJ/YZ）会 503 k8s cluster not found。已在面板 request_decision 等用户确认是否开生产集群。

## 2026-12-16 东区（China-East）现状与两个必解项
- 东区集群已建成 Running：工单 436867088 全流程 finished，cluster id **221257203**，name=`east`，China-East / Federation / logical=default，HJ/hj 1 副本 2C4G shared+reserved，镜像 1.0.0.27。pod `fed-dp-4b8a84daa9-645cff949d-7ttgz` Running，容器双端口 8080+9507（mesh sidecar 生效），`sd lookup --psm sia.cp.morpheus_control --vdc hj` 返回 1 endpoint（cluster=east, mesh=1, mesh_http=1）。
- **阻塞 1：东区 RDS 不可达**（pod 日志 `store="memory" degraded=true`，错误码 2028 `STORAGE_AUTH ... empty db_info`）。已穷尽 CLI 侧：
  - `sd lookup toutiao.mysql.sia_cp_write --vdc hj` → 0 endpoint；`--vdc tjdt` → 2 个 3306。
  - 直打 RDS 内部 API（service-account JWT + `x-bcgw-vregion`）：`?region=pddt` 有 sia_cp 的 psm_auth 记录，`?region=China-East` 返回空。
  - `rds db list -r China-East` 共 20 个库，无任何 `sia*`；东区只有 tos_*/cp_govern/seckms/metrics 等。
  - `rds auth apply` 硬编码只支持 ChinaSinf-North（East 直接 `RDS_AUTH_APPLY_UNSUPPORTED_REGION`）。
  - 东区 RDS 工单平台（`/api/v2/worksheets/types/?region=China-East`）可用，但类型里**没有「新建实例/建库」**，只有 psm_auth(1191)/dml/alter/rename/扩容等。
  - `rds db get cp_govern -r China-East` → `RegionId=China-East`、`InternalAddress` 为空、无 ByteSD endpoint 语义；`sd lookup toutiao.mysql.cp_govern_write --vdc hj` 有 6 个 3306 endpoint（说明东区库确实在 hj 有 endpoint，只有 sia_cp 没有）。
  - byted-sqlx 0.9.1 的 `Endpoint::new_tce_endpoint(psm, db_name)` 只按 PSM+库名走平台映射，**无法指定 vdc/cluster** → 「东区直连北区同一份库」不可行。
  - 关键新事实：`sia_cp` 是 **Sia CP 共享库**（含 sia_perf_*/code_analyses/codebase_oauth 等他人业务表 + 我们的 morpheus_instances/morpheus_threads/morpheus_lark_profiles/morpheus_user_tokens）。所以东区不是「复制一个库」，而是要么在东区申请同域库、要么另建专用库。
- **阻塞 2：东区集群名与 TLB 不匹配**。TLB `sia-workflow.byted.org` 的 `^~/morpheus` location 是 `psm_cluster=default`（service_id 117035）。东区集群叫 `east`，所以域名只解析北区。参照 `sia.cp.http_api`：205257768(default/China-North) + 205258129(**default**/China-East) —— 平台惯例就是东西区同名 `default`。
  - 已用 `tce cluster create --preflight` 证明东区可再建同名 `default`：`can_submit=true`、constraints 空、preview 正确（meta.name=default + China-East/Federation/default + 35 项 env_list + sidecar mesh 100%）。
  - `cluster update` 改不了集群名（返回 no changes），只能删了重建；顺序必须先有可用 DB 再改名，否则一半流量会打到无持久化的东区。
- 北区回归核对（12-16 05:06）：`/morpheus/` → 302 `/morpheus/login` → 302 OAuth 网关（`cloud.bytedance.net/open/ai/service_account/create_and_bind?...&source=morpheus_console_web`），符合预期；`/api/auth/login` 本就不是路由（401 正常）。

## 2026-12-16 东区 RDS 最终定位（修正上一节的推断）
- `sia_cp_write` 的 ByteSD endpoint 逐机房扫描：**pddt=2、tjdt=2，其余 hj/jj/yz/zjg/lf/lq/hl/gl2/zb/xh 全为 0**。所以东区机房（HJ/JJ/YZ/ZJG）根本没有这个库的网络可达性——不是"没授权"，是"不可达"。
- 同族 `sia.cp.http_api` 的东区集群实际建在 **China-East / Kaiser / PDDT**（PDDT 物理属东区），不是 HJ。按同方案预检（China-East/Kaiser/default/PDDT，1 副本 2C4G shared+reserved）→ **配额 0 核**，需 quota 工单。
- 东区（Federation/HJ）预检 `can_submit=true` 仍成立，但只是"资源可开"，DB 仍不可达。
- **TLB 还有第二个约束**：`/morpheus` location 的 `tlb_cluster_info` 带 `region_service_idc` 白名单（东区当前 `['tjdt']`、北区 `['tjdt']`），即除了 `psm_cluster=default` 还要 IDC 在名单内。改名必须同时改 IDC 白名单，否则依然 0 upstream。
- 因此东区只有两条现实路径（都需外部动作）：
  - **A（推荐）**：东区 HJ 新申请专用小库（`morpheus_control`，2C4G 共享，独立于共享库 `sia_cp`），拿 PSM 后跑 migrations 0001–0005 并切 DB_PSM。
  - **B**：东区集群改建到 PDDT 复用同一份 `sia_cp`（数据不分叉），但需 PDDT 配额 + TLB `region_service_idc` 加 pddt。
- 已把面板 decision（`e664dcd7`）刷新为 A/B 二选一，并说明集群名重建要在 DB 就绪之后做。

## 2026-12-16 05:50 生产真机端到端复核（两轮对照）
- 环境：SCM 1.0.0.27 / 镜像 1.0.0.26，域名 https://sia-workflow.byted.org/morpheus，SSO qushuo.625（内置 Browser 已登录会话，直接用页面内 fetch 调 /morpheus/api/*）。
- 第一轮：spawn「PM E2E 1216」→ 200，DB 行 identity=user、status=running；POST input（Reply with exactly: PONG1216）→ turn 只有 user item、status 永久 inProgress（>5min，error=null）；stop → stopped。
- 第二轮：spawn + input（PONG1216B）→ turns items=[user, agent "PONG1216B"]、status=completed。全链路真实可用，但受间歇 502 影响（同一环境两种结果）。
- 结论：objective 的 spawn→send_input→对话回显→stop 已在生产真机跑通（第二轮为完整证据），但稳定性受两个真实缺陷威胁，均已派发：
- 502 卡死（任务 e9db447d，owner_dev_3）：turn 永久 inProgress 且后续输入排队不执行。
- stop 泄漏（任务 365f81f7，owner_dev_2）：返回 status=stopped 但 TAE session 仍 Ready/deleted=false，只能等 4h TTL。根因在 mcp.rs 的 record.status == stopped 分支直接返回 released:false、不再尝试 release。本次已手动 aiosandbox session delete 清理，剩余 0。
- 附带发现：控制台首屏渲染存在空态竞态——刚打开显示「还没有云端 Agent」，点「刷新」后正常显示 4 条；API 本身一直返回数据。属小 UI 缺陷，待排期。

## 2026-12-16 并行推进：502 卡死缺陷已派发
- 面板任务 `e9db447d-663f-4923-aec2-f07b8d0262bc` → doing，派 owner_dev_3（Volta，`source_workspace-dev-3`，detached origin/main 4908974175，干净）新建 `fix/turn-retry-visibility`。
- PM 只读定位给 owner 的三个起点：`model-service-api/src/provider_config.rs` 把未配置 `request_max_retries` 解析成无限重试；`transport-client/src/retry.rs` 的 loop 无总时长上限（base 30s / max 10min）；`app-server/src/bespoke_event_handling.rs` 的 `EventMsg::StreamError` 只发通知不改 turn 状态，于是「无限重试」与「正常生成」在状态上完全不可区分。
- 不变量：不得改全局 retry 默认语义（含 None/0=无限）；不得用猜测式看门狗；错误必须走既有 `ThreadLifecycleStatus`（errored / Waiting{reason}），不新增 schema/状态机/平行 authority。
- stop 泄漏（任务 365f81f7，owner_dev_2）：返回 status=stopped 但 TAE session 仍 Ready/deleted=false，只能等 4h TTL。根因在 mcp.rs 的 record.status == stopped 分支直接返回 released:false、不再尝试 release。本次已手动 aiosandbox session delete 清理，剩余 0。
- 附带发现：控制台首屏渲染存在空态竞态——刚打开显示「还没有云端 Agent」，点「刷新」后正常显示 4 条；API 本身一直返回数据。属小 UI 缺陷，待排期。
- **两处自我更正（重要）**：①「控制台首屏空态」是误判——用两个全新 tab 干净加载（?fresh / ?clean）首屏均正常（who-name=qushuo.625、7 条 PM E2E、无空态），此前是反复用 fetch 操作过的旧 tab 被污染；该误判任务已关闭。② stop 缺陷的真实根因不是「stopped 分支跳过 release」：实测 POST stop → **502 stop_failed**，TAE 返回 `404 + error_code=NotFound.SessionDeleted`（"the session was deleted by qushuo.625 ... not found or expired"），而 `src/sandbox.rs` 的 `is_gone_code`/`is_gone_body` 只认 `NotFound.SessionExpired`/`NotFound.SessionNotFound` → 幂等删除被判失败 → stop 502 且 `morpheus_instances` 行永久停在 running。已把更正后的根因与回归矩阵下发给 owner_dev_2。
- 干净单实例对照（PM CLEAN STOP TEST，thread 01a27bb3-ecda-7cf3-9e93-f704debca103）：spawn → stop 返回 `released:true`、session list 归零、行落 stopped —— 说明正常路径完全可用，缺陷只在「session 已被删/过期」的幂等分支。
- 干净单实例对照（PM CLEAN STOP TEST，thread 01a27bb3-ecda-7cf3-9e93-f704debca103）：spawn → stop 返回 `released:true`、session list 归零、行落 stopped —— 说明正常路径完全可用，缺陷只在「session 已被删/过期」的幂等分支。
- **stop 缺陷已修并上线（2026-12-16 06:19）**：owner_dev_2 cf8a419（`GONE_SESSION_ERROR_CODES` 单真源 + 补 `NotFound.SessionDeleted`，is_gone_code/is_gone_body 共用；2xx 与非 gone 404 语义未放宽；补生产原文 body 与 2xx 分支测试）。reviewer 两轮 PASS，PM 在 wt3 与合并后 main 双跑 cargo test 255+0+3+13+34 全绿，`--no-ff` 合并 main = **218a5e5** 并 push。SCM **1.0.0.29**（online，22.139MB）→ TCE 升级工单 **436888954** 全步骤 finished（Canary→人工确认（PM 手动放行 step 1345726110）→单机房→上线检测 180s 通过）；`cluster list` repo_info=1.0.0.29、image_version=1.0.0.29、未 diverged，新 pod `dp-a39ecf76ae-5fdfd84586-4wffn` Running。**真机复验**：修复前必 502 的两个「session 已删」实例现在 stop 均 200 `released:true` 且行落 stopped；完整端到端 PM E2E V29：spawn 200（identity=user）→ input → agent 回 `V29PONG`、turn completed → stop `released:true` → `aiosandbox session list` 归零。

## 2026-12-16 12:05 首 turn 真相与两个新结论
- **首 turn 不是永久卡死**：TJDT 生产实测同批两个实例各带 initialInstruction。实例 A（01a27cf7-a092）首 turn 2.6s 回 FIRSTOK；实例 B（01a27cf7-c475）停在 inProgress 但 **101.7s 后自己完成**并回 FIRSTOK，紧接第二条输入 3.8s 回 SECONDOK。此前 130/141/160/386s 观测是同一个慢启动，只是没等到降级完成。根因与 owner_dev_3 判断一致：list_all_tools → listed_tools_shared 在无 startup_snapshot 时 await 完整 MCP 握手，playwright-mcp(Chromium) 冷启动慢，两次 60s startup_timeout 内联重驱。验收标准改为「首 turn <30s 产出 agent item」，不是「必须恢复」。
- **MORPHEUS_BROWSER_MCP_DISABLED 根本到不了沙箱（控制面缺陷）**：工单 436960991 finished、集群 env_list 36 项已含该变量，但 morpheus-control 的 src/sandbox.rs::process_start_envs 只显式构造固定白名单（APP_SERVER_VERSION / SCM_JWT / USER_JWT / CAPABILITY_TOKEN / MORPHEUS_HOME / CODEX_HOME / MODEL_TOKEN / CONFIG_TOML_B64），无任何 generic 透传；该变量在 src/ 只出现在测试代码。实测下发后新建实例（thread 01a27d00-8715-7691-9b01-105e3c4bdbda）首 turn 仍卡 165s+。沙箱 run.sh:436 确实消费该变量，所以只差控制面传参。已派 owner_control_web（分支 fix/sandbox-browser-mcp-env）给 SandboxConfig 加可选字段并在 process_start_envs 插入 key=1，要求不加 generic 透传、未配置时输出逐字节不变。
- **沙箱模型 provider 现状**：traex / GPT-6.1-Sol / wire_api=responses / base_url http://10.37.63.25:8766/v1 / 无 token。PM 本机实测该地址连续 5 次 /v1/models 全 200（~0.09s）、/v1/responses 1.7s 正常，16 个模型 owned_by=trae。该地址是 **dev 机器 10.37.63.25 上运行的 traex-responses**，由用户 2026-12-08 明确要求部署（任务 3298e3bb「TAE 部署：proxy 放 dev 机器」），不是来历不明的第三方服务。PM 曾误判为「归属待确认」，已由用户纠正。它与本机 ~/traex-responses（只监听 127.0.0.1:8766）是同一程序的两份部署，模型列表差异只是版本/配置不同。
- **客户端 UI 越界**：用户 12-16 指出「不是谁又把客户端 UI 改了我也没让改啊」。核查当前安装 Capsule（12-16 06:45，sourceCommit 6823396167）相对上一安装包（cef802ecf8）进了 4 次客户端改动：①65a5dfbf15 ui/global-visual 整体视觉（styles.css 721 行 + ConfigWorkspace.css + CloudAgentConsole.css，删 SF Pro Display 与暖色渐变，改 #fafaf9/13.5px/28px/7px）——**无用户授权，是越界**，当时误把任务记录的「前端先自己实现打通流程，不用 review」当成授权；②358ce4d47a 控制面通信卡片（用户 12-15 20:09 要求）；③4908974175 Web 控制台复用客户端对话流（20:07 要求，顺带加 .console-conversation-status）；④6823396167 重试中文案（502 修复必要呈现）。用户选 A：只回退①，保留②③④。已派 owner_dev_2_5（分支 revert/global-visual，dev-2 已 ff 到 8979441c12）。回退要点：不能 revert merge 也不能整文件覆盖（其后两次提交往 styles.css 加了 .inter-agent-chip 与 .console-conversation-status），须以 65a5dfbf15^1 为基线再补回这两块。
- 已在 user-preferences Stable Preferences 增加「『不用 review』不等于『不用确认』」条目。

## 2026-12-16 17:20 CI-only 验证规则 + 两条合并 + 正确读 CI 的方式
- **用户明确要求（反复追问「为啥一直不用 CI」「为啥又本地跑测试」）**：编译和测试一律走 Bits CI，PM 与所有 owner 都不在本地跑 cargo check/build/test/clippy。已写入 project-pm.agent.md、feature-owner.agent.md、user-preferences.md，并删掉 feature-owner 里「owner 本地按需自测」的口子。唯一例外：真实 macOS / Swift / 安装态验证，且必须写明原因。
- **事故与教训**：我先在 /tmp/main-merge 验 9ef822e 报编译失败，owner 说真 HEAD 是 6258501（已修）；我报「本地全绿」时 owner 又误解成 9ef822e。根因是本地重跑既慢又会验到错 commit。已按新规则改为只读 CI。
- **正确读 CI 的入口（重要）**：bytedcli codebase pipeline status --repo <repo> --branch <branch> --pipeline ci.yaml。输出含 Run ID / Run Status / Commit sha / 每个 step。之前用的 bits pipeline <id> 查的是 pipeline 定义（返回 count 0），不是 run——这是「拿不到 CI 结果」的真实原因。
- **合并 1**：feat/agent-path-prompt（6258501，CI run 1273053157634 succeeded 249s，5 step 全绿）→ morpheus-control main = 1072e64。内容：spawn 把 agent 自身树路径作为第一条 input 发出（best-effort，失败只 warn 不阻断/不回滚）；有 initialInstruction 时 prompt 在前同一条 input；run.sh 用 [features]（plugins=false、plugin_hooks=false）关 plugin，幂等、原子写、保留其它表；sandbox_config_toml 契约未变。
- **合并 2**：feat/sandbox-no-plugins（a1338845，CI run 1273052000514 succeeded 781s，含 Thread service lib tests）→ sia/main = 88186e243f（SCM 构建源）。内容：内嵌系统 skill agent-role（codex-rs/skills/src/assets/samples/agent-role/SKILL.md），include_dir! 编进二进制、install_system_skills 启动时装到 $MORPHEUS_HOME/skills/.system；测试用真实 parser + 真实 skill loader 验证。
- **我的坑**：第一次把 codex-rs 合并推到 origin（github qs625/codex），但 SCM 构建用的是 sia remote（code.shi.byted.org:sia/sia-code-agent），已重推修正。
- **同时完成**：飞书真实事件投递验证通过（09:02:52Z，method=1 kind=event bytes=1549，群 chat，真人 sender，mention 解析正确）；根因是 bot 只有 im:message.group_at_msg:readonly，群里必须 @ 才推送。
- **redis 授权已生效**：IAM 7719812512518112283 Approved + cache 工单 121469427 done，get-service 的 Allow PSMs 已含 sia.cp.morpheus_control。
- **已撤销**：app-server 1.0.0.5 升级工单 437058807（用户要求「其余工作做完再更新」）；1.0.0.5 制品已构建成功（83.666MB，commit b0a9a21658）待用。
- **待办**：per-agent provider 六点（owner 实施中：migration 0007、store 两列、spawn 覆盖通道、spawn/rebuild 读配置、/api/model-providers/models 代理+限流、前端向导步骤）。

## 2026-12-16 20:55 2 副本生产复验通过（MCP 无状态 + 端到端）
- 集群已恢复 2 副本：扩容工单 437123354 finished，pod `dp-a39ecf76ae-789bdfc459-djglk` 与 `-hs7ls` 均 运行中；cluster repo=1.0.0.40 / image=1.0.0.39；升级工单 437119202 finished。
- MCP 无状态握手 8/8：连续 8 次 `initialize` 全 200 且响应无 `mcp-session-id`，跨请求 `notifications/initialized` 全 202，`tools/list` 8/8 = 200 且 9 个工具名逐项一致（lark_bind_profile / lark_list_profiles / lark_reply_message / lark_send_message / lark_whoami / list_instances / send_input / spawn_instance / stop_instance）。
- 端到端（实例 PM E2E R2 2REPLICA，thread 01a27eb2-c3f7-7300-b3d6-e482e75a46db）：首 turn completed 109.5s、reportedRequests=4，真实执行 `ls /` 并说明 `danger-full-access`；第二 turn completed 19.9s，沙箱 logs_2.sqlite 31 行中 `MCP startup failed` / `Session not found` / `session expired` 均 0 行、无 ERROR 级。
- stop 返回 `released:true`、行落 `stopped`，`bytedcli aiosandbox session list` 归零。
- 面板：f5780bb6、70d3a5ae 置 done。
- 复验中的两个操作教训：控制台 `/api/instances/{id}/turns` 返回的是 `{thread:{effectiveInitContext,runtimeRestartHistory,thread}}`，turns 在 `thread.thread.turns`；`/api/instances/{id}/input` 的 body 是 `{text}`（不是 `{input:{...}}`）。首 turn 慢启动（~110s）属已知现象，不是卡死。

## 2026-12-17 清理测试实例 + 两个纠正
- **测试实例数据已清空**：DML 工单 121502788（instances）、121503228（threads）、121503243（lark_profiles）全部执行成功，三表计数均为 0。工单停在 `waiting_execute` 时 `bytedcli rds bpm execute` 报 `RDS_BPM_EXECUTE_OP_KEY_NOT_FOUND`，改为在内置 Browser 打开工单页点「执行」按钮才走通。
- **TOS home 清理**：`bytedcli tos list-objects` 用 delimiter 折叠目录、每对象一次 delete-object 极慢（1 个前缀 2000+ 对象）。改用 **S3 兼容端点 + SigV4** 直连 `tos-s3-cn-east.byted.org` 可以扁平列举（list-type=2 + continuation-token）并逐个 DELETE；TOS 的 `?delete=` 批量删除接口返回 400 不支持。已清完 2 个前缀（3067 对象），剩余继续。
- **关键纠正 1（bot 设备码）**：`lark-cli` 是 Go 二进制（`github.com/larksuite/cli v1.0.98`），源码公开在 GitHub `larksuite/cli`。`config init --new` 只是两次 HTTP：`POST https://accounts.feishu.cn/oauth/v1/app/registration`，`action=begin&archetype=PersonalAgent&auth_method=client_secret&request_user_info=open_id tenant_brand` 拿 device_code/user_code，再 `action=poll&device_code=...` 轮询（pending/slow_down 是 HTTP 400 + JSON）。**生产实测通过**，所以 bot setup 不需要子进程、不需要 owner_pod、不需要 leader 选举，改成「begin 写 DB 行 → 任意 pod 顺手 poll → bind 读 DB」即可，净删代码。
- **关键纠正 2（lark 长连接）**：`MORPHEUS_CONTROL_ROLE`（all/web/worker）机制代码里本来就有，生产没配 → 默认 `all` → 每个 pod 都起长连接 + worker。正确修法是 `start_lark_long_connections` 从 `src/http.rs` 的 web 启动路径挪到 `run_worker`，部署改 `web×2 + worker×1`。不要写 leader 选举。
- **删除实例能力已上线 main**：`feat/delete-instance`（1626e66，CI run 1273485751554 succeeded）→ `--no-ff` 合并 main = **47ee3ca** 并 push。含 DELETE 路由、TOS 凭据与沙箱挂载分离（`MORPHEUS_CONTROL_TOS_DELETE_MOUNTS_JSON`）、9 个集成测试。
- **操作失误**：第一次 merge 时主 checkout 停在 `fix/sandbox-image-bubblewrap` 分支，误把合并提交落在该分支上；已 `git branch -f` 复位到 2b4cc09，并在 main 上重新合并后 push（origin/main = 47ee3ca 已确认）。

## 2026-12-17 TOS 清理完成 + 多副本方案最终定稿
- **TOS 桶 `sia-morpheus-sandbox-ce`（62309288）已彻底清空**：对象 0、根前缀 0。过程教训：①`bytedcli tos list-objects` 走 delimiter 折叠目录、每对象一次 CLI 调用极慢；②S3 兼容端点 `tos-s3-cn-east.byted.org` + SigV4 可扁平列举（list-type=2 + continuation-token）；③逐个 DELETE 可用但 10 个/秒；④**`?delete=` 批量删除可用，但 XML 里 key 必须 XML-escape（最初 400 是因为含特殊字符/未转义）**；批量 1000/次，实测 7.5 万对象几分钟清完。
- **多副本方案最终定稿（用户三次纠正后的结论）**：
  1. **不拆 web/worker**——worker 是单点，挂了续期全停（4h 后所有沙箱过期），代价远大于收益。
  2. **每个 pod 都 drain Redis 队列**——`ZRANGEBYSCORE`+`ZREM` 原子，两个 pod 不会拿同一个 job，续期天然不重复。
  3. **删掉整个 `Role` 机制**（enum + 6 方法 + 5 测试 + `MORPHEUS_CONTROL_ROLE` + `run_worker` 入口 + fail-fast 分支）。`worker.rs::run()` 保留，改为 `serve_http_on` 内 spawn。
  4. **`requires_job_queue` 删除**：配了 `MORPHEUS_REDIS_PSM` 就用队列，没配走进程内循环（本地开发），与角色无关。
  5. **飞书长连接**留在 `serve_http_on`，用 Redis `SET NX PX` 短租约保单活（租约丢失下一个 pod 接管，无单点）。
  6. 部署：2 个同构 pod，只需 `MORPHEUS_REDIS_PSM=toutiao.redis.sia`，不配 ROLE。
- **根因确认**：生产未配 `MORPHEUS_REDIS_PSM` 与 `MORPHEUS_CONTROL_ROLE`（37 项 env 全查过），默认 `Role::All` 且 `requires_job_queue()==false` → 忽略 Redis、每 pod 各跑一套进程内循环。这才是 2 副本续期重复的真实原因。

## 2026-12-17 objective 逐项复核（全部通过）
| 需求 | 证据 |
|---|---|
| 控制面在集群稳定运行 | cluster `default`(221149752) status=running，repo 1.0.0.40 / image 1.0.0.39，2 pod 均「运行中」 |
| 注册到 ByteSD | `bytedcli sd lookup --psm sia.cp.morpheus_control --vdc tjdt` → 2 个 endpoint，tags cluster=default / env=prod / kind=pod |
| TLB 域名可访问控制台 | `GET /morpheus/` → 302 `/morpheus/login` → 302 ByteCloud OAuth；登录后 `/api/me` 返回 200 `{username:qushuo.625, canRunAsUser:true}` |
| 控制台可登录 | 在 OAuth 页点「授权」后落回 `/morpheus/`，会话有效；页面渲染出层级树与「共 3 个实例」 |
| spawn_instance | ①Web API：3 次 spawn 均 running；②MCP 工具：`spawn_instance` 31.3s 返回 threadId `01a28257-…` / sessionId / endpoint |
| send_input | Web：`POST /input {text}` → 200 `{ok:true}`；MCP：`send_input {threadId,input}` 返回 turn inProgress |
| 对话回显 | Web 实例首 turn completed 13.9s，真实执行 `ls /` 并说明 `sandbox_mode: danger-full-access`；第二 turn 1.5s 回 `ECHO1217`。MCP 实例 turn completed 104.5s 回 `MCPECHO1217` |
| stop_instance | Web：`released:true` 行落 stopped；MCP：`stop_instance` `released:true`；`aiosandbox session list` 归零 |
- **发现（非阻塞）**：控制台首屏空态竞态复现——首次加载显示「还没有云端 Agent」，点「刷新」后正常显示 3 个实例（API 一直有数据）。已有任务 `ec9cbba6` 跟踪，本次未修。
- **清理**：测试实例行已提 DML 工单 121594132/121594137/121594139（审批中，不催）；TAE session 已归零；TOS 桶此前已清空。

## 2026-12-17 用户决策：不要 east 集群
- objective 里「控制面在 China-East 集群」一句**按现状解释**：控制面稳定运行 + 可被 ByteSD 发现，实际部署 China-North/Kaiser/tjdt（cluster `default` 221149752，2 pod），沙箱在东区 cn-east（cs5qpgd1）。
- 不搬集群、不提 PDDT 配额工单、不改 TLB `region_service_idc` 白名单。此前分析的东区三条约束（DB endpoint 只有 pddt/tjdt、PDDT 配额 0、TLB 白名单只有 tjdt）不再作为待办。
- 另：当前线程没有编辑 goal objective 文本的工具（只有 create_goal / update_goal(complete) / get_goal），goal 文案需用户侧改。

## 2026-12-17 13:40 沙箱模型出口 502 真根因（推翻既有结论）+ 待发送队列确定性 bug
- **502 真根因（任务 fe9fa6bd）**：不是 traex-responses、不是 traex 登录过期、不是 TAE 出网白名单。从真实沙箱（session v1-cs5qpgd1-agriez73gf6u7d76fte53rh6za）内直连 `http://10.37.63.25:8766/healthz` 24 次：200 全部来自 agent gateway pod 组 `dp-60fd541246-64c84678dc-*`；502 全部来自 `dp-8c0abb0359-*` / `dp-dfab2368cc-*` / `dp-7d37617aa1-*` / `dp-2f0aba7947-*`。502 响应体是纯文本 `Bad Gateway`（0.14–0.21s 立即拒绝），而 traex 的错误体是 JSON，故 502 由 gateway 生成。决定性交叉验证：沙箱发 6 次（4×200、2×502），dev 机 `/tmp/traex.log` 的 `request prepared` 恰好从 131 涨到 135 —— 两个 502 从未到达 traex。这三组 pod 访问 `example.com` / `sia-workflow.byted.org` 均正常 200/302，故为部分副本到该内网 IP 的定向不可达。
- **traex 侧无故障**：dev 机（n37-063-025，`ssh dev`）`/tmp/traex.log` 111 prepared = 111 completed，零 error/warn；本机直连 8/8 200（1.3–1.7s）。**dev 上没有 traex CLI**：`command -v traex` 为空，`TRAEX_BIN=/tmp/traex-shim` 是 285 字节 bash 脚本只实现 `traex models`（cat 静态 /tmp/traex-models.json）。`~/.trae/cli/auth.json` 是 12-08 16:05 拷过去的副本：`last_refresh=2026-12-07T06:39:21Z`、JWT `exp=2026-12-21T06:39:21Z`，**从 12-07 后再未刷新且无法自动刷新**（traex-responses 只在 401 时调 TRAEX_BIN 刷新，而 shim 不支持）。本机（Mac）才有真 traex（`~/.local/bin/traex`）+ launchd 常驻的 127.0.0.1:8766。
- **TAE 出网白名单当前并未拦截**：今日沙箱内 `example.com` / `github.com` / `cloud.bytedance.net` 全部 200（12-16 记录里前两个是 403）。白名单拦截特征是 403 + `no matching resource for GET <host>`，与本次 502 特征不符，已排除该假设。
- **待发送队列确定性 bug（新任务 911e920d，已派 owner_dev_2）**：用户口径「重试成功了，pending 的 input 就应该被注入进去」。代码事实：`turn.rs:934` 只在 `recovered_from_retry` 为真时调一次 `admit_idle_pending_input_for_active_turn()`；该标志是**单次 sampling request 的局部结果**（turn.rs:1719/1782/1824/1876/1916），不是 turn 级状态。turn 循环只消费 `turn_state.pending_input` + mailbox（pending_input.rs:499），**完全不读 `idle_pending_input`**，所以 turn 只要不结束，idle 队列就没有第二个消费者。另有两条漏网：①admission 前置 `accepts_async_input_for_current_turn()` 在模型产出最终 assistant 消息时被 `defer_async_input_to_next_turn()` 置 false（stream_events_utils.rs:130 / response_item_policy.rs:22）；②`turn.rs:921 finish_turn` 直接 break 跳过 admission，而 `tasks/mod.rs:1303 terminal_handoff → FinishedTurnAction::Noop` 不启动 pending work。
- **重要口径纠正**：用户 12-17 明确「重试是无限重试的」，所以此前「改成有界重试 + typed 终止」的方向是错的。任务 b1b80f37 的既有描述需要按此修正：不是「加预算」，而是保证无限重试期间 turn 仍可被中断、且排队输入在采样边界被消费。
- **PM 可直接进沙箱取证**：`bytedcli tae sandbox bash --session-id <v1-cs5qpgd1-...> --region cn_east --auth-site cn --command '<cmd>'`，可读沙箱内 `/opt/morpheus-volume/morpheus-home/logs_2.sqlite`（表 `logs`，字段 `id/ts/level/target/feedback_log_body`），沙箱内有 python3 无 sqlite3 CLI。

## 2026-12-17 14:27 多副本修复全量上线 + B 方案（traex 并进控制面）决策
- **多副本修复上线完成**：TCE 升级工单 437354395（SCM 1.0.0.42 / Image 1.0.0.40，Canary→人工放行→单机房→上线检测 180s 全过）；MORPHEUS_REDIS_PSM 配置工单 437356931 完成，env 37→38 项、`MORPHEUS_REDIS_PSM=toutiao.redis.sia` 已生效；2 pod 运行中，ByteSD 2 endpoint，控制台 302 正常。**SCM 出包必须 `-t online`**（offline 会被 TCE 拒绝「is an offline repo」）。**TCE cluster update 的 update_info 必须用 `runtime.env_list`，字段是 `env_name`/`env_value`（不是 key/value），且必须提交全量 env**（增量会报 "no changes in this submission"）。
- **traex 认证关键发现**：traex 内置 ByteCloud service-account 登录（`TRAECLI_BYTECLOUD_ACCESS_KEY_ID` / `SECRET_ACCESS_KEY` / `SITE=cn`）。用控制面现有 AK/SK，在**干净空 HOME** 下 `traex models --json` 与 `traex exec` 均成功。因此 TCE 部署不需要个人 SSO，也没有 12-21 到期问题。
- **trae 网关拒绝 ByteCloud 个人身份（决定性否定）**：用 traex dump 的真实 wire body 打 `copilot-cn.bytedance.net/api/ide/v2/llm_raw_chat`，trae 自有 token → 200 + `event: metadata` 正常；**ByteCloud 个人 JWT 与随手编的垃圾串结果完全相同**（HTTP 200 + SSE `event: error code=1001 ErrNoAuth`）。traex 自身也拒绝：`TRAECLI_BYTECLOUD_JWT=<个人JWT>` → "ByteCloud JWT type must be service_account"。结论：**trae 只认三类身份**——AK/SK service account、service_account 类型 JWT、trae 自有个人登录（`--sso-device` 设备码 / `--git-code`）。
- **本机 auth.json 无 refresh_token**：`login_method=git_codebase`，靠 codebase git 凭据续期，服务端无法代续期；要服务端托管必须走 `--sso-device`（OAuth 有 refresh token）。
- **用户 2026-12-17 决策 B**：不单独部署 traex-responses，把 traex 协议转换代码并进 morpheus-control 进程，挂 `/morpheus/api/model-proxy/v1/responses` 与 `/v1/models`，沙箱 base_url 改指向它。分两步：第一步 AK/SK 兜底（不依赖用户登录，立刻消灭 502）；第二步每用户 trae 设备码授权 + 凭据表 + 自动刷新（个人归因）。任务 6ed5f759，已派 owner_control_web（分支 feat/model-proxy）。
- **残余技术不确定点**：service account 换 trae 网关 token 的具体链路尚未验证通（trae 网关不接受 ByteCloud JWT 直接当 Cloud-CLI-JWT）。候选端点（traex 二进制 strings 可见）：`/api/v1/ai_auth/ai/auth/service_account_app/get_user_access_token`、`/api/v2/GetUserToken`、`/cloudide/api/v3/trae/GetUserInfo`。已要求 owner 卡住立即回报。

## 2026-12-17 14:50 重大纠正：ByteCloud JWT 可以直接鉴权 trae 网关（推翻「身份被拒」）
- **此前结论错误的原因**：我把 JWT 放进了 `X-Code-JWT` / `x-ide-token`。网关真正认的是 **`x-jwt-token`**。个人 JWT 与垃圾串「结果相同」只是表象——两者都因为 header 名错而 ErrNoAuth。
- **实测矩阵（全部 HTTP 200 + 正常 SSE `event: metadata` + `timing_cost`）**：
  - service-account JWT（集群现有 `MORPHEUS_CONTROL_OAUTH_ACCESS_KEY_ID`/`SECRET` 经 BC1-HMAC-SHA256 签名 `GET https://cloud.bytedance.net/auth/api/v1/jwt`，取响应头 `X-Jwt-Token`，claims `type=service_account`）→ `x-jwt-token` → 200 正常出模型。
  - 个人 ByteCloud JWT（`bytedcli auth get-bytecloud-jwt-token`，claims `type=person_account`, `sub=qushuo.625`）→ 同一 header → 200 正常出模型。
  - 同一 JWT 改放 `x-ide-token` → `ErrNoAuth`（"invalid or expired cloud ide jwt... unsupported tenant"）。
  - `traex exec` 在干净 HOME + 个人 JWT 写 `~/.trae/cli/auth.json`（`credential_kind=byte_cloud_jwt`）下也能跑通，抓包证实它发的正是 `x-jwt-token: <个人JWT>`。
- **BC1 签名本身没问题**：早前本机 `/auth/api/v1/jwt` 返回 401 是我签名实现写错（canonical query / header 拼装），按 `src/oauth.rs` 的参考实现重写后 200，`X-Jwt-Token` 正常返回。**不存在源 IP 限制**，无需 TCE webshell 验证。
- **必须的请求头**：`x-jwt-token`、`content-type: application/json`、`accept: text/event-stream`、`version: 0.222.0`、`x-agent-flag: 1`、`x-app-id: 6eefa01c-1036-4c7e-9ca5-d891f63bfcd8`、`x-ide-function: traecli_next`、`x-ide-version-code: 20261217`、`originator: traex-tui`、`user-agent: traex-tui/0.222.0`。`x-flow-traceparent` 可省。
- **请求体字段必要性实测**：`model_name` 必须 `= config_name + "__dev"`，去掉 `__dev` → `4023 ErrUnknownModel`；`user_input` / `extra_info` / `is_preset` / `access_type` / `tools: []` 删掉仍 200；`messages` 用 `content: [{"type":"text","text":...}]` 数组形式。
- **模型目录实时接口**：`POST /api/ide/v1/get_detail_param`，body `{"function":"traecli_next","need_prompt":false,"poly_prompt":false}`，同 JWT 同头 → 返回 `config_info_list` 实测 **29 个模型**。`config_name` 即网关内部名；对外 id 用 `display_config.display_name`；上下文用 `context_window_tokens.{dev,max}`。样例落盘 `~/.morpheus/tmp/traeprobe/sa_models.json`，wire body 样例 `~/.morpheus/tmp/traeprobe/last_body.json`。
- **网关错误也是 HTTP 200**：非法/空 JWT → 200 + `event: error code=1001`；模型名错 → 200 + `event: error code=4023`；上游内部错 → 200 + `event: error code=2001`。**不能只看 HTTP 状态码判成功**，必须在 SSE 首个事件判定，把 1001→401、4023→400、其它→502 映射出去，并且不要先给客户端回 200 再发现是错误。
- **SSRF 坑（已提醒 owner）**：`copilot-cn.bytedance.net` CNAME 到 `inner-all.toutiao-internal-core-lb-v3.lf.bytelb.net` → `10.8.9.232`，是私有地址。现有 `src/model_provider.rs` 的 `validate_base_url` + `GuardedResolver` 会拒绝私有地址/内网后缀，那是给用户自填 provider 用的防护，**不能**套到我们自己的固定上游；trae 上游要单独建朴素 `reqwest::Client`（`read_timeout` 而非整体 `timeout`）。
- **方案简化结果**：第一步与第二步都不需要 traex 子进程、`~/.trae`、`TRAEX_BIN`、内嵌模型目录、trae 设备码授权。第二步改为「按用户从现有 `morpheus_user_tokens`（refresh_token 已加密）现换 access_token 当 `x-jwt-token`，缺失/失效回退 service account」。任务 `39b351ef` 标题与描述已按此改写，设备码流程取消。
- **已交付 owner 的信息**：完整 wire 契约、必带/可省字段矩阵、模型目录接口、错误码语义、SSRF 与流式超时注意事项、可参考的现成实现 `/Users/bytedance/traex-responses`（约 4000 行，已做完 Responses API ↔ trae SSE 映射，含 tool call 合并与 reasoning replay）。
- **唯一剩余未知**：TCE prod pod 出网能否到 `10.8.9.232`（本机通，TCE 内未验），已要求 owner 做成 typed error，上线后第一时间验。

## 2026-12-17 17:10 模型配置生效 + model-proxy 上线 + 4 任务并行派发
- **DeepSeek-V4.1-Flash-1214 500K 已生效**：`~/.morpheus/config.toml` 的 `model_options` 增加 `{ model = "DeepSeek-V4.1-Flash-1214", provider = "traex", context_window = 500000 }`（16:35 写入，备份 `config.toml.bak-*`）；`request_runtime_restart` 后 16:43 恢复，composer footer 显示 `192.3K / 500K`、自动 Compact 阈值 `450K`；配置页 Provider → TRAE CLI 列表已显示 1214（Context window 500000）。重启时 Launcher 有一次瞬时 supervisor_retry（16:42:58 首次拉起 exit 1，随后重试成功），现 app-server pid 8368 正常运行。
- **配置页看不到 1214 的根因**：配置页 `project_model_options` 只合并内置 OpenAI catalog（挂 active provider 名下）+ `model_options`，不读 traex 网关目录；composer 走 `model/list` 读实时目录。
- **TCE 升级完成（model-proxy 上线）**：工单 437419455 全步骤 finished；cluster default(221149752) repo 1.0.0.43 / image 1.0.0.41，2 pod Running（dp-a39ecf76ae-5bf46b6bd8-h7pmh / -dgqqd），ByteSD 2 endpoint。线上验收：`/morpheus/api/model-proxy/v1/models` 无令牌 401 proxy 自身 invalid_api_key（含 model token 文案）、假令牌 401 invalid or expired、控制台 `/morpheus/` 302 → OAuth 正常。任务 `6ed5f759` 置 done。
- **4 任务并行派发（17:10）**：
  - `40f4452a` 配置页实时展示所有 provider 真实模型目录 → owner_dev_2，`source_workspace-dev-2`，分支 `feat/config-live-provider-models` @ adb4d6683f。
  - `be5c0b6f` 所有输入先显示 pending 回归（疑似 b978972299）→ owner_dev，`source_workspace-dev`，分支 `fix/input-pending-first` @ adb4d6683f。
  - `cf3cd7f6` 重试排队 UI 按时间顺序落到对话流对应位置 → owner_dev_3，`source_workspace-dev-3`，分支 `fix/retry-queue-ui-order` @ adb4d6683f。
  - `802c975e` 注册 agent 显式二选一模型来源 → owner_control_web，`morpheus-control-wt2`，分支 `feat/register-model-source-choice` @ e2b0bbb。
- **教训**：用户催促「为啥不并行」「为啥不先派发」——TCE 升级在跑时不应阻塞派发；确认 checkout 干净后应立即派发，不要继续做本地调研。

## 2026-12-17 18:0x 取消独立 reviewer
- 用户要求：「先改下 owner 的 role 吧不需要 reviewer 了，实现好后由你来简单 review 一下」「然后把 review 的 agent 都删掉吧」。
- 已改 `.morpheus/agents/feature-owner.agent.md`（去掉 reviewer child/`@code-review` 委派与 review PASS 门禁，改为 owner 自测后回报、PM 简单 review）、`project-pm.agent.md`（去掉独立 reviewer 与 designer reviewer，PM 直接简单 review）、`ui-design.agent.md`（改为 designer 自检）、删除 `.morpheus/agents/code-review.agent.md`。
- 已关闭全部 review agent：`owner_dev/reviewer`、`owner_dev_2/reviewer`、`owner_dev_3/reviewer`、`owner_dev_5/reviewer`、`owner_dev_2_5/reviewer`、`owner_control_web/reviewer`、`ui_design/reviewer`、`ui_design_rebuild/reviewer2`、`tos_research`。
- 已 followup 通知在跑的 owner_dev / owner_dev_2 / owner_dev_3 / owner_dev_5 / owner_control_web：不再创建 reviewer，完成后直接回报 PM。
- 同步更新 `user-preferences.md` 与 `project-understanding.md` 中 reviewer 相关条目。

## 2026-12-17 18:1x owner 线程全部卡死 → 删除重建
- 现象：用户问「每个 owner 的进度」后 5 个 owner 都没有任何回报，追问「为啥 owner 感觉都卡住了」。
- 根因：17:10 派发时 `~/.morpheus/config.toml` 顶层 `model = "DeepSeek-V4.1-Flash"`（旧名已从 traex 目录移除，只剩 `DeepSeek-V4.1-Flash-1214`）；新 spawn 的 owner 继承坏默认模型，首个请求就被 traex 网关返回 `4001 ... app 6eefa01c...@20261217@traecli_next@DeepSeek-V4.1-Flash not found`，app-server 当作可重试错误无限重试（17:10–18:07 每 ~10 分钟一轮，无工具调用、无输出、rollout 只有 token_count）。17:25 把各 owner 线程 runConfig 切成 1214 也没救回已卡住的 turn。
- 处理：① `~/.morpheus/config.toml` 顶层 `model` 改为 `DeepSeek-V4.1-Flash-1214`（备份 `config.toml.bak-*`），当前运行 app-server 内存仍是旧值、待下次 restart 生效；② `close_agent` 关闭 5 个卡死 owner（owner_dev / owner_dev_2 / owner_dev_3 / owner_dev_5 / owner_control_web），thread 进 archived；③ 用 `spawn_agent` 以同名重建 5 个 owner（新 threadId：owner_dev `01a28382-0bbc-7832-972d-2ea2cd0e4bce`、owner_dev_2 `01a28382-0c4e-7e22-95df-74ea3f018c26`、owner_dev_3 `01a28382-0d08-7b82-a3f5-bd2d101329e1`、owner_dev_5 `01a28382-6d03-7640-9490-478739078e8d`、owner_control_web `01a28382-6d6b-7842-845a-78c943c41e0d`），同 checkout/分支，重新派发原 brief（去掉 reviewer 环节）；确认 5 个新线程已正常跑工具调用、traex 请求持续完成。
- 范围确认：owner_dev_5 问 initialInstruction 是否也停发 → 按用户「取消 spawn 自动发送身份/职责 prompt、注册页文案不变」口径，回退到 52cf675 之前：删身份 prompt，用户显式填写的「启动后发送的初始指令」仍由 web handler spawn 后单独发一条 input。
- 教训：派发前检查 `config.toml` 默认模型是否仍在 traex 目录内；模型名失效会被无限重试吞掉，表现为 owner「卡住」无回报。

## 2026-12-17 18:47 控制面 model-proxy 默认模型修复合并 + 构建 1.0.0.44
- **任务 6cb0678f 合并**：owner_dev_5 交付 `87015fb`（`DEFAULT_MODEL` → `DeepSeek-V4.1-Flash-1214` + 注释 + 新测试 `default_model_is_the_dated_gateway_id`），CI run `1273752247298` succeeded（198s，另同 sha run `1273798128130` 也 succeeded）。PM 简单 review 通过，`--no-ff` 合并 `morpheus-control` main = `985008e` 并 push origin。
- **630ba8e6 一并在内**：`b87fcca` + `87015fb` 都进 1.0.0.44。
- **SCM 构建**：`bytedcli --json scm repo build sia/cp/morpheus_control_svc --commit 985008e --type online` → 版本 `1.0.0.44`（version_id 182225147）。18:47 触发，18:5x 仍 building；完成后做 TCE 升级（repo-info 模板 `/private/tmp/repo-info-43.json`，改 version 1.0.0.44）与安装态验收（`/morpheus/` 302、2 pod Running、ByteSD、真实 spawn→send_input→回显→stop）。
- **agent role 方向落地**：用户要求「这个 role 直接后端持久化」。已建任务 `f84b9ddb`（todo）：role 作为 thread durable 事实存后端（thread metadata / state DB），用 `update_role` 工具替代 `agent_role_load`，内置默认 role runtime 内嵌，compact/resume 从 durable role 重建，移除 agent-role skill 教写文件。已向用户回复具体方案。三个 dev checkout 均被在途任务占用，待空闲派发。

## 2026-12-17 19:01 TCE 1.0.0.44 上线 + 线上 E2E 通过 + 客户端直连 TCE 方向
- **TCE 升级完成**：工单 `437460895` finished（canary / 人工确认 execute-step 1349030429 / 单机房 / 上线检测全过），cluster `default`(221149752) repo `1.0.0.44` / image `1.0.0.42`，2 pod Running（`dp-a39ecf76ae-59cb858d4d-7rpwg` / `-96jr8`），ByteSD 2 endpoint，`/morpheus/` 302、`/healthz` 401 正常。`6cb0678f` 与 `630ba8e6` 均置 done。
- **线上 E2E 复验（Web API，带已登录控制台会话）**：`POST /api/instances` 建 agent（thread `01a283ab-02cd-7d41-bba0-85b3a1361608`，session `v1-cs5qpgd1-agrihkv6or7ijc2p2cz3htzctu`）→ turn 1 completed 2.4s 回显 `ECHO121744`（user text 仅初始指令、无身份 prompt）→ 第二 turn `POST input` 回显 `SECOND121744`（1.96s）→ `POST stop` `released:true` → `DELETE` 清理 `deleted:true`。model-proxy 默认模型 4001 已消除。
- **用户方向：客户端直连 TCE 取代独立 Web 页面**：用户提出「不需要独立页面，让本地客户端连接 TCE 服务」，并追问「怎么把本地行为和云端行为尽量统一」。PM 结论：控制面保留 API / MCP / model-proxy，Web 只做 OAuth 回跳；统一的关键是复用同一套 app-server JSON-RPC 协议——控制面新增 WebSocket JSON-RPC 入口（`/morpheus/rpc`，ByteCloud 登录鉴权，方法沿用 `thread/start`/`thread/input`/`thread/read`/`thread/list`/`thread/close` + 通知转发，内部用现有 `InstanceClient` 调沙箱）；客户端 `appServerClient` 加远端 WebSocket transport，侧栏本地与云端 thread 合并展示，复用同一对话/输入/停止 UI；差异只剩工具供给（本地客户端工具 vs 沙箱 app-server + 控制面 MCP）。任务 `b48d6575` 描述已按此更新。

## 2026-12-17 19:1x 本机实测：可直连沙箱 app-server（收敛架构：控制面不做 JSON-RPC 代理）
- **实测**：本机 `curl "https://port-8080-<session>.cn-east.ai-sandbox.byted.org/readyz?jwt_token=<用户 ByteCloud JWT>"` → 200（无 jwt 401）；Node 手写 WebSocket 升级（`?jwt_token=<JWT>` + `Authorization: Bearer <capability_token>`，capability token 即 TCE env `MORPHEUS_SANDBOX_CAPABILITY_TOKEN`）→ 101，`initialize` 返回 codexHome `/opt/morpheus-volume/morpheus-home`，`thread/read` 直接返回 thread 数据。
- **架构收敛（用户确认「这样就不用 TCE 服务提供这些接口了」）**：对话面客户端直连沙箱 app-server（原生 JSON-RPC），控制面只保留管理面（OAuth、`GET /api/instances` 含 endpoint_url/thread_id + 受鉴权取 capability_token/连接票据、spawn/stop/delete）+ model-proxy（沙箱模型出口）。TCE 不再实现 JSON-RPC 代理/通知转发。任务 `b48d6575` 已按此更新描述。
- **待处理**：capability_token 目前是部署级共享常量（非每实例唯一）；用户 JWT 约 2h 过期，客户端需刷新/失效回登录。

## 2026-12-17 19:16 节奏收敛：TCE 控制台先保住创建流程、去掉查看对话；客户端直连沙箱后置
- **用户口径**：①「注意开发节奏，把 TCE 页面上的查看对话啥的都去掉」；②「先留下创建流程」；③「先确保这个流程没问题，客户端这个作为后续功能推进」。即：现在只做控制台收敛（保留新建 Agent 向导，移除查看对话/对话 drawer/turns/console bundle），客户端直连沙箱任务 `b48d6575` 留队列后续推进，不铺开。
- **已建任务 `d703261d`**（todo）：TCE 控制台去掉查看对话（保留新建 Agent 创建流程）。范围：web/index.html 去查看对话按钮/drawer/turns 渲染/i18n/CSS；src/web.rs 去 /api/instances/{id}/turns、/assets/{file}、console_asset、project_turns；web/console.js + console.css 与 build.sh 复制；tests/web_console.rs 对应测试调整。依赖：与 802c975e 改同一批文件（web/index.html、web.rs、tests/web_console.rs），等其合并后派发。
- **802c975e 状态**：owner_control_web 已修 CI 失败（b8464ac），CI run 1273853054978 运行中。
- **capability token 说明（用户问）**：沙箱 app-server 的 WebSocket 访问令牌（`--ws-auth capability-token --ws-token-file`，值来自 TCE env `MORPHEUS_SANDBOX_CAPABILITY_TOKEN`，run.sh 写入 `/tmp/morpheus_ws_token`），客户端连沙箱时作 `Authorization: Bearer`；与 `jwt_token`（用户 ByteCloud JWT，过 TAE 网关）是两层。与本地无关（本地 stdio 不监听网络）。

## 2026-12-17 19:40 两个任务合并：排队输入落对话流（客户端）+ 注册向导模型来源二选一（控制面）+ 派发 d703261d
- **cf3cd7f6 合并（客户端）**：owner_dev_3 交付 48d6234039（2109a5abb1 实现 → 8fc26a0d18 修单测 → 48d6234039 补测试），CI run 1273807356418 succeeded（760s，3 job 全绿）。6 文件 +279/-28：排队输入改走 ConversationVirtualList extra-row，落在对话流尾部（retry 行之后、composer 之前），块内按 queuedAtMs 排序并列保序，溢出折叠与贴底跟随保留；无后端/schema 改动。已 --no-ff 合并 sia/main = 73129e4123 并 push。**剩余 Capsule 安装态验收**。
- **802c975e 合并（控制面）**：owner_control_web 交付 f3a2e65（rebase 到 985008e，解决与 b87fcca 的 spawn initial_instruction 冲突），CI run 1273855481346 succeeded（279s）。9 文件 +1064/-150：Step2 radio-cards 二选一（内置 TRAE 默认 / 自填 provider）、builtinModel 与 modelProvider 互斥提交、内置模型写 model_config `{builtin_model}` 无 schema 迁移、rebuild 读回、`GET /api/model-proxy/v1/models` 允许控制台 session 只读（`/v1/responses` 仍需 per-instance token）、FakeAppServer 改循环 accept。已 --no-ff 合并 morpheus-control main = b2b993e 并 push。**剩余 SCM 出包 + TCE 升级安装态验收**。
- **d703261d 已派发**：owner_control_web @ morpheus-control-wt2，分支 fix/console-drop-conversation-view（基线 b2b993e）。去掉查看对话/drawer/turns/console bundle，保留新建 Agent 向导与基础管理；测试同步；Bits CI 验证。

## 2026-12-17 19:51 控制面 1.0.0.45 上线 + 新建向导线上验收通过
- **SCM/TCE**：1.0.0.45 build_ok（b2b993e）→ TCE 升级工单 `437482481` finished（canary / execute-step Confirm 1349127784 / 单机房 / 上线检测全过），cluster `default`(221149752) repo `1.0.0.45` / image `1.0.0.43`，2/2 pod Running。
- **线上验收（控制台）**：新建向导 Step1 基本信息 → Step2 模型来源 radio-cards（内置 TRAE 默认，下拉 12 个模型含 DeepSeek-V4.1-Flash-1214，来自 `/api/model-proxy/v1/models` session 只读）→ Step3 绑定 bot → Step4 确认（bot 未就绪下一步 disabled 符合预期）。API `POST /api/instances {name, builtinModel:'DeepSeek-V4.1-Flash-1214', initialInstruction}` 成功（thread `01a283d7-18e9-7fc1-9035-958a1f12d60b`，session `v1-cs5qpgd1-agrihvw7ov2gpn6iz7vuwcapgu`），turn completed 2.0s 回显 `WIZARD1217`，stop/delete 正常。`802c975e` 置 done。
- **d703261d CI failed**：run 1273888348930 @ defda16（Check and test exit 101，152s），已通知 owner_control_web 查日志修复。

## 2026-12-17 20:0x 控制面 1.0.0.46 上线（去查看对话）+ 新建 bot 自动弹授权页/二维码 + 删除初始指令 + 派发 agent role 内置

- d703261d 合并并上线：owner_control_web 交付 784337d（CI run 1273801393154 succeeded），合并 morpheus-control main = da2d980 并 push。SCM 1.0.0.46 build_ok -> TCE 升级工单 437493123 finished（canary / 人工确认 / 单机房 / 上线检测全过，2/2 pod Running）。线上 Browser 验收：无「查看对话」入口、无 conversationDrawer，新建 Agent 向导四步仍在。d703261d 置 done。
- 用户反馈「tce 页面创建飞书 bot 不方便」：本地 lark-cli 能直接 open 本机浏览器，TCE 远端服务不能，之前只给链接让手动粘到飞书；普通浏览器打开 launcher 会被企业安全策略 Conditional Access 拦住（实测 302 到 security.larkoffice.com/conditionalaccess/deny），飞书 App 扫码/打开是可行路径。已建任务 817e007a 派给 owner_control_web（wt2 分支 feat/console-bot-auto-open @ da2d980）：点击创建时同步占位窗口自动打开授权页（保留用户手势）、页面内内联 JS 渲染二维码（verification_uri_complete，无外部依赖）、保留链接/复制兜底、修正「企业安全策略拦截」误导文案、轮询不变。
- 用户反馈「启动初始指令还是没删除」：已建任务 04b84565 追加给 owner_control_web 同分支：删除 Step1 初始指令 textarea、Step4 确认行、提交字段 initialInstruction、i18n key（zh/en 对称 instructionLabel/instructionPlaceholder/confirmInstruction）；测试断言页面不再含 initialInstruction/初始指令。非目标：不改后端 spawn/send_input/input 端点。
- 用户问「agent role 内置做好了吗」：尚未派发（一直 todo）。已派给空闲的 owner_dev_3（source_workspace-dev-3，分支 feat/agent-role-durable @ sia/main 73129e4123）：role 作为 thread durable 事实（ThreadMetadataPatch，复用/扩展 agent_role 存 instructions 文本，无 name/description）；新增 update_role 工具替代 agent_role_load；compact/resume 从 durable role 重建（build_fresh_compact_initial_context / base_instructions_for_turn / current_agent_role_developer_instructions）；thread/start 指定 agentType 时快照写入；默认 role runtime 内嵌；移除 agent-role skill 教写文件；保持 provider/model sticky 语义；CI 唯一验证。
- 在途：be5c0b6f（owner_dev，fix/input-pending-first）、40f4452a（owner_dev_2，feat/config-live-provider-models）已跑 ~2.5h 仍在定位/实现；cf3cd7f6 已合并 sia/main 73129e4123 但尚未 Capsule 安装验收。
- 环境事实：lark-cli config init --new 输出 https://open.feishu.cn/page/cli?user_code=...，accounts registration 返回 open.feishu.cn/page/launcher?user_code=...；两者在内置 Browser 都被 Conditional Access 拦截（需可信设备/飞书 App）。

## 2026-12-17 20:2x 控制面 1.0.0.47 上线：bot 自动弹授权页 + 二维码、删初始指令；飞书用户「有进展告诉我」已回复

- 817e007a + 04b84565 合并：owner_control_web 交付 de39eab（自动弹授权页+内联纯 JS 二维码，无 CDN）与 9cd9858（删初始指令字段），CI run 1273863231746 @ 9cd9858 succeeded；--no-ff 合并 morpheus-control main = `babb8df` 并 push。
- SCM 1.0.0.47 build_ok → TCE 升级工单 `437501038` finished（canary / 人工确认 execute-step 1349221280 / 单机房 / 上线检测全过）。线上 Browser 验收：页面含 qrSvg/bot-auth/window.open；新建向导 Step1 仅名称/说明两个输入框，无初始指令；无查看对话。两项任务置 done。
- 飞书消息 om_x100b7d09296e0cb8b4b2495a0ca047a「有进展告诉我」：已加 OnIt reaction 并用 lark_reply_message 回复进展（控制台 1.0.0.46/47 已上线验收；agent role 内置已派 owner_dev_3；be5c0b6f / 40f4452a 在途；cf3cd7f6 已合并待 Capsule）。
- 在途：f84b9ddb（owner_dev_3，feat/agent-role-durable）、be5c0b6f（owner_dev）、40f4452a（owner_dev_2）。owner_control_web 已空闲。

## 2026-12-17 20:46 Runtime Capsule 安装：cf3cd7f6 排队输入落对话流生效

- 在 canonical source_workspace（main 73129e4123）构建 Capsule：release `sha256:9e6039b4…`，sourceCommit `73129e4123`，activation `capsule-1797511531151-fcdc3c73c60dbd7c`。Launcher select-candidate + request_runtime_restart 后重启完成：selected/directChild 均为 9e6039b4（pid 60939），payload 进程跑 9e6039b4，app-ui 正常渲染，3 个 owner（owner_dev / owner_dev_2 / owner_dev_3）重启后仍 running 且继续写会话。cf3cd7f6 置 done。
- 注：构建期间 3 个 owner 本地会话只读定位，未编译；重启只打断 PM 自己的等待轮询，无产品工作损失。

## 2026-12-17 20:56 agent role 设计补充：role 需要 description 且 list_agents 返回

- 飞书用户 om_x100b7d09f74c3ca0b3bd06260c6ffb3：「感觉 agent role 还是要一个 description 吧，然后 list agent 的时候，把这个 description 给返回回去」。已加 OnIt reaction 并回复同意，已更新任务 f84b9ddb 描述 + followup 给 owner_dev_3（正在做 feat/agent-role-durable）：role durable 事实 = { description（一句话目录说明）, instructions（开发者指令正文） }，无 name；update_role(description, instructions) 持久化；thread/list、thread/read 投影 role description；客户端 list_agents / read_agent 每条返回 description；thread/start 指定 agentType 时快照命名 role 的 description+instructions；默认 role 内嵌默认 description；回归矩阵加 description 在 update_role / thread/list / list_agents / compact / resume 后仍存在。

## 2026-12-17 21:2x 左侧 Agent 树设计确认 + 第 4 worktree 扩容 + 派发 TCE set_model 与客户端 tab 改造

- 用户确认（飞书 om_x100b7d0a4a70a4b4c21a5ef3fd658d9）：「都统一为一个虚拟的根节点，然后其他的就按树的结构展示。然后本地的新建 project 直接改为新建 thread」。去掉 project 一等概念；本地/云端两个 tab，各自虚拟根 + parent→child 树；cwd 文件夹名作 root 副标题。
- 用户同意扩容第 4 个 worktree（om_x100b7d0a46befca4c2a06bda7f27c64）：新建 `/Users/bytedance/.morpheus/source_workspace-dev-4`（分支 `feat/sidebar-local-cloud-tabs` @ sia/main 73129e4123），新建固定 owner `owner_dev_4`（thread 01a2842a-f868-7243-9ed1-8bef7dc949db）并派发任务 `1ffec6f9`（本地/云端 tab + 虚拟根 + 去 project 化 + 新建 thread）。
- 用户问「本地客户端和 TCE 服务都实现修改 agent 模型配置的 MCP tool 做了吗」→ 回复均未做。已建任务 `7a94d7a9` 派给空闲 owner_control_web（wt2 分支 `feat/mcp-set-model` @ babb8df）：控制面 MCP 新增 `set_model`（threadId 可选默认自身、归属校验；builtinModel 或 modelProvider 二选一；持久化 model_config/ciphertext 到实例行；同源热更新走 thread/runConfig/set，来源切换持久化后停实例 rebuildRequired）。客户端侧 `df84be8b`（list_models + thread/runConfig/set MCP tool）仍排队，等三个客户端 owner 任一交付后派。
- 在途 5 个 owner：owner_dev（be5c0b6f）、owner_dev_2（40f4452a）、owner_dev_3（f84b9ddb + description/list_agents 补充）、owner_control_web（7a94d7a9）、owner_dev_4（1ffec6f9）。
- Capsule 已安装：release 9e6039b4 / sourceCommit 73129e4123（含 cf3cd7f6），pid 60939，cf3cd7f6 置 done。
- 21:24–21:33 owner_dev_2 异常：旧线程 01a28382-0c4e 连续两次 turn 在收到输入后 ~135ms 直接 task_complete（无任何模型输出，21:08 与 21:24 各一次），checkout 无提交。已 close_agent 并重建 owner_dev_2（thread 01a28434-6568-77a2-8f92-f8e604109231），同 checkout/分支重新派发 40f4452a。其余 4 个 owner（owner_dev / owner_dev_3 / owner_control_web / owner_dev_4）运行正常。

## 2026-12-17 22:0x 控制面 1.0.0.48 上线：MCP set_model

- 7a94d7a9 合并：owner_control_web 交付 9c68904（CI run 1273850349826 succeeded，lib 477 / http_auth 18 / web_console 64 / mcp_stateless 3），PM review：set_model 二选一校验 + SSRF + 列宽、update_instance_model_config（Memory+Sql）、热更新 thread/runConfig/set（同源且 endpoint/key/window 不变）、来源切换或失败走 stop_instance + rebuildRequired。--no-ff 合并 morpheus-control main = 584c07e 并 push。
- SCM 1.0.0.48 build_ok → TCE 升级工单 437548107 finished（canary / 人工确认 1349435531 / 单机房 / 上线检测全过）。7a94d7a9 置 done（线上 MCP 实测待补，或由后续客户端 set_model 联调覆盖）。

## 2026-12-17 22:0x 1.0.0.48 set_model 线上 MCP 实测：发现多副本缺陷并派修（2f59e23e）

- 线上 MCP（`https://sia-workflow.byted.org/morpheus/mcp`，带 `X-Morpheus-Sandbox-Home-Key`）实测 1.0.0.48：
  - tools/list 含 `set_model`（参数 builtinModel / modelProvider / reasoningEffort / serviceTier / threadId 可选）。
  - 持久化路径：stopped 行（thread 01a28257…）set_model builtinModel → `{ok:true, rebuildRequired:true, modelConfig:{kind:builtin}}`，DB `model_config={"builtin_model":"DeepSeek-V4.1-Flash-1214"}`。
  - 校验：builtinModel + modelProvider 同时传 → `-32602 set_model needs exactly one of ...`。
  - 热更新路径：spawn 新实例（thread 01a28454-72c4-7ba0-a8c7-4af828eadf74，35.7s）后第二次 set_model → `{ok:true, rebuildRequired:false, runConfig:{model:"DeepSeek-V4.1-Flash-1214", modelProvider:"custom", reasoningEffort:"high"}}`。
  - **缺陷**：第一次 set_model 请求落到无本地 live handle 的 pod（2 副本）→ 返回 `rebuildRequired:true`，但 DB row 仍 `status=running`、沙箱未停，旧 config.toml 继续用旧模型；之后 send_input 走 reconnect 而非 rebuild，模型不会生效。已建任务 `2f59e23e-e53e-4a86-8b82-d1d86b0a3003` 派给空闲 owner_control_web（morpheus-control-wt2，分支 `fix/set-model-cross-replica` @ 584c07e）：无本地 handle 且 row running 时先 `reconnect`，Live 走同一 hot_swappable 判定，Gone→rebuildRequired，瞬态错→可重试 typed error，stopped 保持只持久化；回归矩阵 A–E 五条。
  - 清理：实测实例已 stop（thread 01a28454… closedLiveClient:true/released:true；01a28257… released:false 幂等）。
- 5 个 owner 当前活跃：owner_dev（be5c0b6f）、owner_dev_2（40f4452a）、owner_dev_3（f84b9ddb）、owner_dev_4（1ffec6f9）、owner_control_web（2f59e23e）。

## 2026-12-17 22:3x 控制面 1.0.0.49 上线：set_model 跨副本修复（2f59e23e done）

- 2f59e23e 合并：owner_control_web 交付 d77e3e5（src/mcp.rs +304 / src/testing.rs +15，CI run 1273867154690 succeeded 359s，lib 482 / http_auth 18 / web_console 64 / mcp_stateless 3）。review：无本地 handle 且 row running → reconnect，Live 走同一 hot_swappable 判定（热更新失败仍 stop_instance + rebuildRequired），Gone → rebuildRequired:true 不改 row，Err → 「model config was saved…retry set_model」可重试 error；stopped 只持久化；5 条跨副本回归用例 A–E。--no-ff 合并 morpheus-control main = `86f7153` 并 push。
- SCM 1.0.0.49 build_ok（1.0.0.50/51/52 为同一 commit 误触发的重复构建，未使用）→ TCE 升级工单 `437559391` finished（构建/安检/小流量/人工确认/单机房/上线检测全过）。集群 default repo 1.0.0.49，2 pod Running。
- 线上 MCP 复测（1.0.0.49）：spawn thread `01a2846c-d2df-70b0-809d-b7408a9b6fcb`（16.0s）→ set_model #1 即返回 `rebuildRequired:false` + `runConfig{model:DeepSeek-V4.1-Flash-1214, modelProvider:custom, reasoningEffort:medium}`（修复前首次调用必返回 rebuildRequired:true 且不停沙箱）→ set_model #2 reasoningEffort:high 也 `rebuildRequired:false` → stop `closedLiveClient:true/released:true/status:stopped`。
- 4 个客户端 owner（owner_dev / owner_dev_2 / owner_dev_3 / owner_dev_4）仍在途。

## 2026-12-17 23:2x be5c0b6f 修复合并（输入先 pending 回归）+ owner_dev_4 提交

- be5c0b6f 根因（owner_dev 日志+代码链）：非 b978972299 回归。Panels.tsx isRetryWaiting 只看 retryRow.phase waiting/cancelFailed，而 retryRow 从 retry/attempt 一直保持 waiting 到 turn/completed → 整个重试后 turn 期间 Cmd/Ctrl+Enter 被路由到 onQueueMessage（queueForNextTurn:true）→ idle_pending_input → 显示「待发送」。修复 c7c82f78c5：新增 isRetryWaitCountdownActive(state, now)（phase waiting/cancelFailed 且 nextAttemptAtMs>now）；useRetryWaitNow 仅倒计时运行时 1s 刷新；Cmd/Ctrl+Enter 恒走 onSendMessage；queue-send 按钮保留显式排队；不改 b978972299 admit 与后端/schema。CI run 1273982072834 succeeded 622s（三 job 全绿）；前一轮 1273964073474 因新测试缺 conversationCells 走 empty 分支已补并 amend。--no-ff 合并 sia/main = `5c13a85b98` 并 push sia。任务 be5c0b6f 置 done。
- owner_dev_4 提交 `5cd756f558`（feat/sidebar-local-cloud-tabs，23 文件，含新增 VirtualRootRow、sidebar-tab-list、buildLocalAgentSidebar、CloudAgentSidebar 树化、thread.ts 去 project 化、i18n localTab/cloudTab/newThread）。CI run 1273913827586 运行中（Frontend succeeded，两 Rust job running）。PM 初步 review：tab/虚拟根/树/新建 thread 契约符合；待 CI 全绿后合并。
- owner_dev_3（f84b9ddb）实现中（77 文件改动，agent-runtime/state-api/app-server-protocol/app-server tests）；owner_dev_2（40f4452a）仍在调研。

## 2026-12-17 23:2x–00:0x 客户端三项交付合并：输入 pending 修复 + 左侧 tab/去 project + MCP 模型工具

- be5c0b6f（输入先 pending 回归）合并：c7c82f78c5 → main 5c13a85b98（CI 1273982072834 succeeded 622s）。
- 1ffec6f9（左侧本地/云端 tab + 虚拟根 + 去 project 化 + 新建 thread）合并：5cd756f558 → main c2ea127a5f。与 be5c0b6f 在 Panels.tsx 有冲突（main 新增 useRetryWaitNow，分支删 ProjectSection/ChatSection），手动解冲突保留双方结果；main CI run 1274007247874 失败在 CI runner 从 GitHub 拉 tungstenite-rs 依赖（基础设施）。
- df84be8b（客户端 MCP list_models + set_model）合并：22efdae344 → main e0adef2556（CI 1273928914690 succeeded 388s）。
- **main 最终验证**：CI run 1273947776770 @ e0adef2556 succeeded 866s（Rust check and tests / Thread service lib tests / Frontend tests and build 三 job 全绿）。
- 任务：be5c0b6f、1ffec6f9、df84be8b 均置 done。owner_dev 空闲（可接新任务）。
- 在途：owner_dev_3（f84b9ddb，agent role 持久化；CI 三轮失败：SessionMeta 缺字段 → analytics Thread 缺 role_description → thread-service 测试 8 个编译错误，已逐轮把错误日志发给它修复）；owner_dev_2（40f4452a，配置页 provider 真实目录；已批准方案 A–E 并开始实现）。
- 待办：Capsule 构建 + 安装态验收（三项客户端改动：输入不先 pending、左侧 tab/虚拟根/新建 thread、list_models/set_model MCP tool）；f84b9ddb 合并后再次 Capsule。

## 2026-12-18 00:1x Capsule 安装生效 + 三项客户端改动安装态验收

- Capsule 构建：sourceCommit `e0adef2556`，release `sha256:efa9244493…`，activation `capsule-1797523635592-3314e7edbae26482`；previous `9e6039b4`。select-candidate + request_runtime_restart 后 selected/directChild 均为 efa9244493（pid 22671/22678）。
- 安装态验收：
  - app-ui snapshot：左侧「本地/云端」两个 tab、虚拟根节点、「新建 Thread」按钮、每个 root thread 的「删除 Thread X」入口；本地树（/self 12 后代、go 的标准库是libc吗、telebot）；云端 tab 可见。
  - 客户端 MCP：tools/list 含 `list_models` 与 `set_model`；`list_models` 返回 162 个模型（openai 9 / ark 138 / deepseek 2 / traex 13）；`set_model` 缺省 threadId 作用于当前 thread（返回 runConfig{DeepSeek-V4.1-Flash-1214, traex, medium}）；省略 modelProvider 自动解析成功；空 model 返回 invalid_arguments。
- 重启后 owner_dev_3（f003bb34cb）、owner_dev_2 会话继续运行。

## 2026-12-18 00:4x f84b9ddb 合并 + Capsule 9e75cd64 安装生效（agent role 持久化）

- f84b9ddb（agent role 持久化 + update_role + description）合并：owner_dev_3 交付 01a49a734c（7 commits，88 文件 +1159/-663），CI run 1273877152002 succeeded 526s（三 job 全绿）。PM 简单 review 通过（migration 0043、state/thread-store/thread-service/tool-service/app-server/客户端全链路、SKILL.md 改教 update_role、role 文件缺失仍可 resume）。--no-ff 合并 sia/main = 3429df52e5 并 push sia；main CI run 1273904249858 succeeded 411s。任务置 done。
- Capsule 构建：sourceCommit 3429df52e5，release sha256:9e75cd64…，activation capsule-1797525698349-c0a3a56aeb7305ec（previous efa9244493）。select-candidate + request_runtime_restart 后 selected/directChild 均为 9e75cd64（pid 28322）。
- 安装态验收：`update_role` 已出现在本线程工具列表、`agent_role_load` 已移除；`list_agents` 每条返回 `description` 字段（旧 thread fallback 为 role 名如 project-pm/feature-owner）；左侧本地/云端 tab 仍在。
- 重启后 owner_dev_2 的 turn 在 00:16 空总结结束（40 次工具调用、8 文件已改），已 followup 让其继续完成 40f4452a；owner_dev_3 已完成并空闲。

## 2026-12-18 01:0x–01:2x 重建 owner_dev_2 + 两个高价值任务并行派发 + 过期待办清理

- **owner_dev_2 线程再次空 turn（根因确认）**：旧线程 `01a28434-6568-77a2-8f92-f8e604109231` 在上下文 445K/500K（89%）时，00:16/00:43/00:48 三个 turn 均空 `task_complete`（无模型输出、无工具调用、无 error 事件）；traex 日志无对应请求。已 close_agent 关闭旧线程，保留 `source_workspace-dev-2` 8 文件未提交改动（+399/-118），重建 `owner_dev_2`（thread `01a284f2-1635-7bb3-a68d-f8ee5888cb7e`）继续收尾 40f4452a（方案 A–E、补测试、push、CI）。
- **并行派发**（01:20，三个 owner 同时在途）：
  - `eacbeb98` 沙箱工作文件持久化 → `owner_control_web`（morpheus-control-wt2，分支 `feat/sandbox-workspace-persistence` @ 86f7153，thread `01a28504-3a4f`）：按用户 01:09 口径「单目录树、不新增挂载点」，复用 `/opt/morpheus-volume`，HOME 指 `/opt/morpheus-volume/home`，spawn 默认 cwd 指 `/opt/morpheus-volume/workspaces`（显式 cwd 优先），run.sh/rebuild 一致，走 CI。
  - `b1b80f37` turn 重试看门狗 → `owner_dev`（source_workspace-dev，分支 `feat/turn-retry-watchdog` @ 3429df52e5，thread `01a28504-836a`）：无限重试 + 10 分钟退避无总时长上限；给 turn 重试等待加总时长上限（到期 typed 错误终止、不再静默悬挂），核对长退避 UI 可见性与排队输入入口，走 CI。
- **用户飞书问答**：①「什么进度了？」→ 已回复当前已上线项 + 40f4452a 在途 + 队列；②「沙箱工作文件持久化是啥？」→ 已解释已持久化（MORPHEUS_HOME/CODEX_HOME/lark/browser）与未持久化（agent cwd/HOME）；③「把工作文件和配置目录放到一整个目录挂载不行吗？」→ 已确认可行且最合理，不新增挂载点，复用现有 `/opt/morpheus-volume`，把 HOME 与 cwd 指进同一目录树（已记入任务进度）。
- **代码核实并关闭的过期待办**：`8f8c1e4a`（run.sh register_control_mcp 已写 mcp_servers.morpheus_control + env_http_headers，63c4de9）、`5816acee`（parent_thread_id 持久化 + instance_paths + last_activity 已落地）、`3ef1915d`（Redis 授权+PSM env 已配，默认 key 可接受）、`94cb920e`（TTL 续期已改 Redis 队列单 owner；user-token 缺口另立）。
- **新发现残留缺陷（已建任务 07444088）**：队列模式（MORPHEUS_REDIS_PSM 已配）下 main.rs 用 `with_timers(false)`，register_handle 在 `!timers_enabled` 时直接 return 于 start_user_token 之前 → 用户身份沙箱的 BYTECLOUD_CLI_API_JWT_TOKEN 永不被刷新，2h 后沙箱内 bytedcli/SCM 401（沙箱 TTL 4h）。7242392 有意移除 worker 里的 ensure_user_token_loop 并注明「separate follow-up needing single-owner design」。已建任务，等空闲派发。
- **39b351ef 现状**：model-proxy 无 SA 兜底 + 控制台模型来源/配额文案已有部分；仍缺 401 显式提示 + 重新登录入口，已补进度记录，待派。
- 三个 owner 当前都在途（40f4452a / eacbeb98 / b1b80f37）；剩余 todo 中多项为 PSM 性能/引擎类历史任务（非本项目主线）。

## 2026-12-18 02:1x–02:2x 线上验收 eacbeb98 部分通过 + 发现 rebuild 用户身份 P0（c4f9420b）

- **main CI 复核**：sia/sia-code-agent main run `1273966843138` @ `45205faa41` succeeded（Rust check and tests / Thread service lib tests / Frontend tests and build 三 job 全绿，233s）→ 40f4452a 合并态无回归，待 Capsule 安装态验收后置 done。
- **线上控制台 session 恢复**：重新走 OAuth 授权后 Browser tab 回到 `https://sia-workflow.byted.org/morpheus/`，`/api/me` = qushuo.625，`/api/instances` 可用。
- **线上 MCP 验证 eacbeb98（1.0.0.56 / image 1.0.0.48）**：
  - 用 row 58 的 home_key 走 MCP `spawn_instance`（继承 user 身份）→ thread `01a28532-47ff-7da0-96a3-a483a5d61843`，session `v1-cs5qpgd1-agrikmqvjby5rejvs6x5zylgqq`，14.0s；DB row 59 identity=user。
  - 沙箱内 `pwd; echo HOME=$HOME` → `/opt/morpheus-volume/workspaces`、`HOME=/opt/morpheus-volume/home`；写 `/opt/morpheus-volume/workspaces/persist-probe.txt` 与 `$HOME/home-probe.txt` 后，TOS 桶 62309288 前缀 `<home_key>/workspaces/persist-probe.txt`、`<home_key>/home/home-probe.txt` 均出现 → **cwd/HOME 持久化生效**。
  - **P0 缺陷（任务 c4f9420b）**：`stop_instance` 后 `send_input` 触发 rebuild，两次分别等 185.9s / 187.0s 后报 `sandbox launch failed: app-server /readyz did not report ready within 180s after process start`，row 保持 stopped。根因：`rebuild()` 固定 `launch(&home_key, None, ...)` → service-account session + env 只有 MORPHEUS_SCM_JWT；run.sh 用 service JWT 拉 SCM 403（12-16 已证）→ 5 次重试后 die → /readyz 永不 ready。同时 rebuild 把 row identity 写成 service，用户身份在重建后丢失。
  - 已建任务 c4f9420b 并派 owner_control_web（morpheus-control-wt2，分支 fix/rebuild-user-identity @ 0cabd3e，面板 doing）；要求 user 行 rebuild 用 owner 的 user token 建会话并保持 identity=user + user-token loop、service 行保持、取不到 token 显式错误、补回归测试。
  - 测试实例已通过控制台 API stop + delete 清理（row 59/60 deleted:true）。
- 当前在途：owner_control_web（c4f9420b）、owner_dev（b1b80f37 turn 重试看门狗）；owner_dev_2 空闲（40f4452a 已合并，待 Capsule 验收）。

## 2026-12-18 02:5x Capsule d92cafef 安装生效（含 40f4452a）

- Capsule 构建：sourceCommit `45205faa41`，release `sha256:d92cafef8171da5660f5c9e13a449ef21cc6f58757c7691e4ff1b7237bcb9fde`，activation `capsule-1797532465374-16b283738d644f58`；previous `9e75cd64`。select-candidate + request_runtime_restart 后 selected/directChild 均为 d92cafef（pid 55874/55882），control.json lastDiagnostic null，app-ui 正常渲染。
- 安装态验收（app-ui，Config → Provider）：Ark（用户）展示真实目录（gemini-4-neon-fast-261118、deepseek-v4-1-flash-1214-261214… 折叠「展开全部 138 个模型」）；TRAE CLI（用户）13 个模型（Seed-2.2-Turbo、Seed-Code-UltraFast… DeepSeek-V4.1-Flash-1214 / GPT-6.1-Sol 为 Override 行）；「没有未保存的更改」。40f4452a 置 done。
- 重启中断说明：重启时 PM 正在构建 Capsule（自身），无产品工作损失；owner_control_web（c4f9420b）与 owner_dev（b1b80f37）重启后继续。

## 2026-12-18 02:4x 安装态发现：客户端云端 tab 加载失败 → 本地 cloud-control.json 指向过期 pod IPv6

- 现象：Capsule d92cafef 安装态，左侧「云端」tab 显示「云端 Agent 列表加载失败」。
- 根因：`~/.morpheus/cloud-control.json` 的 `url` 仍是旧 pod IPv6 直连 `http://[2605:340:cd51:5400:e375:e5e2:7809:e362]:10078`（pod 重调度后不可达，TCP connect_ex=61）。控制面现已有稳定 TLB 域名。
- 处理：备份为 `cloud-control.json.bak-20261218`，把 `url` 改为 `https://sia-workflow.byted.org/morpheus`（apiKey 不变）。重进云端 tab 后列表正常加载（空态显示「—」，不再报错）；用 `createCloudAgentApi` 直连验证 `list_instances` 返回 `{ok:true, instances:[]}`。
- 备注：这是本地环境配置修复，不是产品代码改动。客户端云端 tab 对「endpoint 不可达」只显示通用「加载失败」，缺具体原因/重配入口，可作为后续 UX 改进项（与 39b351ef 同类）。
- 在途：c4f9420b 已提交 719b11c + 补测试 c9ff8c9（分支 fix/rebuild-user-identity），CI run 1273951273730 运行中；b1b80f37 owner_dev 仍在实现。

## 2026-12-18 02:45–03:00 c4f9420b 合并上线 + 线上 rebuild/持久化端到端验收通过

- **c4f9420b 合并**：owner_control_web 交付 719b11c + c9ff8c9（分支 fix/rebuild-user-identity @ 0cabd3e，CI run 1273951273730 succeeded 129s）。改动 4 文件 +323/-52：rebuild 新增 rebuild_user_token（identity=user 按 owner 现 mint；无 owner/无 manager/空 token/失败均 typed 错误且不建沙箱）、launch 传 rebuild_user、endpoint_for 用同一 user token 作 gateway JWT、update_instance_session 写回 identity（user 保持 user 并重启 user-token loop；service 保持 service）。--no-ff 合并 morpheus-control main = fae2032 并 push；main CI run 1274027977474 succeeded 184s。
- **SCM/TCE**：SCM `sia/cp/morpheus_control_svc` 1.0.0.59 build_ok（commit fae2032，23.317MB）→ TCE 升级工单 437641372 全步骤 finished（构建/安检/小流量/人工确认 step 1349656813 手动放行/单机房/上线检测 180s 全过）；cluster default repo 1.0.0.59 / image 1.0.0.49，2 pod Running（dp-a39ecf76ae-764b889648-lwl9g、-dbx9c）。
- **线上 rebuild 复验**：row 58（thread 01a2846c…，user）stop 后 send_input 触发 rebuild 13.9s 成功，session agrii3ez… → agrikxkgnz…，DB identity 仍 user，沙箱内 HOME=/opt/morpheus-volume/home（修复前 180s 超时）。
- **eacbeb98 最终验收**：新 spawn user 实例 row 61（thread 01a2855e…，25.2s）→ 写 /opt/morpheus-volume/workspaces/keep-me.txt 与 $HOME/keep-me-home.txt（TOS 桶 62309288 出现对应对象）→ stop（released:true）→ send_input 触发 rebuild 14.9s → 沙箱内 pwd=/opt/morpheus-volume/workspaces、HOME=/opt/morpheus-volume/home，cat 两文件分别输出 hello-persist / home-persist。测试实例已 stop+delete 清理（id>=58 已删）。c4f9420b、eacbeb98 置 done。
- 当前在途：owner_dev（b1b80f37 turn 重试看门狗，source_workspace-dev 分支 feat/turn-retry-watchdog @ 3429df52e5）；owner_dev_2 / owner_control_web 空闲。

## 2026-12-18 03:0x 派发 07444088（队列模式 user-token 刷新）并确认 owner_dev 方案

- **owner_dev（b1b80f37）回报**：根因三处——① turn-service turn.rs RetryBudget::new(stream_max_retries()) 无总时长上限（三条重试路径）；② transport-client retry.rs 在 request_max_retries=None/0 时 max_attempts=None，单次 stream_responses_started 内无限重试（30s 起、10min 封顶），所以只在 turn 循环加 sleep 上限不够，必须给整个 sampling 尝试加 wall-clock deadline；③ staged compact 的 staged_retry_budget 同样无限。UI 现状已核对无需改前端（RetryStatusCard 有倒计时；turn 终止后正常完成 turn/completed 起下一 turn 消费队列）。方案：thread-service 加单 turn 重试总时长常量（默认 15min），采样重试与 staged compact 共用 deadline，到期返回既有 typed 错误 ProtocolErr::RetryLimit（→ ResponseTooManyFailedAttempts → turn failed）；有限 retries 语义不变；不改 config/schema/前端。PM 已批准 15min 并强调退避与 transport 等待都要可取消、cancel 立即 TurnAborted，要求提交时 append_progress。
- **07444088 派发**：owner_control_web（morpheus-control-wt2，分支 fix/queued-user-token-refresh @ main fae2032，面板 doing）。要求用共享队列补齐 user-token 刷新调度（single-owner/幂等/跟随 rebuild/stop/reclaim 后停止），不重开 in-process timer，回归矩阵 A–G。
- **当前在途**：owner_dev（b1b80f37，刚确认方案开始实现）、owner_control_web（07444088）；owner_dev_2 空闲。

## 2026-12-18 03:0x TCE 1.0.0.59 上线后线上健康复核

- TLB/控制台：`/morpheus/` 302、`/morpheus/login` 302、`/morpheus/mcp` 无 key 401；已登录会话 `/morpheus/api/me` 200、`/api/instances` 200。
- ByteSD：`sd lookup --psm sia.cp.morpheus_control --vdc tjdt` → 2 endpoint（cluster=default/env=prod/kind=pod/mesh=1）。
- TCE：cluster default repo 1.0.0.59 / image 1.0.0.49，2 pod Running（dp-a39ecf76ae-764b889648-lwl9g、-dbx9c）。
- 本地 `~/.morpheus/cloud-control.json` 已指向 `https://sia-workflow.byted.org/morpheus`（备份 .bak-20261218），客户端云端 tab 加载正常。
- TAE 模板 `cs5qpgd1` 现状：`cloud_volume_per_session=0`、`faas_create_volume=false`、`replica_limit.*.cloud_volume_quota_gib=0`（与 12-16 记录的 40GiB/50 不同）——1e7ae72f 的事实基础已变，待重新评估是否仍需要改模板（后续确认后再决定关闭或改范围）。

## 2026-12-18 03:0x–04:3x 三连交付：队列 user-token 刷新 / bytedcli override / SSRF 主机白名单 全部上线并验收

- **07444088（队列模式 user-token 刷新）完成**：owner_control_web 交付 `0955ee1`（5 文件 +765/-13，CI run `1273920164866` succeeded）→ review 通过 → `--no-ff` 合并 main `df65efb` → main CI `1273931458050` succeeded → SCM 1.0.0.62 → TCE 工单 `437651495` finished。线上 spawn user 实例（thread `01a28580-e3af-7791-902d-42a46e6929e6`）约 5min 后 `/tmp/morpheus/user_jwt` 写入（0600，1567B，新 iat），证明队列调度/单 owner/周期 requeue 在真实 2 副本 + Redis 下生效。
- **786b9a7e（bytedcli override 位置参数）完成**：PM 真机发现 `bytedcli auth set-bytecloud-jwt-token --token ...` 报 `missing required argument 'jwt'`（bytedcli 0.217/0.219 只认位置参数），且被 `|| exit 0` 吞错，override 文件从不写入 → owner_control_web 交付 `db17946`（仅 src/sandbox.rs +201/-12，CI `1273967262722` succeeded）→ 合并 main `d2b4694` → main CI `1273983104002` succeeded → SCM 1.0.0.63 → TCE 工单 `437660185` finished。线上验收：spawn thread `01a285a0` 约 5min 后 `/tmp/morpheus/user_jwt` 与 `/root/.local/share/bytedcli/data/jwt_override.cloud.bytedance.net.json` 同时出现且 token 一致（sha256 `f65950c25bae`），`env -u BYTECLOUD_CLI_API_JWT_TOKEN bytedcli auth status` 显示 `Auth Source: JWT Override`；实例已 stop。
- **648563a4（SSRF 主机白名单 + 字面量 IP 重定向绕过）完成**：owner_control_web 交付 `45b7428`（5 文件 +670/-55，CI `1274006614274` succeeded）→ review 通过 → `--no-ff` 合并 main `07c7e8f` → main CI `1274030519554` succeeded（203s）→ SCM 1.0.0.65 build_ok → TCE 升级工单 `437664125` finished（cluster 221149752 default：repo 1.0.0.65 / image 1.0.0.52，2 pod Running `dp-a39ecf76ae-6bbf8cf688-l2zmp`/`-zpf2q`）→ env 工单 `437665766` finished（new_env_vars 39 项，含 `MORPHEUS_MODEL_PROVIDER_ALLOWED_HOSTS=api.openai.com,generativelanguage.googleapis.com,ark-cn-beijing.bytedance.net,ark.bytedance.net`）。
  - 线上 `POST /api/model-providers/models` 实测：白名单内 `api.openai.com`→504 upstream_timeout、`generativelanguage.googleapis.com`→502 unauthorized(401)、`ark-cn-beijing.bytedance.net`→502 unauthorized(401)、`ark.bytedance.net`→502 no_model_list；未列入白名单的 `cloud.bytedance.net` 与字面量 `http://10.37.63.25:8766/v1`→400 private_address；公网 `api.anthropic.com`→502 unauthorized(403)。
  - env 取值决定：精确主机（不用 `.bytedance.net` 宽后缀，避免把整个内网域名树纳入探测面）；`api.openai.com`/`generativelanguage.googleapis.com` 因公司 DNS 劫持到 10.72.212.244 才需显式列出。
- **e0429382 置 done**：本体（per-agent provider ca2e52d）已上线，B 项 `.no_proxy()`（a0390b2）在 main，A 项白名单已随 07c7e8f 上线。
- **1e7ae72f 置 done**：核对 runtime_release 工单 `mbdqzpxpxdxxpidx`（V7→V8）系统盘 `ebs_volume_mount_info` 由 40GiB 云盘变 `{}`，`cloud_volume_per_session=0`，此后多次 spawn 成功。
- **CI 触发发现**：morpheus-control 的 main push 后不自动触发 CI，需手动 `bytedcli --json codebase pipeline run -R sia/morpheus-control --branch main --pipeline ci.yaml`。
- **TCE 操作记录**：升级工单到人工确认需 `deployment execute-step --step-id <id> --action start --yes` 放行；`cluster update` 改 env 必须提交完整 `env_list`（39 项），未完成工单会阻塞后续 preflight（`ExistUnfinishedTicket`）。
- **owner_dev（b1b80f37 turn 重试看门狗）**：仍在实现，`source_workspace-dev` 8 个未提交文件（含新 `retry_watchdog.rs`、`compact_tests.rs`），未提交；当前无空闲控制面 owner 待派新任务。

## 2026-12-18 04:3x 派发 39b351ef（控制台模型凭据 401 提示与重新登录入口）

- PM 代码核实：`web/index.html` 的 `api()` 对任何 HTTP 401 都置 `state.sessionExpired=true` + 固定文案「登录已过期，请重新登录。」（line 999-1006），把 `/api/model-proxy/v1/models` 因用户 ByteCloud 凭据缺失/过期返回的 typed 401（code=invalid_api_key / gateway_unauthorized，message 含 sign in to the console again）抹掉；服务端 `CallerResolver::resolve_username`/`console_caller` 语义正确（无 SA 兜底）。
- 已派 `owner_control_web`（`morpheus-control-wt2`，从 origin/main 07c7e8f 切 `fix/console-model-credential-hints`），面板置 doing：区分控制台 session 401 与模型凭据 401、显示模型凭据提示 + 重新登录入口、zh/en 对称、清理残留 trae 设备码文案、回归矩阵 A–F，走 Bits CI。
- 主工作区核对：`source_workspace` 本地 `main` = `sia/main` = `45205faa41`（与 `origin/main` 的差异是 GitHub remote，不推）；`source_workspace-dev-2/-3/-4` 均在 `45205faa41` clean。
- 在途：`owner_dev`（b1b80f37 turn 重试看门狗，8 文件未提交）、`owner_control_web`（39b351ef）。

## 2026-12-18 04:4x–05:0x 39b351ef 合并上线 + b48d6575 只读调研 + owner_dev 提交待修 CI

- **39b351ef（控制台模型凭据 401 提示 + 重新登录入口）完成**：owner_control_web 交付 `c6fe0c9`（分支 fix/console-model-credential-hints @ 07c7e8f，2 文件 +109/-12，CI run `1274028740354` succeeded 224s）→ review 通过 → `--no-ff` 合并 main `4270c94` → 推送 origin/main → main CI run `1274029963778` succeeded 125s → SCM 1.0.0.66 build_ok（手动 `scm repo build --commit 4270c94d --type online`）→ TCE 升级工单 `437672233` finished（人工确认 step 1349681754 放行）→ cluster 1.0.0.66 / image 1.0.0.53，2 pod Running `dp-a39ecf76ae-b86b97465-rs5fd`/`-kfggg`。线上验证：`/morpheus/` 302；带 session cookie 的页面含 classifyUnauthorized/modelCredentialExpired/relogin（zh/en 对称）；`/api/model-proxy/v1/models` 200；`/api/instances` 200。
- **b48d6575 只读调研（owner_dev_2）**：客户端 AppServerClient 单实例 stdio、main.cjs 全局广播 notification/request，无 per-thread transport 路由；Rust `RemoteAppServerEndpoint::WebSocket` 可参考；控制面 `/api/instances` 不含 secret、MCP 无 read_thread；capability token 是部署级共享常量，建议改为控制面签短时单实例票据 + app-server `--ws-auth signed-bearer-token`（`--ws-shared-secret-file/--ws-issuer/--ws-audience`，main 已含，1.0.0.6 制品基于 d99648ba）；CloudAgentConsole 是旧只读形态应退化为创建/管理入口；切片 T1 连接票据与鉴权 → T2 客户端远端 transport → T3 侧栏合并与对话复用 → T4 控制面 Web 退化。
- **b1b80f37（turn 重试看门狗）**：owner_dev 提交 `16a5ee89bb`（分支 feat/turn-retry-watchdog，8 文件 +803/-23，含新 retry_watchdog.rs 361 行：15min 单次采样尝试 deadline、流打开暂停计时、成功清零、取消即 TurnAborted），已 push sia；但 Bits CI run `1274036622338` @ 16a5ee89bb 失败（job「Rust check and tests」rust-check-step_10 exit 101，orca 3758282917），已通知 owner_dev 查日志修复重跑。
- **当前队列**：b1b80f37（owner_dev 返工中）；b48d6575 待 PM 定票据方案后拆 T1–T4 派发（owner_control_web 空闲、owner_dev_2/3 空闲）。

## 2026-12-18 05:1x–05:3x b1b80f37 合并 + Capsule f0371993 安装生效 + b48d6575 拆分 T1/T2 派发

- **b1b80f37（turn 重试看门狗）完成**：owner_dev 交付 `16a5ee89bb` + `98461c0cda`（分支 feat/turn-retry-watchdog，CI run `1273940088066` @ 98461c0cda succeeded 364s，Thread service lib tests 1068 passed）→ review 通过 → `--no-ff` 合并 sia/main `63d575ed70` 并 push → main CI `1273931667202` succeeded 351s → canonical 构建 Capsule `sha256:f0371993…`（activation `capsule-1797542498836-501031bff8875a6f`，schema v2，288 entries，sourceCommit 63d575ed70，codesign --deep --strict 通过）→ select-candidate（control revision 550096）+ request_runtime_restart → selected/externalCurrent/directChild 均为 f0371993（pid 88288），lastDiagnostic null；payload 与 app-server 均运行自 f0371993，二进制含 retry_watchdog 符号，app-server 条目 sha256 与 manifest 一致。**流程坑**：本次 package-mac:capsule 写出的 incoming 目录在首次 select-candidate（目标字段写错 `macos/aarch64`）后消失，后用 `dist-seed-capsule` 手工 cp 回 incoming 再 select 成功；原因待查（疑似 launcher 失败路径或 GC），后续构建需注意保留 dist-seed-capsule。
- **b48d6575 拆分并派发**：T1 `15f8b1c9`（owner_control_web，morpheus-control-wt2 分支 feat/sandbox-connect-ticket @ 4270c94）：每实例 ws_secret=HMAC(capability_token,"morpheus-ws-v1:"+home_key)、run.sh/Dockerfile 切 signed-bearer-token、InstanceClient 签 5min HS256 ticket、POST /morpheus/api/instances/{thread_id}/connect、GET /morpheus/api/auth/client/start + callback 302 回 127.0.0.1。T2 `47ddf433`（owner_dev_2，source_workspace-dev-2 分支 feat/client-remote-transport @ 63d575ed70）：cloudAuth 登录、RemoteAppServerClient（内置 WebSocket + Authorization Bearer ticket）、main.cjs 按 threadId 路由、通知按 thread 归属。T3（侧栏合并+对话复用）/T4（控制面 Web 退化）待 T1/T2 后派。
- **39b351ef 已完成上线**（见上节）；当前在途 T1/T2，owner_dev 空闲。

## 2026-12-18 05:4x–06:1x T1 上线验收 + T2 Capsule 00f8a1ef 安装生效 + T3 设计派发

- **main CI 核对**：morpheus-control main `1274033373954` @ `857d09d` succeeded（383s）；sia-code-agent main 首跑 `1274051845634` @ `bcfa27c8fe` 失败于既有计时敏感测试 `electron/modelCacheWatch.test.cjs:157`（`defers writes inside the echo window`，与本改动无关），重跑 `1274054381314` succeeded（353s，三 job 全绿）。
- **T1（15f8b1c9）上线并线上验收通过**：SCM `sia/cp/morpheus_control_svc` `1.0.0.67` build_ok（commit 857d09d）→ TCE 升级工单 `437687376` 全步骤 finished（人工确认 step `1349689699` 手动 start 放行）→ cluster default repo 1.0.0.67，2 pod Running（`dp-a39ecf76ea-79dcfd898f-494fs` / `-6k76z`）。
  - 线上 `/connect` 实测（带自签 `morpheus_session` cookie）：200 `{ok,threadId,wsUrl,ticket,expiresAt,identity:"user"}`，ticket 为三段 HS256 JWT（aud=morpheus-sandbox、iss=morpheus-control、TTL 300s），wsUrl 含 `?jwt_token=<用户 ByteCloud JWT>`。
  - 用 ticket 作 `Authorization: Bearer` 直连沙箱 `wss://port-8080-...cn-east.ai-sandbox.byted.org/`：握手成功 → `initialize` 返回 codexHome `/opt/morpheus-volume/morpheus-home` → `thread/read` 成功。MCP `send_input`（`{type:"text",text}`）后，用 ticket WS `thread/read` 读到 turn completed + agentMessage `T1CONNECT-OK`。
  - 边界：非 owner connect 404 not_found、无 cookie 401、stopped 409 `instance_not_running`、无 auth 头或 capability-token 握手失败（旧共享 token 已不被接受）。回归：MCP spawn/send_input/stop/delete 正常；测试实例（01a28609-*、01a2860a-*）已 stop+delete 清理。
  - 坑：MCP `spawn_instance` 当前无 name 参数（仅 cwd/parentThreadId）；`send_input` 的 `input` 必须是 `{type:"text",text}`，传裸字符串会 400 invalid type。
- **T2（47ddf433）Capsule 交付并安装态验收**：canonical 构建 release `sha256:00f8a1ef547d9b09b36e6d473c697b12fd36841b514b67097bfef410fa765d95`（activation `capsule-1797544975243-4ed64aafc93ea287`，sourceCommit `bcfa27c8fe`，288 entries）→ `select-candidate`（revision 550099）+ `request_runtime_restart` → 重启后 selected/externalCurrent/directChild 均为 00f8a1ef（pid 1227），lastDiagnostic null；payload `app.asar` 含 cloudAuth.cjs/remoteAppServerClient.cjs/remoteThreadRegistry.cjs/threadTransport.cjs/remoteRouting.cjs 与 cloudLogin/connectCloudThread 通道；app-ui 正常渲染、MCP 与本地会话正常。15f8b1c9、47ddf433 均置 done。
- **T3（28aff39e）已建任务并派 ui_design 出设计稿**：b48d6575 的云端 thread 复用统一对话 UI。交互 contract：保留「本地/云端」两 tab 结构；选中云端行开同形态 conversation tab；未登录引导 cloudLogin、已登录显示用户名+退出；连接中/已连接/断开/未登录四态，断线不自动重连可重试；running 且已连接可发送/停止；stopped/failed 只读禁 composer；云端隐藏本地 cwd/文件/终端只留实例信息；保留创建向导；CloudAgentConsole 去自写只读 DetailView。大 UI 改动需用户明确确认设计稿后才派开发。
- **环境**：`~/.morpheus/cloud-login.json` 尚不存在（客户端尚未完成 OAuth 登录），T3 联调前需走一次 cloudLogin。

## 2026-12-18 06:1x 目标全链路复核（生产环境）

- TCE：cluster default(221149752) running，psm sia.cp.morpheus_control env prod，China-North/Kaiser/tjdt，repo 1.0.0.67，2 pod Running（dp-a39ecf76ae-79dcfd898f-494fs / -6k76z）。
- ByteSD：`bytedcli --json sd lookup --psm sia.cp.morpheus_control --vdc tjdt` → total 2 endpoints（tags cluster=default / env=prod / kind=pod / mesh=1）。
- TLB 控制台：`https://sia-workflow.byted.org/morpheus/` → 302 login → 302 ByteCloud SSO；`/healthz` `/mcp` `/api/*` 无凭据 401；内置 Browser tab 已登录 qushuo.625，云端 Agent 列表加载正常（13 条）。
- 线上 E2E 复跑：MCP `spawn_instance` → thread `01a28610-17ed-79e1-9d31-982661a4405f`，endpoint `port-8080-v1-cs5qpgd1-agrimd6jivyklhsdtaj5chkdua.cn-east.ai-sandbox.byted.org`（cn-east，user 身份）；`send_input` 发送 `Reply with exactly this token...: E2E-0611-OK` → 用 `/connect` 票据直连沙箱 WS `thread/read` 读到 turn completed + agentMessage `E2E-0611-OK`；`stop_instance` → released:true/stopped；DELETE → deleted:true。
- 结论：原目标（控制面运行+ByteSD+TLB 控制台+登录+生产环境 spawn→send_input→回显→stop，东区 cn-east）全部以当前证据复核通过。

## 2026-12-18 11:2x 飞书问进度 + 重建 ui_design

- 飞书 om_x100b7d7e21228ce0b31d65fdf708c54「什么进度了？」：已加 OnIt reaction 并汇总当前状态。
- 发现 ui_design 线程 01a273f6 连续 4 个 turn 空返回（task_complete 无 assistant 输出，最后有效输出停在 12-14），导致 T3 设计稿未产出；已 close_agent 并按固定映射重建 ui_design = thread 01a2872e-64d1-7660-86f0-0eab01dd70f3，重新派发 T3（28aff39e）设计 brief，新线程已开始执行。
- 当前进度：原目标已达成（TCE 1.0.0.67 运行中 / ByteSD 2 endpoint / TLB 控制台已登录 / 生产 E2E 通过）；b48d6575 T1 已上线验收、T2 Capsule 00f8a1ef 已安装生效、T3 设计进行中（大 UI 改动需用户确认设计后再派开发）。

## 2026-12-18 14:1x 补齐派发：bot 创建权限 / retry 行顺序 / request_user_input 迁客户端 / 彻底删 plugin；T3 设计稿待确认

- 用户 14:0x 连续追问「啥进度了」「为啥不派发任务」「干了半天一个任务没派发」——根因：plugin 任务挂着旧 A/B 决策门未解除，bot 权限/request_user_input 等结论停在调查未派发；已向用户道歉并立即落地。
- 新任务并派发（均置 doing）：
  - 552afc5e 飞书 bot 创建时一次性提交所需权限 → owner_control_web（morpheus-control，branch fix/bot-create-scopes）。先查 Feishu app/registration begin 是否支持 scope/scopes，或 grant 后自动申请 scope API；至少 im:message:readonly、im:chat:read 及收消息实际所需 scope；保留 bind 后探测兜底。
  - 85f4caaa 连接重试条未按时间顺序插入（/self 01a1f87f 13:55 annotation）→ owner_dev（source_workspace-dev，branch fix/retry-row-chronological @ bcfa27c8fe）。PM 已定位 App.tsx currentConversationAnchor + retryRowState.ts placeRetryRowAfterAnchor 的末尾回退/activityFold 行为；要求按时间顺序锚定、不靠 timing hack。
  - 647612fd 删除服务端 request_user_input 与死工具 list_subscriptions，request_user_input 改为客户端 morpheus_browser MCP tool → owner_dev_3（source_workspace-dev-3，branch feat/request-user-input-client-mcp @ bcfa27c8fe）。含 skill_dependencies/skills.rs 内部依赖处理、客户端 renderer 问答 UI、取消/并发。
  - 90ca8c43 彻底删除 plugin 功能（用户已明确选全删，已 resolve 旧决策门、更新标题/描述为全删范围）→ owner_dev_2（source_workspace-dev-2，branch feat/remove-plugin @ bcfa27c8fe）。保留原生 skills/hooks/MCP/durable agent role；移除 plugin-service/plugin-service-api、app-server plugin RPC/marketplace/remote/share、request_plugin_install、Features、schema/tests/docs；分 Stage A/B；config 旧 [marketplaces]/[plugins] 需容忍。
- T3（28aff39e）：ui_design 完成三次修订并提交 8575fa6e13（原地修订 review.html + 24 资产，静态自检通过）；PM 已在内置 Browser 打开修订稿并 request_decision 请用户确认，确认前不派实现。
- dev checkout 基线：dev / dev-2 / dev-3 均已在 bcfa27c8fe（dev-2/-3 原分支已 detach 到 sia/main）。

## 2026-12-18 15:1x 用户反馈：左侧对话与 agent tree 分开 + 取消对话只读 profile 限制（不另改设计）

- 用户原话：「还有现在左侧agent tree 为啥对话也混在 一起了, 还是和之前一样对话和agent tree分割开, 然后对话的profile不要做限制了」「不需要改设计啊」「就用之前的就行了」。
- PM 定位：12-17 的 5cd756f558 把 ProjectSection 树与独立 ChatSection 合并成 buildLocalAgentSidebar，chat 根与项目根同列；electron/threadConfig.cjs 对 chat 传 permissions: ":read-only"（26f8cda3ad 引入）。
- 处理：新建任务 b480537d 派 owner_dev_4（source_workspace-dev-4，branch fix/sidebar-chat-split-and-profile @ bcfa27c8fe），把「对话」从 agent tree 拆出为独立对话区（沿用旧 ChatSection 列表样式但不回退整体旧版，保留本地/云端 tab + 虚拟根 + 去 project 概念 + 新建 Thread + 现有 agent tree），并取消 chat 的 read-only 权限 profile，改为与本地项目 thread 相同的 approvalPolicy never + sandbox danger-full-access。已开工。
- ui_design：曾追加修订请求，用户说不需要改设计后已撤销；ui_design 确认未改动，T3 review.html 停在 d78f9c5473（md5 6408a9416ae1494aa74f6e881fdb040a）。
- 当前 5 个 doing：b480537d（owner_dev_4）、85f4caaa（owner_dev）、647612fd（owner_dev_3）、552afc5e（owner_control_web）、90ca8c43（owner_dev_2）；T3 28aff39e 设计稿待用户确认。

## 2026-12-18 17:2x 飞书 bot 搜索/按 id 查/引用消息 + 合并 plugin 删除与 request_user_input 迁客户端

- 用户追问 bot 权限：保持只收 @（不加 im:message.group_msg），但要支持搜索群消息、按消息 id 查消息，且 @bot 时引用了一条消息要能看到被引用内容。PM 实测本地 bot profile `morpheus-bot-1796801072651-62178-1`（cli_ab93be69d8789d17）：`im:message.group_at_msg:readonly` + `im:message.p2p_msg:readonly` + 事件 `im.message.receive_v1` 收 @ 消息；`search:message` + `im:message.reactions:read` 搜索成功（旧 bot cli_ab9272d3 缺 search:message 报 app_scope_not_applied）；`im:message:readonly` 下 `+messages-mget` 成功且带 sender 名称（不需要 contact scope）。引用消息：事件只带 `parent_id`/`root_id`，必须用 `+messages-mget` 查内容。
- 新任务 1870b288 拆分派发：owner_control_web（morpheus-control-wt3 分支 fix/bot-search-quoted @ main 1b3f7c0）：REQUIRED_BOT_SCOPES 加 search:message + im:message.reactions:read（共 7 个），MCP 新增 lark_search_messages / lark_get_messages，LarkEventDelivery 用 `+messages-mget` 解析 parent_id 写入 envelope.quoted，QR 编码器扩展并真实解码校验；owner_dev_2（source_workspace-dev-2 分支 feat/lark-search-quoted @ 7ba9fec769）：mcp-servers/lark 补 search 过滤、新增 lark_get_messages、入站 reply_to/root_id 异步查被引用消息注入 quoted、新建 bot verification URL 追加 addons（7 scope + 事件）；owner_dev_3（source_workspace-dev-3 分支 feat/lark-quoted-ui @ 78c0aaacbf）：客户端解析/渲染 mcp-input 的 quoted 引用块。
- 合并 90ca8c43（plugin 彻底删除，owner_dev_2 交付 1dca16cb95，CI run 1274326060802 三 job 全绿）：--no-ff 合入 sia/main 7ba9fec769 并 push。
- 合并 647612fd（request_user_input 迁客户端 MCP + 删 list_subscriptions，owner_dev_3 交付 cfaf1dda88，CI run 1274385516802 三 job 全绿）：与 plugin 删除有 4 处冲突，PM 解冲突（features REMOVED_FEATURE_KEYS 保留两边；tool-service planning 去掉两个已删模块；tool_display 工具数 18 / needs_display 6），--no-ff 合入 sia/main 78c0aaacbf 并 push；main CI run 1274310515458 运行中。
- morpheus-control main CI run 1274325147906 @ 1b3f7c0 succeeded；SCM 构建 1.0.0.69（commit 1b3f7c0）building，待 build_ok 后 TCE 升级（含 552afc5e 的 5 scope addons），但 1870b288 会再改 scopes，可合并后一起出包，避免升级两次。
- 待办：main CI 1274310515458 绿后构建 Capsule 交付 b480537d/90ca8c43/647612fd（大改动：左侧对话区拆分、plugin 删除、request_user_input 客户端化）；85f4caaa（owner_dev retry 行）、ff2baf46（owner_dev_4 image provider）在途；T3 28aff39e 设计稿 a7f2dd500c 仍待用户确认。

## 2026-12-18 19:3x–19:5x 合并 image provider + 客户端设置派发 + bot 7 scope 出包 + 隐藏流恢复行

- 合并 ff2baf46（图片生成独立 image provider）：owner_dev_4 b76f3c93ba（30 文件 +613/-33，CI run 1274468243714 三 job succeeded）review 通过 → merge --no-ff 到 sia/main = 8dd432e610 并 push；main CI run 1274487303426 @ 8dd432e610 succeeded。行为：config.toml/profile 可用 image_provider 指向 model_providers 条目；未配置时保持旧行为；image_gen 可用性 = 显式 image provider || 旧 standalone_image_generation；图片请求走独立 provider 的 base_url/auth（responses/chat/azure 通用），turn.rs 在 image_provider_id 变化时重建 client。
- 用户要求「客户端设置加上 image provider啊」：新任务 34635d95 派 owner_dev_4（source_workspace-dev-4，branch feat/client-image-provider-setting @ 8dd432e610）：backend FORM_FIELDS + FIELDS 加 image_provider（thread scope 禁止编辑）、ConfigWorkspace 默认区加 Image provider 下拉（复用 provider choices，未设置/继承、thread disabled）、丢弃/引用校验与 i18n/测试。进行中。
- 用户要求「不要显示这个（响应中断，正在自动继续。）」：owner_dev_3 交付 611e57dc8a（3 文件 +18/-42，CI run 1274410837762 succeeded）→ merge --no-ff 到 sia/main = 054e41d0ba；客户端对 modelStreamRecovery 返回空 entry，保留后端自动续跑与协议类型，删掉无用 i18n。main CI run 1274410403586 运行中。任务 ae22223b 记 done。
- 合并 1870b288 控制面：owner_control_web fix/bot-search-quoted 3d4674d（CI 1274355051266 succeeded）→ merge --no-ff 到 morpheus-control main = 9a65063（8 文件 +1170/-14：REQUIRED_BOT_SCOPES 7 个含 search:message + im:message.reactions:read、lark_search_messages/lark_get_messages、入站 quoted、QR v13-15）→ main CI 1274487470338 succeeded → SCM sia/cp/morpheus_control_svc 1.0.0.72 build_ok（commit 9a65063，23.425MB）→ TCE 升级工单 437980434（default 221149752，人工确认 step 1350935787 已手动放行），canary 与人工确认 finished，单机房/上线检测 running。上线后 552afc5e + 1870b288 一并交付。
- 818ae0eb（角色去文件化 + 删 agent_type）：后端 owner_dev 在 feat/init-context-agent-role 修测试编译后连续提交 4d0b002019 / 4087292aab，CI run 1274416959490 @ 4087292aab 运行中；客户端 owner_dev_3 cb8ecad41d 已 CI 绿（1274416178946），等后端绿后一起合并。
- 说明：`/self` 重启 recovery 缺失原因已定位（restart_recovery 对 final/completed 且无 active goal 的线程判 goal_inactive；/self 18:45/18:51 两次重启持久化为 final/completed），是否修等待用户决定。Ark Connector provider（arkcli-agent-plan）配置与 traex 同款无限重试已生效。
- 20:1x Capsule d36576c6 安装生效：canonical HEAD 054e41d0ba 构建 release sha256:d36576c61da533e359f8c74f30154e737a430796145340450c6a735944a86458（activation capsule-1797596295361-0186ced01e3e7be2，288 entries，sourceCommit 054e41d0ba）。同前坑：package-mac:capsule 的 incoming 目录被第一次错误 select 清掉，重新 cp dist-seed-capsule 到 incoming + chmod 755 后 select-candidate 成功；request_runtime_restart 后 selected/externalCurrent/directChild 均 d36576c6（pid 92375/92390），lastDiagnostic null。含 8dd432e610（image provider 独立后端）+ 客户端 1870b288/054e41d0ba（隐藏流恢复行）+ 下午合并的 chat 拆分/plugin 删除/request_user_input 客户端化/retry 行。
- 20:2x 合并 818ae0eb（角色去文件化 + 删 agent_type）：owner_dev 45e3900dc2（后端 112 文件 + 客户端 owner_dev_3 cb8ecad41d 22 文件，CI run 1274427666946 三 job 绿：Rust check、Thread service lib 1053 passed、Frontend）→ merge --no-ff 到 sia/main = d5bdb19c7d；与 8dd432e610/054e41d0ba 无冲突（tool_config 的 image_generation_available 与 agent_type 字段互不重叠）。已 push sia/main，main CI run 1274524435970 运行中。
- 20:2x 合并 34635d95 客户端 image provider 设置：owner_dev_4 3fd536bde9（13 文件 +302/-14，CI run 1274419527938 三 job 成功）→ merge --no-ff 到 sia/main = 19811918ee 并 push；main CI run 1274420305922 运行中。
- 注意：main 最新 19811918ee（含 818ae0eb + 34635d95）尚未构建 Runtime Capsule；待 main CI 绿后构建交付。当前安装态是 d36576c6（054e41d0ba）。

## 2026-12-18 21:0x Capsule 0c8b1ffa 交付（含角色去文件化 + 客户端 Image provider 设置）

- main CI run 1274490361090 @ 19811918ee succeeded（682s，三 job 绿）；之前 run 1274420305922 失败仅既有计时敏感测试 modelCacheWatch.test.cjs:157 偶发，重跑通过。
- 21:0x 在 canonical 19811918ee 完成 Capsule 构建（CARGO_BUILD_JOBS=2 nice -n 15，cargo Finished release 13m41s，总约 15m）：release sha256:0c8b1ffaa0e096dd917c6fe1082072711ca31b3402fda21e4683a1ca24089467，activation capsule-1797598466431-8e0ab94a13a1c83d，sourceCommit 19811918ee94bb5fbeae7514852ce9ad4e65dbcb。
- select-candidate（os=darwin/arch=arm64，一次成功，incoming 未被删）→ request_runtime_restart → 安装态验证：control.json revision 550115，selected/externalCurrent/directChild 均 0c8b1ffa，directChild pid 1735（payload + app-server 均来自该 artifact），lastDiagnostic null；app-ui tab 加载新 artifact app.asar；list_agents 11 个线程全部恢复（/self 与 /self/ui_design running，其余 completed）。
- 安装态 UI 验证：打开设置 → Config 页字段含 #config-field-image_provider（位于 model_provider 后）；右侧 Init 上下文 8 个部分（权限/Skill/Agent 角色/Instructions/环境/Runtime 活动/MCP Servers/Tool），section 列表无 Agent types（旧 compaction 快照工具描述里仍有历史 agent_type 文本，属旧捕获内容）。
- 任务面板收尾：818ae0eb、ff2baf46、b480537d、85f4caaa、647612fd、90ca8c43 追加安装态证据并置 done。
- 仍待用户决定：/self 重启 recovery 是否修（goal_inactive 判定）；T3 28aff39e 设计稿 a7f2dd500c 是否确认。
