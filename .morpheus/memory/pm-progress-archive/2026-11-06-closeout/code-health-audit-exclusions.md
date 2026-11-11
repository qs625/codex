# 清理审计排除项（2026-11-07）

R246 parse_permission_request → permission_request_decision: deny trim/to_string
builds final owned output, no independent temporary copy; Allow ignores message.
Buffer reuse needs extra trim branches/boundary work, no net simplification in
this brief. Fixed limited NO-GO, not whole-hooks or all future trim optimization.
See round246-permission-hook-projection.md; R245 pending delivery remains.

R244 non-MCP FunctionToolOutput → function_tool_response: R125 already retired
owned single-text clone; remaining &self copies retain repeated-read/independent
output ownership. No new retirement fact; historical gate stop, fixed limited
NO-GO. Not whole output.rs/current caller-complete audit; MCP/resource/into_text
not expanded. See round244-function-output-history-gate.md.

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

第三轮 workspace owner 定向审计（ace12c3b3，固定 dev，只读 NO-GO）：

- App bindWorkspaceBrowserTab/bindWorkspaceTerminalTab 重新检查 placeholder
  存在且未绑定，处理异步迟到；Panel createPendingRef 防重复发起创建。
  两者不同边界，不能互删。
- Browser selectBrowserPanelTabs 的 normalizedActiveTab 与 surfaceActiveTab
  分别表达后端 active 与 manager/workspace/detached 选择。state ingest
  投影不能替代 surface 参数变化时的 useMemo 计算，不能引入过期缓存。
- Terminal create 返回的 activeTabId/末尾 tab fallback 没有不可达证明；
  保留真实响应兼容。Browser 异步错误 revision fence 也必须保留。
- Browser/Terminal 错误格式化语义不同；Terminal 的微型同形 formatter
  复用不足以独立建立有价值 tranche。测试 normalizer wrapper 的 import
  搬动不删除实质兼容路径，不凑清理数量。
- workspaceTabs storage denied/损坏 JSON catch 是外部偏好存储容错，
  不应让 tab 切换失败；tabsEqual 空值归一化不等于 drag 解析重复。

未修改代码、未运行测试/build、未唤醒 reviewer。后续仅在新响应 contract
或实际 profile 证据出现时复核；保留原始设计与生成图片。

第三轮 live runtime 定向审计（ace12c3b3，固定 dev2，只读 NO-GO）：

- live_thread_runtime 的五方法 MemoryConsolidation handle 是仍被 memory
  使用的窄 native adapter；删除将重新暴露 broad handle，并非净收口。
- Inspection 各方法及 CreatedThread telemetry adapter 均有生产 caller。
  manager 窄 trait 委托已用 macro 共享，无无caller旧 facade。
- display snapshot 与当前 name read 分别承担完整展示和串行事件 rename
  复验，不能用过期 snapshot 合并。native/external 分支保留在 runtime owner。
- listener attach fast path 与串行 runner 间有 await/subscribe/watch 和
  session identity fence，两次 info read 不是重复。external Ok(None)、
  客户端 invalid request 与 runner internal error 不应合并。
- usage best-effort wrapper 有两个真实 caller，warning/default 是展示策略；
  persisted nonzero context 优先与 Include/Exclude 保留 legacy attribution
  并避免无谓扫描，不能以净删除为由移除。

未改代码、未运行 Cargo/tests、未唤醒 reviewer。未来新证据若允许立项，
需覆盖 native/external/missing、loaded/cold authority、rename并发、
listener替换/close fence、usage模式与失败降级；当前不重复调查。

第三轮 command/exec 转换审计（ace12c3b3，固定 dev3）：

- ExecCommandRunOutput 是 service raw DTO，ExecCommandToolOutput 是本地
  response/code-mode/hook adapter。唯一转换 helper inline 只搬行；
  alias 会遇到跨crate trait impl 边界，不以搬移语义换删除包装。
- initial snapshot lossy 诊断、异步 watcher 跨chunk UTF8解码、模型 token
  truncation 分别有真实输入/预算语义，不合并。活进程先存储再激活通知
  承担取消与输出顺序，不改 initial-wait/async item contract。
- direct/code-mode是互斥消费，completed hook是额外投影，不为少量重复
  formatting 新增 cache/构造器。stdin interaction事实/history/ack不同，
  cwd前后解析及独立service EmptyStdin校验仍保留。

例外晋升：补审整个workspace确认 ToolOutput::log_preview 无消费者，
只有声明、11个impl和Box转发；允许四文件删除该API及两个专用helper。
不因删除范围小否决明确消失的旧概念。该候选独立review/验证，不将
其成功扩大为允许删除上述真实边界。

第四轮剩余 desktop IPC 库存（1d96352f3，固定 dev，只读 NO-GO）：

preload 三个 invoke 方法组及 custom read/subscribe/watch 均有真实生产入口；
renderer src 的零引用不足以证明删除。retryRendererCrash/openRendererSafeEntry
由 appLifecycle 生成的 crash recovery HTML 调用，必须保留。report context、
fatal、healthy 分别是上下文/故障/成功事实，不合并。file watch 订阅/启动/
停止处理早到取消与正常清理，不以重复防御删除。review-image APIs 仍有
BrowserPanel caller。剩余 Browser/Terminal、config/account、Git/LSP、goal、
file、voice 入口均有直接生产调用，未扩审其内部语义。

无修改/测试/reviewer。manual reattach 已删除；未来只有新产品入口删除
证据再对具体 capability 重开全链审计，不重复无目标扫 preload。

第五轮 skills 边界（798ca4dec，固定 dev2，只读 NO-GO）：

- skills crate 是嵌入资源安装，skill-service 持发现/解析/cache，
  skill-service-api 持选择/正文读取，thread-service 消费并记录交接事实。
  公共安装/cache root、manager/API入口均有真实caller。
- config-key 与 cwd/force_reload缓存的来源不同，已共享 build_skill_outcome；
  不直接互调。canonicalize对root/skill/script/workdir不同输入负责，不能
  假设早先归一化足够或加标记/cache忽略symlink/不存在路径fallback。
- 必填frontmatter验证硬错误与optional metadata warning/drop不同；
  执行时per-skill filesystem重新读正文不等于重复frontmatter解析。
- first-wins保留skill/root/fs映射一致，显式mention歧义/结构化path与
  implicit命令识别不同；不丢skill scope/path/plugin的analytics事实。

无源码/测试/reviewer变动；只有新contract/caller/profile证据再重开。

第六轮 plugin/memory 审计（9ce51c11a）非晋升部分：

- plugin manager manifest后异步skills加载，再由apps/MCP独立load APIs重读
  manifest。后两入口有独立caller；共享manifest需新入口并改变读取时点、
  warning次数，不能作为简单行为保持去重。保留外部manifest/MCP JSON
  必填、路径约束、transport兼容与来源诊断。
- memory API各provider、citations、startup context、consolidation handle
  均有真实consumer。optional prompt读取/模板失败是best-effort策略；
  MCP invalid_params和extension RespondToModel是不同surface。
  extension str→Value→DTO解析含空白→{}兼容与错误位置文案，不直接合并。
  两SearchArgs分别拥有schema边界，不新增泛型跨surface合并。

仅晋升无consumer plugin projections层与memory stdio启动便利入口，
不扩大为允许删除真实PluginRuntime/extension/MCP handler职责。

第七轮 file/MCP 审计（571e9e18b）非晋升部分：

- file tree removedPaths供invalidate，reconcile处理自身输入与errors不同key集合；
  不为去重计算新增plan DTO或改变helper独立入口。edit lifecycle path fence、
  load token/root fence、LSP cancelled和watch早到取消/cleanup均有独立职责。
- MCP environment/cwd/HTTP选择、has_servers、server_pollutes_memory、
  metadata/cache入口均有真实caller；Disabled实现总Ok不证明真实manager/
  connection错误可删。Session/dependency即时refresh与queued refresh是
  真实路径，必须保留；elicitation/auth/approval/外部JSON与恢复不重开。

仅晋升重复captured save-memory policy与无consumer service refresh转发。

第八轮 files/analytics 边界（e751e204b）非晋升部分：

- openai-files-api上传trait/DTO/auth/disabled/shared alias均有实际消费者。
  窄header-only AuthProvider、turn path resolver适配器隔离宽依赖，不能
  因一行委托删除。JSON create/finalize是独立HTTP时点；binary upload、
  auth JSON和typed URL诊断不能泛化合并。
- MCP文件字段scalar/array/unsupported、重复declared field重复upload与
  后续失败不提交pending replacements都有真实contract，不加dedup/cache
  或提前修改参数。metadata/read/fs与多入口URI归一化不是同输入重复解析。
- 单caller build_transport内联仅搬四行构造，未删除旧API/owner，不单立项。
- AnalyticsEventsClient是实际Arc sink，track_*有真实host消费者；context
  组装多caller，秒/毫秒时钟单位不同，不移走诊断或硬合并。

files仅只读NO-GO无测试；只晋升两个无caller telemetry closure便利包装，
不删除真实tool_result_with_tags与success tracing。

第九轮 metrics/trace/code-mode（a7094d45e）非晋升部分：

- TraceWriter create/write payload/append/flush都有真实I/O或serialization失败；
  append与append_with_context均有生产caller，不能丢envelope上下文或顺序。
  thread/tool/code cell/compaction投影分别有消费者，不合并事件语义。
- metrics global counter/duration/timer、RuntimeMetricsSummary merge/is_empty/
  responses_api_summary与实际MetricsSink::histogram均有消费者。
- code-mode stored values/execute/wait/host回调/metadata/Disabled service均有
  实际caller；WaitOutcome转换保留先判LiveCell的provenance，图片/文本输出
  有protocol差异，不重开ToolOutput/参数解析或V8状态机。

仅晋升无人调用global histogram helper与bridge始终Some的worker返回型收窄。

第十轮 settings/approval/rollout（f7a76831d）非晋升部分：

- account auth/login 分支涵盖真实 apiKey/amazonBedrock；catalog normalization
  与当前选择补展示职责不同；draft validate/serialize/dirty各有独立输入边界。
  无profile不引入cache，单分支同文案不单立项。
- approval cache序列化失败保留诊断与真实请求，exec/apply-patch Result存在
  真实拒绝/取消/timeout/path错误；network adapter与Deferred.finish有消费者。
- rollout raw committed截断与active snapshot/fork边界不同；reconstruction、
  interrupted marker均有真实consumer。state_db Option与try_init是不同错误策略。
  Session纯同步adapter去async暂不晋升，不为微小机械变化进入replay调度区域。

仅晋升未消费settings sections快照、guardian无caller旧启动入口与rollout旧Config别名链。

第十一轮 send/hooks/permissions（04b7c86fa）：

- sendMessagePayload/Flow均有真实caller；renderer draft到IPC DTO负责剥离本地
  image属性、annotation目标绑定、provider-null和serviceTier absent/null。
  Electron turnInput对外部IPC输入的验证不能因内部caller正常而删除。
  submission的pendingAttempt、acceptedDrafts和accepted分别保护in-flight互斥、
  已接收草稿防重及post-accept本地失败不重发；catch/rethrow只清理仍拥有的
  pre-accept attempt。普通composer/annotation入口及各自consumeDraft语义不同。
  无完整旧职责可删除，保留全部gate，不机械内联别名/单层wrapper。
- hooks声明/key source、固定八事件投影、list全部字段及warnings有真实消费者；
  runtime preview/run/disabled/factory均实际接线，boxed future是dyn边界。
  config entry默认folder与显式adapter输入不同；parse/path warnings有真实来源。
- permissions amendment accessor和EmptyExecPolicyLoader有consumer；append具有
  磁盘/JoinError/空前缀与host等真实失败。用户批准host与amendment host是不同来源，
  不删除比对；Starlark loader read/parse/path诊断保持。

仅晋升hooks无人消费逆序选项与重复ExecPolicyApprovalRequest定义/逐字段转换。

第十二轮 diagnostic/connectors/feedback（c76dd793d）：

- toolInspector的unknown/circular/redaction深度保护与stringify catch有实际
  输入来源；duration在header/details均消费。contextInspector历史structured
  输入需fail-closed验证，Exact text/model context与typed display职责不同。
- feedback延续pre-delivery.md Round137 caller-complete NO-GO：普通/auth-env
  tags emit兼容行为不同；附件、consent、diagnostics与read/poison/join错误均
  有真实消费者/来源。公开save_to_temp_file无仓内caller但无新退休contract
  证据，不重开旧结论。cfg(test)表面整理与微型内联不单立项。

本轮晋升ThreadAnalysis未消费lifetimeSeconds输出，保留实际label与时间guards。
- connectors AppInfo等定义唯一；DirectoryApp是HTTP输入含分页/visibility/aliases，
  与输出不同。完整目录/accessible MCP/plugin声明及cached/unexpired策略各有
  authority；磁盘read/parse警告、OAuth/network与best-effort workspace错误策略
  保留。request-scoped Apps/ready/cache gate不动；connectors-types孤立Bazel
  target不与功能清理捆绑。只另晋升plugin API复制的connector policy/sanitizer。

第十三轮 search/compact/network API（df1a6ed97）：

- relatedThreadContext延续Round71与2026-10-31归档caller-complete NO-GO；
  source收集/Unicode/chunk/async取消及compact邻接语义不重构，仅晋升重复
  未消费matchIndex输出。保留start/end/身份/preview与全部输入校验。
- compact Policy resolve/validate和trigger Result/Option有真实错误/缺失输入
  contract；显式正数limit绝对值与fallback ceil规则不变。配置同名memory
  types属于真实schema，EndpointSession与历史替换/恢复边界保持。
- network BlockedRequest构造生成timestamp，deny/ask附真实source/reason；
  parse、display fallback、policy normalize输入域不同；runtime快照/boxed
  adapter、Disabled factory错误与环境传播仍有真实消费者，不合并或放宽。

另晋升compact无consumer五DTO簇与network policy重复Args/new，避免双authority。

第十四轮 preferences/state/sandbox API（14a18ca7e）：

- slashMenu延续已交付section/request职责，建议全部字段有执行/搜索/展示
  消费者，不机械内联单字段壳。terminal prefs、tree expansion延续Round122
  caller-complete NO-GO；stored strict fallback与interactive clamp输入域不同，
  unknown/storage/JSON失败真实存在，tree identity/latest-time/order/512 pruning
  各有职责，不抽跨schema通用helper。全三个模块本轮NO-GO。
- state metadata/builder/page types已API reexport，ThreadRow承担真实SQLite
  decode/诊断；canonicalize/title/identity/git字段有真实consumer。aggregate
  runtime trait的Result有真实SQL/I/O来源，不从facade/Disabled推断无错。
  agent-job/memory/goal状态机不进入本轮。
- sandboxing内部沿用Round15 NO-GO；normalize permissions/intersection/tag/
  compat与typed platform transform错误均保留。CoreApplyPatchEnvironment
  真实持有TurnEnvironment，跨apply-patch trait adapter仍是真实边界。

仅晋升重复LogEntry DTO/复制batch与同trait exec环境identity桥/同DTO投影。

第十五轮 artifact/filesystem/model projections（732cf79d8）：

- ArtifactRow及本地helpers全部有consumer；完整源码copy/open与有界展示
  不同，inline/url fallback、MIME、CSP/escaping和objectURL生命周期保留。
  ZoomableImage已为共享唯一owner；PNG passthrough/转换、decode/context/
  encode/clipboard错误及finally revoke、controlled open/focus均有职责。
  不为微型MIME重复或inline立项。
- Config到ModelsManagerConfig筛选八字段及四字段metadata override，不是
  同形复制。model_info global/slug覆盖优先级、context min、truncation mode、
  fallback/marker/personality与unknown slug warning均保留。hosted search
  availability和content capability是不同事实，tool-config协商仍必要；
  不为marker重复contains立项，不重开catalog/EndpointSession历史排除。
- file-system std实现与exec-server Tokio实现阻塞/取消语义不同；Direct/
  Unsandboxed对Some/restricted context的拒绝域不同。copy spawn_blocking/
  JoinError、recursive/symlink/self-descendant/platform helpers都有消费者，
  不合并实现或抽公共helper。absolute-path/path-utils历史NO-GO不重开。

仅晋升FileMetadata/ReadDirectoryEntry与exec wire同形DTO簇及四条往返转换；
独立app-server wire/schema、请求验证、错误映射和sandbox gate不在scope。

第十六轮 links/exec outputs/git metadata（dd5a41148）：

- filePreviewBrowser.ts全部helpers/导出有consumer；语言/path/displayPath识别、
  安全localDocument URL与loading/error/git-diff显隐条件保留。controller
  当前执行结果ignored/unavailable/url与展示eligibility不同，不合并owner。
  markdown.tsx activation modifier与target eligibility是两个输入域；
  local callback/HTTP callback/desktop错误诊断/window fallback均有consumer，
  异步失败后的local路径不得进入window.open。browserUrl Round115与local
  Markdown image历史NO-GO未重开，已私有化类型不重复立项。
- exec文件内容为Vec bytes↔dataBase64真实转换；提前改为ByteChunk会改变decode
  时点和InvalidData/invalid-request诊断。四空响应{}不等于unit的null，
  helper各expect核验不同operation tag。无同形domain DTO可统一，不为合并
  空struct名立项。HTTP输出已复用唯一protocol DTO；HeaderMap/Vec保重复header、
  name/value校验与非UTF8处理，buffered/stream/type-erased API和RMCP SSE/
  auth/content-type转换有真实职责，错误映射不删。请求/恢复状态机不进入。
- git-info collect与turn metadata采集字段/时点不同；origin URL与完整fetch
  remote map、dirty快照不能当重复authority。Git启动/I/O/timeout/nonzero/
  UTF8/detached/unborn的best-effort Option/Vec语义保留。URL/SCP/GitHub/GHE
  remote归一化有真实consumer；root同步遍历与ExecutorFileSystem trust输入域
  不同，gitdir/worktrees/common repo解析不能删除。旧get_git_remote_urls
  零caller wrapper早已退休，page-local listing dedup不重开。GitInfo与host
  ApiGitInfo为typed GitSha/String/字段命名真实schema投影，不跨persistence合一。

本轮七个具体模块/职责均NO-GO；三owner始末tracked clean，无源码/测试/
build/cache/worktree改动，无reviewer唤醒。PM抽查wire/Markdown/trust关键实现。
无实施候选，不以微型inline、少次predicate或新增通用helper凑数。

第十七轮 formatting/analytics/telemetry（4e3c7d4d5）：

- scheduleDisplay入口及recurrence/timezone/nextFireAt/unknown输入helpers全部
  有consumer；compact JSON不同于conversation string passthrough/pretty格式。
  conversationPresentation过滤commandNotification并去空cell，仍有生产
  consumer，不动display/recovery边界，历史defer无新退休证据不重开。
- analytics第八轮Arc sink/track_* host/context/秒毫秒helpers有真实职责；
  仅晋升16型同形facts及完整From转换簇。GuardianReview mapping、queue
  best-effort warning/drop、HTTP/auth/reducer/schema/采样全保留。
- TraceWriter写入/flush及事件投影第九轮NO-GO保持；MCP trace disabled/
  enabled/id/add_request_meta全部有consumer，object merge/None创建/nonobject
  fallback是真实输入语义。仅晋升已为同nominal类型的SSE/WS克隆转换链。

另晋升conversationFormatting完整重复私有JSON实现；不新增通用formatter。

第十八轮 command summary/memory/skills（f424816c4）：

- skills沿第五轮及历史146–148已完成副本删除的NO-GO提前停止；当前service
  root/module均API reexport，无新退休证据。SkillsLoadInput默认allowlist与
  builder仍有语义，load/cache/root/fs/frontmatter边界不重扫，不删公开路径。
- memory沿第六轮NO-GO提前停止：API已唯一持有contract/citations/startup
  DTO，concrete负责FS/template。MCP/extension共享backend但各有schema、
  default/clamp与错误surface，非同形identity转换；consolidation完全不进入。
  旧stdio便利入口已退休，不重复晋升。历史caller库存明确沿用而非本轮新scan。
- terminal/thread command focus Round76、active command selector/tail和
  toolInspector输入/诊断边界已有完整保留证据，不重开。

仅晋升旧notification四API/class与独占bounded formatter死链；历史
previewBlockText NO-GO因其唯一consumer已无生产接线而定点重开。实际通知
生产typed inputFact、inspect ID/chronology/raw history/protocol均保持。

第十九轮 remaining tool presentation/command/auth types（1d3baf6f9）：

- conversationToolPresentation剩余11导出均有生产consumer：conversation消费
  summary/details/category，conversationActiveCommands消费legacy predicate。
  内部status/exit/null/finite/label/unknown guards有不同输入语义；structured
  details保惰性safeJson。无新test-only簇，不为单方法class/wrapper inline立项。
  toolInspector/focus/active tail历史NO-GO未重扫。
- command API Wait/Stdin/Snapshot型已唯一定义，service/unified_exec直接
  reexport/消费。snapshot采集真实进程facts并按thread过滤；trait桥维持对象
  安全owner，不从delegate推断无错。capture raw bytes+ExitStatus到portable
  String/exit_code承担decode、Unix signal、timeout124及Denied诊断，
  非同型DTO复制。run output/stdin/UTF8 watcher历史NO-GO不重开。
- auth-types/client-types沿pre-delivery Round6 public contract保留结论停止；
  本轮仅模块起始边界确认，未找到更细原始crate caller库存，不声称重新
  caller-complete。AuthMode→TelemetryAuthMode为多对一语义，body preparation
  的serde/compression/header/raw限制及签名精确bytes是真实边界。无新退休
  证据，不删公开builder，不触auth安全或retry恢复。

全三路NO-GO，无源码/验证/cache改动；PM抽查capture finalizer、auth mode
映射与11个前端导出。保持当前authority，无实施/merge/Capsule事项。

第二十轮 coverage-led leaf audit（761936a79）：

- 新查voiceCaptureState：toggle条件有Panels consumer，stop的session/status/
  message三字段由controller分别消费，thread ID用于final transcript等待。
  null/silent输入是真contract，不删投影字段或移入异步controller。新查
  annotationGeometry：唯一位置函数及left/top/arrowLeft/placement全被组件
  或直接contract tests读取；上下摆放/viewport/arrow clamps是不同约束。
  两模块NO-GO，无重构收益。panelSizing/restartProgress历史NO-GO停止。
- file-search沿历史296及后续caller-complete NO-GO停止，旧file_name_from_path
  已退休不重复。terminal-detection仅is_zellij曾退休，故本轮新核剩余API：
  TerminalInfo结构供TUI/CLI，user_agent为sanitized transport header，非重复
  DTO。唯一OnceLock、injectable Environment、tmux两个来源、zellij fallback、
  非Unicode warning/命令失败None与sanitize均有职责，保probe与缓存时点。
- features沿Round137、client-identity沿294完整库存、install-context沿Round6
  及后续private-live/injectable API结论停止，无新源码/caller扫描。保registry/
  legacy/config precedence、Originator状态和InstallContext::from_exe。
  此处明确沿用历史证据，不声称本轮重新证明全部consumer未变。

本轮三新模块完成caller库存，其余历史筛选停止；三路NO-GO，无源码/测试/
build/cache改动。PM抽查voice stop字段及terminal environment/header边界。

第二十一轮 projection/utilities（1126b25f3）：

- string/elapsed沿历史Round18/19保留结论停止，仅定位文件/声明；public
  contracts/function-item consumers无新退休证据，不声称本轮caller-complete。
  Round124补符号索引：utils/string::find_uuids及is_uuid_bytes/is_hex_range
  候选亦先遵守此public-contract门禁；exact无caller不是新退休事实。
  stream-parser沿Round22/136完整NO-GO停止，不进入parser状态机。
- template沿Round10保留结论；有限入口核对确认parsed复用与one-shot均
  documented，parse四错/byte offset、render missing/extra/duplicate和
  Error::source有真实contract，不当无语义包装删除，不改首错顺序。
- renderer systemNotification新库存：唯一导出有App/tests consumer，completed
  edge、preload同步异常与Promise拒绝是不同best-effort边界；true表示符合
  通知edge非投递成功。历史Electron helper结论不能冒充renderer已审。

仅晋升context analysis始终空的toolBreakdown旧输出/专用DTO与workflow
panel-global timeline死投影。后端raw breakdown→categories及每run timeline
仍为真实consumer，相关guards/排序/limit/skills/budget均保持。

第二十二轮 thread analysis/approval/tool metadata（eabe4e066）：

- approval非策略payload/grants已API唯一，bash构造生成真实JSON/tool name；
  dispatch保持对象安全与async owner。历史cache serde、拒绝/取消/timeout/
  path、network adapter/Deferred finish均保留。仅新双定义线索单独授权
  定点审计后晋升ExecPolicyNetworkRuleAmendment及完整等价mapping副本；
  API/host gate/锁/网络effect/持久化调用链保持。无现有直接持久化测试，
  真实host测试位于permissions-service，不以debug编译冒充动态覆盖。
- tool planning normalized metadata到Responses wire有真实schema parse、
  properties/output envelope、rename/defer裁剪、strict=false与false omission；
  不是identity转换。ToolSpecRequest执行传播越过非执行metadata范围，且
  context历史152已live，不扩大跨domain签名修改；跨trait hook排除。
- threadAnalysis仅晋升无人读取aggregate monitors.eventCount/专用方法和
  ChangedFileSummary.updateCount累加。单monitor、RightPanel显示域事件数
  与global原aggregate不同，不能替换；eventsByTool/totalCount/sections/
  changed path/kind/lastSeenOrder/compact/schedule/runtime时间guards保持。

第二十三轮 run config/permissions/MCP（06fc5a876）：

- gitPanelView五输出均由RightPanel消费，staged+unstaged可同时归类、null
  snapshot fallback计数是真实来源；controller I/O不动。runConfigUpdate历史
  状态/持久化门禁停止，仅晋升display summary无人读provenance字段。
  provider-null/远端availability/current-only fallback/selection/label不变。
- permissions共享请求/规则已API唯一；loader policy+warning为真实whole
  contract，append/Empty loader历史保留。API Error到parser Error增加
  location和Starlark来源，非同形identity，不合并依赖或移走source/span诊断。
- MCP曝光算法阈值/Apps排除/Computer Use direct/去重及Option缺省保留；
  仅晋升McpToolExposure重复DTO和完整两字段move投影。McpAppUsageMetadata
  已API唯一，ToolInfo→usage选不同名称并有missing Option语义，非副本。

第二十四轮 sidebar/plugin metadata/template leaf（731559766）：

- plugin config_layers由plugin-service-api唯一持有，service仅reexport；
  config投影保name/folder/disabled/TOML及precedence，非重复DTO。marketplace
  add metadata为Git增加实际sparse_paths、Local路径格式转换，并提供时间/
  revision落盘参数；source/name lookup有不同输入和错误时点。两模块新
  caller库存均NO-GO，真实read/parse/write错误保留。PM抽查转换与reexport。
- collaboration-mode-templates四公开const及Bazel exports保持；DEFAULT/PLAN
  有model-service/TUI消费，EXECUTE/PAIR_PROGRAMMING虽仓内零引用，但无
  公开API退休证据。模板文本不同，不能合并authority或改provider提示。
  PM抽查四const及public exports；无测试/build，不能推断仓外consumer。
- AgentTree label helper有真实leaf显示、title/aria和测试contract，节点字段
  有consumer，NO-GO。workspace/tree prepass及selection历史结论不重开。
  仅晋升Chat组无人消费statusClass/updatedAt及专用forest aggregate链；
  项目summary/count/max、canonical root状态、Chat顺序与导航均保持。

三路始末tracked clean（前端历史untracked素材保留）；上述只读阶段无源码/
测试/build/cache/reviewer动作。唯一Chat候选另授权实施，不扩大到附带发现
duplicateRootThreadIds；后者未完成本轮退休验收，不列GO。

第二十五轮 project metadata/workflow/resources（866463306）：

- workflow metadata新caller库存：API唯一持Manifest/Summary/Details，
  concrete直接reexport；Manifest是输入，Summary增加source/path且skip正文，
  Details flatten并显式提供正文。不是同形DTO，保持list/describe/prompt
  独立contract与id/entry/frontmatter错误诊断。历史discovery/Weak构造/
  rollout trace已审链不重扫。PM抽查serde与details实现，NO-GO。
- useProjectResourcesController新库存：三个hook输出/四factory方法/全部回调
  有真实消费者；initial两种请求独立settle/report，background失败保当前
  skills，不能合并失败策略。generation/identity gate防旧选择迟到发布，
  React hook与controller各有职责。六既有测试仅阅读未跑；PM抽查gate与
  两类错误路径。NO-GO，不提predicate/inline微清理。
- duplicateRootThreadIds完成新whole-shape库存后仅晋升dead字段、专属ID map
  与私有参数透传链；三条字段断言退休但三测试主体保持。收益小且完整，
  不称构树优化；duplicateRootThreads/slice及duplicate-root最终树仍真实
  消费。历史prepass/NaN/canonical/grouping不重开，negative project max
  独立覆盖缺口继续保留，不冒称动态验证。

只读阶段三路tracked clean，无源码/测试/build/cache/reviewer动作；前端
历史素材保持。唯一字段闭包另授权实现，其他两路idle。

第二十六轮 controllers/goal-context metadata/role spec（92466a394）：

- 新审useGitDiffPreviewController：五hook输出、六lifecycle方法、全部state
  字段均有消费者。App持whole state用于workspace tab/preview，不是dead
  透传。manager/workspace迟到发布、不同diff请求与错误fallback真实，保留。
- 新审usePanelResizeController：四hook输出live，Browser使用resizing；
  factory finishResize仅返回属性无外部调用，但函数仍供pointerup/cancel/
  blur/cleanup真实释放capture和样式。无完整计算链退休，不为一行返回属性
  开实施。PM抽查listener对称清理；既有panelSizing算法不重扫。
- 新审goal只读metadata边界：API/concrete直接共享protocol ThreadGoal，
  state-api持persisted facts、state公开reexport。state→protocol删除内部
  goal_id、DateTime转秒/status转wire，SQL Row解码毫秒/ID/枚举会失败，
  不是同形DTO；DB absent/error和tool whole-output语义保留。不扩大到
  goal mutation/accounting/recovery。生产get两消费者与共享投影caller已库存。
- 新审ContextUsageSkillDetection唯一借用型持skills/cwd/total_count；
  构造count saturation和Some/None detection有意义，shell/function检测/
  loaded count均消费。public convenience低引用不是删除授权，散字段仅搬
  API。既有usage锁/Include三态和已交付reverse-pass历史结论不重开。
- 新审agent-roles/spawn_tool_spec：唯一build输出完整String进入spawn schema；
  用户优先/去重、32角色/1024字符预算、omitted计数、显式锁设置优先与
  文件/TOML best-effort降级均有职责。8现有tests仅阅读，model-only/坏文件
  未见独立case，不冒称全分支覆盖。PM抽查预算与锁设置fallback；不改
  provider-visible文字、不重开既有role loader。

五个具体新模块/边界全NO-GO，历史筛选与本轮新库存分开；三路始末tracked
clean，历史untracked素材保留，无源码/测试/build/cache/reviewer动作。
无新的稳定架构规则或用户偏好需要补写；不运行无关测试或重启。

第二十七轮 schema viewer/extension prompt/review formatter（4cefdea86）：

- JsonSchemaViewer新完整库存NO-GO：唯一生产入口RightPanel complete gate，
  递归properties/items/composition/unknown facts全部有consumer；500节点/
  12深度/单omission为真实有界展示。raw audit是独立审计contract，不能用
  JSON替换结构化展示当去重。5直接tests及RightPanel相关仅阅读未跑。
  已审config/editor/controller历史停止；TerminalOutputView因conversation
  consumer越界停止筛选，不冒称完整库存。
- extension-api PromptFragment/PromptSlot唯一持slot/text，ContextContributor
  Vec→thread-service startup section放置有真实职责；examples与tests消费
  policy/capabilities/contextual placement。HookPromptFragment持hook_run_id/
  wire审计且无slot，不同shape，不能因TODO或名称相似合一。公开低引用
  构造/variant不删；无重复authority，NO-GO。不扩大memory或hook执行域。
- protocol num_format为唯一数字展示owner，separators生产live；SI入口仓内
  仅tests但公开contract无退休证据，NO-GO。不inline wrapper凑数。
- 仅晋升app-server完整重复render_review_output_text，复用thread-service
  现有公开authority。PM逐项抽查trim/explanation/findings/fallback/join相同；
  app-server None fallback常量仍live保持。thread-history explanation-only
  有不同语义不合并。要求补共享formatter exact-text矩阵；不能把单测或
  编译冒充Some/None event动态E2E。

三路只读阶段tracked clean、旧素材保留，无源码/测试/build/cache/reviewer
动作。唯一formatter簇另授权实现，其他两路idle。

第二十八轮 annotation/self-command/thread-store config/review hint（721525597）：

- AnnotationInputInspector新完整库存：真实structured input与model input是
  不同审计事实；原文/null历史缺失展示、entry切换scroll/focus和Escape有
  consumer。共享tool-inspector样式不等于内容authority重复。两markup测试
  仅读未跑，不声称交互覆盖，NO-GO。PM抽查modelInput投影。
- SelfCommandDialog新完整库存：快捷键、trim、缺project/busy/空输入guard
  都有真实consumer；normalize helper已共享UI判断与提交边界。Dialog项目
  型的局部未读字段不代表IPC producer dead，不扩大执行域。5直接tests
  仅阅读，真实focus/键盘无动态验收，NO-GO。旧bundle拆分保留结论不重开。
- ThreadStoreToml/ThreadStoreConfig新库存：raw serde tagged/schema型的Local{}
  与默认化runtime的Local unit不同公开Rust形状；None补Local、InMemory
  schema隐藏、id保持是真contract。仅移动match不减复杂度；合一需明确
  source API迁移及serde/schema parity证据，不能当identity alias晋升。
  四factory选择及whole Config消费者真实；unknown/missing/wrong id和已
  删除endpoint诊断保持。不进入SQL/store I/O，NO-GO。旧未接线config_tests
  不算覆盖；转换无专项测试，未来矩阵含schema及各backend parity。
- review_prompts::user_facing_hint新库存：四ReviewTarget分支、Unicode chars
  短SHA、title Some/None、Custom trim及显式hint优先真实；app-server已经
  直接复用唯一实现，无重复formatter。仅现有commit事件断言相关，四
  inline tests针对provider prompt不等于hint全覆盖，NO-GO。PM抽查函数。
  thread_summary沿历史103完整退休链停止，不重开保留的metadata验证/
  warn与两类turns通知contract，不称本轮重新caller-complete。

四新职责组全NO-GO；三路tracked clean、旧素材保留，无源码/测试/build/
cache/reviewer动作。不新增稳定规则或用户偏好，无安装交付需要。

第二十九轮 skill/plugin展示与render结果（5157880c6）：

- 新审RightPanel skills/plugins CollectionItem叶投影，非整个RightPanel/
  context parser重审。五字段key/title/summary/meta/detail均渲染，footer
  counts/rootAliases/描述截断统计有consumer；collapsed摘要与expanded
  detail是不同展示职责，已共用CollectionRenderer，无平行authority。
  plugin availability Unknown不能推断enabled。NO-GO；相关静态markup
  tests仅读，不声称真实click/keyboard覆盖。PM抽查字段渲染闭包。
- 新审skill-service-api AvailableSkills/AvailableSkillFact/SkillRenderReport：
  内部预算后结果→protocol fact含typed SkillScope到String真实投影，
  context-manager instructions只移动两组文本行，非同形DTO。report/
  warning/structured有startup消费者，API/concrete已经reexport；空skills
  None、预算/aliases/marker/role/警告时点保持。NO-GO，tests仅静态库存。
  ToolSuggestDiscoverablePlugin只筛选到marketplace/connector边界即停止，
  不冒称第二个新模块caller-complete。历史skills发现/缓存/解析不重扫。
- dev3仅历史筛选：turn_plugin_injection在code-health历史已退休BTreeSet→
  Vec冗余链（3af55b2bf/canonical2662be873）；当前两个BTreeSet直入renderer，
  两域输出/顺序/去重/empty仍真实。无新退休证据，不重开，不把有限源码
  确认说成新完整consumer库存。受保护执行/恢复/诊断域未扩审。

本轮两个新窄边界NO-GO加一路历史筛选停止；三路tracked clean、历史素材
保留，无源码/测试/build/cache/reviewer动作。无新稳定事实或偏好规则，
无merge/Capsule事项。后续格式方向需具体新线索，避免重复扫已交付链。

第三十轮模块接线/类型定义线索（4df2b909b）：

- 唯一新完整库存voiceInput.ts：三个export和buildVoiceTranscript私有helper
  被实时controller实际调用；baseDraft/committedSegments/liveSegment全读，
  immutable state保存后用于真实draft。trim/filter、base尾空白分隔及final
  清live buffer有用户文本语义，无dead链。2纯helper测试与controller source
  assertions仅阅读，空final/各分隔分支无完整独立覆盖声明，NO-GO。PM抽查
  纯合成与直接caller；未进入controller session/recovery。shared/images
  仅定位声明，触及错误分类/Blob副作用停止，不当新完整库存。
- dev2两个定义名线索提前停止：RunningCommandSnapshot沿第十九轮API
  唯一facts/thread过滤/真实process输出边界；AutoCompactPolicy/Trigger沿
  第十三轮已交付死DTO清理及保留contract。仅新定义/符号对照，不冒称
  当前caller-complete，不重跑历史tests，不进入compact恢复。
- dev3两个module接线线索提前停止：config-state命中历史115完整源图/
  fingerprint/alias/origin/diagnostics保留；agent-runtime命中历史150的15
  文件sole-lib/module/cfg/path test/resource/Cargo/Bazel完整库存。前者仅
  新文件/manifest声明对照，后者仅读历史，不声称任何文件新证明不可达。
  不凭root未直接mod或测试文件名删除；未来需实际新orphan线索。

本轮一新模块NO-GO、四线索历史停止，三路tracked clean、历史素材保留。
无源码/测试/build/cache/reviewer动作，无新稳定事实或偏好，无安装事项。
当前这些筛选方向已高度覆盖；后续先给出具体新差异/重复/不可达证据，
不能将相邻模块名称轮换当作持续代码优化进展。

第三十一轮当前source exact-body线索（865e683b9）：

- 词法粗扫仅是候选生成，不证明等价。mention三函数同body但API predicate
  接受冒号、TUI不接受；三方合一NO-GO。仅两TUI strict parser及其依赖
  判定相同，晋升crate内现有mention_codec复用；API语法、两plain/encode
  predicate、env/path过滤与history adapter不变。
- config两份merge/三份default-folder确实同body，但config-state既有merge
  有alias normalization，不等价；跨域另挂public helper仅搬职责，NO-GO。
  raw TOML overlay/default与显式folder来源保持。公开new低仓内引用不是
  退休授权；tests只库存未跑，不冒称merge parity证明。
- network新确认API/concrete pattern验证/normalize/global predicate/expand
  及DomainPattern parse依赖相同，normalize_host已共享API；仅晋升完整
  concrete重复簇退休。API约束parse_for_constraints/allows保持，glob编译/
  Reject guard、unix socket→domain→deny compile和typed→anyhow位置不变。
  接受四个doc-hidden pub纯函数为必要跨crate可见性成本，不公开enum。
  要求exact输出、typed字段/首错与glob/ordering回归，不能仅以词法相同
  或API单测冒充网络安全动态E2E。

三路只读阶段tracked clean、历史素材保留，无源码/测试/build/cache/
reviewer动作。两GO另授权实施，config owner idle；本轮为新具体线索，
不把历史network输入域/skills加载保留结论扩成这些算法已审。

第三十二轮exact-body新线索（410f991b0）：

- shell检测同std Path精确名/file_stem递归算法，两个enum同variant但runtime
  型有serde/inherent方法，不能直接alias。晋升shell-utils唯一算法+runtime
  五臂nominal桥，接受两个doc-hidden pub出口；不改变执行/fallback。
- 外部配置rewrite不仅搜索body和word predicate相同，术语表顺序/CLAUDE.md/
  AGENTS.md/Codex输出也相同，晋升复用migration既有domain wrapper，删
  app完整三函数簇；通用replace仍private。明确不借机改Codex文字、Unicode
  needle/overlap潜在问题、I/O/skip/trim调用语义。
- state/thread-store preview及prefix-strip、Image常量同型同算法，晋升state
  唯一纯authority（接受两个doc-hidden root出口）；不合并两side不同标题
  eligibility/normalization，不搬preview_seen/patch/append/touch/SQLite或
  恢复。要求literal marker/images优先矩阵，不以单测称持久化E2E。

三路只读基线clean、旧素材保持，无源码/测试/build/cache/reviewer动作；
三具体GO另授权实施，Cargo容量窗口由PM协调。

第三十三轮tool名称/plugin collector/MCP schema（7c9312069）：

- 两flat_tool_name同nominal ToolName为protocol唯一型，tool-service-api仅
  reexport。晋升类型owner唯一Cow投影，删两helper并直接调用；Display
  保持formatter不委托Cow，None借用/Some含空namespace拥有及无delimiter
  拼接保持。禁止以to_string替代或移动memory/schedule/hook职责。
- plugin collectors同输入/whole summary与同parser依赖，晋升skill-service-api
  mention边界持唯一collector；thread仅有plugin-service dev依赖，不能误当
  production edge或移到plugin API制造循环。旧plugin public路径保reexport，
  thread专属模块完整退休；顺序、重复plugins不去重、@/$、case/path/empty
  和Text/Mention筛选保持，不动发现加载/availability。
- MCP schema词法命中code-mode-api的cfg(test)fixture helper；生产wrapper
  唯一在tool-service，NO-GO。为fixture去重新增public API/跨层依赖不成立。
  三parser tests以生产builder作expected不等于独立literal schema证明，
  code-mode两description tests仅消费样例，未运行不冒称动态覆盖。

三路只读阶段clean、旧素材保持，无源码/test/build/cache/reviewer动作；
两GO另授权实施，schema owner idle。词法扫描含test与同名依赖的限制保留。

第三十四轮三个具体投影（49fbb98b0）：

- network_approval_context_from_payload 两生产定义同nominal输入/输出及同
  is_ask_from_decider依赖；晋升approval-service-api纯转换，旧public路径
  reexport，command删完整副本。三个文件、零deps；保protocol→host→trim
  次序、Ask/Decider gate、managed-network调用时点及missing context deny。
  不合并历史amendment真实host来源或安全验证。
- thread_config_snapshot_sandbox_policy NO-GO：两处只是同13行字段适配，
  真正算法已由sandboxing-api唯一持有；snapshot type明文仅copied facts，
  需service helper留consumer。移到type需新增public API且违既有职责，
  移到sandboxing-api反向耦合。direct caller分别goal metadata及resume
  mismatch；现有service-tier测试sandbox=None，不能称sandbox parity覆盖。
- ContentItem text四生产投影：原三处同body，app memory wiring另有同义
  iterator（实施前复核）。接受protocol::models一个pub纯函数作type-domain
  owner，context-manager保公开reexport；五生产文件收口，不加model API
  到上层context-manager依赖。相比只删realtime一份，完整退休三份算法。
  原Input/Output非空text按序newline join、不trim、忽略image、无text None
  保持；role/phase/contextual、realtime后trim/budget及app fallback时点不动。
  compact user_message_text和function-call-output投影是不同contract；
  memory startup测试helper仅fixture，不为此新增跨层接线。

只读阶段三路tracked clean、旧素材保持，无Cargo/fmt/test/cache/reviewer；
两GO已明确授权实现，review先于验证，容量窗口由PM串行调度。PM未把
静态同文或编译当作安全/恢复E2E。无新增用户偏好；稳定规则待最终验收写入。

第三十五轮fingerprint/quoted scalar/token percentage（d9acfabbc）：

- hooks与config-state的version_for_toml+canonical_json同nominal TOML/
  JSON及workspace sha2依赖，完整同体。晋升hooks复用config-state既有pub
  authority，删完整双函数簇/独占imports与hooks sha2依赖，接受一个
  hooks→config-state生产边并核实实际传递闭包增量；不引heavy config-service。
  原to_value→Null/canonical sorted keys/array order/to_vec→default/sha256
  小写hex前缀保持。command_hook_hash normalization及env替换前时点不动；
  trust hash字节需独立literal golden，不能用重信任掩盖变化。
- frontmatter六private quote helpers确同std算法与line错误，但无适当既有
  shared primitive owner；选domain新增两域依赖，放config-types则扩大
  schema crate解析职责，另建crate/框架成本不足。NO-GO。各caller
  starts_with前提、JSON解码前trailing验证、list separator及workflow独立
  错误保持。直接tests缺unterminated/UTF8完整证明，本轮未运行。
- token percentage两方法同12000 baseline/raw total/f64 round，但TUI与
  protocol不同nominal。owner建议只构造临时protocol TokenUsage填total、
  其余Default再调用；PM拒绝该GO：为约10行算术新增wire完整型读取范围
  的隐含耦合，缺自然scalar入口；不为微型共享新增公共helper。最终NO-GO。
  三TUI直接caller及view/wire/Display、unknown-window行为保持，未改预算/
  auto compact；原极端i64算术不借机改饱和分支。

三路只读阶段tracked clean、历史素材保持，无Cargo/fmt/test/cache/reviewer；
仅fingerprint另行明确授权四文件实现，review先于验证。两NO-GO owner idle。

第三十六轮sandbox first-attempt/auth adapter/Windows resolver（b0b262f13）：

- 两私有SandboxOverride及first-attempt算法同源，ExecApprovalRequirement
  经不同reexport实际唯一定义permissions-service-api。晋升sandboxing-api
  既有selection边界，接受enum+fn两个public item，零依赖变更；完整删
  两consumer enum/helper、caller直接导入。保Skip true→denied-read→
  RequireEscalated顺序；WithAdditional不bypass。上游Forbidden/审批及
  下游真实sandbox/managed-network/retry gate均不动，不扩邻近wants helper。
- auth两个小mapping背后是完整重复manager/recovery adapter。login已公开
  model_provider_auth_manager Option入口，model已有login依赖；晋升删除
  model本地整簇约120行并重接三消费者，零新API/依赖。provider-scoped
  选择/custom external bearer/auth snapshot仍原owner，保None、refresh
  suppression、MissingChatgptAccountDetails和typed transient/permanent
  payload/source、has_next/next时点；不改AuthManager状态机。
- Windows resolver NO-GO：同体但仅config有production consumer，
  sandboxing旧public只test消费；为此新config public API不足。保profile
  legacy true优先、任一legacy key存在即使false也阻断top配置等原优先级。
  TUI/exec permission→SandboxMode另型且有filesystem/cwd/network语义，
  只新库存，不与Windows resolver合一，也不默认晋升另一实施brief。

三路只读阶段clean、素材保持，无Cargo/fmt/test/cache/reviewer；两GO已明确
授权五/四文件实现，固定review先于验证。dev3 idle；dev2 debug cache已回收
为容量历史，不是源码故障，验证前需精确规划，不自行清cache/hydrate。

第三十七轮tool JSON/hook labels/dynamic spec（ff12d264d）：

- memory extension与file-subscription同ToolCall/Error两阶段parser，晋升
  tool-types一个pub inherent方法；保function_arguments Fatal先于JSON、
  全空白含Unicode→{}、非空原串→Value→DTO、原serde error文本/分类。
  不合并domain前缀parser或直接from_str<T>。接受8文件闭包：5活跃+3
  未接线event-command源码仅迁移import/call，不复活module，不算执行覆盖。
- 三HookEventName PascalCase完整表晋升类型owner唯一as_pascal_case方法，
  删TUI两/analytics一private helper，零依赖。snake_case serde/persistence/
  schema及UI描述不同contract保持，不以Debug输出代替字面表。
- DynamicToolSpec完整DTO合一NO-GO：app namespace None→null、defer false
  省略，core相反；schema/TS optional也不同。仅Deserialize authority GO：
  app委托core反序列化后move五字段，删private De/legacy算法，零新API/
  deps。保defer显式值优先legacy反义字段、非法legacy即使新值有效仍报错、
  duplicate/required/unknown语义，父experimental与生产validate/转换不动。

三路只读阶段clean、素材保持，无Cargo/fmt/test/cache/reviewer；三项已另行
授权有界实现，固定review先于验证，Cargo由PM串行安排。词法相同不是
wire/type等价；真实边界和未编译源码明确区分。

第三十八轮具体线索（eb8627eec）：

- dev1 memory MCP/extension error映射命中第六/十八轮不同surface门禁，
  未重新库存。storage两个private format-error helper分别保留
  "format raw memories"与"format rollout summary"诊断前缀，各六处
  writeln映射；参数化仅搬一行包装，无净职责收益，NO-GO。
- dev2 filePreviewBrowser命中历史真实发布gate保留；conversationSearch
  命中第十三轮matchIndex已退休链。有限当前对照确认Panels仍读结果
  identity/preview/sourceLabel和response limited/queryIssue，无新consumer
  退休事实。不是新完整搜索审计，不重开Unicode/async取消，NO-GO。
- dev3新SkillInterface闭包GO：skill/plugin API六字段同型，既有单向
  skill→plugin API依赖，app wire已reexport plugin型；补plugin Eq，保
  skill model公开reexport，删内部型与app两/TUI一完整字段桥。接受公开
  nominal及trait面扩展，不新增symbol/deps。core snake_case协议型、
  loader校验与remote normalization独立保持，不alias。五生产文件。
  原测试库存误称icon越界拒绝测试已撤回；实际779为invalid brand color、
  819为default prompt过长。skills_for_cwd不直接调用converter；enabled
  skills过滤后才转换。后续只据实际名称验证，不冒称越界覆盖。

只读阶段三路clean、素材保持，无验证；仅dev3另获实现授权，其他两路
idle。本轮实现/验证与交付证据在后续专属归档记录。

第三十九轮具体线索（318fea934）：

- apply-patch owned IO From保存原source，borrowed From依kind/text重建，
  同context不代表source等价；PartialEq仅比较文本不能证明source保真。
  network approval String展示与ToolError typed payload为不同surface，
  无完整职责退休收益。两快速NO-GO，非全workspace From/?库存。
- usePanelResizeController命中第二十六轮门禁；新useGitSnapshotController
  当前caller/tests闭包确认十项RightPanel消费和全部六lifecycle方法有用。
  refreshToken虽外部未读仍驱动内部effect；不为一属性收窄建立tranche。
  保identity/disposal/迟到结果gate，无新可退休计算链，NO-GO。
- skill内部SkillDependencies/SkillToolDependency与core同字段且已有依赖，
  复用core两型、保旧model reexport，catalog用既有From可退休两struct及
  重复转换，GO。app独立schema/TS/feature型与TUI反向桥仍真实，不合并。
  接受公开nominal及新增traits成本。loader顺序/空tools折叠及env筛选不动。
  没有collector直接测试，不以mention parser测试替代其覆盖。

只读三路clean，无验证/缓存动作，仅dev3另获两文件实施授权。

第四十轮（9e9ba6e01）：

- dev1 analytics scalar两helper沿第八/十七轮保留结论停止：usize饱和MAX，
  Option<i64>负数/失败→None，非同contract。PM抽读确认其实际可见性为
  pub(crate)，不是报告所称private；无删除/收窄授权。新transport
  ReqwestTransport::map_error本就唯一，send/body/stream三处共用，
  无重复authority；把它移到types会新增reqwest耦合，NO-GO。PM抽读分类
  与dispatch caller，非全transport重审。三现有tests仅库存未运行，
  不能声称覆盖所有timeout/Network分类。
- dev2 resources controller命中第二十五轮、SelfCommandDialog命中
  第二十八轮完整历史，无新consumer退休证据即停止；有限export定位
  不算新完整库存，未扩大self-command执行域，NO-GO。
- dev3 feedback request tags命中第十二轮/旧Round137；GitInfo→host
  命中第十六轮，typed SHA/String及字段/时点不同。两条仅历史门禁停止，
  不称feedback上传/git执行域重新caller-complete，NO-GO。

三路tracked clean、素材保留，无源码/验证/构建/cache/reviewer动作，
无merge或安装事项。五条历史门禁与一条新具体快速NO-GO明确区分。
后续候选先从当前重复簇或caller变更事实生成，减少重复命中旧域；
无新稳定架构事实或用户偏好，现PM/owner规则无需修改。

第四十一轮当前source exact-body线索（7c203c115）：

- provider_info与provider_transport的Azure wrapper/六marker算法同型同序，
  复用transport既有pub wrapper可完整退休info两函数，零API/deps，GO。
  保name ASCII等价先于Option、substring非host parser、不trim；OpenAI
  case-sensitive短路不变。public compaction能力低生产引用不据此删除。
- 三is_common_env_var同11项ASCII名单及六真实调用点，GO共享injection
  既有helper，经skill-service既有reexport给TUI；接受一个doc-hidden pub
  函数成本，删两TUI名单。第三十一轮不同mention语法NO-GO继续保持，
  parser/name-char/path/短路位置不合并，无新依赖。
- 两TUI line_to_owned同nominal ratatui Line/Span，GO由既有common owner
  pub(super)持有，删render副本及独占Cow import。保style/alignment、
  span顺序/空内容、Borrowed复制与Owned移动及wrap/height时点，零crate
  对外public/deps。

三项各有当前caller闭包，不以词法同体代替等价证明；已另行授权2/4/2
文件实现，固定review先于Cargo，验证由PM串行安排。

第四十二轮具体簇（dfcddb04a）：

- config alias/origins旧Round115保留真实遍历/诊断，不重开优化。新证据是
  config/src/key_aliases.rs与fingerprint.rs已无Rust mod/path/include或
  资源接线，真实merge/state已reexport config-state；GO仅删84行两个
  dead源码文件。Bazel glob列srcs不等于Rust模块接线；README文字引用
  由PM修正，不当执行依赖。live config-state/旧state_tests不扩改。
- 两PluginSummary description同nominal同or-before-trim算法，GO保
  chatwidget原owner，crate内可见性+父reexport供app，删完整app副本。
  空short遮挡long、Unicode trim、eligibility/PluginId/status/padding保持，
  别型PluginCapabilitySummary/PluginDetail算法不合并。
- memory SearchArgs into_request命中第六/十八轮schema/default/clamp
  与surface不同门禁；有限当前复核不同nominal与原装配位置，非新完整
  memory库存，无可退休链，NO-GO。不加common DTO搬15行包装。

仅前两项另获2deleted/3生产文件实现授权，固定review先于串行验证；
只读三路clean，原素材保留。

第四十三轮（9c49dcb0c）：

- exec/file-system copy helper簇沿第十五轮std/Tokio、spawn JoinError、
  sandbox Some/restricted及平台职责保留。当前有限module/reexport核实
  local_file_system真实接线，不是orphan；非新完整库存，NO-GO。
- 新TUI start/resume/fork response mapper库存：三独立wire nominal有不同
  experimental标识，公共计算已由permission_profile与session mapper持有。
  剩余是显式字段读取，进一步共享需trait/macro/虚构DTO，NO-GO。保clone、
  permission fallback与ID错误先后/history metadata await/turns消费时点。
  现resume回归不冒称start/fork全部parity或invalid-ID次序覆盖。
- 新history new_turn局部闭包：两builder与私有PendingTurn不同nominal，
  两模块均真实接线；共享字段依赖不等于内部型相同。None first-index
  UUID、后续rollout-current、Some空串bound及初态flags/index时点各归
  builder。跨crate下移会暴露flags/构造语义，反向依赖成环，抽tuple/trait
  factory只搬24行无净收益，NO-GO。不扩完整history assembler合并，
  不凭低生产引用删public builder。tests仅库存，不称UUID分支全覆盖。

本轮一历史门禁停止、两新局部库存NO-GO；三路tracked clean、素材保留。
无源码/Cargo/fmt/build/cache/reviewer动作，无交付事项。无新稳定架构
事实或用户偏好，现agent规则足够。

第四十四轮config四个测试文件（048cb2254）：

- state_tests141行未接线且与shared live文件前缀逐字一致，shared5项
  测试保留，GO删旧文件。不是按test文件名/低引用删测试。
- merge_tests未接线但含两个独有ConfigToml反序列化与MemoriesToml
  Some(true)断言，直接删NO-GO；GO在config façade恢复原3tests接线、
  显式toml::Value import，原body/expected不改，不给config-state新增
  typed config依赖。新增执行覆盖与副本删除明确分开。
- hooks_tests与types_tests均有真实cfg(test)/path接线，保6/4tests，
  不因shared同文或reexport façade而删除。本轮只这四文件闭包。

已授权三文件（state删除、merge接线/import），完整review先于验证；
shared前缀/模块资源及全部旧断言由固定reviewer独立复核。

第四十五轮（746d7a1a7）：

- 两plugin configured Value reader同nominal同body，GO保loader唯一解析，
  manager public stack wrapper不动，零public API/deps。接受manager坏配置
  warning target/source迁至loader；消息/等级/次数/fallback及时点保持，
  不伪称日志metadata完全相同，不加origin参数框架。
- 两environment parser不仅字段转换，还调用真实runtime validate并映射
  JSONRPC错误；GO父private helper完整持编排，原caller位置直调，保None
  零校验/Some empty一次、完整转换后validate、顺序重复/错误code/message/
  data，不删gate或改变runtime owner。
- 三workspace plugin wrapper包含async query/cache与Err→true，非纯
  config投影。结构GO及warning归并成本明确，但父文件与environment
  冲突，登记queued_not_authorized，先合并前项再更新baseline发brief。
  不提前查询/共享cache结果，不合并6caller独立短路。

前两项另获2/4文件实施授权，固定review先于验证。第三项仅候选，
不将调查GO当实施授权。
# Round85 image byte/dataURL boundary

四公开API均真实消费：URL资格、标准base64、typed内存尺寸、cached Original估计
各有唯一owner。history轻量len与Original缓存计算时点、image_ref分层拒绝、
raw provider payload与dataURL contract不同；不为薄wrapper/三match新增组合helper。
None缓存/锁/poison与TRACE保留。完整限定证据见round85-image-byte-boundary.md；
无新consumer或完整能力退休证据不重开。
# Round87 file tree load tracker

fileTreeLiveRefresh四字段与六API均真实消费：generation保completed/tombstone，
loading保并发busy，pending合并补刷，counter跨reset单调避免旧请求撞号。
hook session/root/watch guard有不同身份/时点，不为少Set改Map或删stale fence。
完整窄审计及测试覆盖限制见round87-file-tree-tracker.md；无新职责证据不重开。

# Round99 marketplace error projections

MarketplaceListError保path/message与partial-load诊断；ConfiguredMarketplaceUpgradeError
保marketplace_name/message与upgrade/cache-refresh聚合、public aliases和CLI/WARN职责。
仅这两错误投影限定NO-GO，不合并两contract或抽薄helper，不扩大marketplace全域。
证据见round99-marketplace-errors.md；无新职责证据不重开。

# Round107 session init error mapping

session_rollout_init_error两mapper分别持first-mappable source chain选择和
7 kind/5组路径诊断，caller整链日志与fallback整链/Fatal时点不同且均保留。
准确可删闭包为空；不为map_err/字符串美化或join延迟立项，不顺改重试分类。
仅live init诊断限定NO-GO，见round107-session-init-errors.md；无新职责证据不重开。

# Round109 unified exec error contract

UnifiedExecError八variant/三constructor均真实生产，SandboxDenied output与tool
Debug→RespondToModel、command Display诊断不可互换；Error source None保持。
无可删闭包，不为薄构造加helper或改写。限定证据见round109-unified-exec-errors.md；
无新职责证据不重开，不声称生命周期/恢复E2E覆盖。

# Round114 tool runtime contracts

ToolExecutor/Future、ToolExposure三模式、ToolPayload三variant及
FunctionCallError两分类均保真实producer/consumer与不同执行/发现/错误职责。
不为薄Display/Error或同形便利层合并；Round51 extension旧闭包仅历史核对。
此限定NO-GO不包含新的log_payload+caller preview借用性能候选。
证据见round114-tool-runtime-log-borrow.md；无新职责证据不重开。

# Round116 Git tooling errors

GitToolingError四variant均有真实producer，Io由command.output()?隐式From；
process状态/stderr、UTF8 source、repo path与transparent Io链各持真实诊断。
branch选择性None与review Err阻止启动不同，不能将错误折叠None或String。
限定NO-GO见round116-git-error-boundary.md；无新producer退休证据不重开。

# Round120 metrics errors

MetricsError11variant/Result均有真实producer/consumer，保验证顺序、
disabled/reader缺失与SDK失败不同分类、三source链及flush-before-shutdown。
上层局部忽略/Display不使下层错误冗余；不为薄map_err/derive造helper。
限定证据round120-metrics-errors.md；无新producer退休证据不重开。

# Round121 configuration error projection

config_errors首个typed cloud source识别与reason/errorCode/detail/status/action
投影均有真实职责及RPC测试断言，不为source遍历同形合并session mapper。
桌面丢data不证明wire可删，也不宣称relogin已在桌面接线。
限定证据round121-config-error-projection.md；无新职责证据不重开。

# Round141 turn metadata visibility

TurnMetadataBag私有化不删任何重复authority/转换，只有公共
Default/Serialize/Clone/Debug能力损失，限定NO-GO。header merge与MCP
解析输入/时点/fallback不同，不抽薄helper；Round131 workspace退休不重开。
见round141-turn-metadata-visibility.md，无新职责或contract退休证据不重开。

# Round146 session overlay model priority

EffectiveSessionConfigOverlay外model最终覆盖内model（含空String），
approval_policy是独立typed最终覆盖。当前caller同源不使public冲突输入
contract成为identity；一field/setter收益不足以接受行为迁移，局部NO-GO。
见round146-session-overlay.md；无新职责退休或明确迁移证据不重开。

# Round149 plugin root domain projections

PluginSkillRoot按输入first-path wins再排序，PluginAgentDir由root/agents
派生后按(path,plugin_id)排序再去重，来源/冲突winner/消费者不同。
共同字段不证明共同authority；合DTO/generic不退休policy，限定NO-GO。
见round149-plugin-root-domains.md；无新职责退休证据不重开。

# Round153 normalized skill rules

SkillConfigRules持normalized exclusive selector/Hash cache身份与来源排序，
raw serde配置和loaded metadata resolve是不同阶段；WARN/canonicalize fallback/
last-position precedence不能靠raw替换或合阶段保留。限定NO-GO，见
round153-skill-config-rules.md；无新职责退休证据不重开。

# Round163 model input convenience projection

response_input_item_from_user_input真实供token估算/prompt debug/compact消费，
project_user_input唯一持content+provenance。展开薄投影无authority退休收益，
保LocalImage时点/占位诊断，限定NO-GO；见round163-model-input-projection.md。

# Round166 command session error construction

CommandSessionError::new为私有message提供真实跨模块producer入口，
terminal unavailable/finished wait/Display适配都消费。删除需迁移public构造
无authority退休收益；限定NO-GO见round166-command-error-constructor.md。
# Round227 marketplace removal checks

plugin-service/src/marketplace_remove.rs remove_marketplace_root的exists与
symlink_metadata保独立follow/error/两快照语义；dangling symlink为合并反例。
resolve/inspect/remove诊断与config先写、typed outcome/error消费保留。
限定NO-GO见round227-marketplace-remove-checks.md，无新契约证据不重开。
# Round238 Bedrock underscore-header filter

model-service/src/amazon_bedrock/auth.rs过滤helper保key Vec后remove。
锁http1.4.0无retain/extract_if，remove删同key全部多值；
drain重建/重复搜索无简单净收益，禁止套HashMapAPI或为此升级依赖。
限定NO-GO见round238-bedrock-header-filter.md，实际API/契约变化后再评。
# Round243 configured Git marketplace snapshot

marketplace_upgrade.rs ConfiguredGitMarketplace保Git-only/requiredsource及
sparse None归空、忽略last_updated的Eq职责。raw MarketplaceConfig不可替代；
新增tuple/compare/normalizer只重建原职责，无净删除。限定NO-GO见
round243-marketplace-snapshot.md，新consumer/契约事实后再评。
