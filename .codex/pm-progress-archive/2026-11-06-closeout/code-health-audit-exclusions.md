# 清理审计排除项（2026-11-07）

持续清理 goal 首轮审计不以删除行数代替收益。以下路径已调查，
当前没有足够的无行为变化删除证据；下轮不要无新证据重复调查。

- 前端 androidConnectionPayload 承担扫码/JSON/URI 外部输入校验；
  runConfig fallback 涉及模型远端 availability；sendMessageFlow catch/rethrow
  承担 pendingAttempt 释放及 accepted 后防重复，不作为冗余防御删除。
- app-server elicitation/dynamic tools 的 turnTransition 分别是 return、
  Cancel 或 Decline；permissions 和 auth refresh 有独立安全/typed 错误语义。
  不统一成万能 fallback，不删除外部 JSON 校验。
- model-service compact_client/memories_client 已共享 EndpointSession 的
  auth/telemetry。不同 endpoint DTO、文案及 compact 独有 reasoning shaping
  有真实语义，少量 decode 包装不值得新增泛型 mini-client，ApiError::Stream
  分类涉及恢复，不混进本轮重构。
- config-service layer_io/macos 已共享 strict_config 唯一解析核心。
  Path/DisplayName 诊断来源、span、相对路径 base 和 strict opt-in 不同，
  不用额外模式参数搬动少量包装。
- managed_features 显式 root/profile 冲突检查与合并 defaults/profile/legacy/
  overrides 后的 effective 校验是不同边界；必须保留来源及错误顺序。
- config-toml config_lock 的 read 和 validate_replay 是两个独立 public 入口，
  后者的 expected/actual 不保证由 read 产生；metadata shape 已共用核心，
  不可移除任一入口的校验。

dev2 为只读审计，无 Cargo、源码改动或空提交。前端和后端审计分别晋升
user-input display ownership 与 MCP runtime gate 两个独立 tranche。

Launcher 单独根因：Host 受控 exit0，但 supervisor 只按 release 变化判断
handoff；同 release 会误记 unexpected 并 backoff 自动恢复。真实异常 exit0
必须仍保留诊断。专用退出码方案尚未实现：当前在线 producer 不升级稳定
外壳，完整 App/DMG 安装与旧 Launcher 会话退出不在当前交付范围。
新旧 Launcher/payload/previous/Seed 需要完整兼容矩阵，不能仅更新 Capsule
宣称修复已生效。暂记 blocked_stable_shell_delivery。
