# 云端接入架构整理与「可替换云端实现」设计（T69-32）

状态：设计稿（只读盘点 + 设计，未改产品代码）
基线：`sia/main` @ `fa01d0ddc1`（客户端 `apps/root-worker-prototype`，控制面 `morpheus-control` main `88bac82`）
动机（用户 22:40）：「一个中心服务，然后每台 server 运行在不同的地方……本质上应该是所有东西都走云端，只是说我们每台机器可能只运行很少几个云端的 server。客户端现在云端接入这块架构整理下，云端的实现要能很方便地替换」。

---

## 1. 现状盘点：云端接入面

### 1.1 桌面端 Electron main（`apps/root-worker-prototype/electron`）

| 文件 | 角色 | 关键内容 |
| --- | --- | --- |
| `cloudControlHttp.cjs` | HTTP 基元 | `validateControlUrl`（http/https、无 userinfo/query/fragment）、`controlWebBase`（剥掉 `/mcp` 后缀，同一 URL 复用 web 路由）、`resolveControlWebBase`、`requestControlJson`（带 `Cookie: morpheus_session=…`，20s 整体超时含 body、401→`login_required`、错误消息脱敏 `redactUrls`） |
| `cloudAgentControl.cjs` | 实例目录 API | `resolveControlConfig`：`MORPHEUS_CONTROL_URL` → `$MORPHEUS_HOME/cloud-control.json` → 默认 `https://sia-workflow.byted.org/morpheus`；`createCloudAgentApi`：`listInstances` GET `/api/instances`、`listBuiltinModels` GET `/api/model-proxy/v1/models`、`spawnInstance` POST `/api/instances`、`getInstance` GET `/api/instances/{id}`、`startBotSetup`/`pollBotSetup` `/api/bots/new[/{id}]`、`deleteInstance` DELETE `/api/instances/{id}`、`resumeInstance` POST `/api/instances/{id}/resume` |
| `cloudAuth.cjs` | 登录 + 连接票据 | `createCloudAuth`：打开 `<base>/api/auth/client/start?port&nonce`，本机 loopback `/callback` 收 `session`+`username`，存 `$MORPHEUS_HOME/cloud-login.json`（0600），解析 `v1.<payload>.<mac>` 过期时间；`requestConnectTicket` POST `/api/instances/{id}/connect` → `{threadId, wsUrl, ticket, expiresAt, identity}` |
| `remoteThreadRegistry.cjs` | 每 thread 远程连接表 | `threadId → {client, identity, expiresAt}`；`connect` 单飞去重；server-initiated request id 包成 `remote:<threadId>:<id>` 并在 `serverRequest/resolved` 上还原；`status()` 给渲染层 |
| `remoteAppServerClient.cjs` | 远程 app-server WS JSON-RPC 客户端 | 连接 `wsUrl`，初始化握手，通知/请求分发 |
| `threadTransport.cjs` | 按 thread 路由 RPC | `request(threadId, method, params)`：registry 有 → remote，否则 local stdio；`isRemoteThread`（当前连着）、`isKnownRemoteThread`/`rememberRemoteThread`（见过即云）、`respondToServerRequest`/`rejectServerRequest` |
| `terminalTransport.cjs` | 终端按 thread 路由 | 云 thread 走 remote（断线时报错不回退本地），本地走 stdio；通知按 `threadId` 归属 |
| `remoteRouting.cjs` | 远程事件信封 | 通知/请求补 `threadId` + `remote: true` |
| `main.cjs`（~431-520、2006-2075、2964-3012） | 装配 + IPC | `createCloudAuth` → `createRemoteThreadRegistry({connectTicket})` → `createThreadTransportRouter` → `createTerminalTransportRouter`；IPC：`codex:cloudAgent:{instances,builtinModels,spawn,get,botSetupStart,botSetupPoll,delete,resume}`、`codex:cloudLogin/Logout/Status`、`codex:connectCloudThread/disconnectCloudThread`；`codex:cloudAgent:instances` 返回后把每行 `thread_id`/`spawnId` 记入 `rememberRemoteThread` |
| `preload.cjs` | 渲染层桥 | 暴露 `window.codexDesktop` 上 `codex:cloudAgent:*`、`cloudLogin/Logout/Status`、`connectCloudThread/disconnectCloudThread`、`codex:projectTasks:snapshot/create` + `subscribeProjectTasksChanged` |
| `projectTaskStore.cjs` / `projectTaskTool.cjs` | 客户端自有任务板 | SQLite `userData/project-tasks.sqlite`；IPC `codex:projectTasks:snapshot({cwd})` / `create({cwd,title,description,idempotencyKey,threadId,agentPath})`；MCP 工具 `manage_project_tasks` 由 `browserMcpTools.cjs` 注册，写入同一 store |
| `scheduleStore.cjs` / `scheduleTool.cjs` / `scheduleSpec.cjs` | 客户端自有 schedule | SQLite `userData/schedules.sqlite`；MCP 工具 `schedule_subscribe/list/unsubscribe` 由 `browserMcpTools.cjs` 注册；到期经 `mcp-input` 投递 |

### 1.2 渲染层（`src/`，桌面与 web 共用）

| 文件 | 角色 |
| --- | --- |
| `lib/cloudAgent.ts` | 类型契约 `CloudAgentApi`（listInstances/listBuiltinModels/spawnInstance/getInstance/startBotSetup/pollBotSetup/deleteInstance/resumeInstance）+ 行归一化 `normalizeRow`（`thread_id`/`spawn_id`/`path`/`parent_path`/`status`/`error`） |
| `lib/cloudAgentBridge.ts` | 桌面适配：`window.codexDesktop` IPC → `CloudAgentApi`（只归一化，不造数据） |
| `lib/useCloudAgentSnapshot.ts` / `cloudAgentSnapshotPoll.ts` | 侧栏列表轮询（窗口 focus、可见性、静默刷新） |
| `lib/cloudAgentSpawnPoll.ts` / `cloudAgentResume.ts` / `cloudThreadOpen.ts` | pending 行轮询、resume 流程、点开 cloud 行的决策表 |
| `lib/cloudThreadConnection.ts` / `cloudThreadConnectionController.ts` / `useCloudThreadConnections.ts` | 渲染层连接投影（`connectCloudThread`/`disconnectCloudThread`/`cloudStatus`），错误码 → i18n key |
| `lib/cloudLogin.ts` / `useCloudAuthStatus.ts` | 登录入口与登录态（`cloudStatus` → `/api/me`） |
| `lib/cloudThreadConversation.ts` | 用行里的 `path` 作为 cloud thread 的 `agentPath`（`/qs_bot`），并构造占位 Thread |
| `lib/webBridge.ts` | **浏览器版** `window.codexDesktop`：`controlBase` 来自 location（`runtimeMode.ts`），同源 `/api/*` + `api/instances/{id}/ws`；`cloudStatus`→`/api/me`、`cloudLogin`→`location.assign(loginUrl)`、`cloudLogout`→POST `api/auth/logout`；`connectCloudThread`/`disconnectCloudThread`；thread JSON-RPC 走 `webCloudThreadClient`；`projectTasks` 仍是 stub（`snapshot` 返回空、`create` 返回 `unavailable_in_web`）；无 terminal |
| `lib/webCloudThreadClient.ts` | 浏览器端每 thread 一个同源 WebSocket 客户端 |
| `lib/runtimeMode.ts` | `controlBaseFromPathname`/`controlApiUrl`/`loginUrlFromLocation`（`/morpheus/app/` → `/morpheus/`） |
| `components/useProjectTaskSnapshot.ts` | 任务板 hook，调 `window.codexDesktop.snapshot({cwd})` / `create({cwd,threadId,agentPath})`，按 `creatorThreadId` 过滤 |
| `App.tsx` | `createCloudAgentBridgeApi()` 单例；`useCloudAgentSnapshot`、`useCloudThreadConnections`、`cloudRowAgentPath`；云 thread 的 `readThread/sendMessage/interrupt/...` 走 `window.codexDesktop` 通用通道（内部由 main 的 `threadTransport` 按 threadId 路由） |

### 1.3 控制面暴露给客户端的端点（`morpheus-control` @ main `88bac82`）

公开（无 session）：`GET /login`、`POST /api/auth/logout`、`GET /api/auth/client/start`（桌面 loopback 登录）、CAS/OAuth 回调、`GET /`（console）、`GET /app`、`/app/{*path}`（web 客户端静态资源）。

受 session cookie 保护（`web_router` protected 组）：

| 端点 | 用途 | 客户端调用方 |
| --- | --- | --- |
| `GET /api/me` | 登录态 | web `cloudStatus` |
| `GET/POST /api/instances` | 列表 / 异步创建（202 pending） | 桌面 + web |
| `GET/DELETE /api/instances/{id}` | 单行 / 删除 | 桌面 + web |
| `POST /api/instances/{id}/stop` | 停止 | web 控制台 |
| `POST /api/instances/{id}/resume` | 显式重建 | 桌面 + web |
| `POST /api/instances/{id}/connect` | 签发票据 + 直连 `wsUrl` | 桌面（`requestConnectTicket`） |
| `GET /api/instances/{id}/ws` | 同源 WS 代理到 sandbox app-server | web（`webBridge`） |
| `POST /api/instances/{id}/input` | 发送输入 | 控制台/外部调用方 |
| `GET /api/instances/{id}/thread` | 读会话 | 控制台/外部调用方 |
| `GET/POST /api/instances/{id}/project-tasks` | 云端任务板（T69-25 新增） | 客户端尚未接入 |
| `GET /api/profiles`、`POST /api/bots/new`、`GET /api/bots/new/{id}` | bot 绑定 / 设备码向导 | 桌面 + web |
| `POST /api/model-providers/models` | 模型目录（控制台） | 控制台 |

非 session：`/mcp`（Bearer，控制面 MCP：`spawn_instance`/`send_input`/`list_instances`/`stop_instance`/`set_model`/`lark_*`/`schedule_*`/`manage_project_tasks`）、`/healthz`、`/api/model-proxy/v1/{models,responses}`（per-instance 签名 token）、`/api/sandbox/app-server[/latest]`（共享 Bearer，沙箱下载制品）。

---

## 2. 边界判定：云端具体实现 vs 调用方契约

### 2.1 调用方契约（应稳定、与实现无关）

1. **实例目录**：`CloudAgentApi`（list/get/spawn/delete/resume/botSetup/builtinModels）—— 渲染层只依赖这些方法与 `CloudAgentRow` 的归一化结果（`threadId`/`spawnId`/`path`/`parentPath`/`status`/`errorMessage`/`name`）。
2. **登录态**：`cloudStatus()` → `{loggedIn, username, threadIds, connections}`、`cloudLogin()`、`cloudLogout()`。
3. **每 thread 连接**：`connectCloudThread(threadId)` → `{ok, threadId, connected, reused, code}`、`disconnectCloudThread(threadId)`；事件 `cloud/threadConnection/changed`。
4. **每 thread app-server RPC**：`request(threadId, method, params)`、`respondServerRequest`/`rejectServerRequest`、通知 `{method, params, threadId, remote:true}`——`threadTransport` 已经是这层的「路由契约」，只是它的远端实现写死成「控制面发票据 + 直连 wsUrl」。
5. **终端**：`terminalTransport.transportFor(threadId)`（本地/远程），通知按 thread 归属。
6. **任务板**：`snapshot({cwd, threadId?})` / `create({cwd, title, description, idempotencyKey, threadId, agentPath})` + `projectTasks:changed`。
7. **Schedule**：MCP 工具 `schedule_subscribe/list/unsubscribe` 的 schema/语义。

### 2.2 云端具体实现（应可替换）

| 层 | 当前实现 | 是否已可替换 |
| --- | --- | --- |
| 控制面 base URL | `resolveControlConfig`（env / `cloud-control.json` / 生产默认） | 部分：单 URL，无「多 server」概念 |
| 认证 | `cloudAuth.cjs`（桌面 loopback OAuth）+ cookie `morpheus_session`；web 走 `/login` 重定向 | 部分：session 存储是单个 `cloud-login.json` |
| 实例目录 HTTP | `cloudAgentControl.cjs` 直调 `/api/instances` 等 | 可换：接口在 `CloudAgentApi`，实现绑在 `createCloudAgentApi` |
| 连接票据 | `requestConnectTicket` POST `/api/instances/{id}/connect` → `wsUrl`（含 gateway JWT）+ `ticket` | 可换：`remoteThreadRegistry` 注入 `connectTicket`/`createClient` |
| WS 客户端 | `RemoteAppServerClient`（桌面）/ `webCloudThreadClient`（web 同源代理） | 可换：`createClient` 注入；web 侧 wsUrl 由 `webBridge` 拼 |
| 路由集合 | `threadTransport.rememberRemoteThread`（由列表结果和 connect 填充） | 需要：行里无 server 归属，只有 threadId |
| 任务板 | 客户端 SQLite（`projectTaskStore.cjs`）；控制面已有云端 API 但客户端未接 | 双实现并存，未抽象 |
| Schedule | 客户端 SQLite（`scheduleStore.cjs`）；控制面已有 `schedule_*` MCP 工具 | 双实现并存，未抽象 |
| Bot 绑定 / 模型目录 | 同 control base 上的 `/api/bots/new`、`/api/model-proxy/v1/models` | 绑在同一个 URL 上 |
| 文件/工作区/Git | 桌面 `workspaceConfigTransport` 按 `threadTransport` 远端走 WS；web 直接 `threadClient` | 已随 thread RPC 抽象 |

### 2.3 耦合点与泄漏到 UI 的假设

1. **单一 control URL + 单一 session**：`cloud-login.json` 只存一个 `url`/`session`；所有 API（实例、bot、模型、任务板、connect、WS 代理）共享一个 base 和一个 cookie。多 server 时「哪个 server 的 session」无处安放。
2. **「cloud = 一个 provider」**：`CloudAgentRow` 无 `serverId`/`hostId`；`threadTransport` 的远端集合是一个扁平 `Set<threadId>`，没有「thread 属于哪个 server」的归属信息，断线重连只能重问同一个 control。
3. **直连 vs 代理两套路径**：桌面拿 `wsUrl`（sandbox 直连，URL 里带 gateway JWT，只在 main 进程持有）；web 走同源 `/api/instances/{id}/ws` 代理。两套实现各自拼 URL，新增一种 server 需要两处都改。
4. **登录两套流程**：桌面 loopback（`/api/auth/client/start`）、web 重定向（`/login?next=`）；都假设只有一个 auth 服务。
5. **任务板按 `cwd` 寻址**：`useProjectTaskSnapshot` 传 `cwd`（本地路径）而不是云 thread/agent path；云 thread 的 cwd 在客户端未必存在，且云端任务板按 `projectPath`（agent path 首段）分区。这是 UI 层对「本地 store」的直接泄漏。
6. **Schedule 所有权冲突**：云 sandbox 内 agent 调控制面 MCP 的 `schedule_*`（T69-25）与客户端 `browserMcpTools` 的 `schedule_*` 同名同义；如果两套都注册，模型会看到重复工具，且触发源不同（云端 job queue vs 客户端 tick）。
7. **`path` 由控制面算**：UI 用行里的 `path` 作为 cloud thread 的 `agentPath`，依赖控制面 `instance_paths`（thread parents + 实例 name）。多 server 时 path 的唯一性/父子关系需要中心统一算。
8. **`rememberRemoteThread` 由列表填充**：如果列表来自多个 server 合并，必须把每行归属一起带回来，否则终端/模型目录路由会错。
9. **web 能力缺口**：`webBridge` 的 `projectTasks` 是 stub、无 terminal；`snapshot`/`create` 的签名却是本地 cwd 版。两端契约不一致。

---

## 3. 目标架构：中心服务 + 每台 server（agent host）

### 3.1 角色

- **中心服务（Center / Cloud Control）**：唯一对客户端暴露的 origin。
  - 身份与登录（ByteCloud SSO / OAuth，桌面 loopback + web 重定向）。
  - **Server 注册表**：`server_id`、endpoint（管理面地址）、能力（sandbox / terminal / 模型）、健康状态、所属区域、配额。
  - **实例目录**：每行带 `serverId`、`path`（中心统一算）、`status`、`spawnId`、`owner`；创建时由中心选 server（显式 `serverId` 或调度策略）。
  - **连接票据**：`POST /api/instances/{id}/connect` 由中心向该实例所属 server 换取/签发短时票据（客户端始终只见中心）。
  - **任务板 / schedule / bot 绑定 / 模型目录**：中心持久化（已经/正在实现），按 owner + project 分区。
  - **WS 代理（web）**：中心转发到对应 server 的 sandbox。
- **Server / Agent Host（运行在不同地方的机器）**：只跑少量 sandbox 与 app-server 实例。
  - 执行 sandbox 生命周期（create/stop/resume/delete）、TTL 续租、user-token 注入、模型代理本地侧、制品下载。
  - 暴露 per-instance app-server WS（接受中心签发的短时票据）。
  - 向中心心跳上报：`server_id`、负载、实例列表摘要、能力。
  - 不再持有客户端 session；只信任中心签名的服务间凭证。

### 3.2 数据流（目标）

```
Desktop (Electron main) / Web (same-origin)
        │  session cookie (中心)
        ▼
  Center: /api/instances, /api/instances/{id}/connect|ws|project-tasks, /api/servers, /mcp
        │  service-to-service (signed ticket / mTLS / internal token)
        ▼
  Server A (host) ── sandbox app-server WS ──►  thread RPC / terminal / workspace / git
  Server B (host) ── ...
```

- 桌面仍只拿中心签发的 `wsUrl`（指向中心代理或 server 直连 + 短时票据）；**JWT/凭证不进渲染层**。
- 若某 server 无法被中心代理 WS（跨机房），`connect` 可返回 `wsUrl` 直连该 server + 中心签发的 `ticket`（server 验签，不认 cookie）。
- 实例行新增字段：`serverId`、`serverLabel`、`endpoint`（可选，仅内部/诊断）。`path` 仍由中心算。

---

## 4. 可替换抽象接口

放在渲染层可共享的纯 TS 契约（建议 `src/lib/cloud/contracts.ts`，无 Node/Electron 依赖），Electron main 与 webBridge 各自实现：

```ts
export interface CloudProvider {
  auth: CloudAuth;
  catalog: CloudInstanceCatalog;
  connections: CloudConnectionProvider;   // 每 thread 连接 + 事件
  threads: CloudThreadRpc;                // 现有 threadTransport 契约
  terminal: CloudTerminal;                // 可选，默认复用 threads
  projectTasks: CloudProjectTaskStore;    // 云端或本地实现
  schedules: CloudScheduleStore;          // 云端或本地实现
}

export interface CloudAuth {
  status(): Promise<CloudAuthStatus>;      // {loggedIn, username}
  login(): Promise<CloudLoginOutcome>;     // 桌面 loopback / web 重定向
  logout(): Promise<{ok: boolean}>;
}

export interface CloudInstanceCatalog {
  listServers(): Promise<CloudServer[]>;
  listInstances(): Promise<CloudAgentRow[]>;       // 每行带 serverId
  getInstance(threadId: string): Promise<CloudAgentInstance>;
  createInstance(input: CloudAgentSpawnInput): Promise<{threadId, serverId, status}>;
  deleteInstance(threadId: string): Promise<{threadId}>;
  resumeInstance(threadId: string): Promise<{threadId, status}>;
  stopInstance(threadId: string): Promise<{threadId, status}>;
  botSetupStart(name: string): Promise<{setupId, url}>;
  botSetupPoll(setupId: string): Promise<CloudAgentBotSetupPoll>;
  listBuiltinModels(): Promise<CloudAgentBuiltinModel[]>;
}

export interface CloudConnectionProvider {
  connect(threadId: string): Promise<CloudThreadConnectOutcome>;
  disconnect(threadId: string): Promise<void>;
  status(): Promise<{threadIds: string[]; connections: CloudConnectionInfo[]}>;
  onEvent(cb: (event: CloudThreadConnectionEvent) => void): () => void;
}

export interface CloudThreadRpc {
  request(threadId: string, method: string, params?: unknown): Promise<unknown>;
  respondServerRequest(requestId: string, result: unknown): Promise<void>;
  rejectServerRequest(requestId: string, message: string, code?: number): Promise<void>;
}

export interface CloudTerminal {
  transportFor(threadId: string | null): {kind: "local" | "remote"; request(method, params): Promise<unknown>};
}

export interface CloudProjectTaskStore {
  snapshot(input: {threadId?: string; projectPath?: string; cwd?: string}): Promise<ProjectTaskSnapshot>;
  create(input: {threadId?: string; projectPath?: string; cwd?: string; title: string; description?: string; idempotencyKey: string}): Promise<ProjectTaskCreateResult>;
  subscribeChanged(cb: (event: {projectPath: string; version: number}) => void): () => void;
}

export interface CloudScheduleStore {
  subscribe(input: {schedule: unknown; label?: string; message?: string}): Promise<ScheduleSubscribeResult>;
  list(): Promise<ScheduleListResult>;
  unsubscribe(subscriptionId: string): Promise<{unsubscribed: boolean; subscriptionId: string}>;
}
```

实现清单：

| 实现 | 位置 | 说明 |
| --- | --- | --- |
| `ControlPlaneProvider`（桌面） | `electron/cloud/provider.cjs`（合并 `cloudControlHttp`+`cloudAgentControl`+`cloudAuth`+`connectTicket`） | 单中心；后续接多 server 只需换 `listServers`/`resolveServer(threadId)` |
| `WebSameOriginProvider`（浏览器） | `src/lib/cloud/webProvider.ts`（现 `webBridge` 的 cloud 部分抽出） | 同源 `/api/*` + `/api/instances/{id}/ws`；任务板/schedule 直接打中心 API |
| `LocalProvider`（可选） | 桌面本地 stdio app-server + SQLite store | 用于「本地模式」或离线开发；契约相同 |
| `MultiServerCenterProvider` | 中心多 server 落地后的桌面实现 | `listServers` 来自 `GET /api/servers`；`connect` 用中心票据 |

**桌面与 web 共用方式**：渲染层只 import `src/lib/cloud/contracts.ts` 与 `cloudAgentBridge`/`webBridge` 的适配层；现有 `window.codexDesktop` IPC 形状保持不变（`cloudAgentBridge.ts` 是契约 ↔ IPC 的适配器）。新增能力（server 列表、云端任务板）先加契约方法，再由两个适配器分别实现。

---

## 5. 多 server 注册与按 instance 路由

1. **注册**：每个 server 启动时向中心注册（`POST /api/servers/register`，带 server 凭证），上报 `serverId`、`endpoint`、`region`、`capacity`、`capabilities`；周期心跳（复用中心 job queue 或 server 主动心跳）。中心维护 `morpheus_servers` 表（状态：`online/offline/draining`）。
2. **归属**：`morpheus_instances` 增加 `server_id` 列（默认 `"default"`，迁移 0014）。列表/单行/connect 全部返回 `serverId`。
3. **路由**：客户端只认 `threadId`；中心按 `threadId → serverId` 转发：
   - HTTP 管理操作（stop/resume/delete/connect/ws/project-tasks）：中心内部调用对应 server，或直接在中心完成（状态在中心）。
   - WS：中心向 server 换 `ticket`（或签发中心自签 ticket），桌面拿 `wsUrl` 直连，web 走中心 `/api/instances/{id}/ws` 代理。
   - 客户端不再需要知道 server 地址；`serverId` 只用于 UI 分组/展示与诊断。
4. **选 server（create）**：`POST /api/instances` 可带 `serverId`；缺省按 `online` + 容量/区域/owner 亲和选一台；选不到时返回 typed error（不静默落到默认 server）。
5. **容错**：server `offline` 时其实例行保留（状态可标 `unreachable`），`connect` 返回 `server_unavailable`；不自动迁移实例（sandbox 与 home 绑定在该机器）。
6. **任务板 / schedule 归属**：由中心持久化（按 `projectPath`/`threadId`），不随 server 走；server 只是执行者。这样「一个中心服务」是唯一真相源。

---

## 6. 扩展点

- `CloudProvider` 工厂：`createCloudProvider({ mode: "desktop" | "web" | "local", endpointResolver })`。
- `CloudEndpointResolver`：把 `threadId`/`serverId` 解析成 `{baseUrl, authKind}`；单中心实现返回固定 base，多 server 实现查 `/api/servers` 缓存。
- `CloudTicketSource`：`connectTicket(threadId)` 的可替换实现（中心代理 / 直连 server 自签）。
- `CloudThreadRpc` 的 `transportFactory`：远程 WS vs 本地 stdio，按 `threadId` 分派（现有 `threadTransport` 已具备）。
- `CloudProjectTaskStore` / `CloudScheduleStore` 的实现可换：本地 SQLite（`LocalProvider`）vs 云端 HTTP/MCP（`ControlPlaneProvider`/`WebSameOriginProvider`）。
- `CloudNotificationBus`：把 `cloud/threadConnection/changed`、`projectTasks:changed`、`models:changed` 统一成一种订阅（桌面走 IPC，web 走同源事件/WS）。

---

## 7. 分步迁移计划（每步行为保持、可单独合并）

1. **文档（本 PR）**：仅新增本设计文档。
2. **纯契约抽取（无行为变化）**：新增 `src/lib/cloud/contracts.ts`（类型 + 纯函数），让 `cloudAgent.ts`/`cloudAgentBridge.ts`/`webBridge.ts` 的 cloud 部分类型指向它；补类型/单测。现有 IPC、HTTP 路径一字不改。
3. **Electron main 合并实现**：把 `cloudControlHttp.cjs`+`cloudAgentControl.cjs`+`cloudAuth.cjs`+`requestConnectTicket` 收敛成 `electron/cloud/provider.cjs`（导出 `createCloudProvider`），旧文件保留为薄 re-export；现有测试原样通过。
4. **中心行加 `serverId`**：控制面 `morpheus_instances.server_id`（迁移 0014，默认 `default`），列表/单行返回；客户端 `CloudAgentRow` 加可选 `serverId`；UI 不展示。单 server 部署行为不变。
5. **`/api/servers` 与 `CloudEndpointResolver`**：中心返回 server 描述（单 server 时一条 `default`）；客户端引入 resolver，所有 cloud base 拼接改为经 resolver；仍指向同一中心。
6. **云端任务板接线**：`useProjectTaskSnapshot` 对 cloud thread 改用 `GET/POST /api/instances/{threadId}/project-tasks`（按 `threadId` 而非 `cwd`），本地 thread 仍走本地 store；`CloudProjectTaskStore` 契约统一两者。web 端 `webBridge` 同步实现（替换 stub）。
7. **Schedule 归属收敛**：cloud thread 只暴露控制面 `schedule_*`（或客户端只对本地 thread 注册）；避免同名工具重复。先文档/开关，再切默认。
8. **多 server 注册/心跳 + 中心转发**：server 注册表、`server_id` 路由、中心向 server 换票据；桌面 `connect` 仍走中心。用两台测试 server 验证按 thread 路由与断线降级。
9. **web 端补齐**：terminal（走同源 WS 代理）、任务板、schedule 与桌面契约一致；`webBridge` 的 `unavailable_in_web` 项逐项收敛。

每步的验收：现有单测 + 新增契约测试；第 4/8 步需要控制面迁移与 e2e（两台 server 的实例列表/连接/任务板）。

---

## 8. 风险与待决策

1. **双所有权**：任务板与 schedule 当前客户端 SQLite 与控制面各自实现；迁移期必须选一个 owner（建议 cloud thread → 中心，local thread → 本地），并在 UI 明确当前 board 来源，避免同一 thread 看到两份。
2. **`cwd` → `threadId/projectPath`**：`useProjectTaskSnapshot` 现按 `cwd` 取数；cloud thread 的 cwd 可能不在本地，改按 threadId 后要保证 root thread 与子 agent 共享 `/qs_bot` 的过滤规则一致（`filterProjectTasksForThread`）。
3. **直连 WS 的凭证**：桌面 `wsUrl` 带 gateway JWT，只在 main 持有；多 server 直连时需中心签发短时 ticket 并由 server 验签，不能把中心 cookie 发给 server。
4. **`threadTransport` 的 known-remote 集合**：必须由「列表 + connect」两处同时填充 `serverId` 归属；漏填会把云 thread 误路由到本地 stdio（终端/模型目录已有此约束）。
5. **中心成为单点**：所有 API/WS 代理经中心；需要明确中心不可用时的降级（已连接的 WS 保持、新 connect 失败并提示）。
6. **迁移 0014**：`server_id` 默认值与回填（存量行 `default`）；RDS DDL 限制同 0013。
7. **工具重复**：`manage_project_tasks`/`schedule_*` 同时在客户端 MCP 与控制面 MCP 注册；需要决定 cloud sandbox 里只挂哪一套（建议按 thread 是否 cloud 决定，或控制面工具优先）。
8. **兼容旧客户端**：`/api/instances` 新增字段是加法；但若以后把 connect 改为中心代理，旧客户端的 `wsUrl` 直连路径要保留一个版本。
