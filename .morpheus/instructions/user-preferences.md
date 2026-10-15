# User Preferences

## Stable Preferences
- 自动 Compact 的正常阈值优先使用模型服务端或显式模型配置返回的正数 `auto_compact_token_limit`，该字段本身就是绝对触发 token 数，不再额外乘比例；字段缺失时才使用 `ceil(model context_window × model_auto_compact_ratio)`，默认比例为 90%。manual Compact 与真正的 context-window exceeded recovery 仍是独立安全路径。
- Computer Use 的 persistent virtual cursor overlay 应持续绑定并发布在 exact target window 的紧邻上层，不以目标 app/window 是否 frontmost 为绘制门槛；后台时由 macOS 正常窗口层级自然遮挡，用户切回目标 app/window 后无需新 action 自动看到最后逻辑位置。不得自动 activate/raise、使用全局置顶 overlay、移动真实系统鼠标或走坐标 fallback。
- Morpheus 自身源码的主 checkout 固定为 `~/.morpheus/source_workspace`；普通开发 worktree 固定使用相邻的 `source_workspace-dev`、`source_workspace-dev-2`、`source_workspace-dev-3`，后续构建也从这套 checkout 执行，不再使用 `~/Projects/my-codex*`。
- 产品改动要选择合适的构建重启时机：重大 bugfix、重大 feature、Launcher/runtime/安装恢复链路改动，或需要真实安装态验收的修改，应从 `~/.morpheus/source_workspace` 立即构建 Launcher 期望的完整 Runtime Capsule并 full restart；低风险小修复不必每次单独重启，可以记录后与后续改动批量交付。必须区分“已 merge”和“已安装生效”，并持续记录待交付 commit 与当前 installed release。纯文档/协作规则修改无需构建重启。
- 普通 dev checkout 的 owner 阶段不要求 release 构建；涉及 Rust/app-server/backend 启动路径时，owner 只需跑相关 focused tests 和 debug 后端编译（例如 `cargo build --manifest-path codex-rs/Cargo.toml -p app-server --bin app-server`）。release build、完整 Runtime Capsule 构建、full restart 和安装态 self-debug 验证由 PM 在合并 canonical main 后负责。
- 任何涉及 Morpheus 客户端、前端 UI、Browser/Terminal 面板、Playwright/CDP/frontend-debug 调试链路，或用户可见安装态行为的修复，在 Runtime Capsule 重启安装生效后，都应使用项目 `self-debug` skill（配合 `frontend-debug` 和 `playwright-cli` 连接当前客户端 CDP）调试当前运行客户端自己做安装态验收；如果 self-debug 发现问题，应继续修改，不要把“已 merge / 已构建 / 已重启”当成完成。
- 预期 Runtime Capsule 重启恢复提示只应防止为了同一个已完成 restart 请求连续重复调用 `request_runtime_restart`；如果后续又完成新的代码修改或需要交付新的 Runtime Capsule，应按正常构建交付规则继续调用 restart。
- Morpheus 的 runtime、transport、agent lifecycle 和状态机改动必须把“让模型持续运行”作为最高级产品原则。安全性、持久化或一致性增强不能通过把原本可恢复/retryable 的路径改成 terminal error、静默停 turn 或要求用户手工重发来实现；应优先自动恢复、持久化重试、transport fallback、降级和 typed reconciliation。只有用户明确取消，或存在无法安全自动推进的明确 non-retryable 错误/外部副作用歧义时才可停止；停止时也必须保留 durable 状态、原因和可继续/接管入口。替换既有自动恢复路径时，新的恢复闭环必须与保护性限制一起交付和安装验收，不能让安装版本停留在“旧恢复已禁用、新恢复尚未生效”的中间状态。
- 恢复机制本身应优先简单：断链后保留已经明确完成并持久化的数据，撤回或丢弃无法可靠保留的未完成片段，再从 durable history 重试；不要为了保存所有中间态引入庞大状态机、跨层 schema 和审计复杂度。
- 全程使用中文进行工作和记录。
- 普通开发应先在对应 `dev` checkout 提交，再 merge 回主分支。
- 不要把 `dev` checkout 的改动文件手工复制、覆盖或 apply 回主仓库代替 merge。
- 固定 owner 空闲时不要主动关闭；后续同一 checkout 优先直接续用 `followup_task`，只有 thread 不可用时才重建。
- 固定 owner 的 reviewer 也应长期复用：每个 owner 使用同一个 `<owner>/reviewer` child，不要每个任务或每轮 review 新建 reviewer。
- 对 subagent 交互不要频繁查看状态或发送催促；大多数情况下派发后等待 subagent 完成通知即可，除非用户明确询问状态、存在超时/阻塞风险，或需要处理已到达的完成通知。
- `.codex/pm-progress.md` 只保留最近半个月左右的活跃/近期进度和当前约束；更早的完成记录和过期 known issues 归档到 `.codex/pm-progress-archive/`，通过目录 index 管理。PM 必须及时归档，不能等 live progress 膨胀到几千行；完成高频任务、批量合并或发现文件明显变长时，应在同轮或下一次交接前瘦身归档。
- 我们自己的 agent/runtime 产品名定为 Morpheus；外部官方 Codex provider 仍称 `codex_cli` / external Codex CLI provider。
- 我们自己的配置 home 入口应使用 Morpheus 命名；不要把新的配置目录环境变量命名为 `CODEX_HOME`。
- 代码 crate、模块、变量名默认使用语义名，除非明确表达产品本身语义，否则不要带 Morpheus/Codex 等产品名。
- ThreadProvider / agent provider 设计中 external agent 和内置 agent 都应作为一等公民平等对待；遇到能力不对等时，默认补齐 provider-neutral runtime 语义，而不是通过隐藏 external 工具或降低 external 能力来表面对齐。
- 对仍 loaded/running 的 thread，`thread/read` 必须直接返回后端 live runtime 的完整权威快照；不要读取持久化 history 后再由 app-server 或客户端与 live state 合并。持久化读取只用于 unloaded/cold restore 或明确的 durability fallback，客户端不负责拼装当前运行真相。
- 讨论或推进多个设计方向时，应把每个设计都作为一等公民平等对待；不要默认把某个设计降级为临时、次等或只能被隐藏的路径。
- workflow JS 脚本等待 agent 完成时应使用语义化 `await agent.wait()`；`poll_event` 是 agent 内部等待事件的 tool，`wf.pollEvent()` 只作为低层/advanced API 保留，不作为普通脚本的推荐等待入口。
- PM 汇报任务数量和状态时必须覆盖完整队列，包括 queued、dispatched、in-progress、merged、pending_capsule_delivery、installed_effective；不要只报当前正在验收或刚触发的任务，避免遗漏用户之前已提出但暂未派发的排队任务。
- Thread tree 的用户可见状态不要暴露 runtime 的 `loaded/notLoaded`，也不要显示 `Inactive` 或 `Idle`。正在执行显示 `Active`，等待显示对应 `Waiting`，没有当前工作且没有权威失败时统一显示灰色 `Done`；`Done` 表示当前工作已收口，不代表 thread 以后不能再次启动。
- 当已有 queued 任务解除阻塞且存在空闲、不冲突的 dev checkout 时，应主动并行派发；不要等用户追问才推进。若暂不派发，必须明确说明原因（例如 checkout 忙、依赖未 merge、文件/语义冲突或需要先验收高风险修复）。
- 做代码质量、模块化和性能优化时不要过度保守，不要只挑很小很安全的改动；在设计意图、不变量、禁止路径和回归矩阵清楚的前提下，应主动推进更大但连贯的优化 tranche。
- 当普通产品开发队列清空、没有高风险 merge、Runtime Capsule 构建重启或安装态验收在途时，PM 应主动利用空档安排代码清理、模块化或性能优化，不等用户重复提醒。代码健康任务仍遵守全局独占规则：在当前安全边界完成后启动，由 `owner_main` 优先承担；每轮选择一个高杠杆、可完整收口的大 tranche，完成 review/回归后重新评估产品队列，新产品任务到来时不得让无边界的长期重构阻塞交付。
- 涉及 UI、产品交互或用户可见工作流时，不要只围绕“要不要某个页面/面板/按钮”做局部实现，也不要 code-first。必须先把用户要完成的任务、入口/触发方式、运行中反馈、确认/取消/接管、错误恢复、审计证据、完成后的结果证明，以及与现有 Browser/Terminal/Conversation/RightPanel 等界面的关系说清楚；再决定 UI 形态和最小实现切片。
- UI/交互设计要把多个产品形态作为一等方案比较，而不是默认把第一个想到的形态当主方案、把其它方向降级为 workaround。最终 brief 应说明为什么推荐方案最符合用户偏好和当前产品约束。
## Working Style
- 优先直接修改代码或文档，不要只停留在分析。
- 对当前项目的 PM/owner 协作规则，应遵循 `.morpheus/agents/project-pm.agent.md`。
- 工作过程中如果识别到新的稳定用户偏好或长期项目事实，应分别更新 `.morpheus/instructions/user-preferences.md` 和 `.morpheus/instructions/project-understanding.md`。
- 以后开发新功能前要先说清楚实现方式；如果需求、语义边界或实现细节有不清楚的地方，先问清楚再推进。
- 派发给 owner 的任务 brief 不要只写目标和范围；要写完整设计意图、状态机约束、不变量、预期实现轮廓、禁止路径和验收测试矩阵，避免 owner 自行补全关键设计。
- owner 完成后，先按设计验收，再看测试验收；如果实现没有按 brief 的设计完成，即使测试通过也要返工。
