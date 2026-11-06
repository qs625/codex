# 代码清理第二批交付（2026-11-07）

## 实现与验证

- `29be42a07835c4491b4aedcba48223aae874e470` / merge `9a793c28c`：
  tool-service lib.rs 与 domains/mod.rs 删除 DirectToolRoute enum/helper
  及过时 legacy router 注释，dispatch 只 classify 一次。Workflow early
  return、普通 domain 优先级、code-mode/extension 条件及 unknown Fatal
  文案/传播不变。生产 +2/-22，无新抽象或状态。
  固定 reviewer PASS；真实进程
  `single_domain_routing_preserves_workflow_function_and_unknown_dispatch`
  1 test / workflow_list、update_plan、unknown 三 case PASS，检查真实模型
  function_call_output 及 unknown 不 resample。既有
  `code_mode_exec_plan_sorts_namespaced_tools_after_plain_tools` PASS
  （是 spec 排序测试，不冒称 dispatch 覆盖）；debug app-server PASS。
  一次误写 Cargo target 在测试执行前被拒，纠正为 `--test all` 后执行通过。
- `a7c1995dae47263ba9e4fd5ae192e54721a4a69a` / merge
  `617e5c9bb208c212052207b8df100f873a9f42f5`：
  生产仅 ops.rs 删除 submit_core_op 的 7 行 loaded preflight，保留
  external provider 优先门禁、command owner get_thread/submit 和
  ThreadNotFound 映射。额外 trace 读取只读，无 Result/业务副作用。
  增强现有 compaction 测试，没有新 fake 框架。
  固定 reviewer PASS；以下 app-server `--test all` 精确用例各 1/1 PASS：
  `suite::compaction::thread_compact_start_triggers_compaction_and_returns_empty_response`、
  `suite::compaction::thread_compact_start_rejects_unknown_and_cold_thread_ids`、
  `suite::turn_start::external_root::external_root_rejects_native_only_active_ops`、
  `suite::turn_start::external_root::persisted_external_root_rejects_thread_processor_core_ops_without_restore`。
  debug app-server PASS。正常只有一次模型请求，missing/cold 完整错误
  -32600/thread not found:id/data=None 且零 responses；external 无 restore。
  internal 拒绝由未改 native map 调用链审查证明，不冒称新增进程专项覆盖。

两项均先 review 再 Cargo，diff check PASS，仅既有 linker/future-incompat
提醒。无 schema/配置/数据迁移，各可单 commit revert。

## 安装态

canonical 完整 producer 及候选/安装签名 deep/strict PASS。release
`sha256:b9a6a444a1e8f224875f7243c0183dad0c7567ca2bf11de1c393d2911f263904`，
source `617e5c9bb208c212052207b8df100f873a9f42f5`；
current/selected/directChild 一致。control 548484，Launcher 22263，
payload 57249，app-server 57273 parent 57249，lastDiagnostic=None。
实际进程路径属于该 Capsule；app-server manifest SHA256 实测一致：
`7bd400702a7cbe10b80d087138e93dba0d001f0c386ae4b1fa656a12aac54a9a`。

真实 Electron CDP9222 指向 b9a6a444，console errors/warnings=0。
安装后 exec 普通工具与只读 workflow_list 均返回成功（registry/diagnostics
正常），原 objective 通过 get_goal 确认 active，/self 恢复继续执行。
unknown Fatal 在隔离真实进程测试覆盖，不在用户当前 turn 故意触发。
本次不同 release 切换，不宣称修复已挂起的 same-release Launcher 诊断。

六个 Done 线程完整 durable status 及计数与重启前完全相等：

| 线程 | task_started | user_message | turn_aborted |
| --- | ---: | ---: | ---: |
| owner_dev | 8 | 1 | 0 |
| owner_dev/reviewer | 5 | 1 | 0 |
| owner_dev_2 | 2 | 0 | 0 |
| owner_dev_2/reviewer | 19 | 1 | 0 |
| owner_dev_3 | 12 | 3 | 0 |
| owner_dev_3/reviewer | 11 | 1 | 0 |

基线仅使用非 archived 唯一路径对应的真实 id；比较按捕获 id 完成，
没有向六线程发送验证输入或改写数据库。旧 archived 同路径记录不计入。
现场 `/tmp/morpheus-code-health-batch-two-{capsule,before,after}.json`。
