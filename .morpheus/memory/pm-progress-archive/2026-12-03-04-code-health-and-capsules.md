# 2026-12-03/04 代码健康 tranche、MCP section 与 Capsule 交付（原样归档）

归档日期：2026-12-10。

## 2026-12-03 MCP server 信息改独立 section

- 用户明确要求：MCP server 的 initialize instructions 独立成一个 init context section，不再放在工具定义 description 里；随后追加「工具定义里就不用重复了吧」。
- **PM 自我纠正（重要，勿重犯）**：我曾把方案拆成「A 只改展示 / B 改 developer 文本」两个选项，是错的。init context 的 `sections` 本来就是发送内容的投影——`push_init_context_section`（`events_history.rs:1239`）一次同时写 `developer_sections`（真发模型）和 `display_section_drafts`（UI 审计）。真正的「只展示不发」只有 `push_display_only_init_context_section`（agentRole 用），那会让模型看不到，等于没做。所以只有一条实现路径。
- **PM 上一轮结论也不完整**：我说「init context 没有 MCP section」只在标签维度成立。MCP 信息实际寄生在 `kind: "tools"` 段里的 `namespace mcp__X__` description，由 `ManagedClient.server_instructions` → `rmcp_client.rs:491` 填入 `namespace_description`。同一份文本被三处消费：namespace description（`tool-service/src/domains/mcp.rs:211`、`domains/discovery.rs:521`）、`tool_search` 的 "Available servers" 列表（`domains/discovery.rs:496-509` + `planning/tool_specs/tool_search.rs:60-76`）、code-mode exec 的 `## mcp__X__` 段（`code-mode-api/src/lib.rs:521-531`）。真实 rollout 已验证。
- **时机硬约束（关键设计依据）**：`build_initial_context_with_overrides`（`events_history.rs:4160`）执行时 MCP 子进程尚未启动（`start_session_mcp_runtime` 只登记 plan）。在那里读 instructions 会把所有 MCP 子进程启动塞进 thread 创建，是明确性能回归，必须禁止。可用时机是首轮 `built_tools`（`turn.rs:3409` 已调 `list_all_tools()`）和 compact 路径（`compact.rs:1671`，server 已在运行）。
- 任务 `10c39fe0` 派发 owner_dev_2（dev-2，分支 `feat/mcp-servers-section`，base 288a6e5749）。范围：新增 `MCP Servers` 段（真发模型）、清掉 `namespace_description` 三处重复、protocol 加 `InitContextStructured::McpServers`、前端 inspector 校验分支。不变量：thread 创建不启子进程、每 thread 只出现一次、resume 可见、compact 重建、模型文本与 UI text 同源。
- 冲突处理：`ad6f39a3` 原计划删 `ManagedClient.server_instructions`（判为 B4 孤儿），已改为**保留**，因为它正是新段的权威来源。该字段本身无读点，但功能链是活的——`:720` 把 `initialize_result.instructions` 作实参传给 `list_tools_for_client_uncached`，`:491` 用它填 `namespace_description`；清理时只能删字段与赋值，绝不能删这条链。`10c39fe0` 落地后这条链会被有意改为不填 `namespace_description`，届时 `server_instructions` 才成为新段的唯一消费者。

### 2026-12-03 合并：B4 残留清理 + test_sync_tool 删除

- `ad6f39a3` 合并 `21f5ff73a2`（0fbf2be130，7 文件 +12/-119）。`rmcp_client.rs` 零 diff（A 项按新方向撤回）。B：`turn.rs` 恒空 `available_connectors` 5 处下游按恒空语义传空；`collect_explicit_app_ids_from_messages` 仍从 `app://` 路径解析 id（不是死调用），`from_skill_items` 空切片首行 return 确为死调用。C：两处 `build_plugin_injections` 只删 apps 分支。连带删 `plugin-service` 未用 `connectors-api` 依赖、thread-service 死重导出 `build_connector_slug_counts`。
- `ed160935` 合并 `5f29756643`（f6556c1dde，12 文件 +24/-314）。**用户要求直接删除而非恢复门控**。根因：`8a298e0e1b`（refactor to split core）搬 function tools 进 tool-service 时丢了 `828b837235` 的 `experimental_supported_tools` 门控，`test_sync_tool` 无条件进模型工具列表；`tool_display.rs` 测试还把泄漏固化成期望值（len==34）。
- 测试替代保持强度：trace 用 `workflow_list`（success）/`workflow_describe`（不兼容 payload 走 Fatal）；`code_mode_cells` 用 `workflow_list`——**pending 计数由 continuation 队列 + turn 所有权驱动，不是靠工具延迟**，所以 instant 工具仍能测排队/取消/owner；app-server 与 thread-history 用 `workflow_list`。
- canonical 兜底：`cargo build --workspace` exit 0；`thread-service` tool_dispatch_trace 6/6、code_mode_cells 20/20 全绿；`plugin-service` 281、`mcp-service` 203 passed。
- **既有失败（非本次引入，已在 pristine base 288a6e5749 独立复现）**：`tool-service` 的 `code_mode.rs::runtime_admission_and_started_failure_keep_distinct_classification`；`thread-service --lib` 74 个（集中在 agent::control，错误文案不符，如期望 "unsupported operation: thread manager dropped" 实际 "no thread with id"）；app-server tool_items 7 个。建议另行排期。
- **PM 流程教训**：为验证 base 既有失败，我在 canonical 上做了 `git stash push -- codex-rs` + `git checkout 288a6e5749 -- codex-rs`，随后 `git checkout HEAD --` 恢复时被 stash 残留把已删的 `test_sync.rs` 带回了工作区（已手工删除修正）。**今后验证 base 失败必须在独立 worktree（如 /tmp/tst-base）做，不得在 canonical 上切换 codex-rs 内容。**

### 2026-12-03 派发：close_agent 归档 thread + thread 内 item 时间戳

- `49f94b40`（close_agent 成功后归档 receiver thread 并推 `thread/archived`）派给 owner_dev，分支 `fix/archive-thread-on-close-agent`，base `74a1462907`（canonical main HEAD）。落点：`thread_processor/ops.rs:652 emit_thread_live_event_notification_to_connections` 识别 `EventMsg::CollabCloseEnd`，复用 `ops.rs:395 prepare_thread_for_archive` + `thread_lifecycle_locks`。关键约束（已写进 brief）：`close_agent_tool` 在 `result?` **之前**就发 `CollabCloseEnd`，所以失败也会发 → 必须按 `end_event.status` 判成功才归档；只归档 receiver 子树（不碰 sender）；归档失败只 warn，绝不能污染 close 结果；幂等 + 不阻塞 close 通知主路径；协议零新增（复用既有 `ThreadArchived`）。要求 owner 核实客户端是否已消费 `thread/archived`（已消费则后端发即可，未消费只报告不顺手改）。
- `83dd1336`（thread 内 item 时间戳跳变，用户报告「14 点变 16 点」）已建任务，暂未派发。**根因已定位，不是客户端读错**：
  - rollout 每行有真实时间（`RolloutLine.timestamp`，`protocol_parts/rollout_and_skills.rs:675`；实测 12-03 会话 2997 行跨 42 分钟逐行不同）。
  - 但 `ThreadHistoryBuilder::handle_rollout_item(&RolloutItem)`（`thread-history/src/lib.rs:264`）只吃 `RolloutItem`，**拿不到 line timestamp**，于是 Turn 内 item 没有自身时间。
  - `ThreadItem` 44 个变体只有 `BuiltinToolCall`/`EventDrivenToolCall` 有 `started_at_ms/completed_at_ms`；`CommandExecutionNotification/CommandWait/CommandWriteStdin/EventCommandEvent` 另有 `created_at_ms`。UserMessage/AgentMessage/Reasoning/CommandExecution/FileChange/McpToolCall/DynamicToolCall/CollabAgentMessage/ContextCompaction 全部无 item 时间。
  - 客户端 `conversation.ts:151` 用 `turn.completedAt ?? turn.startedAt`（**优先完成时刻**），`:244` 仅四类 tool call 用 item 时间，其余全回退 turn 时间 → turn 运行中显示开始时刻、完成后整体跳到结束时刻。用户看到的 14:06→16:22 就是一个 16 分钟 turn 的 startedAt→completedAt 跳变。
  - 修复方向（已写进任务）：后端 `handle_rollout_item` 增加带 timestamp 的入口并贯穿 projection 链；给需展示时间的 item 变体补 `created_at_ms`；live 路径用事件到达时刻保证与回放一致；客户端 `formatItemTimestamp` 泛化 + `turnTimestamp` 回退改用 `turn.startedAt`。禁止客户端插值/猜测。
- `1a99f30d`：owner_dev_3 已提交 `6b956ddb0d`（trace-context span 测试 drain 到 TurnComplete，因 live manager 后首个事件变成 TurnStarted），dev-3 工作区 clean，尚未合并；该分支后续仍有 C/E/F/G 类定性在做。
- `e3e573b9`：owner_dev_2 阶段 A `6e57f37600` + 阶段 B `3e8b209c05` 已提交；当前 dev-2 有未提交改动（`browserMcpServer.cjs`/`main.cjs`/`scheduleSpec.cjs`/`scheduleStore.cjs`/`scheduleStore.test.cjs`，+78/-31），在修 SSE 通道与 `every_interval` 短间隔长时间关闭后 guard 耗尽丢行（改数学跳转），PM 已跑 `node --test electron/scheduleStore.test.cjs` 8/8 通过。
- 2026-12-03 合并 `4cd92da547`（fix/stale-test-fixtures，7 文件 +256/-29）：产品修复仅 `events_history.rs` 27 行（无可审计 identity 时跳过 audit，避免旧 thread 每轮硬失败）。全量 thread-service lib 1106 passed / 23 failed / 8 ignored（base 74 failed），23 条全为 pristine baseline 既有，已分流三任务（request_permissions/active-turn fixture 重建、guardian 子会话不发请求、其余既有失败）。
- 2026-12-03 新任务 `af8757f9`（schedule 写侧回归，派 owner_dev_3，分支 fix/schedule-legacy-write，base 4cd92da547）：PersistedSubscription::Schedule 的 skip_serializing 使 serde 序列化该变体直接 Err（PM 实测），导致含旧 schedule 的 metadata/压缩/durability 写回失败（state serialize_subscriptions→upsert_thread、rollout write_session_meta_line、live_thread persist_derived_metadata）。修法：去掉 skip_serializing 使其 round-trip；两处 active 判断只看非 Schedule 条目避免假 Waiting。
- 2026-12-03 新任务 `746c1971`（retry UI 重新设计，派 ui_design）：用户要求重试状态做进对话流内联条目，让用户看出两条 item 间隔很久是卡在重试。后端 RetryAttempt 链路已存在，问题是 Panels.tsx:2034 把卡渲染在消息容器外。原地改版 .morpheus/design/retry-status-and-queue/review.html，PASS 后须用户确认。
- 时间戳任务 `83dd1336` 已派 owner_dev_2（分支 fix/thread-item-timestamps，base 641e436233），此前漏派已纠正。
- 待交付：`10c39fe0`（MCP Servers 独立段，已合并 `fbdfd7a2e6`）、schedule 任务（`641e436233`）、测试修复（`4cd92da547`）都需 Runtime Capsule 重启才生效，目前尚未构建/重启。

### 2026-12-03 安装态交付：Capsule 28d538fc

- canonical HEAD `e093344842`，合并链：`c587d2c1a3`(schedule 写侧回归 af8757f9) → `2d018b6c9a`+`c20ab4c4a9`(retry UI 设计稿) → `e093344842`(item 时间戳 83dd1336)。
- `af8757f9`：owner_dev_3 两提交 `1e0abbb04e`+`c1e6812715`，Schedule 变体保留 `schedule/message` 原样 round-trip、`has_active_backend_subscriptions` 只排 Schedule。canonical 验证 protocol/state/rollout/file-subscription/app-server 定向全绿。
- `83dd1336`：owner_dev_2 提交 `d28aff9d43`（叠 `8ca7710e59`）。工具 end handler 补 `set_created_at_ms_if_absent`：ExecCommand/Dynamic 用 completed_at_ms，begin/request 用 started_at_ms 兜底；Patch/Mcp/WebSearch/ImageGen 无持久化时间保持 None。schema 重生成 18 文件仅新增可选 createdAtMs，无 bindings/ 夹带；新增 begin→end 断言最终值=completed(1800)。canonical thread-history tool_replay 17/17、app-server 34 passed/1 failed。
- 该 1 failed `pruning_preserves_first_compaction_tools_capture_across_compactions` 在 merge-base `641e436233` 与 dev-3 基线独立复现，属既有失败；已建任务 `7c7f652f` 跟踪。另建 `ab14389a`/`d9cb7172`/`3facea0a` 三个 thread-service 既有失败分流任务。
- 前端 conversation.test.ts 136/136；客户端已消费 `createdAtMs`（conversation.ts item 时间优先 item、turn 回退 startedAt ?? completedAt）。
- Capsule：`pnpm run package:root-worker-prototype:mac:capsule`，releaseId `sha256:28d538fc…`，sourceCommit `e093344842`，app-server release 构建 18m。已 request_runtime_restart，安装为 externalCurrent（前一版 c08c6392 保留回滚），运行进程+app-server 均来自新 artifact，codesign --deep --strict exit 0，近 30min 日志 0 ERROR。
- 安装态端到端：安装态 app-server thread/read 真实 thread 01a1e3d3 → 29/29 turn item createdAtMs 在 turn 内分化；CommandExecution 294/294 带时间且 != turn completedAt；FileChange/MCP 按设计回退。state_5.sqlite 52 条 archived_at（close_agent 归档生效）。
- 已知安装态阻碍：客户端登录凭据已失效（refresh token 已用），UI 显示「重新登录」提示，阻塞通过 UI 目视验证 thread；不影响 app-server 投影验证。此为既有问题（任务 ed9e6c63 系列跟踪）。

### 2026-12-03 代码健康 tranche 批次（4 个，均已合并 canonical）

canonical HEAD 推进到 `1f0bd227a9`，4 个纯删除/去重 tranche 全部 reviewer PASS 并合并，canonical 定向测试全绿：

1. `408669491d`（c0315a15c1）：删 plugin-service 的 mentions 死模块（mentions.rs 121 行 + mentions_tests.rs 161 行/9 测试 + lib.rs mod/4 pub use），清 3 个仅被其用的依赖（context-manager/mcp-types/skill-service-api）。plugin-service 272 passed。
2. `6415ef4e37`（b573167406）：收窄 skill-service-api app_mentions 死 API 面——删 collect_explicit_app_ids_from_skill_items(+3 测试) 与无调用方包装 collect_tool_mentions_from_messages，build_connector_slug_counts 改私有，清孤立 use/helper。+1/-92；skill-service-api 78 passed。
3. `b953308dce`（b246e0f5f7）：thread-history 复用 app-server-protocol 的 build_command_execution_begin/end_item（item_builders pub(crate)→pub + mod.rs 重导出），compat_items 删重复实现+map_notify_on+7 孤立 use。+6/-69；thread-history 156 passed。
4. `1f0bd227a9`（b681a1a63f）：file-system 与 exec-server 之间 6 个逐字相同文件系统 helper（copy_dir_recursive/copy_symlink/destination_is_same_or_descendant_of_source/symlink_points_to_directory/system_time_to_unix_ms/reject_sandbox_context）收敛到 file-system（doc(hidden) pub），exec-server 删副本改调用。+21/-88；file-system+exec-server 全绿。

取证方法：diff 逐行对比（diff_lines=0）确认逐字相同；pub fn 0 外部引用扫描确认死代码；每条都有固定 reviewer PASS。这些改动触碰运行时 crate，需重建 Capsule 安装生效（下一步）。

- Capsule 已交付：`sha256:7c05025d…`（sourceCommit `1f0bd227a9`），安装为 externalCurrent（前版 224a5056 保留回滚），运行进程+app-server 均来自新 artifact，codesign --deep --strict exit 0，release 构建（无 debug_assertions）。安装态冒烟：thread/read 真实 thread 29 turns/1010 items/294 commandExecution 全带 createdAtMs；近 10min 无 plugin/skill/exec/mentions 相关 ERROR（仅既有认证 token 过期 2 条）。4 个 tranche 全部安装生效。

### 2026-12-03 代码健康 tranche 第二批（2 个）+ Capsule f2c98ed8

canonical HEAD 推进到 `7f8ec7384e`：

5. `4c6eddb6ce`（38d1bc933f）：新建 config-types/src/frontmatter.rs 承载 double_quote_end/parse_single_quoted_scalar/strip_inline_comment，skill-service/agent-roles/workflow-api 三处逐字副本删掉并用别名导入（13 调用点不变）。+75/-168；四 crate 测试全绿（34/85/25/22）。
6. `7f8ec7384e`（4acd10fb21）：plugin-service-api 的 merge_toml_values 改 doc(hidden) pub，skill-service-api 删副本改调用（已依赖 plugin-service-api）。+3/-17；6/78 全绿。

Capsule `sha256:f2c98ed8…`（sourceCommit `7f8ec7384e`）已安装为 externalCurrent（前版 7c05025d 保留回滚），运行进程+app-server 来自新 artifact，codesign --deep --strict exit 0，release 构建。安装态冒烟：thread/read 29 turns/1010 items/294 commandExecution 全带 createdAtMs；最新日志仅 WARN（analytics 401 / plugin source skip），无 ERROR。

### 2026-12-03 代码健康 tranche 第三批（1 个）+ Capsule c877f578

7. `8b60f549e1`（f9d06f4102）：resolve_existing_path 从 exec-server 收敛到 file-system（doc(hidden) pub），is_valid_sed_n_arg 在 shell-utils 内收敛到 is_safe_command（pub(crate)，parse_command 改 use）。+5/-47；file-system 6 / shell-utils 140 全绿。reviewer 首轮发现 exec-server 孤立 `use std::path::Path`（clippy -D warnings 会失败），已修。

Capsule `sha256:c877f578…`（sourceCommit `8b60f549e1`）已安装为 externalCurrent（前版 f2c98ed8 保留回滚），运行进程+app-server 来自新 artifact，codesign --deep --strict exit 0，release 构建。安装态冒烟 thread/read 29 turns/1010 items 正常，近 5min 无 ERROR。

### 2026-12-03 代码健康 tranche 第四批（3 个）+ Capsule bd7cf065

8. `b8afdbbcbd`（7b25b8c258）：config 的 hook_events_into_matcher_groups 与 hooks-api 逐字重复，改为从 hooks_api 重导出。+1/-23；hooks-api 3 / config-service 532 / hooks 114 全绿。
9. `de96c923e5`（d31322d204）：model-service 内 reasoning_effort_preset 两份收敛到新 src/reasoning_preset.rs。+22/-34；model-service lib 367 passed。发现 2 个 model-service 既有失败（responses_websocket_stale_retry::openai_tool_round_keeps_previous_response_incremental_suffix、sse_end_to_end::deterministic_traex_gateway_error_is_not_retryable），base 已复现。
10. `6901f2d5ec`（fb6c1042d4）：exec 与 tui 的 sandbox_mode_from_permission_profile 收敛到 app-server-protocol（doc hidden pub fn）。+32/-46；app-server-protocol 241 passed。既有失败（exec suite websocket 404 21 条、tui manager_dependency_regression、tui discard_side_thread stack overflow）base 已复现。

跳过项：emit_feedback_auth_recovery_tags 在 thread-service 是 `#[cfg(test)]` 辅助、model-service 是生产代码，非同性质重复。

Capsule `sha256:bd7cf065…`（sourceCommit `6901f2d5ec`）已安装为 externalCurrent（前版 c877f578 保留回滚），运行进程+app-server 来自新 artifact，codesign --deep --strict exit 0，release 构建。安装态冒烟 thread/read 29 turns/1010 items 正常。

### 2026-12-03/04 代码健康 tranche 第五批（2 个）+ Capsule 1dd2212f

11. `010b2ec988`（dc6ce7a96b）：plugin-service 内 ensure_git_success 两份逐字副本收敛到新 src/git_command.rs。+22/-30；plugin-service 272 passed。
12. `49e40c6c21`（46847c10a7）：app-server 两条 test-only import（DynamicToolCallStatus、SessionId）移入各自 `#[cfg(test)]` 模块，消除 release 构建长期 unused_import 警告。+2/-2；owner 实测 fresh release 编译 0 unused-import 警告。

跳过项：resolve_windows_sandbox_mode（config 不依赖 sandboxing 会成环）、read_acl_mutex_exists（跨两个 Windows-only 二进制，无法本机验证）。

PM 独立复核：owner 引用的 base 010b2ec988 已含全部 tranche，不能证明既有失败；PM 用清理前真实基线 `5b8fc72122` 独立 worktree 验证 app-server --lib 5 条失败（pruning_preserves_first_compaction_tools / feature_catalog_snapshot / workspace_thread_read_never_pairs / known_empty_definitions_survive_replay / runtime_restart_outcome）在该基线同样 FAILED，确属既有失败。

Capsule `sha256:1dd2212f…`（sourceCommit `49e40c6c21`）已安装为 externalCurrent（前版 bd7cf065 保留回滚），运行进程+app-server 来自新 artifact，codesign --deep --strict exit 0，release 构建，安装态冒烟 thread/read 29 turns/1010 items 正常。

**构建教训**：后台 disk-cleanup 与 Capsule release 构建并发会删 `~/.cargo/targets/*/release/build` 指纹目录，导致 `E0463 can't find crate`。今后构建 Capsule 前必须确认无 disk-cleanup 进程在跑，或等清理完成再构建。

### 2026-12-04 代码健康 tranche 第六批（2 个）+ Capsule 145712a9

13. `12b7a25c8e`（9c5a820ff4）：model-service 内 merge_request_headers（含重复单测）收敛到 request_headers.rs。+59/-96；model-service lib 366 passed。
14. `f1b2a526bc`（0f1a3e52f4）：model-service 内 with_default_client_headers 收敛到同一 request_headers.rs，清孤立 transport_client_identity use。+9/-14；366 passed。

跳过项：remote_plugin_auth_from_codex_auth（两处签名不同 Option<AuthMethod> vs Option<&AuthMethod>，语义不同）。

Capsule `sha256:145712a9…`（sourceCommit `f1b2a526bc`）已安装为 externalCurrent（前版 1dd2212f 保留回滚），codesign --deep --strict exit 0，release 构建，安装态冒烟 29 turns/1010 items 正常。

### 2026-12-04 代码健康 tranche 第七批（1 个）+ Capsule e4f5b0f9

15. `fc7edd1b79`（f911b9cecd）：state 与 state-api 的 epoch_millis_to_datetime 收敛到 state-api（doc hidden pub，搬入 legacy 注释），state 改 re-export。+7/-14；state-api 8 / state 179 全绿。

Capsule `sha256:e4f5b0f9…`（sourceCommit `fc7edd1b79`）已安装为 externalCurrent（前版 145712a9 保留回滚），codesign --deep --strict exit 0，release 构建，安装态冒烟 29 turns/1010 items 正常。

### 2026-12-04 代码健康 tranche 第八批（1 个，本轮最大单项）+ Capsule fb8a00e7

16. `2cee29b570`（cbe987d9a9）：删除 `config/src/runtime/config_tests.rs`（11607 行）。该文件是陈旧副本，`runtime/mod.rs` 只加载 `#[path="config_tests/mod.rs"] mod tests;`，全仓无 `config_tests.rs` 的 `#[path]` 引用，从未编译（其测试从未运行）。**PM 自我纠正**：最初用非递归 glob 判定「8 个测试缺失」，owner 指出已存在于 `config_tests/fixtures_and_requirements/precedence_and_setup.rs`；PM 递归复核确认死文件 280 个 fn 名在新模块（含嵌套）100% 存在、无 dead-only。canonical `cargo test -p config-service --lib` 532 passed（删除前后一致，证明死文件贡献 0 测试）。

另：PM 用「pub fn 无跨文件引用」脚本扫出 85 个候选，但抽查 `agent-identity` release 构建无 dead_code 警告，说明多数是 crate 公共 API（对外 API 面），不作为死代码处理。

Capsule `sha256:fb8a00e7…`（sourceCommit `2cee29b570`）已安装为 externalCurrent（前版 e4f5b0f9 保留回滚），codesign --deep --strict exit 0，release 构建，安装态冒烟 29 turns/1010 items 正常。

### 2026-12-04 代码健康 tranche 第九批（2 个）+ Windows 修复 + Capsule 98adc66c

17. `cb11b008f6`（da0642bff0）：以真实全量 `cargo build --workspace` 取证（49 warnings，dead_code 仅 4 条全在 runtime-launcher）。删 `terminate_identity_and_wait` + 仅它用的 `wait_for_identity_exit`/`signal_identity`、永不构造的 `LaunchAttemptOutcome::RanThenWaitFailed` 变体+分支+测试、`resolved_profile_layer` 多余 mut；删 7 个零引用依赖（app-server/rollout-trace、command-service/{hooks,tool-service-api}、file-subscription/thread-store、otel/model-service-api、thread-service-api/agent-roles、utils/readiness/time）。+1/-81。runtime-launcher 50+2 passed、agent-runtime 115 passed。

18. `aaf7074a6c`（f55afc86e2）：7 条依赖按真实 cfg 重分类（仅测试用→dev-dependencies：thread-service/app-server-protocol、app-server-transport/{hmac,state}、external-agent-sessions/thread-history；仅 Windows 用→target.cfg(windows)：command-service/utils-home-dir、shell-utils/url、tui/windows-sandbox）。crate 集合与行为不变，Cargo.lock 无变化。workspace 警告 30→23，剩 7 条全为假阳性/Windows-only/外部。

附带修复 `405887305a`（5d61867ca5）：command-service Windows-only 路径 `crate::config::find_codex_home`（该 crate 无 config 模块，base 已存在，Windows 构建必 unresolved）改为 `utils_home_dir::find_codex_home`；并删 `ExecCommandRequest.sandbox_cwd` 只写不读死字段（#[allow(dead_code)] 掩盖）。Windows target 无法本机构建，判定基于 cfg 门控+签名+依赖静态核验。

已证伪/边界：`build_connector_slug_counts` 实际有调用方（P3 记录过时）；`ExecRequest.expiration/capture_policy` 在 destructure 中被消费传入 ExecParams，非死字段；`ExecRequest`/`ToolError` 活跃；剩余 allow(dead_code) 多为 analytics 事件 schema 变体（删除破坏契约）、tui/Windows/Linux 专属模块。

Capsule `sha256:98adc66cb780…`（sourceCommit `5d61867ca5`）已安装为 externalCurrent（前版 fb8a00e7 保留回滚）：运行进程+app-server 来自新 artifact，codesign --deep --strict exit 0，release 构建（debug_assertions 计数 0），安装态真实 WS RPC 冒烟 thread/list+thread/read 成功，新进程仅 3 条 ERROR 均为既有环境问题（本地 LM Studio/Ollama 未起、ChatGPT 凭据过期）。

### 2026-12-04 代码健康 tranche 第十批（2 个，去重）+ 磁盘回收

19. `bfae00b5ea`（276c9831bd）：删同 crate 字节级重复测试 3 个：apply-patch invocation.rs 的 test_unified_diff_last_line_replacement + test_unified_diff_insert_at_eof（保留 lib.rs 版本）、config config_edits.rs 的 loads_compact_prompt_from_file（保留 compact_prompt.rs 版本），并清理孤立 PathExt / unified_diff_from_chunks re-import。纯删除 113 行。apply-patch 68→66、config 532→531，均 0 failed。

20. `1d4fab852a`（e13324154f）：tui crate 内两份字节级相同的私有 slash_command_args_elements（chat_composer.rs impl ChatComposer + slash_dispatch.rs impl ChatWidget）收敛为 bottom_pane/prompt_args.rs 单一 pub(crate) fn，3 处调用改共享，删两份定义 + 孤立 ByteRange import。+40/-57。tui build exit 0、slash 155 passed；整包 tui lib 的 3 个 app_link_view 失败 + 栈溢出测试经 base 276c9831bd 复现为 pre-existing。

已证伪/排除方向：config vs config-types hooks_tests、config vs config-state merge_toml_values、thread-service vs rollout-api fork snapshot 为跨 crate 镜像测试（合理）；tui exec_flow vs approval_requests 实为不同快照宏（非重复）；config loader vs local_loader 的 test_provider 为各测试模块私有夹具；create_config_toml 35 处签名各异；add_auth_headers 为 trait 方法不同实现；build_plugin_injections 的 plugin-service 副本已在早期 tranche 清理，现仅 thread-service 一份且有生产调用方。

磁盘事件：dev-2/dev-3 空闲 checkout 的 target（各 6.1G/5.7G）曾导致可用空间降到 29GiB 触发 owner 门禁；PM 用真 cargo（~/.cargo/bin/cargo clean，非 fork 包装器）清理，回收 11.8G。后续 canonical/dev 全量构建仍会推高占用，持续关注。

### 2026-12-04 代码健康 tranche 第十一批（1 个）+ 两次磁盘回收

21. `983dc3d908`（f2628fa690）：恢复编译期检查 + 删真死变体。A 删 command-service ExecRequest 结构级过时 #[allow(dead_code)]（PM 先临时移除实证 dead_code=0）；B1 删 analytics TrackEventRequest::ReviewEvent 上方过时 allow（变体在 reducer.rs:1437 有 production 构造）；B2 删 app-server-transport 真死变体 ServerEvent::Ack（全仓无构造、只 Serialize 无 Deserialize、无法 wire 反序列化）+ 同步 segment_id match。+1/-5。三 crate 编译 exit 0、dead_code=0、analytics 76 passed。
   **PM 纠错**：原 brief 误判 B 为「加保留注释」，owner 取证叫停（ReviewEvent 有 production 构造、Ack 是真死变体），PM 复核确认后改为全部删除。

allow(dead_code) 定性结论：多数为有意保留（analytics 事件 schema 变体、RuntimeRestartGuard RAII Drop 守卫、LoadableToolSpec::Function serde 变体、cfg-gated 模块），不宜盲删；已确认过时的 2 处（ExecRequest 结构级、ReviewEvent 变体）与真死变体 ServerEvent::Ack 已处理。

磁盘：canonical debug target 多次增长（集成验证用）。PM 两次删 canonical target/debug（保留 release 供 Capsule 增量构建），各回收约 20G/4G。dev target 34G（owner 活跃 checkout，保留）。后续大构建前先看 df。

### 2026-12-04 重新交付安装态 Capsule dbd2dcfd（canonical f2628fa690）

安装态从 98adc66c（5d61867ca5）刷新到 dbd2dcfd28c5（sourceCommit f2628fa690），纳入第 19/20/21 清理 tranche。已请求重启并激活为 externalCurrent（previous 98adc66c 回滚）。验收：运行进程+app-server 来自新 artifact，codesign --deep --strict exit 0，release 构建（debug_assertions 计数 0），安装态真实 WS RPC 冒烟 thread/list+thread/read 成功，新进程仅 3 条 ERROR 均为既有环境问题。

磁盘清理（本轮）：incoming/ 下 14 个历史 capsule 残留（7.8G，current/previous 已在 artifacts 中活跃，incoming 副本无用）全部删除；canonical target/debug（9.3G）删除。两次回收使可用空间从 16GiB 回到 34GiB，支撑了 release capsule 构建。

### 2026-12-04 代码健康 tranche 第十二批（1 个）

22. `ed1cace5bd`（b1699984b9）：删两组同文件、无 cfg 门控、字节级完全相同的重复测试（-27）：tui markdown_render_tests 的 code_block_inside_unordered_list_item_multiple_lines（保留 code_block_multiple_lines_inside_unordered_list）、thread-service agents_md_tests 的 missing_morpheus_home_instructions_dir_is_ignored（保留 no_instruction_files_returns_none）。tui markdown 172 passed；thread-service agents_md 32 passed（owner checkout）。

测试去重收口结论（重要）：全仓「同文件 + 同 cfg 属性 + body 字节级相同」的重复测试扫描结果为 0。曾误判的两类均已证伪：
- context-manager normalize_adds_missing_output_for_function_call（#[cfg(not(debug_assertions))] release-only）vs ..._inserts_output（普通）：编译条件不同。
- hooks pre_tool_use vs post_tool_use 的 command_input_uses_request_tool_name：各有独立 command_input_json（参数类型 PreToolUseRequest vs PostToolUseRequest）与独立 CommandInput schema，测不同序列化路径，属平行覆盖。
- 跨 crate 同名同体测试（config vs config-types 等）为各 crate 独立实现的合理镜像。

教训：跨文件/跨模块同名同体测试多为平行实现覆盖，删前必须确认调用的是同一函数与同一 cfg 条件；脚本比对 body 时必须同时比对完整属性（含 cfg）。

### 2026-12-04 清理收口 + 环境整理

清理方向全量收口结论：
- 测试去重：全仓「同文件 + 同 cfg 属性 + body 字节级相同」重复测试 = 0。
- 死文件：脚本扫出的 210 个「未引用 .rs」全为误报（未解析 mod.rs 链式声明与内联 mod），不可信；改用真实编译警告为准。
- warning：只剩假阳性（install-context debug-only、workflow optional）、Windows-only（windows-sandbox-rs 5 条）、外部（proc-macro-error2、linker）。
- allow(dead_code)：多为有意保留（schema/RAII/serde/cfg-gated），过时的已清。

环境整理：删除 4 个历史 baseline/perf worktree（detached HEAD、clean、非固定 checkout）：/private/tmp/base-1a1ed2、/private/tmp/canon-base、~/.morpheus/wt-baseline-1a1ed9be、~/.morpheus/analysis-artifacts/deprefix-b5b6/perf-base，回收约 7G（28→35GiB）。worktree 列表现仅 canonical + 三个固定 dev checkout。

结论：行为保持的有界清理已无低风险高杠杆目标剩余；进一步仅剩大文件拆分（thread_read_activity_projection.rs 7200 行等，高风险）或功能级重构，需用户批准。

### 2026-12-04 代码健康 tranche 第十三批（1 个）

23. `9ff1d1c226`（477bfc5340）：rollout/src/list.rs（2752 行生产模块）原带 `#![allow(warnings, clippy::all)]` 整块关闭编译检查。移除后暴露 4 个真实 dead_code：删纯死 `Cursor::new`（无 id 版，生产用 new_with_id/From<StateAnchor>）与 `collect_files`（rollout 内 0 调用）；给仅测试用的 `read_head_summary`/`read_head_summary_accumulator` 加 `#[cfg(test)]`。+2/-28。cargo build -p rollout dead_code=0；cargo test -p rollout --lib 212 passed。

生产模块整块 allow(warnings/clippy::all) 全仓已清零：剩余 5 处（rollout/src/{tests,recorder_tests,state_db_tests,metadata_tests,session_index_tests}.rs）全部是 `#[cfg(test)]` 测试模块，合理保留。

### 2026-12-04 代码健康 tranche 第十四批（1 个）

24. `f1f764b9c6`（6d2f42b5d8）：收敛跨 crate 完全重复的 Windows 设备路径规范化。normalize_windows_device_path + is_windows_drive_absolute_path 在 utils-absolute-path 与 config 各一份、body 字节级相同；absolute-path 版本改 pub fn，config 删本地副本改为导入调用。+4/-30。config 531 passed、utils-absolute-path 25 passed；config 的 is_windows:bool 参数化测试不受影响。

跨 crate production 重复收口结论：dup_fns 扫描剩余项均为误报——request_typed 6 处是不同 impl 块（RemoteAppServerClient/RequestHandle 等）的多态实现；test_provider/capture/test_session_telemetry 为各测试模块私有夹具。生产级跨 crate 字节级重复已清（本轮 normalize_windows_device_path + 早期 build_plugin_injections 等）。

### 2026-12-04 模块边界核查 + 决策登记

模块边界（crate 依赖）核查：脚本检出 6 对 mutual deps，逐一核实全是「一侧 prod、另一侧 dev」或「双向 dev」（approval-service↔core-test-support、thread-service↔tool-service 双向 dev、cli prod→tui / tui dev→cli、core-test-support↔login、permissions-service-api prod→protocol / protocol dev→permissions-service-api）。dev-dependency 循环是合法测试依赖，不进入生产依赖图，无需修。无真实生产模块边界循环。

决策登记：用 manage_project_tasks request_decision 正式登记 746c1971（retry UI 实现确认，含落点/九态/App.tsx 捕获要点）与 2f0ce804（队列方向三选一），二者 needsDecision=true，等待用户拍板。

清理方向全量收口：生产整块 allow 已清、同条件重复测试已清、跨 crate 生产重复已清、过时 allow 已清、crate 级/模块级 allow 均合理、模块边界无真实循环、死文件脚本不可靠已弃用。剩余仅大文件拆分（高风险，需用户批准）。

### 2026-12-04 前端清理方向核查

前端（apps/root-worker-prototype，280 个 ts/tsx）取证结论：
- 测试 helper 重复（makeThread 15 处、makeTurn 5 处等）是各测试文件的定制 fixture，签名/参数各异，非字节级重复；收敛需统一签名，改动面大风险高，不适合有界 tranche。
- 31 个「导出但全仓无外部引用」符号：多为 type/interface（同文件用或作类型标注）或同文件内使用的值导出（CLIENT_PERFORMANCE_KEY/projectTaskTotal/contextInputValue/PROJECT_TASK_COLUMNS 均在自身文件内调用，只是多了 export）；formatDate/platformLanguages 是 i18n 模块有意公共 API（README 记录）。收窄收益极小。

结论：前端清理同样无低风险高杠杆目标。Rust + 前端两侧行为保持清理均已收口。

### 2026-12-04 安装态刷新到 bc8381a7（canonical 6d2f42b5d8）

安装态从 dbd2dcfd（f2628fa690）刷新到 bc8381a76f60（sourceCommit 6d2f42b5d8），纳入第 22/23/24 清理 tranche（同条件重复测试删除、rollout 整块 allow(warnings) 移除+死 helper 删除、跨 crate normalize_windows_device_path 去重）。已重启激活为 externalCurrent（previous dbd2dcfd 回滚）。验收：进程+app-server 来自新 artifact，codesign --deep --strict exit 0，release（debug_assertions 计数 0），安装态 WS RPC 冒烟 thread/list+thread/read 成功，新进程仅 3 条 ERROR 均为既有环境问题。

### 2026-12-04 清理边界最终确认

测试 helper 死代码扫描：脚本把 #[test] 函数本身误判为「未调用 helper」（测试函数由框架运行，不被直接调用），产生 924/903/940/496 个假阳性，不可靠，弃用。

行为保持清理已全量收口（Rust + 前端）：
- 生产整块 allow(warnings) 已清（rollout list.rs）
- 同条件同文件重复测试 = 0
- 跨 crate 生产字节级重复已清（normalize_windows_device_path 等）
- 过时 #[allow(dead_code)] 已清（ExecRequest/ReviewEvent/ServerEvent::Ack）
- crate/模块级 allow 均合理（测试/Windows/生成代码）
- 模块边界无真实生产循环（6 对 mutual deps 全是 dev-dep 合法循环）
- 死文件/未引用文件脚本不可靠（mod.rs 链式声明误报 210 个）；测试 helper 死代码脚本不可靠（#[test] 误报）
- 前端：测试 fixture 各文件定制签名、导出收窄收益极小

剩余仅大文件拆分（thread_read_activity_projection.rs 7200 行等，高风险，需用户批准）。

### 2026-12-04 真实回归修复 tranche（第 25）+ 既有失败分诊

25. `1ecddec71d`（dda2f1c422）：修复 prune 丢失首个 compaction tools 捕获的真实回归。任务 7c7f652f 结案（done）。
- 根因：prune_turns_impl 收集 CompactionTools 用 turns.iter().rev() 取最后，边界之后的 stale duplicate 顶替了 canonical 捕获。.rev() 由 7729bb6bf51(10-26) 引入（非 7d8ebb625f；后者只是 clone→move 并保留 rev）。
- 修复：新增 latest_context_compaction_turn_index + compaction_tools_fact（取最新 ContextCompaction turn 含之前的最后一个 CompactionTools，无边界回退整体最后）；impl 与 legacy clone reference 共用保 parity；boundary_fact 仍 rev、latest_compaction 仍 last 不变；move-based 未退化；新增语义测试覆盖 stale-before/boundary-adjacent/after-boundary。
- 验证：build_api_turns_from_rollout_items_tests 36 passed；app-server --lib 822 passed / 7 failed 全 pre-existing（4 已知 + 3 native_agent_role_for_resume 基线复现）；workspace build exit 0 无新增 warning。
- 教训：parity 测试若两侧共用同一 impl，无法发现共同语义错误；真实回归需语义测试。性能优化前应确认不改变语义。

既有失败分诊进展：7c7f652f 已结案（真实回归修复）。其余 3 个 todo（thread-service 分流①②③）仍待处理。

### 2026-12-04 代码健康 tranche 第十五批（1 个）

26. `8182fb1c27`（da472f58f3）：删 thread-service 测试构建暴露的 10 个测试专用死代码（FailPersistLiveThreadFactory + FailPersistLiveThread 整组、manager_tests 的 live_thread_snapshot_for_config/external_display_session_meta/external_display_turn_started/external_display_token_checkpoint/seed_provider_facts_thread/provider_facts_metadata/stored_source_string）+ 18 条孤立 import，纯删除 -286 行。thread-service --lib --no-run 0 dead_code；workspace build exit 0。owner 基线对比：全量 24 failed 与基线 dda2f1c422（1108/23）一致，1 个 5s 超时 flaky 单跑 3/3 通过证伪。

thread-service 既有失败分诊：全量 --lib 当前 24 failed（RUST_MIN_STACK=32MB 下），均在基线复现（pre-existing），非本轮引入。这些需逐条定性（fixture 过时 vs 真实缺陷），是任务卡 ab14389a/d9cb7172/3facea0a 的范围。

### 2026-12-04 thread-service 既有失败分诊（24 个）

全量 thread-service --lib（RUST_MIN_STACK=32MB）24 failed 均在基线 dda2f1c422 复现，pre-existing。按 panic 点分类：
- 3 个 rollback（runtime_features.rs:383/435/662）：均在 `Arc::get_mut(&mut sess).expect("session should not have additional references")` panic，sess 被额外 Arc 持有（fixture 在 session 生命周期演进后留下悬垂引用）——fixture 类，但修复需逐测试理解 session 持有链，工作量大。
- 4 个 guardian（guardian_internal_tests.rs:1499/1632 等）：assertion left==right，mock 时序/请求布局差异。
- 多个 request_permissions / shutdown / turn_flow：assertion 或 timeout，mock/fixture 时序类。
- 1 个 completed_agent_path_can_still_receive_followup_while_registered：5s 超时 flaky（单跑 3/3 通过）。

判断：这些是深水区 fixture/时序既有失败，非产品缺陷；逐个修复成本高、易引入新问题，且属「让旧测试变绿」而非 objective 要求的行为保持改进。本轮已从该批次挖出真正高价值项（prune 真实回归 + 10 个测试死代码）。剩余 24 个既有失败建议作为独立测试健康专项，需用户决定是否投入，不在无指引下逐个深挖。

### 2026-12-04 thread-service 24 既有失败 — rollback 组进一步取证

3 个 rollback 测试（runtime_features.rs:383/435/662）在测试**开头**就 `Arc::get_mut(&mut sess).expect(...)` 失败，说明 make_session_and_context_with_rx 返回时 session 已有第二个强引用。已核验：构造器无 spawn 持 session 的后台任务、无 Arc::clone(&session)；TurnContext.session 是 Weak（不增计数）；self_weak 是 Weak。第二个强引用来源需深入 Session 内部结构排查（可能某字段持有自身 Arc 或 fixture 隐式持有）。属深水区 fixture 问题，逐测试修复成本高。建议作为独立测试健康专项，需用户决定。

### 2026-12-04 rollback 组实证（Arc::get_mut 异常）

在 dev 临时给 thread_rollback_clears_history 加 Arc::strong_count 打印（已回滚）：运行输出 DBG strong_count=1 weak_count=2，但紧接着 Arc::get_mut(&mut sess) 仍返回 None 并 panic。strong=1 时 std Arc::get_mut 应返回 Some——此矛盾说明 Session 内部存在自引用/非标准持有机制（如 self_weak OnceLock 已 set 后的某种行为，或 sess 类型/持有链有特殊处理），是极深层 fixture 问题。继续深挖成本极高、非产品价值。结论：24 个既有失败需独立测试健康专项，已登记决策请用户定夺。

### 2026-12-04 安装态刷新到 6503bf5a（canonical da472f58f3）

安装态从 bc8381a7（6d2f42b5d8）刷新到 6503bf5a0ba8（sourceCommit da472f58f3），纳入 t25 prune 真实回归修复（运行时相关）+ t26 测试死代码删除。已重启激活为 externalCurrent（previous bc8381a7 回滚）。验收：进程+app-server 来自新 artifact，codesign --deep --strict exit 0，release（debug_assertions 0），安装态 WS RPC 冒烟 thread/list+thread/read 成功，ERROR 均为既有环境问题（含 models cache 空文件首次启动自愈）。构建前清理了 incoming 历史 capsule + dev incremental 腾空间（19GiB 成功从头编 release）。

### 2026-12-04 测试构建 dead_code 扫描扩展

- config-service --lib --no-run：无 dead_code 警告（已覆盖）。
- tui --lib --no-run：构建需从零编译 livekit-protocol 等大依赖，磁盘降到 9GiB 已中止（不适合作为常规取证手段）。前几轮已清理 config/apply-patch/rollout/thread-service 的测试死代码，主要 crate 已覆盖。
- 结论：测试构建 dead_code 清理已覆盖主要 crate；tui/app-server 全量测试构建代价过高（大依赖从零编译），不作为常规手段。

### 2026-12-04 目标 (1)(2) 源码实证核验（非记忆）

直接检查安装 capsule 对应源码（canonical da472f58f3 = 安装态 6503bf5a）：
- (1) item 时间戳方案 A：thread-history/src/basic_events.rs:326/344/370、tool_events.rs、lifecycle.rs 均用 item.set_created_at_ms_if_absent(Some(completed_at_ms))；app-server-protocol/src/protocol/item/thread_item.rs:797 的 set_created_at_ms_if_absent 实现 `value.filter(|v| *v > 0)`（非正值视为 unknown，不渲染 1970）+ `if slot.is_none()`（首次已知时间胜出）+ 覆盖所有 item 类型。方案 A 已真实实现。
- (2) schedule 写侧回归：protocol/src/subscriptions.rs 的 PersistedSubscription::Schedule 变体已去掉 skip_serializing（Fs/ProcessExit 仍有，属不同变体），带注释「must still round-trip」；file-subscription/src/registry.rs:428 restore 时 `Schedule { .. } => {}` 静默忽略（不重新插入、不计 active），注释「moved to client-owned MCP server」。Schedule round-trip + active 只看非 Schedule 均已实现。
- (4) 安装态 6503bf5a 已验收（进程/签名/release/RPC 冒烟）。

### 2026-12-04 小型 allow 清理取证

- linux-sandbox/src/landlock.rs:16 `#[allow(unused_imports)] use landlock::Access;`：Access 全 crate 0 使用（只有 AccessFs）。PM 临时移除后 cargo build -p linux-sandbox exit 0 无 unused 警告 → 确认过时。仅 1 行，收益小，记入待合并清单（可与其它小项一起做）。
- command-service/src/process_capture.rs:174 `#[allow(unused_mut)] let mut timed_out`：unix 下会被重新赋值（需 mut），非 unix 下不需要——是跨平台编译的有意处理，保留。
- linux-sandbox 测试构建无其它 dead_code。

### 2026-12-04 app-server request_processors 重复扫描

扫 app-server/src/request_processors/**，5 组同体函数：
- 3 组涉及 thread_processor_tests.rs（测试 helper 跨文件，收敛需共享 test-support，收益低）。
- 2 组 next_tick/remove 在 turn_projection_cache.rs 与 restart_history_cache.rs，但各操作自己独立的 clock/entries 字段，收敛需抽象共享状态结构（引入新抽象），违反「不引入新抽象」原则，保留。
结论：app-server request_processors 无低风险真重复。

### 2026-12-04 guardian 失败深入取证（潜在真实回归 vs fixture）

guardian_review_surfaces_responses_api_errors_in_rejection_reason：历史日志（跨 8b80b29b 等多个 commit）稳定失败为 assert_eq!(decision, Abort) vs 期望 Denied。
- 设计：approval_review_runtime.rs 中 GuardianReviewError::{PromptBuild,Session,Parse} → Denied（fail-closed，rationale 含错误信息）；Timeout→TimedOut；Cancelled→Abort。
- 测试 mock 返回 HTTP 400 invalid_request_error，应走 Completed(Err)/SessionFailed → GuardianReviewError::session → Denied。实得 Abort 说明错误被映射成 Cancelled。
- 测试带 skip_if_no_network!（仅 sandbox 网络禁用时 skip；本机有网会真跑）。
- 判断：可能是真实回归（400 错误被错误映射为取消而非 fail-closed Denied），也可能 mock/时序导致走了取消路径。需实际跑该测试（thread-service 测试构建重 3.5min）确认。属深水区，已记录证据，需用户决定是否投入确认+修复。

这批 guardian 失败（assert_eq decision）可能不止 fixture 问题，与 prune 类似可能是真实回归。但逐个确认需重构建，成本高。

### 2026-12-04 收口：guardian/rollback fixture 修复已合并（纠正上条误判）

PM 源码溯源纠正了上条「guardian 可能是真实回归」的猜测：
- `guardian_review_surfaces_responses_api_errors_in_rejection_reason` 的 Abort 不是 400 被误映射成 Cancelled，而是 **fixture 缺口**：测试走 `approval-service::review_approval_request` → `Session` 的 `ApprovalSessionCapability::run_review_session`（session_capability.rs 约 1614）首行 `if !approval_origin_active(turn)` 直接返回 `ReviewRuntimeError::Cancelled` → Abort。`approval_origin_active` 要求 `active_turn.tasks[sub_id]` 存在且 turn_context ptr_eq 且未取消；而 fixture `make_session_and_context_with_auth_config_home_and_rx` 的 `active_turn=Mutex::new(None)`、从不 add_task，故恒 false。与 prune 无关，非产品回归。
- 3 条 rollback（Arc::get_mut expect）同理：`Arc::get_mut` 在 weak_count>0 时返回 None 是 std 正确行为，fixture 已建 self_weak/turn.session weak 引用，故必然 None，非 bug。

修复 tranche（分支 fix/thread-service-fixture-active-turn-dev1，commit 8deced129c，merge 71f86bcebe）：纯测试 fixture，+113/-17，仅 guardian_internal_tests.rs（#![cfg(test)]）与 session/tests/runtime_features.rs（#[cfg(test)] mod tests）。guardian 新增 register_active_turn（start_task 注册永不结束任务）+ live-manager fixture 修死 AgentControl；rollback 改 owned Session 先 attach_thread_persistence 再建 weak。5 条测试全绿，cargo build -p thread-service exit=0。纯测试改动无需 Capsule 重建；已同步 dev/dev-2/dev-3 到 71f86bcebe。

剩余（归 3facea0a）：thread-service 另有 6 条 guardian 失败根因不同（3 条走 run_review_session_for_test 绕过 gate + 3 条 session::tests::guardian_tests mock 时序），未处理。

### 2026-12-04 analytics 死代码清理 + pending capsule

- 编译器实测（临时移除 analytics/src/events.rs 9 处 allow + `-W dead_code`）证 8 个未构造变体：FinalApprovalOutcome{ConfigAllowed,PolicyForbidden}、ToolItemTerminalStatus{Interrupted}、ToolItemFailureKind{ApprovalAborted,SandboxDenied,PolicyForbidden}。三枚举均 pub(crate)、仅 Serialize、无 Deserialize/match/外部引用。
- NotNeeded 经 PM 核实为活契约（path_and_lines.rs:513 构造、562 断言 "not_needed"），保留其 allow，不删。
- 合并 5d422440f3（merge ca3101bab6，单文件纯删 14 行 = 6 变体 + 8 处过时 allow，owner cargo check/build/test -p analytics exit=0 / 76 passed）。
- 状态：**已交付安装态**。canonical 构建经 fork cargo 重定向到共享 target ~/.cargo/targets/source_workspace-50c3ce8f（非孤儿）。误删其 debug+release 后磁盘 16G→162G，触发一次干净全量 release 构建。capsule ef6993e8（source 5d422440f3）：codesign --deep --strict 通过、app-server release（0 debug_assertions）、payload 内 app-server 305MB。request_runtime_restart 返回 aborted 但客户端已重启成功，control externalCurrent=ef6993e8、externalPrevious=6503bf5a、14 进程全来自 ef6993e8。安装态 WS RPC 冒烟（原始 WS 客户端）：handshake 101、initialize + thread/list 均返回 result。已删旧 incoming capsule-1796334691369。
- 教训：~/.cargo/targets/source_workspace-* 不是孤儿，fork cargo 会重定向 canonical 构建到它；删它等于清空热缓存，代价是一次全量 release 构建（~25min）。以后仅在其确无构建引用且磁盘极度紧张时清理，且须意识到重建成本。

### 2026-12-04 rollout deprecated 别名清理（pending capsule）

- 编译器+全仓 rg 实测：rollout/src 3 个 #[deprecated] 项零引用且 list 为 pub(crate)（非对外 API）：list.rs `ConversationItem`/`ConversationsPage` 两个 type alias、lib.rs `find_conversation_path_by_id_str` pub use 别名。底层 ThreadItem/ThreadsPage/find_thread_path_by_id_str 本体仍大量使用。
- 合并 74ee24045f（merge 996429fb94，纯删 9 行，owner cargo check/build -p rollout exit=0）。已同步 dev 三 checkout 到 74ee24045f。
- 状态：pending_capsule_delivery（零行为变化，随 retry UI 一起构建；当前 installed capsule 仍 ef6993e8/source 5d422440f3）。
- 附：command-service 探测发现 ToolError::Rejected(String) 的 payload 看似 never read，但实际经 fallback 的 `format!("{err:?}")`（Debug）消费，dead_code 忽略 Debug，故 allow 正确保留，非死代码。sandboxing 的 cfg_attr(not(test)) fn 确为仅测试使用，allow 正确。

### 2026-12-04 command_label 去重（pending capsule）

- 实测 thread-service/src/context/runtime_activity.rs:171 与 tool-service/src/domains/runtime_state.rs:373 两份字节级相同的私有 fn command_label（trim，>80 char 截断加 "..."），两 crate 均已依赖 utils-string。
- 合并 165cbdfbe0（merge 51e130945d）：utils-string 新增 pub fn command_label（体逐字一致），两处私有 fn 删除改 import，新增 4 单测（<=80/>80/trim/多字节 char）。owner check/build 三 crate exit=0、cargo test -p utils-string 22 passed。已同步 dev 三 checkout。
- 状态：pending_capsule_delivery（零行为变化，随 retry UI 一起构建；installed 仍 ef6993e8/source 5d422440f3）。
- 注：另有 emit_feedback_auth_recovery_tags、resolve_windows_sandbox_mode 等同体对，但属不同 crate 的独立平行实现（跨 crate 镜像），收敛需共享状态/依赖调整，收益低，暂不做。

### 2026-12-04 windows sandbox 解析去重（pending capsule）

- 实测 config/src/runtime/mod.rs 与 sandboxing/src/windows_sandbox.rs 的 resolve_windows_sandbox_mode / _private_desktop / legacy_windows_sandbox_keys_present / legacy_windows_sandbox_mode 字节级相同（仅 visibility 差异）。
- 关键依赖事实纠正：config 的 crate 包名是 `config-service`（workspace Cargo.toml: `config-service = { path = "config" }`），sandboxing 正常依赖 config-service；因此 config→sandboxing 会成环（实测 cargo metadata EXIT=101 cyclic）。config-toml 无 config/sandboxing 依赖，是正确下沉层。
- 合并 007323a9af（merge 677b7147ce，+89/-143）：config-toml 唯一实现 4 个 fn，config 与 sandboxing 均改调 config_toml::，sandboxing/src/lib.rs:30-33 仍再导出，外部 sandboxing::resolve_* 路径不变。owner build 三 crate 0 warning、test sandboxing 53/config-service 531+2/config-toml 5 passed。已同步 dev 三 checkout。
- 状态：pending_capsule_delivery（行为保持，随 retry UI 一起构建；installed 仍 ef6993e8/source 5d422440f3）。

### 2026-12-04 四项清理批量 Capsule 交付（已安装生效）

- 把 4 个 pending 清理 tranche（analytics 死枚举、rollout deprecated 别名、command_label 去重、windows-sandbox 解析去重）合并后 HEAD=007323a9af，增量 release 构建（~9min cargo + dsymutil + codesign）。
- capsule `3ee759e5`（source 007323a9af）：codesign --deep --strict 通过、app-server release（0 debug_assertions）、305MB。
- request_runtime_restart 返回 aborted 但客户端已重启：control externalCurrent=3ee759e5、externalPrevious=ef6993e8（回滚保留）、12 进程全部来自 3ee759e5。安装态 WS RPC 冒烟：handshake 101、initialize + thread/list 返回 result。旧 incoming capsule 已清理。
- 结论：4 个行为保持清理全部已安装生效，installed 与 canonical HEAD(007323a9af) 一致。

### 2026-12-04 tui 过时 dead_code allow 清理（pending capsule）

- tui/src/custom_terminal.rs:458 pub fn get_cursor_position 带 #[allow(dead_code)]，但实际被 tui.rs:916（pending_viewport_area，从 tui.rs:760 draw 可达）调用；Terminal<B> 无含该方法的 trait（仅固有方法），调用确解析到它。PM 临时删该 allow 后 cargo check -p tui EXIT=0 无任何 dead_code 警告 → allow 过时。
- 合并 e678243dd1（merge d626790237，纯删 1 行）。owner check/build -p tui exit=0 无 dead_code 警告。已同步 dev 三 checkout。
- 状态：pending_capsule_delivery（零行为变化，随 retry UI 一起构建；installed 仍 3ee759e5/source 007323a9af）。

### 2026-12-07 01:2x 功能收口 + Capsule 交付（installed effective）

- canonical 收口：T31 协议 source（`ea44b99445` + `2299b782b5`）、T34 openai-backend-client 死 Cloud Tasks API（`a1d19174bf`）、T32 待发送输入设计稿（`390658dda8`）、T30 body 超限死循环（`b3ee483f94`）。全部经固定 reviewer PASS + 分支 CI 双绿后 `merge --no-ff`。
- T30 根因：非 staged compact 失败后把 compact prompt control item 留在 history，下一次 pre-sampling compact 再追加一份 → body 每次 +2531 字节。修复=按 prompt 精确删除控制项（staged 路径排除）、所有 size 失败走 `mark_terminal_handoff`、pre-sampling 终态失败把用户消息按正常用户轮记录（`TurnAborted` 单独分支不记录）、同类终态错误 3 次熔断。
- Capsule：`pnpm run package:root-worker-prototype:mac:capsule`（release 23m42s）→ `sha256:371497b5…`，sourceCommit `8fb6fc69c2`，288 entries，codesign `--deep --strict` exit 0，app-server 299MB。首次 `request_runtime_restart` 只重启了旧 capsule；用 `MorpheusLauncher select-candidate` 选中新 capsule 后再次 restart 才生效（教训：request_runtime_restart 只重启「已选中」的 capsule，构建后必须先 select）。
- 安装态验收：control current=`371497b5`、externalPrevious=`2a25e137`（可回滚）；全部进程来自新 artifact；app-server 含 T31 标记（`external_app` 13、`McpInput` 20）、T34 端点零命中、T30 错误文案在位；前端 bundle 含 `retryRowState`/`RetryAttempt`/`scope`（T28）；App UI 正常（7 项目侧栏 + 目标面板）；近 30min `pre-sampling compact` 刷屏 0 条、新 ERROR 0（仅 4 条既有本地 ollama 刷新失败）。
- CI 平台事实：main 上 push 不触发 run（普通 commit 与 merge commit 都实测过），`branches: ['!main']` 已移除也无效，`submit` 事件写法同样无效。两次试验性改动 `e3d6858472`/`34ad0c2cb6` 与探针 `8fb6fc69c2` 已全部 revert，main 树与 `b3ee483f94` 逐字节一致（`git diff b3ee483f94..HEAD` 为空）。已记入 user-preferences。
- 在跑：T31-② 入站 MCP input 对话投影（owner_dev，分支 `chore/display-mcp-input`，head `b9389136a4`，reviewer PASS，CI `1267733656322` 双绿 + `1267761018882` 绿），owner 正在补删 reviewer 指出的死字段/CSS 增量。
- 待用户决策：T32 队列设计稿的 idle 假设在运行时不可达（重试期 task 仍在，`handlers.rs` 先 `steer_input` 成功 → 进 `turn_state.pending_input`），已 `request_decision`（A 改投影 turn pending 并另做 storyboard / B 维持 idle-only / C 只留设计）。

### 2026-12-04 三项清理批量 Capsule 交付（已安装生效）

- 把 tui 过时 allow、config 冗余测试、utils-string 死 API 三项 pending 清理（HEAD=9d011dd335）增量构建 capsule `477a60f5`（source 9d011dd335）：codesign --deep --strict 通过、app-server release（0 debug_assertions）、305MB。
- request_runtime_restart 返回 aborted 但客户端已重启：control externalCurrent=477a60f5、externalPrevious=3ee759e5（回滚保留）、12 进程全部来自 477a60f5。安装态 WS RPC 冒烟：handshake 101、thread/list 返回 result。旧 incoming capsule 已清理。
- 结论：三项行为保持清理已安装生效，installed 与 canonical HEAD(9d011dd335) 一致。

### 2026-12-04 utils-cli 死公共 API 删除（pending capsule）

- utils/cli/src/config_override.rs 的 pub fn apply_on_value 全仓（含测试）0 调用；其私有 helper apply_single_override 仅被它调用。CliConfigOverrides 仍被广泛使用但只用 parse_overrides/prepend_root_overrides。canonicalize_override_key（parse_overrides 用）与 toml::Value（parse_toml_value 用）保留。
- 合并 7a3540d606（merge 4eff01ce33，+1/-57：删 2 函数 + 修正过时模块 doc）。owner check/build -p utils-cli exit=0、test 16 passed。已同步 dev 三 checkout。
- 状态：pending_capsule_delivery（零行为变化，随 retry UI 一起构建；installed 仍 477a60f5/source 9d011dd335）。

### 2026-12-04 utils-cli 清理 Capsule 交付（已安装生效）

- utils-cli 死 API 清理（HEAD=7a3540d606）增量构建 capsule `0d4c9c8e`（source 7a3540d606）：codesign --deep --strict 通过、app-server release（0 debug_assertions）。
- request_runtime_restart 返回 aborted 但客户端已重启：control externalCurrent=0d4c9c8e、externalPrevious=477a60f5（回滚保留）、12 进程全部来自 0d4c9c8e。安装态 WS RPC 冒烟：handshake 101、thread/list 返回 result。旧 incoming capsule 已清理。
- 结论：installed 与 canonical HEAD(7a3540d606) 一致。注：本次构建 dsymutil 阶段异常慢（~4min CPU 写 893M dSYM），属已知 debug-symbol 步骤。

### 2026-12-04 turn-items 死公共 API 删除（pending capsule）

- turn-items/src/remote_compaction.rs 的 pub fn build_compact_request_log_data + pub struct CompactRequestLogData 仅被 lib.rs 再导出，全仓（含 hooks/thread-service 消费 crate、含测试）0 调用；remote_compaction.rs 其它 fn 仍用，文件保留。
- 合并 1c1a6c9fec（merge 20d2b46e01，纯删 26 行 = fn + struct + 2 pub use + 孤立 import）。owner check/build 三 crate exit=0、test turn-items 53 passed。已同步 dev 三 checkout。
- 状态：pending_capsule_delivery（零行为变化，随 retry UI 一起构建；installed 仍 0d4c9c8e/source 7a3540d606）。

### 2026-12-04 state db filename 可见性收窄（pending capsule）

- state/src/runtime.rs 的 pub fn logs_db_filename()/state_db_filename() 仅被同文件 *_path 使用；state/src/lib.rs 的 pub use 后无任何外部调用（10 个消费 crate 0 引用）。state_db_path/logs_db_path 外部有调用，保留 pub。
- 合并 90d2fd5299（merge f1cdabea7b，+2/-4：删 2 行 pub use、2 fn 改私有）。owner check/build -p state/thread-service/rollout exit=0、test state 179+1 passed。已同步 dev 三 checkout。
- 状态：pending_capsule_delivery（零行为变化，随 retry UI 一起构建；installed 仍 0d4c9c8e/source 7a3540d606）。
- 注：tui 其余 allow 多为 Windows/linux/test cfg 门控（合法）；一次 RUSTFLAGS='-W dead_code' 全量探测因改 RUSTFLAGS 触发从零重编译、成本高，改用单点 plain cargo check 验证。tui 无热缓存，全量 dead_code 扫描不划算。

### 2026-12-04 死公共 API 批量 cluster（doing）

- 全 crate `pub fn` 批量扫描（total==1 即仅定义处）产出 5 个候选 crate；逐一复核后确认 11 个符号全仓含测试 0 引用，且 5 个 crate 均无 publish 标记（内部 crate，删除安全）：
  - agent-identity/src/lib.rs 8 项：public_key_ssh_from_private_key_pkcs8_base64、verifying_key_from_private_key_pkcs8_base64、curve25519_secret_key_from_private_key_pkcs8_base64、agent_registration_url、agent_identity_biscuit_url、agent_identity_request_id、build_abom、仅被 build_abom 用的 pub struct AgentBillOfMaterials。
  - app-server-protocol：PermissionProfileSelectionParams::into_id、macro 生成的 ServerNotification::to_params。
  - config-types：UriBasedFileOpener::get_scheme（枚举本身广泛使用，只删 impl 块）。
  - apply-patch：new_add_for_test（doc 写“exclusively for testing”，实际无测试使用）。
- 必须保留：agent-identity 的 VerifyingKey/Curve25519SecretKey/URL_SAFE_NO_PAD/protocol 依赖；app-server-protocol 的 TryFrom<JSONRPCNotification>、PermissionProfileSelectionParams 的 new/From/Serialize/Deserialize；apply-patch 的 ApplyPatchAction。
- 连带清理：agent-identity 的 `use protocol::protocol::SessionSource;` 删除后变 unused。
- 任务 9592f643-9f9c-472b-ba81-45cc6d3b5524（doing）；派 owner_dev 到 dev-1，分支 chore/drop-dead-pub-api-batch，基于 90d2fd5299。

### 2026-12-04 第一批已合并 + 后续三批并行

- 第一批 9592f643 已合并 canonical `f898c6a5ba`（merge --no-ff 6a485b156b，5 文件 -115/+0，纯删 11 符号）。PM 独立核验 committed diff 与 brief 一致、保留项逐字节未变；canonical 侧 `cargo check -p agent-identity -p app-server-protocol -p config-types -p apply-patch -p login -p app-server` EXIT=0。已 ff 同步 dev-2/dev-3 与 dev-1。标记 pending_capsule_delivery。
- 并行派发三批（均基于 f898c6a5ba，纯删 0 引用符号）：
  - `a4f5cab0` → owner_dev_2 / dev-2，分支 chore/drop-dead-api-batch-2：McpServerRefreshParams、ApprovalServiceFutureStatic、APPLY_PATCH_TOOL_INSTRUCTIONS（连带删 md 文件与 BUILD.bazel 的 exports_files/compile_data 条目）。
  - `9e21d6b8` → owner_dev_3 / dev-3，分支 chore/tui-dead-code-allows：12 处过时 `allow(dead_code)` 删除 + textarea `update_named_element_by_id` 改 `cfg_attr(target_os="linux")` + 修复 app_event.rs:745-746 悬空 doc/孤立 attribute（全仓唯一此模式）。
  - `22ff9a13` → owner_dev / dev-1，分支 chore/drop-dead-api-batch-3：protocol 5 项（explicit_path_entries、get_subscriptions、image_attachment_id、is_protected_metadata_directory_name、text_content_mut）+ connectors-api `accessible` 整模块 + feedback save_to_temp_file + mcp-service-api enabled_for + model-service-api unique_by_attachment_id。
- 扫描方法与结论：全 crate `pub fn`/`pub struct|enum|const|type|trait` 统计（total==1 即仅定义处）→ 再人工核对保留项/生成代码/平台门控；`config/src/remote_loader/proto/*.rs` 是 prost 生成文件，其 as_str_name/from_str_name 不可删。
- 设计目录 `.morpheus/design/queue-pending-input/` 只有 assets、无 review.html，属未完成稿，暂不动；任务 2f0ce804 仍待用户决策。

### 2026-12-04 六批清理全部合并 + Capsule 交付生效

- canonical HEAD 依次推进：`f898c6a5ba`（第一批 11 符号）→ `a42e856c80`（第三批 protocol 5 项 + connectors-api accessible 整模块 + feedback/mcp-service-api/model-service-api，含 owner 连带删 FeedbackSnapshot::as_bytes 并改测试读同模块私有字段）→ `bbd159ba48`（第二批 McpServerRefreshParams/ApprovalServiceFutureStatic/APPLY_PATCH_TOOL_INSTRUCTIONS + md + BUILD.bazel 条目）→ `1e95f54e1e`（tui 12 处过时 allow + textarea cfg_attr 收窄 + app_event.rs 悬空 doc/孤立 attribute 缺陷修复）→ `b5441e4caa`（第四批 otel 4 + openai-backend-client 2 + network-proxy/permissions-service-api/turn-items/tui/windows-sandbox 各 1-2）。
- 每批 PM 均独立核验 committed diff 与 brief 一致、保留项未动，并在 canonical 跑 cargo check；三 dev checkout 全部 ff 同步到 `b5441e4caa`。
- 完整 Runtime Capsule 构建（12m release）成功：releaseId `677c6c3d…`、sourceCommit `b5441e4caa`。安装态验收：codesign --deep --strict 通过、app-server 292M release（debug_assertions 0）、control externalCurrent=`677c6c3d…`、externalPrevious=`0d4c9c8e…`（回滚保留）、运行进程全部来自 677c6c3d、WS RPC 冒烟 handshake 101 + thread/list OK。旧 incoming 已清理。
- 结论：6 批零行为变化清理（累计约 -700 行死代码）全部已安装生效，installed 与 canonical HEAD 一致。
- 待办观察：owner_dev_2 在 dev-2 checkout 调用 manage_project_tasks 返回 taskNotFound（面板项目归属随 cwd 变化），本批由 PM 代记；后续需确认 dev checkout 下的面板归属规则。

### 2026-12-04 PM 核验失误与纠正（tui dead_code allow）

- 事实：tui 清理批次里我判定 `AppCommand::Shutdown`、`RestoreMode::Full`、`RtOptions` impl 的 allow 过时，依据是 `rg` 找到调用点。但这些命中全部是 **pattern match**（`matches!`、`match` 分支）而非构造/调用，`cargo check` 仍报 dead_code。owner_dev_3 在合并后自行 `cargo check -p tui` 发现并提交修正 `12bdcfddf5`（恢复 3 处 allow），PM 已 ff 合并。
- 教训（已写入判断准则）：dead_code 判定必须靠编译器（`cargo check` 的 warning 增删）验证，不能靠 grep 命中数。pattern match 不算“使用”。
- 影响：Capsule `677c6c3d`（sourceCommit `b5441e4caa`）含这 3 条新增 dead_code warning，但**无行为差异**（纯 warning）。修正已进 canonical `12bdcfddf5`，将在下一批 Capsule 交付中生效。

### 2026-12-04 第五批死类型/常量删除（pending capsule）

- 合并 `6df3708650`（merge --no-ff e09a87c473，11 文件 -119/+0）：collaboration-mode-templates 的 EXECUTE/PAIR_PROGRAMMING 常量 + execute.md/pair_programming.md、jsonrpc-types 的 JSONRPC_VERSION、protocol 的 ClientVersion/ConversationPathResponseEvent/ShellCommandToolCallParams/StreamInfoEvent/ThreadContextUsageCategory/USER_INSTRUCTIONS_OPEN_TAG/CLOSE_TAG、thread-service 的 pub type ThreadToolServiceApi。
- 保留核验：PLAN/DEFAULT、ENVIRONMENT_CONTEXT/APPS/SKILLS/PLUGINS tag 常量、ThreadContextUsageCategoryBreakdown、pub(crate) ToolServiceApi。
- 验证：owner check 4 crate before/after 均 0 warning；app-server-protocol 241 passed（schema 无漂移）；jsonrpc-types+protocol 260 passed；PM 在 canonical 复跑 cargo check 6 crate EXIT=0 无新增 warning。已 ff 同步 dev 三 checkout。
- 状态：pending_capsule_delivery（installed 仍 677c6c3d/source b5441e4caa）。

### 2026-12-04 Capsule e4ec3f84 交付生效（含 tui 修正 + 第五批）

- 构建成功：releaseId `e4ec3f84…`、sourceCommit `6df3708650`；codesign --deep --strict 通过、app-server 292M release（debug_assertions 0）。
- 安装态验收：control externalCurrent=`e4ec3f84…`、externalPrevious=`677c6c3d…`、9 个运行进程全部来自 e4ec3f84、WS RPC handshake 101 + thread/list OK、app-ui URL 指向 e4ec3f84 且界面渲染正常。旧 incoming 已清理，磁盘 122GiB 可用。
- 结论：tui 3 条 dead_code warning 修正与第五批死类型删除均已安装生效，installed 与 canonical HEAD(6df3708650) 一致。

### 2026-12-04 第六批（unused import）+ 第七批（test-only dead code）

- `f31f835d82`（merge 3cbf761676，12 文件 -54）：删除全 workspace 54 处 unused import（app-server 测试 42 + thread-store-api 7 + model-service/code-mode/tool-service/agent-identity/agent-identity-api 各 1）。
- `3b58fdbff8`（merge 0f6c85d958，13 文件 +6/-579）：删除 30 处 test-only dead code，含 plugin_install.rs/plugin_read.rs 各一整套重复 helper（AppsServerState、McpServer、start_apps_server、list_directory_connectors、connector_tool、write_connectors_config）+ 各 25 个孤立 import；thread_status.rs 的 RestartExit::ManualStop 变体及全部匹配臂。
- 合并冲突：两批都在 turn_processor.rs 删了同一处 import；PM 判定 UserInput/TurnRequestProcessor 均无使用者，两行全删。
- 保留项：file-subscription::subscription_entry 是 `#[cfg(not(test))]` 生产分支使用的 test-build 假阳性，保留。
- canonical `cargo check --workspace --all-targets`：EXIT=0、error 0、unused import 0（基线 54）、dead code 30→1（仅上述假阳性）、总 warning 108→16。
- 状态：pending_capsule_delivery（installed 仍 e4ec3f84/source 6df3708650）。

### 2026-12-04 第八/九批（lint 噪音 + 去重）+ Capsule e975a997 交付生效

- `2338897169`（merge 5000197bb4，4 文件 +12/-12）：supervisor.rs 去嵌套 unsafe + 3 处 macro 前 `///`→`//`。
- `dfe5909288`（merge be51131669，listing.rs +46/-92）：两个 `#[test]` 内逐字相同的 45 行 `turn_context` helper 提升到 `mod tests` 顶层共享。owner_dev_2 的 followup 工具连续失败导致固定 reviewer 未收到，PM 另派独立 code-review agent 只读审查并 PASS（两份旧副本 diff 为空、新 helper 除 dedent 外逐字等价、剥离 helper 后 5111 行完全一致、+46/-92 与预期一致）。
- canonical `cargo check --workspace --all-targets`：error 0、unused import 0、dead code 1（已知假阳性）、unnecessary unsafe 1→0、unused doc comment 3→0、总 warning 16→8。
- Capsule `e975a997`（sourceCommit dfe5909288）构建成功：codesign --deep --strict 通过、app-server 292M release（debug_assertions 0）、control externalCurrent=e975a997 / externalPrevious=e4ec3f84、9 进程全来自 e975a997、WS RPC + app-ui 验收通过。
- 状态：installed 与 canonical HEAD 一致。磁盘 80GiB 可用（仍 >50G 阈值）；主要占用为 fork cargo 热缓存 source_workspace-50c3ce8f 66G + shared-deps 30G，属可再生但删除需全量重编译，暂保留。
- 工具问题记录：owner_dev_2 所在 thread 的 followup_task 会把 content 数组二次编码成字符串导致失败（约 25 次），append_progress 也报 taskNotFound；该 thread 需重建或排查。

### 2026-12-04 目标收口（用户决定：retry UI 不在本次范围）

- 用户指示：在跑的代码清理完成后即完成目标。
- 已完成并安装态交付：(1) item 时间戳方案 A（后端 `set_created_at_ms_if_absent` 的 `>0` 过滤 + `event_item_projection` 落 started/completed；客户端 `formatItemTimestamp` 用 `createdAtMs ?? completedAtMs ?? startedAtMs`，turn 回退）；(2) schedule 写侧回归（`PersistedSubscription::Schedule` 去掉 `skip_serializing`，round-trip 测试，restore 忽略 Schedule）；(4) 完整 Capsule 构建/重启/安装态验收（installed `e975a997`，sourceCommit `dfe5909288`）。
- (3) retry UI 内联改版：**用户决定本次不实现**，任务 746c1971 保持未实现状态（设计稿与 reviewer PASS 保留，落点分析就绪），已从本次目标范围移出。
- 清理阶段成果：合并 9 批零行为变化 tranche（死公共 API 约 25 项、死类型/常量 11 项、54 unused import、30 test-only 死代码、4 条 lint 噪音、turn_context 去重、tui 过时 allow 等），累计约 -1400 行；`cargo check --workspace --all-targets` error 0、unused import 0、dead code 1（已知假阳性）、warning 108→8。

### 2026-12-04 config 冗余 hook 测试删除（pending capsule）

- config/src/hook_config.rs 是 config-types 类型的纯 re-export 壳；其 hooks_tests.rs 的 6 个测试与 config-types/src/hooks_tests.rs 同名测试覆盖相同（5 个逐字节相同，第 6 个 hooks_toml_deserializes_inline_events_and_state_map 仅 super::HookStateToml vs 裸 HookStateToml 路径限定差异，同一类型语义等价）。
- 合并 573a8c545b（merge 2d05a2b34f，删整文件 240 行 + mod 声明 4 行 = -244）。owner check/build -p config-service/config-types exit=0；test config-service 525+2（少 6 对应删除）、config-types 34 passed 含 6 项。已同步 dev 三 checkout。
- 状态：pending_capsule_delivery（零产品行为变化，随 retry UI 一起构建；installed 仍 3ee759e5/source 007323a9af）。

### 2026-12-04 utils-string 死公共 API 删除（pending capsule）

- utils/string/src/lib.rs 的 pub fn find_uuids（及私有 is_uuid_bytes/is_hex_range）全仓除自身定义与测试外 0 调用；utils-string 其它 pub fn 均有外部调用。
- 合并 9d011dd335（merge aaf3e3ae46，纯删 67 行 = 3 函数 + 3 测试 + 孤立 use）。owner check/build -p utils-string exit=0、test 19 passed（少 3）。已同步 dev 三 checkout。
- 状态：pending_capsule_delivery（零行为变化，随 retry UI 一起构建；installed 仍 3ee759e5/source 007323a9af）。
