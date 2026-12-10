# 2026-12-07 活跃队列快照（原样归档）

归档日期：2026-12-10。

### 已归档的旧安装态（2026-12-07 22:24）

- Capsule `sha256:64cdc20ebff01edbc73985c9ba763053b2317887d68a68bfe9f968fc3dc49306`，
  sourceCommit `ae7ae95531`，288 entries，codesign `--deep --strict` valid，payload app-server
  299MB release（`debug_assertions` 0）。已 `select-candidate` + `request_runtime_restart` 生效，
  directChild pid 51202（22:24:02 启动）运行新 capsule；externalPrevious `f178ae34`（可回滚）。
- canonical main = `ae7ae95531`（含 `38987ae2c9` 图片压缩、`29cdfa051d` 输入/reply 设计定稿）。
- 安装态核验：`bootstrap-recovery.jsonl` 14:24:08.364 fanout begin → 14:24:09.745 end，
  7 succeeded / 0 failed；morpheus-client MCP server initialize + tools/list 正常（8 个工具：
  browser / manage_project_tasks / publish_artifact / reply / request_runtime_restart /
  schedule_list / schedule_subscribe / schedule_unsubscribe）。
- 已收口 done：`5535097f` 删恢复并发槽位、`af8c474c` 工具走 MCP、`48b61ca6` 组内 patch 同级行、
  `e31ed73e` 图片压缩、`d93ae10b` MCP elicitation never。

### 已归档的旧安装态（2026-12-07 19:10）

- Capsule `sha256:3107d638556371cf1e1cb4bd02193d21e6046444b2ea75a48380d73882d73aa4`，
  sourceCommit `f12654ca66`，288 entries，553MB，codesign `--deep --strict` valid，app-server
  release 286MB（无 debug_assertions）。已 `select-candidate` + `request_runtime_restart` 生效，
  17 个进程全部来自新 capsule；externalPrevious `3853788a`（可回滚）。
- canonical main = `66545c2d01`（已含 `696f62e993` mcp elicitation never、`66545c2d01`
  CI schema fixtures step），尚未为新 main 构建 Capsule → **pending_capsule_delivery**。
- 已安装生效的最近一批：MCP 逐条时间戳、输入队列（`queueForNextTurn` / `pendingInput`）、
  重试行锚点、apply_patch 并入 tool group（`78219626ae`）、schema 重生成。

### In flight

- **`9ecd14d7` 输入/reply 设计**：已定稿。`ui_design` 提交 `29cdfa051d`（已合并 main），
  `review.html` sha256 `1cadab5915ea36aa620df4337bfc36d2c0327ac63fbfd3344ee579ada455a69c`，
  assets 28 张双向一致。固定 reviewer 七轮、12 项 P1/P2 全部关闭，PASS@`390eda2b`。
  **状态 `design_complete_awaiting_user_approval`：必须等用户本人明确确认后才能派实现。**
- **`247288b7` 审计视图**：设计 PASS（sha256 `ba27018e…`），仍在等用户确认三项数据降级。
- **`ed72114e` / `73afe0de`**：Input 来源父任务，待设计确认后按新版 review.html 实现。
- **`06be9ded` lark MCP 接线**：todo + needsDecision，4 个交互细节已被 `d93ae10b` 的 URL
  授权卡片覆盖（审批区 + 链接 + 不信任按钮 + domain=all），可据此收敛。
- **`ce7013e7`** 性能项留待下一轮。

### 本轮验收证据（2026-12-07）

- 恢复 429 节流（`50586953`，已 done）：12s 间隔实测 12.0–12.2s、fanout 16/16 成功、重启后首个
  60s 429 为 0；但 429 未回落（5–19 条/分钟持续 ~65 分钟）→ 结论「只错开提交时刻、不限制在飞数」，
  后续由 `e429b934` 用有界并发替代。
- 归档终态（`4aa4f140`，已 done）：`archived=1 AND thread_status LIKE active` 15 → **0**；
  归档行 133 completed / 26 interrupted / 3 shutdown，无 active；抽查行保留 `last_agent_message`。
- tool_suggest 缓存（`adf284ac`，已 done）：`skills_for_config` 命中率 61/73（84%），
  原热点栈 `built_tools → list_tool_suggest_discoverable_plugins → read_plugin_detail` 在 ~70 万
  叶帧样本中只剩 0.004–0.008%，`read_directory` 0–0.12%。

### 上一轮记录（installed capsule `2e6a5913`, sourceCommit `9e19a6f699`）

- **T36 审计视图设计**：已收口。`ui_design_2` 提交 `727ee30ad6`，reviewer_2 两轮 FAIL→修订→最终 PASS
  绑定 `review.html` sha256 `ba27018e…`，PM merge 为 `b907e49f32`。设计仍在等用户确认后才派实现。
  实现前数据可行性已核实（`~/.morpheus/analysis-artifacts/t36-audit-feasibility.md`）：`input_id` 非 thread 内
  唯一（行主键用 `entry.id`）、出站 ref 只能按 `(server, tool)` 白名单回填（`unavailable` 是常态）、
  **时间戳只有 turn 级**（逐行精确时间需另开后端 schema 任务）。
- **T32 待发送输入队列**：`0fdd4585` 仍等用户 A/B/C 决策（idle 假设在运行时不可达）。
- **agent role body 上限** `be5d1384`：已完成并安装生效（8K→32K 字符，commit `18c435554e`，
  merge `5fa0cf80d1`）。安装态：`agent_roles` WARN 从每次启动 31 条降到 0；`unknown_agent_role`
  从 66 个 thread 降到 5 个（剩下 5 个是 cp_http_api 项目里已删除的 legacy owner/reviewer 角色，
  判定正确）；74 个 perf-owner thread 中 8 个已 active。
- **thread/list restart recovery 角色解析串行化** `c809ec8c`：已完成并安装生效（commit `3e803af4c1`，
  merge `accb7750a0`）。安装态：`thread/list` handler p50 5ms / p90 17ms / max 17ms（8 样本），
  对照前 48h 204 样本 p50 5 / p90 38 / **max 1643ms**，启动尖峰消失。
- **当前安装态 Capsule**：`sha256:2ae66e52a6d8…`，sourceCommit `accb7750a0`，288 entries，
  codesign `--deep --strict` exit 0，directChild pid 26135，externalPrevious `2e6a5913`（可回滚）。

### CI 结论 2026-12-07（重要，已写入 user-preferences）

main 上的 `submit` 触发不可靠：`ci.yaml` 在 main 只有 1 个 submit run（`1267851132162` @ `30793287b0`，
正是改 trigger 的那次 merge），之后 `d1c2ba4987` / `5c51845fea` / `9e19a6f699` 三次 merge 都没产生 run。
已排除「分支过滤」与「缺 submit」两种解释。结论：不再改 trigger；分支 CI 是唯一可靠自动门禁，main 侧以
PM 本地完整 Capsule + 安装态验收为准。
