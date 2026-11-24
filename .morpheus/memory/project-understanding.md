# Project Understanding

当前可复用事实与约束；实现、设计、安装及验收边界分别记录。历史轮次的完整原文、
详细验证与旧状态保存在[2026-11-11 历史](pm-progress-archive/project-understanding-history-2026-11-11.md)；
其中旧 installed/待办/工具链状态不能覆盖本文件更新。其它证据从[归档索引](pm-progress-archive/index.md)查询。

## 当前安装、工具链与记忆

- Installed Capsule（2026-11-24）：`296b4e547665c7376bdfd616adc5652902c859b2c5ace34b88733f6930412133`，
  source `ba0d50f858`，control revision 549411，app-server PID 29815，`externalCurrent == directChild`。
  PID 只是当次验收身份，非固定配置。
- Manifest命名policy允许普通顶层bare目录名或codex前缀，semantic例外单值/utils不变；8边界测试PASS。
  53命名诊断消除、56feature诊断保留/CI非绿；config test-support改变缺loader fallback，四crate cfg/实例仍未证。
- Bazel生成的依赖/feature元数据不等于实际Rust cfg；本地宏只传显式crate_features，不能据query加载宣称编译或实例一致。
  [构建边界证据](pm-progress-archive/2026-11-15-bazel-boundaries.md)保留缺包修复、严格查询与配置阻塞。
- 已合并SDK pin：官方CLTools26.6含SDK26.5；catalog Digest对应压缩TOC SHA1，非全pkg SHA1；[认证链](pm-progress-archive/2026-11-15-sdk-acquisition.md)。
  scratch嵌入自身编译OUT_DIR，不是后续sandbox写权限；WebRTC两独立消费者在既有hermetic模式改用本action OUT_DIR，普通Cargo不变。
  CoreAudio/WebRTC此aarch64配置真实库构建及独立bridge字节归因PASS；最终应用链接/运行/其他架构/预编译bundle认证未证：[交付](pm-progress-archive/2026-11-15-sdk-native-delivery.md)。
  [R302–304](pm-progress-archive/round302-304-installed.md)：metadata无生命周期覆盖权；开流复用idle预算不限制成功长流；Browser URL居中/标注最右。
  [R301标注身份](pm-progress-archive/round301-installed.md)：普通框opacity1，新编号沿未发送集合max，旧身份保留。
  [R299打开图标](pm-progress-archive/round299-installed.md)：Skill/Instructions/Compact统一无常驻字按钮，title/aria保留。
  [R298 Compact按钮交付](pm-progress-archive/round298-installed.md)：单个“打开文件”，无复制源路径。
- i18n、R290、R292、R293/R294、R296 已 installed；R295 是待用户确认的设计，未实现。
  安装证据：[R296 integrity](/Users/bytedance/.morpheus/analysis-artifacts/round296-delivery/integrity.json)；
  同目录 control-after/history-comparison/locale-live 保留实际验收入口，不将局部 live PASS 扩大为全场景。
- [R283–R296 installed 归档](pm-progress-archive/round283-296-installed.md)保留完整交付：
  31条历史 thread/rollout/status 快照相同；live 仅语言切换、Config 与 Annotate 入口有限验收。
  连续 Add/all-box 行为是 isolated fixture 证明，未向真实用户草稿 Add 或重放，未作真实配置写入。
- Cargo 持久 wrapper 为 `~/.local/share/morpheus/cargo/bin/cargo`，固定 fork `v0.102.0-9`；
  local 与 Capsule 构建复用同一 resolver/commandEnv，旧“Capsule 用 stock”结论已失效。
- 此 fork 忽略 build/target 目录覆盖，保护旧诊断输出时不得假定隔离有效。
  本轮仅测试验证用相同 rustc1.97.1 的 stock Cargo1.97.1，metadata 先证明独立 CARGO_TARGET_DIR；
  Capsule 仍用正常 pinned 链。证据见 shutdown-wrapper-implementation-2026-11-15-dev3。
- 2026-11-15 pinned 构建结束自动 build.gc 删除了 guardian 原诊断 binary 与 257 输出；旧哈希清单不能证明文件仍在，
  原 binary SHA d661551f… 当前不可用。共享输出不得承担长期诊断归档。
- 用户 Cargo config 已备份并仅新增 `[build.gc] enabled=false`（精确 e611 源码表明此项在 GC 前返回，frequency=never 不足）；
  官方 archive 与 installed binary 哈希相同、tag 绑定 exact 源码。后续 pinned 调用显式 `--config build.gc.enabled=false`。
- 已安装 wrapper 对明确 build/metadata/test 在首个独立 `--` 前注入最终 GC=false，其他命令未保护；
  不要宣称任意 alias/external 都受保护。
- Shutdown明确ephemeral才允许None writer，Some writer仍append+flush失败关闭；真实owners成功后
  同步收束active并保pending，通知逐项无await交给现commit owner避免取消丢后缀。无新authority；
  owner/canonical10exactPASS，原两fixtureFAIL日志保留。证据shutdown-contract-implementation-66da37f66-dev3。
- canonical root `target` 持有迁移后的共享 build 数据，旧 `~/.cargo/targets/source_workspace-50c3ce8f`
  是兼容 symlink；`~/.cargo/targets/shared-deps` 原地保留，artifact 出口仍按 metadata 判定
  （各 worktree 的 `codex-rs/target/<profile>`），不可猜 target 路径。
- fork 忽略标准 target-dir/build-dir overrides，wrapper 支持 `+toolchain`、保显式 compiler override，
  拒绝 fork unsafe clean。project-build GC 已实测；idle-project discovery 不扫描 symlink，
  因而不覆盖迁移 root 的自动整根 idle 回收；不是 stock/fork 性能基准或 APFS 物理回收证明。
- stock rustup proxy `~/.cargo/bin/cargo` 保留；单次 packaging 可 `MORPHEUS_CARGO_STOCK=1`，
  shell 可直接调用 stock。禁止将 stock CARGO_TARGET_DIR 指向 shared root 来 clean。
  试用无自动升级/定时任务；回退保留 payload/cache，位置恢复只在所有构建 idle 时操作。
- 用户要求“先跑几天看看”：保现 trial target/shared-deps 观察增长，除 fork 自身 GC 或用户明确清理，
  不额外手工清 trial cache。已有 daily cleanup 不新建/重复；其它有证据 unused cache 可清，本 trial target 先保。
- [R292 RESULT](/Users/bytedance/.morpheus/round292-evidence/RESULT.md)保留迁移 manifests、GC/构建实测、
  锁与工具链证据及 rollback；操作说明见 `scripts/cargo-trial.md`。旧 hydrate 限制见历史，使用前重核工具能力。
- User Compact 已去首行及 Files Already Read；Project Compact 已删除。自定义 compact prompt 与内置 fallback
  的 runtime 能力仍存在，不把当前配置文件删除误写成整个能力退休。
- 三个维护 skill 已合并为用户级 `~/.morpheus/skills/maintain-project-memory/SKILL.md`；
  memory/progress/archive 当前在 `.morpheus/memory/`，但 skill 按上下文定位，路径不固定。
  user preferences 主文件≤200行，project understanding≤300行，标题/空行计入；不以超长行规避。
- memory 的 instruction_files 注册已移除，不自动把 memory 正文注入 init/compact history；
  原 `.codex/` 项目资料迁至 `.morpheus/`，历史证据的旧路径仍保留当时含义。

## 工作与交付边界

- owner 本人实现、修复、验证和提交；child 只做只读探索/独立 review，不代写产品或测试。同区域/语义链 follow-up
  优先续派原 owner（除非忙碌/隔离/依赖冲突）；协作角色以 `.morpheus/agents/` 为准，一个 owner 复用一个固定 reviewer。
- 固定 checkout 独立开发；已批准范围内自主推进 review/普通测试与构建，不设例行 Node/Cargo 槽。真阻塞、实质扩域、
  共享 contract/资源冲突才协调；PM 集成，完整 Capsule/安装/重启只在 canonical 执行。canonical 为
  `~/.morpheus/source_workspace`，固定 dev、dev-2、dev-3 同级；`~/Projects/my-codex*` 仅旧只读/恢复来源，dev 提交后 merge。
- review 绑定具体字节；最终 PASS 后相同字节提交无需重复 review，交哈希与 committed diff 供 PM 核验；
  格式/测试/临时接线变化仍需同 reviewer 审增量，未解决复审不得撤回。
- 临时测量 runner 启动前保存输入/配置 hash 与有效 nested Cargo/rustc；有界回收自建进程组，异常落盘并非零退出；
  leader 退出不代表子进程退出。旧 PASS 不代替当前能力核查。
- Cargo.lock seed 不保证 generate-lockfile 保版本或后续 locked run 成功；须核 exact name/version/source/checksum/
  依赖边与实际 A/B exit。JSON 用原生 list，shell 显式传播失败。Rust consumer 审计须解析 dependency rename 与
  lib.name（如 `tool_service_api`）；代码健康选题须查 exclusions 与完整 archive，既有 NO-GO 无新职责证据不重开。
- tranche 仅在产品队列空且无高风险交付在途时开展；有 before/after ownership、回归矩阵与收口点，不演变为背景重写；
  固定 worktree 可并行独立边界，共享语义/机械大范围改动由 canonical 独占。
- merge、构建、安装与用户验收必须区分；重大改动及时完整 Capsule，低风险可明确 pending delivery。文档不构建/重启；
  桌面 manifest 不含独立 CLI 时不能把 TUI 源码/CLI build 称为 CLI 已安装。installed-content-equivalent 仅适用于
  metadata 唯一差异且 entries/launch/target/hash/signature 一致，不冒称 manifest 逐字相等或旧 source 已更新。
- Morpheus 是自有 runtime 产品；`codex_cli` 是外部官方 provider。代码默认语义名，不滥加产品名前缀；
  `~/.morpheus/reference-sources/` 只读参考，不是主线 checkout。

## 状态 authority 与恢复

- 严格区分 live runtime、persisted event/history、model-visible context；先定位故障属于哪条链。
  display 走 typed `EventMsg -> ThreadItem`；`ResponseItem` 属模型输入，不从 raw marker/assistant JSON 反解 UI。
- 后端状态 owner 持有 durability、状态转换、重试、幂等、提交与恢复；客户端提交意图、消费 typed snapshot。
  正常 input 足以驱动生命周期时，不增加客户端 readback、consume/claim/retry ledger 或 participant report。
- 模型持续运行是活性目标：retryable transport/provider/lifecycle failure 应可取消、可观察、durable 自动恢复，次数只控制
  backoff/fallback/telemetry；取消、typed non-retryable auth/policy/protocol/input、或无幂等/reconciliation 证据的
  ambiguous side effect 才能阻断，后者须有 blocked 与继续/接管路径。
- R307：生产 ModelRequestError adapter 必须进程内直接传递，保原 CodexErr 与唯一 is_retryable 判定；
  字符串往返会把 InvalidRequest 误转 Stream 并触发连续 HTTP 400 重试（180e588d8 已安装 2dee5fdb83ed）。
  私有 serde(skip) owned source 不跨序列化，旧 message/kind 形状与 legacy fallback 保持；具体 400 拒绝字段未知。
- 断链保 durable completed items/确认工具结果，无法证明的未完成输出 retract/drop 后从 durable history 新请求；不为短暂
  中间态预建复杂持久状态机。恢复 gate 与替代恢复必须同切片交付，不能安装半迁移。restart prepare 仅将真正 active turns
  写为 typed interrupted 并完成 barrier，任一失败阻止切换；启动单次 thread/list 对 interrupted 各发一条普通恢复 input。
- Done owner/reviewer shutdown 不覆盖 Completed、不造恢复 input；正常 teardown 不擦真实 interrupted。Session teardown
  复用 abort 主体但禁止尾部启动 pending work，普通 interrupt 保留 continuation。
- active goal completion/continuation 与 restart gate 同调度边界；prepare 借真实 permit 纳入真实 TurnStarted，
  goal/DB 复验失败则 Blocked 并恢复旧调度；不合成假 TurnAborted 或只有 Active metadata 而无继续入口。
- cold turn/start 在 submit 前安装幂等 conversation listener，以真实事件更新 durable lifecycle；不能依赖客户端先 resume、
  清 interrupted 或修 DB。协议只带当前 contract 必需事实；Launcher PID/start identity/generation 留进程监督层，
  不复制 thread state、重复 participants 或 UI 推导状态；新增跨层字段须有直接需求证据及兼容测试。
- loaded/running read/list/resume attach 的 turns/items/compact/command/active state 来自单一致性 live snapshot，
  不做 persisted+live merge；unloaded/cold restore 才读 persisted，不能拿最后 persisted turn 覆盖 running。
- reload 排查顺序：事件发出→Limited 持久化→thread-history/protocol replay→runtime registration→renderer；Extended 有事件
  不等于 reload 可恢复，稳定 item 应 live 可见且 reload 可恢复、payload 须有界。`UnifiedExecStartup`/`Agent`
  ExecCommandBegin/End 进入 Limited，UserShell/UnifiedExecInteraction 不借此进入展示恢复；initial_wait 内结束只展示
  tool call/result，真正异步 output/exit 与 subscription fact 才另展示 command event。
- 新 rollout 为 `sessions/YYYY/MM/DD/rollout-<timestamp>-<thread_id>/rollout.jsonl` 容器，
  head/segments.json 同目录；兼容旧 flat/segmented。by-id 只读 manifest head，不读旧大文件/完整 chain；
  显式 segment path 保调试语义；新 head 自带 SessionMeta 与 compact checkpoint。
- `threads.subscriptions` nullable JSON 是 current-state authority：Some([]) 覆盖历史 active，None 才 fallback
  SessionMeta；compact 不能丢 active subscription。structured transaction quarantine 保原始审计，只原子排除后续
  prompt 的 call+output 并投影 typed 有界脱敏说明；provider input[N] 映射须随真实 formatting/compat transform/WS
  suffix 同步，有歧义不得猜最近项或 pop。

## Runtime、agent 与 workflow

- ThreadServiceApi 仅兼容 facade，能力归窄 lifecycle/collaboration/event runtime；NativeAgentRuntime 处理 native agent
  工具。不把 shell/MCP/approval/dynamic tool/完整 Session 塞进 provider adapter 或复建 broad LiveThreadRegistry。
  app-server 是请求/协议装配边界，thread-service 持 runtime/session/control；rollout 持 persistence policy，
  thread-history 与 app-server-protocol 持 replay，前端不补后端缺失事实。
- live inspection/config、command submit、history、usage、goal、listener、feedback、elicitation、skill-watch、
  conversation append、turn validation 已拆窄 runtime；AppServerLiveThreadHandle/旧 registry 已删除。
  memory consolidation 使用专用 handle；created-thread handle 只保 telemetry，不扩回 full handle。
- listener 只持 event stream；idle unload/archive/cleanup shutdown/remove/status 归 ThreadLifecycleRuntime；
  removal 只有实际删 native 才释放 uncounted metadata。external terminal event payload 优先于 live status 查询。
- running resume 顺序保 attach→goal effects→response/usage/goal/request replay→best-effort continue；persisted goal
  mutation/ordered notifications 仍在 app-server，side effects 归 goal runtime。turn overrides 仅 has_any_overrides 时
  在 enqueue 前校验；subscription append 是 async input 可触发 pending，不换成仅 inject；MCP refresh、feedback、
  watch copied reads 保原时点和 warn/fallback。
- 全局虚拟 `/` namespace 跨 project/root；relative 从当前 path 解析，raw ThreadId 受 directory visibility。
  无 explicit path 的普通 root 从 persisted cwd basename 派生；restore 按目标 cwd 重载 config。
  `/root` 仅兼容，不再定义全局根；不能复建 state all-status SQL 平行路径 authority。
- native cold followup 复用 same-ID registry identity/guard；锁/token 原子核 target/path/parent，失败先清 runtime 再 Drop；
  typed close 不复活，token 活跃时不跨 path 迁移，不用旧 snapshot 覆盖 metadata。
- child notification 是 status/update 而非严格 subtree completion；active goal/pending input 阻止通知，同 lifecycle 去重、
  waiting→final 可再通知。bookkeeping 不定义 active，WaitChild 取 direct child 本地状态。
- `poll_event` 统一 command/child/inter-agent 唤醒；空参数，runtime 注入 timeout/backoff，typed pending event 可同 turn
  继续；workflow JS 用 target-specific `await agent.wait()`，低层 event.poll 不做普通轮询替代。生产 lifecycle 不按 tool
  名、文案、provider 或 fixture 特判；等待信号复用 pending-input 链；final 后 late async input 留 mailbox 下轮消费，
  accepts_async_input_for_current_turn 是 turn-local gate。
- `on_task_finished` 是 post-turn 唯一提交点：锁内取 leftover、查 thread pending、清旧 active、决定锁外 effects；
  只有 inspect_pending_input=Accepted 的 leftover 直接启动 follow-up，Blocked 不启动空 turn。无持久 PostTurn 状态；
  active turn 不代表仍接收输入，MailboxDeliveryPhase 已删除。
- native/external 一等 provider-neutral 边界；model-visible tools/schema 分离，共享 control/communication/pending facts。
- external bridge 注入并解析协作 schema/stdin/stdout；typed 输入输出透明展示/reload，不能只 fake UI。tool spec reinjection 由 bridge 负责，compact-aware/有界 repair，不假设 provider 保留、不每次重复整份。
- external spawn/history/tool start-complete/terminal status bounded typed 持久化，raw external JSON 不作普通消息；inter-agent envelope 仅模型格式，展示 CollabAgentMessage/StatusUpdate，compact head 后继续接 live items。
- external durable recovery 基于 Open spawn edge：Completed 可恢复列出，无可重连 process 的 running 明确 Interrupted；Closed+Shutdown 不进默认 list/resolve。list_agents 仍依赖 runtime registry，不能只改查询解决未注册问题。
- OpenCode descriptor 有 session id 仍缺 durable endpoint/input ownership/wait facts，cold restore 禁止伪装可重连；external-source fork 当前是 native target from-history，非 external fork（后者须 fresh session、typed source 及全链测试）。
- Claude CLI stream-json、OpenCode HTTP/SSE 为 adapter transport；Codex app-server 需专用 remote JSON-RPC adapter，不能引入 app-server-client 反向依赖。codex_cli error willRetry=true 仅重试状态，否则 bounded typed error/terminal。
- workflow 是可恢复有限状态/typed 门禁而非可靠性保证；owner wait/timeout/完成消费/校验归 workflow runtime，PM turn 结束不自动持续监督；只固化高价值可验证转移，不膨胀状态机，core gate 提供窄 introspection、策略留 plugin/hook。
  PM turn 结束不自动持续监督；只固化高价值可验证转移，不膨胀状态机，core gate 提供窄 introspection、策略留 plugin/hook。

## Config、Compact、usage 与 UI

- home 为 MORPHEUS_HOME（默认 ~/.morpheus），project assets 为 .morpheus；不兼容 project .codex，
  外部 codex_cli/~/.codex/.codex-plugin 保原义。instructions 顺序：cwd AGENTS hierarchy→home instructions 直属普通
  非隐藏文件→启用 Project instructions→legacy instruction_files；canonical 去重、共享 project_doc_max_bytes，
  sources 只报实际正文贡献。通用 `# Instructions for` marker，旧 AGENTS marker 仅历史兼容；session 本地读取不依赖执行环境。
- ordinary context 按同次读取/预算后的正文 occurrence 增量追加，role/catalog 独立；initial/compact 仍 combined，
  删除不撤回历史、重加重发、组内重排仅该组 fallback，预算挤短也是变化。
- workflow discovery 来自 config_layer_stack 的 project .morpheus/workflows 与 discovery_context；skills discovery 仅有界
  name/description/path/roots metadata、不读 SKILL body，body 只能来自明确 injection/trigger，baseline/diff/compact 不扩大为 loaded。
- compact 是独立 phase，仍支持 workspace/home COMPACT.md 与内置 fallback；复用普通 build_prompt 链，仅在 compact 调用点传空
  TurnToolInputs。replacement 只 initial context、近期真实 user、当前 compact 最后 assistant；不复制 memory checkpoint，
  不展示 compact turn/row，客户端按需加载 history。
- compact final 仅取当前 compact prompt 后最后 assistant；PostCompact Continue 后一次性物化 fresh context。
  BeforeLastUserMessage 共享 reference/display 与 user baseline；DoNotInject 只原子更新 baseline、reference None。
  durable Compacted+optional TurnContext flush 后才发布新 head/live baseline，失败不露部分 checkpoint。
- loaded skills 是当前可信 body 状态，successful compact 清除 compact 前 load 的 current-state，不是永久历史标记。
- overflow recovery suffix-staged：真实 ContextWindowExceeded 后暂存尾 suffix、compact prefix、必要时扩大 suffix，
  成功接回重试；不删 persisted、不重复展示/持久化 suffix，visible_replacement_history_len 保 reload；单条输入过大仍报错。
- auto compact：正数 auto_compact_token_limit 是绝对值不再乘 ratio；否则 ceil(context_window×ratio)，默认 0.90；
  manual/model-switch/overflow 各自独立。
- User Config unset 是本层未设置，null 只删目标键，已不存在则 noop；不是全部配置起点或指定默认 provider。
  effective provider 优先 request→selected profile→merged cfg→openai；inherited 是移除当前字段后其它 enabled layers 合并。
- User model select 仅投影已有 runModels catalog，按 draft/inherited provider 过滤、同 slug 合并，current/custom/unknown 保留；
  loading/empty/error 不清值，改 provider 不清 model 也不隐式写 provider；Thread model 仍 input、Provider disabled，dirty/CAS/Apply/secret 门禁保留。
- Config 使用 selectedThreadId 唯一上下文、实际 cwd 的 shared target，不造 thread-private 文件；Electron IPC 代理 app-server
  config API，不直接 fs 拼写 TOML。资源 preview 同页 readonly Markdown，main 重核 scope/context/section、
  bounded 256KiB FD UTF8/nofollow/nonblock/regular-file；不保证普遍外部 writer race。
- basic 自有 User provider 可编辑；advanced/secret/unsupported 只读以防整表 replace 丢隐藏字段，与 builtin/managed/file readonly 分开。
  R295 未实现；不能只解禁 UI，未来须安全字段 patch/CAS 契约。Provider onboarding 用现 account API；OpenAI apiKey/chatgpt
  才视 authenticated，不虚构通用 Connector OAuth。
- Settings Provider registry/model_options 与当前/thread model selection 分工；不写全局 model/provider 冒充新增模型。
  catalog authority 在 model-service remote compatibility/bundled fallback，更新 version 使旧 cache 失效；不硬编码前端新模型
  或要求用户删 cache；renderer Thread overlay 可 provider=null，wire/持久化仍 string。
- usage/cache presence 保 Missing/Integer/Invalid；source strict decode 先行，私有 stats best-effort 不引 provider 错误。
  cache ratio 与 context 占用独立，compact epoch sum(cached)/sum(input)，pending 保旧值；不从 TokenUsage 补覆盖。
- reportedUsage valid pair（含0/0）保恢复事实，partial 仅 positive input 且标 Reported requests；legacy 缺总量 Unknown 到 compact。
  HTTP/Chat hidden retries/redirects 不证 physical attempts，WS 要 owner 完整覆盖证据；不加 durable request ledger，
  不把局部 Known live sample 推成全 provider/partial 安装验收。
- context usage 是当前 history bytes/估算 occupancy 而非精确 wire tokens；tools metadata 是最新 prepared registered definitions、
  覆盖不累积，observed empty 与 unknown 分开；instructions/role/environment/async 占 I/O，skills 维持独立语义。
- generation facts 复用 usage/compact checkpoint，TTFT 与 output rate 独立样本/覆盖，Partial/unknown 明示，不加 request ledger。
  i18n 只翻产品文案；用户/模型/tool/code/path/raw error 与 annotation wrapper 保原文，OS permission 文案由 OS/bundle 控制；
  Android companion i18n 不据桌面 installed 推成完成。
- File 复用 OS picker/Text/Image：草稿 metadata，send snapshot 读 bytes，main 独立签名/UTF8 核验，text/file 1MiB、batch 4MiB；
  无 Rust File schema/path authority。原子失败留草稿，清理 accepted IDs 不删后续编辑。
- 所有用户工作流先明入口/反馈/确认/取消接管/恢复/审计/完成证明，再选 UI；真实操作位置不被模拟展示替代。picker 复用
  既有边界不扩 composer；Upcoming 在 Skills 后自然流；raw kind-only drag 不伪造 truthy active ID。
- Annotate inline Markdown remount→observer→layout feedback 已以稳定组件/context 修复，保 observer。R296 以 composer collection
  为唯一 authority，未发送的已 Add targets 仍是普通 Annotate boxes；mode 保 active，新批次不重复 prior payload。
  Skills list/detail 有界滚动，未知 Compact source 为 Unavailable。
- image_ref 权限扫描真实 for_prompt typed outputs（含 quarantine/normalization），非图片 turn 不授权；view_image 成功后发原格式
  attachment tag+typed pixels、同 code-mode ID，旧无 ID 结果不追注册。exec stdout 是文本，不能 base64/PIL roundtrip 充图像输入。
- Browser 是 Chromium WebContentsView+preload annotation/capturePage/CDP，App Annotate 是 React DOM rect/descriptor；
  Monaco/xterm 依赖 DOM。无已证 GPUI Chromium host 或量化不可恢复瓶颈，不授权 Electron rewrite。Computer Use exact-window
  visual evidence 不能因 AX trusted 消失；overlay click-through 紧邻目标正常层级，后台交 WindowServer occlusion，
  不激活/raise/全局置顶/动系统鼠标，不绕 target-bound AX。
- `publish_artifact` 是唯一 model-visible 发布入口，typed ConversationArtifact 走 live/reload/persistence；不恢复旧 marker parser，
  不从普通 Markdown/code block 自动解析 artifact，不作为 runtime inspection/control。HTML sandbox 可自包含 script，但禁止
  same-origin/top-navigation/forms/popups；SVG 禁 script，Markdown 复用 MarkdownContent。URL artifact 是有界 http/https card，
  须用户显式 action 才导航 Browser，发布本身不导航。
- reasoning 默认不在 transcript 展示，保 typed data/schema/context usage/token accounting；
  [artifact/客户端原约束](pm-progress-archive/project-understanding-history-2026-11-11.md#key-module-map)保详细入口。

## Capsule、客户端与验证入口

- signed App Bundle 是只读 Launcher+Seed；Main/preload/renderer/app-server/config 同 verified release，external artifacts
  current/previous 两代、Seed 独立 fallback；不写 bundle 或激活时重新 codesign。source workspace 是候选生产能力而非启动依赖；
  无源码仍跑 Seed/external，restart typed disabled；不自动 clone/build/pull/reset。`/self` 仅真实源码结构 materialize，
  IPC 只发该 cwd；Cmd+P 是专用 self 输入方向。
- 完整 restart 在 selection/spawn 前停止旧受信进程树；禁止 daemonize/double-fork/setsid/group escape。
  逃逸/超时/身份或归属歧义/残留 durable Blocked；CooperativeObservedEmpty 非 kernel-contained/敌对同UID强证明。
  hot typed reject，legacy full 仅映射同一完整重启；失败退 previous，无 previous 退 Seed。
- payload Capsule 不升级稳定 Launcher；host↔Launcher 改动须核新旧 payload/previous/Seed 兼容，外壳升级走完整 App/DMG
  与旧会话退出，不原位替签名 binary、不吞 exit0 异常诊断/backoff。installer workflow tag `desktop-v*.*.*` 产
  DMG/Windows zip/Linux tar.gz；缺 signing/notarization secrets 明示 dev/unsigned。
- Android 是同一 stdio app-server 附 mobile capability-token WS listener，无第二 runtime；Settings 只 typed/versioned
  QR(endpoint/token)，外部 tunnel 提供 wss、不内置 tunnel；companion 走 initialize/list/read/resume/start/turn 与
  typed notifications，不读本地 home/rollout/config 或解析 raw provider。
- 关键入口：thread-service `session/codex_runtime.rs`、`agents_md.rs`、`session/turn_context.rs`、tools/wait；rollout
  `src/policy.rs`；app-server `request_processors`/thread ops 与 `tests/suite/thread_start.rs`；thread-history
  `handle_event`；protocol `event_mapping.rs`/`thread_history/tool_events.rs`；客户端 `apps/root-worker-prototype`。
- protocol/thread_history/tests 历史目录未整体接线；已迁 active snapshot/TurnContext 用例到真实
  `protocol::tests::thread_and_turn`，剩余孤立 attrs 不算覆盖，不盲接/删除独有断言；Bazel glob 也不证明 Rust 可达。
  裸 Session fixture 的 DisabledToolService 不证明生产 dispatch gate；需真实 ThreadService/AgentControl 保活 home/cwd、
  按 mock 选 HTTP/WS；不为 fixture 放宽 permit/path gate，`Arc::get_mut` 的 Weak 条件不能绕真实 ownership。
- 默认最小必要验证；review PASS 前不跑 Rust/Cargo。后端启动路径在 checkout 根运行
  `cargo build --manifest-path codex-rs/Cargo.toml -p app-server --bin app-server`；仅 CLI/TUI 变更加 codex-cli；
  不默认全 cargo test/广域 fix/snapshot/schema/lockfile workflow。
- sandbox V8 aarch64 库404为既有 exact-base 构建缺口，不把默认 Capsule PASS 称 sandbox 安全构建 PASS。
  synthetic alloc/requested bytes 不等于 RSS/CPU/线上频率/延迟/物理磁盘或恢复 E2E；skip/编译不冒充测试运行。
- 测量 app-server 内存必须用隔离 `MORPHEUS_HOME` + 独立端口 + 同一安装态二进制，并按「空 home / +config / +单个 rollout /
  +完整 sessions / +N 次 read」分层取样。实测基线约 40MB；完整 3.9GB sessions 只到约 370MB；每加载一个 thread 增 70–90MB；
  同一 thread 重复 read 每次再增约 18MB 但 `heap` 的 640B 桶数不变（分配器高水位，非堆对象泄漏）。因此「启动固定占 1.5GB」
  是错误归因，640B 桶也不是 `EventMsg`(720B) 或 `RolloutItem`(736B)——两者落在 768B 桶且量级小 30 倍。
- `thread/read` 冷读会 auto-resume 并急切拉起全部 MCP，**有两条链，必须同时处理**：
  (a) `McpConnectionManager::new` 逐个 `spec.start`（每次 4 个子进程，每个 270–290MB）；
  (b) `Session::new`（`bootstrap.rs:863`）无条件 `schedule_startup_prewarm`（`tokio::spawn`，不阻塞构造）→
  `built_tools`（`turn.rs:2869`）→ `list_all_tools` → 再拉起 MCP，并额外发起 `provider_phase turn_id="auto-compact-0"`
  （纯读会触发 provider 请求）。实测 MCP start 早于 `thread_read_completed` 275ms。
  修复需：首次启动推迟到 `ensure_client`（惰性能力已存在，release 后按需重启）；给 `thread/read` 的 auto-resume 传
  「不调度 prewarm」的 typed 策略（Defer），turn 路径保持 Schedule 并在 Defer 后补一次 prewarm；
  同时保持 turn/tool/`list_all_tools` 必须等到就绪、且 `list_all_tools` 不得静默返回空。
- `thread/read` 投影缓存（`turn_projection_cache`，key = thread_id + display revision，`RETAINED_THREADS=16`）曾因
  `listing.rs:1057` 的 `(!legacy_init_context_facts.is_empty()).then_some(revision)` 而**从未生效**：空 facts 返回 `None`，
  正常路径全绕过、只有 legacy 升级才传 revision（正是注释说不能复用的场景）。判据：连读 8 次 `view_ms` 平在 67–84ms 不降。
  535→84ms 的改善来自 `49ac384c56` 与 `75655bc48`，不是该缓存。修复为 `facts.is_empty().then_some(...)` + 真实 handler 测试。
- `view_ms` 剩余成本已归因：`build_display_turns_from_borrowed_rollout_items` 每次全量重跑 `project_display_slots`
  （三 stage）+ `build_turns_from_rollout_item_refs` + `merge_associated_compaction_tools`，实测约 **18µs/KB** 线性
  （416KB→17ms，4367KB→78ms）。缓存命中后全跳过、只剩 `Arc` clone。

## 代码健康保留门禁与职责索引

- [历史原文 Stable Architecture Rules](pm-progress-archive/project-understanding-history-2026-11-11.md#stable-architecture-rules)
  保留逐符号 ownership、NO-GO、已退休 API/依赖与验证边界；改相关符号前必须定点查，不按本节摘要重建旧 wrapper。
- 纯共享只合相同 nominal/语义；wire serde/schema/TS、core、UI及执行阶段不同即保适配。
  保 Some空遮 fallback、缺失/invalid/null、trim/排序/重复/首错、await/锁/采样/Drop时点与真实 source 诊断。
- 已审 authority：state-api 持 Stage1/Phase2/LogEntry；tool-service-api 持 ExtensionData/executor/output；
  mcp-service-api 持 exposure/call outcome/start request（Approved outcome 独立）；permissions/approval API 持请求/网络投影。
  protocol 持 ContentItem text、ToolName flat、shell environment、HookEventName 与 shared skill dependencies；
  plugin-service-api 持 SkillInterface；tool-types 持 ToolCall JSON 参数与 DiscoverablePluginInfo；
  app wire 与 core DynamicToolSpec 保各自 Serialize/schema/defer/null contract。
- config-state 持 alias/origins/merge/TOML fingerprint；plugin loader 持 parsed plugins map，
  PluginRuntime 持能力投影；skill injection 持 env predicate/explicit plugin mentions，各 mention parser 语法仍独立。
- file-system 持 FS wire metadata；shell-utils 持路径分类；network-proxy-api 持 domain pattern；analytics-api 与
  session-telemetry-api 持 facts；login 持 model auth manager/snapshot；model-service-api 持 provider/header/Azure
  transport predicate；真实执行/缓存/审批仍归 concrete owner。protocol 持 guardian/file-change/argv 展示纯投影，
  thread-service 持 review full-text；conversation safeJson 与 schedule compact JSON 不混；raw event/history/身份/status/权限不迁 formatter。
- code-mode turn worker 包括 Disabled CodeMode 都必需，原具名 Box 作用域持有 Drop；WorkflowService 只 Weak，
  调用时 upgrade；preview controller 持 root/path 发布 gate，不在 memory updater 复制。
- typed error/source/时点、公开 owned eligibility、延迟首 poll、IO barrier、真实 lease/watermark、provider-neutral
  nominal contract 不能因薄包装/同文字面退休；公开 API 成本不冒称仓外兼容。依赖删边不证明包不构建或 features 等价；
  readonly 测试、格式旧债、临时 oracle 与线上端到端分开；已退休 CSV job tools、Terminal 批量 Reattach、
  无 consumer 的便利 API/DTO/registry 不为旧测试复建平行 authority。
- 模型容量三字段（`protocol/src/openai_models.rs`、`app-server/src/models.rs`、
  `model-service/src/provider_runtime.rs`）：`max_context_window` 是硬天花板；
  `context_window` 是生效窗口，写入时被 `min(context_window, max_context_window)` 夹住；
  `resolved_context_window()` = `context_window.or(max_context_window)`；
  `auto_compact_token_limit` 未设时由 `context_window` 与比例推导。UI 必须对夹取给出可见反馈。
- plugin-service 插件加载在 async 路径误用同步 `std::fs`（`loader.rs` → `load_plugin_manifest`、
  `append_plugin_hook_file`、`configured_plugins_from_codex_home`），阻塞 tokio worker，
  表现为 wall 远大于 CPU（实测 47ms wall / 0ms CPU）；此类问题看 wall vs CPU。
- `thread/read` 的 `view_ms` 不是单一成本：turn 投影（cache 命中 ~2ms）只占约 20%，
  大头是 `Session::usage_snapshot` 每次在 session-state 锁内**两遍**遍历
  `projected_model_input_items()`（`build_thread_context_usage_from_history` +
  `compact_token_usage_estimate`），每遍用 `serde_json::to_writer` 序列化每个 item
  只为数字节（273MB thread 上约 47–52ms + 46–50ms）。改这里之前先确认 key 覆盖
  追加路径：`ContextManager::history_version` 只在重写时 bump，`record_prepared`
  追加不 bump，`set_registered_tool_metadata_bytes`/`set_reasoning_content_replay`/
  `update_token_info` 也不 bump。
