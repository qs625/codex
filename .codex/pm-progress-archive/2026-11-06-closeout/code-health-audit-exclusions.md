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

第二轮前端 event 投影审计（基线 d7a9cd518，固定 dev）：

- thread.ts mergeThreadSnapshot 在 incoming snapshot 归一化之后，对
  existing+incoming 合成事实再次归一化，两个输入不同；增量
  updateThreadTurn/item 也独立依赖 compaction normalizer，不能直接删除。
  不引入 normalized 标记、并行 cache 或 normalized/raw 双入口隐式前置条件。
- active command overlay/tail 两处 running selector 可局部复用数组，但
  selector 的 last-id 去重与状态过滤、exit notification pruning、
  legacy placeholder/compact boundary/entry equality 各有职责。
  一次 filter 的局部消除不足以建立高杠杆 tranche，不夸大性能收益。
- conversation collectConversationProjectionFacts 预扫描需要完整 history 的
  canonical tool、compaction、command facts；timeline 单 pass 无法在不新增
  回填/cache 的情况下保持未来事实影响早先展示的语义，不盲合遍历。

本轮 NO-GO，无实现/测试。后续只有实际 profile 或复现证明热点时，再用
performance skill 测量；不是永久禁止优化这些区域。

第二轮后端审计（基线 d7a9cd518）：

- Apps processor 仍消费 thread-scoped Feature::Apps；Catalog 使用按请求
  Config 重建 provider deps/auth/attestation 的模型服务路径，startup cwd/
  home 与 latest config 来源不同；CommandExec 仍使用 terminal 执行和策略。
  不为删字段丢失来源，不为单 caller 新造接口。
- Thread processor submit_core_op 的 loaded preflight 可能可删，但 inspection
  仍承担 instruction sources、unsubscribe typed状态及 listing/start；
  当前不扩大到恢复热点。Workflow discovery 仍依赖 cwd config layers，
  Feedback 已有窄 runtime，各自有真实职责。
- thread-service direct/model 与 code-mode 调用已共享 dispatch authority，
  输出分别为 ResponseItem 与 JS JSON；quarantine 与业务参数错误不是同一层。
  function_arguments 管payload兼容，domain parser管DTO；cwd环境预解析和
  带AbsolutePath guard完整解析有先后依赖，legacy shell_command仍有caller。
  runtime_state display保真与strict EmptyArgs承担不同职责；extension宽容
  hook投影不能代替执行校验；短错误包装不引入泛型合并。

例外晋升：PM检查 DirectToolRoute 只有一个caller，却引发完整二次domain
分类。接受删除该过时包装并复用唯一classification，虽范围小但明确净删除
概念，不能把“高杠杆”机械解释为拒绝所有小而充分的清理。未知工具Fatal、
Workflow early dispatch和各domain优先级保持，未获授权改写整个dispatcher。

Launcher 单独根因：Host 受控 exit0，但 supervisor 只按 release 变化判断
handoff；同 release 会误记 unexpected 并 backoff 自动恢复。真实异常 exit0
必须仍保留诊断。专用退出码方案尚未实现：当前在线 producer 不升级稳定
外壳，完整 App/DMG 安装与旧 Launcher 会话退出不在当前交付范围。
新旧 Launcher/payload/previous/Seed 需要完整兼容矩阵，不能仅更新 Capsule
宣称修复已生效。暂记 blocked_stable_shell_delivery。
