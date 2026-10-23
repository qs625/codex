# Morpheus Conversation UI Redesign v2

## 目标与边界

Conversation 是 Morpheus 的主要操作与审计工作区。本设计覆盖长对话定位、任务输入与配置、assistant/tool/command/subagent 运行状态、RightPanel 详情联动、approval、blocked/error/retry/takeover、completion proof，以及 Compact/reload 后继续。

设计保持当前三栏 shell：

- 左栏：Project、thread、agent 与生命周期导航；
- 中栏：Conversation 主线、typed audit items 与 composer；
- 右栏：Files、Git、Browser、Terminal、Workflow 等既有表面，以及所选审计项的上下文详情。

本设计不重构 Browser，不修改 runtime/schema/protocol，不把展示语义替换成虚构能力。Compact、Init Context、Initialization Tools、restored、stale 只表现现有 typed 事实。

## 当前安装态 baseline

安装态 release：`sha256:c3a4bc3144c3e067e9406fa5ce956afe99aeeb826defa3b3e2b456e7714fd678`，通过 CDP `127.0.0.1:9222` 连接 Electron 37.10.3。

![当前顶部与 Compact 状态](assets/conversation-ui-redesign-v2/baseline-current-top-compact.png)

![当前底部、activity 与 composer](assets/conversation-ui-redesign-v2/baseline-current-bottom.png)

本轮细化重新连接当前安装态 release `sha256:8920113d0f5558574501da93c20b21af84afa766f748ba0fb06d452c67cb49d1`，确认 Workspace tabs 的真实 shell：

![Workspace tabs 当前安装态 baseline](assets/conversation-ui-redesign-v2/baseline-workspace-tabs-2026-10-23.png)

- tabs 位于中间 Workspace 顶部、Conversation 内容之上，属于 `role=tablist` 的 Workspace object 导航；
- `/self` 为选中 tab，带 lifecycle 状态点、标签和关闭按钮；
- `conversation-ui-redesign-v2.md` 为未选中文档 tab，保持同一层级；
- `+` 创建新的 Workspace object；当前菜单可进入 Terminal、Browser 或 Chat；
- tab label 超长时省略，tab list 横向滚动；它不是 conversation filter；
- tab 可关闭、拖拽排序，选中/未选中状态由 `aria-selected` 与视觉底色共同表达。

**不可变约束：**所有 Conversation 设计必须原位保留 Workspace tabs。不得删除、移入左侧栏、合并进 RightPanel、替换为普通标题或改成 turn/filter 导航。

必须保留：

- 三栏 shell 与 Conversation/composer 同列关系；
- Workspace tabs 的位置、对象导航含义、选中/未选中、关闭、增加和横向溢出语义；
- typed tool、command、agent、Compact、Init Context、Initialization Tools 审计事实；
- RightPanel 的 Files、Git、Browser、Terminal、Workflow 等真实表面；
- live、reload、restored、stale 的真实状态语义。

需要改变：

- 长对话缺少清楚的当前位置、跳转入口和状态摘要；
- assistant、tool、command、subagent 的视觉层级相近，扫描成本高；
- activity 展开后占据主线，完成结果容易被中间过程淹没；
- 中栏选中项和 RightPanel 详情缺少明确联动；
- blocked/error 目前缺少稳定、就地、可接管的恢复层级；
- completion、Compact 和 reload 后继续缺少清楚的证明与连续性表达。

## 设计原则

1. Conversation 主线优先。用户请求、关键 assistant 说明、当前活动和最终结果形成第一阅读层。
2. typed audit 事实不丢失。活动默认折叠成分组摘要，只展开一个当前或选中项。
3. 状态不只依赖颜色。Running、Waiting、Blocked、Completed、Restored、Stale 均使用文字、图标和颜色共同表达。
4. 详情按需进入 RightPanel。中栏选中态必须与右栏标题、来源和状态一致。
5. composer 是单一任务入口。附件、运行配置、cwd、模型、权限范围和提交/停止相邻可见。
6. 错误不打断审计链。保留已完成事实，并明确提供重试、接管和取消。
7. 完成必须有证明。结果、变更、测试和用时同时呈现，过程仍可展开复核。

## 主设计图

![Conversation 主设计图](assets/conversation-ui-redesign-v2/morpheus-conversation-main-design.png)

主设计图展示运行中的长任务：顶部保留 thread 状态、`12 / 38` 位置提示、Compact/Init Context/Initialization Tools；中部按 typed item 分组活动；只展开当前 command；右栏与中栏选中项同步显示 `Command details`；composer 保留附件、run config、cwd、模型、权限和停止操作。

### Tabs 固定后的细化主设计图

![Conversation tabs 细化主设计图](assets/conversation-ui-redesign-v2/morpheus-conversation-main-design-tabs-refined.png)

细化图把 Workspace tabs 固定为 shell 第一层；Conversation 内采用 hybrid turn folding，并把 Commands 与 Inter-agent 分成不同的 typed groups。选中的 Init Context 在 RightPanel 展示来源、大小、token 与 provenance，不从 raw marker 反解内容。

## Reference provenance

| Step | Derived crop | Original full screenshot | App / source / capture | 采用 | 拒绝 |
| --- | --- | --- | --- | --- | --- |
| A | `step-a-dsh-long-conversation.png` | `reference-dsh-session-completion-error.png` | DeepSeek Harness 本地真实运行 UI；原始 `/tmp/morpheus-conversation-redesign/dsh-session.png`；2026-10-23 核验转存 | 会话选中、正文位置标记、长对话导航 | DSH 品牌、大面积空白、仅 hover 浮层 |
| B | `step-b-codex-composer.png` | `reference-codex-conversation-composer-output.png` | 官方 Codex 桌面真实 UI；实际 App 截图；2026-10-23 核验 | composer 内就近放附件、权限、模型与提交 | 深色品牌皮肤、巨型输入框、仅用颜色表达权限 |
| C | 暂无 | 暂无 | **暂无真实参考 UI**。官方 Codex 实际任务提交受 target-bound Computer Use/辅助访问限制，未取得 running/tool/subagent 截图 | 仅以 Morpheus 现有 typed live 状态设计自身画面 | 完成态、代码、机制图或草稿冒充运行态 |
| D | `step-d-codex-output-panel.png` | `reference-codex-conversation-composer-output.png` | 官方 Codex 桌面真实 UI；实际 App 截图；2026-10-23 核验 | 按需右栏、来源分组、主线到详情联动 | 常驻漂浮卡、无选中关系 |
| E1 | `step-e1-dsh-confirmation.png` | `reference-dsh-preview-confirmation.png` | DeepSeek Harness 本地真实运行 UI；原始 `/tmp/morpheus-conversation-redesign/dsh-initial.png`；2026-10-23 核验转存 | 保留背景上下文、理由清楚、主操作明确 | 所有 approval 都用全屏阻断 modal |
| E2 | `step-e2-dsh-error.png` | `reference-dsh-session-completion-error.png` | DeepSeek Harness 本地真实运行 UI；2026-10-23 核验转存 | 错误就地靠近失败 turn、原因可扫读 | 只有红字、恢复动作藏在溢出菜单 |
| F1 | `step-f1-dsh-completion.png` | `reference-dsh-session-completion-error.png` | DeepSeek Harness 本地真实运行 UI；2026-10-23 核验转存 | 明确 Completed 与用时，再呈现结果 | 只靠绿点、没有产物/测试/变更证明 |
| F2 | 暂无 | 暂无 | **暂无真实参考 UI**。截至 2026-10-23 未取得可核验 Compact/reload continuity UI | 只表现 Morpheus 已有 Compact/restored/stale typed 事实 | Claude 机制图、普通完成态或伪截图冒充真实参考 |

所有 derived crop 由 `sips` 从对应 original 非破坏性导出。Claude Code compaction/streaming 图片只用于机制理解，未进入本交付目录，也不计作真实 App UI 证据。Codex 未提交任务草稿同样未进入证据集。

### 细化主题 reference mapping

| Theme / state | 真实参考 | 采用 | 明确不证明 / 拒绝 |
| --- | --- | --- | --- |
| Workspace tabs shell | `baseline-workspace-tabs-2026-10-23.png`，Morpheus 当前安装态，CDP 9222 | tabs 的真实位置、tablist 层级、selected/unselected、close、add、horizontal overflow | 它是产品 baseline，不是外部参考 App |
| Init Context source inspector | `step-d-codex-output-panel.png`，Codex 实际 UI | 右栏来源分组、按需展开 | 不证明 Init Context runtime 语义 |
| Init Context initial/reinjected/truncated/failed | **暂无真实参考 UI** | 依据 Morpheus typed facts 设计 | 不使用 raw marker、Claude 机制图或普通消息卡冒充 |
| Hybrid turn continuous reading | `reference-codex-conversation-composer-output.png`，Codex 实际 UI | conversation 与 composer 连续阅读 | 不复制深色品牌皮肤 |
| Historical long turn | `step-a-dsh-long-conversation.png`，DSH 实际 UI | 长会话位置感、完成状态 | 不复制 hover-only 导航 |
| Approval/blocked/error 不折叠 | `step-e2-dsh-error.png`，DSH 实际 UI | inline error 与恢复入口 | 不证明 Morpheus retry/takeover runtime |
| Compact/reload folding continuity | **暂无真实参考 UI** | 依据 Morpheus typed boundary/restored/stale 设计 | 不使用机制图冒充 |
| Multi-command source/log detail | `step-d-codex-output-panel.png`，Codex 实际 UI | source/output 详情层级 | 不证明批量或并行 command UI |
| Multi-command batching/parallel | **暂无真实参考 UI** | 依据现有 command typed status 设计 | 不使用完成态或 generic task list |
| Multi-agent result/source detail | `reference-codex-workspace-output.png`，Codex 实际 UI | 结果和来源组织 | 不证明 agent identity、parent-child 或 lifecycle |
| Multi-agent running/nesting | **暂无真实参考 UI** | 依据 Morpheus agent path/lifecycle 设计 | 不使用 command list 伪装 agent UI |

## Storyboard

### A–D

![Storyboard A–D](assets/conversation-ui-redesign-v2/morpheus-conversation-storyboard-a-d.png)

#### A 定位当前工作

用户从 sticky 状态摘要或位置提示跳到当前活动 turn。Conversation 保持 `12 / 38` 和轻量位置轨道，长对话滚动后仍知道当前位置与运行状态。

参考：`step-a-dsh-long-conversation.png`，来源为 DeepSeek Harness 实际 UI。

#### B 发起带配置与附件的任务

用户在同一 composer 添加附件并确认 run config、cwd、模型与权限范围后发送。发送后 composer 原位进入 stop 状态，不另开流程面板。

参考：`step-b-codex-composer.png`，来源为 Codex 实际 UI。

#### C 查看 assistant/tool/subagent 运行

assistant 流式内容保持在主线，Command、Tool、Subagent 以 typed 分组行持续更新；只展开当前 command，其余活动保留状态摘要和时间。

参考：**暂无真实参考 UI**。不得用完成态、机制图或未提交草稿代替。

#### D 展开详情并联动 RightPanel

用户选择一个 command/tool/subagent 行，中栏显示明确选中态，RightPanel 同步展示相同 item 的来源、状态、输出、时间和操作。关闭或换选时，右栏随 typed selection 更新。

参考：`step-d-codex-output-panel.png`，来源为 Codex 实际 UI。

### E1–F2

![Storyboard E1–F2](assets/conversation-ui-redesign-v2/morpheus-conversation-storyboard-e1-f2.png)

#### E1 Approval / 确认

需要权限时，在触发 command 下方展开 inline approval，显示原因、命令摘要、范围与审计来源。用户可取消、仅本次允许或始终允许，Conversation 上下文保持可见。

参考：`step-e1-dsh-confirmation.png`，来源为 DeepSeek Harness 实际 UI。

#### E2 Blocked / Error / Retry / Takeover

失败后同一 turn 进入 Blocked，保留此前完成的审计项，并在错误卡内直接提供重试、接管和取消。重试继续原任务；接管停止自动推进并把 composer 置于用户可编辑状态。

参考：`step-e2-dsh-error.png`，来源为 DeepSeek Harness 实际 UI。

#### F1 Completion proof

完成后顶部和任务组进入 Completed，主线呈现结果、变更文件、测试和用时；activity 折叠为可复核摘要，提供查看变更和打开结果。

参考：`step-f1-dsh-completion.png`，来源为 DeepSeek Harness 实际 UI。

#### F2 Compact / Reload 后继续

Compact/reload 后顶部明确显示 Context compacted、Restored 和 stale 数量；Compact boundary、Init Context 与 Initialization Tools 仍作为可审计 typed rows，completion proof 保留，composer 可继续输入。

参考：**暂无真实参考 UI**。Claude 机制图不计作证据；设计不增加 checkpoint、自动回滚或其他未确认能力。

## 组件与状态 contract

### Conversation header

- thread 名称与 lifecycle；
- Running、Waiting、Blocked、Completed、Restored、Stale 等文字状态；
- 长对话位置，如 `12 / 38`；
- Compact、Init Context、Initialization Tools 的现有入口或状态；
- 不用大面积恢复 banner 挤占正文。

### Turn 与 activity group

- 用户请求和关键 assistant 说明为主阅读层；
- typed items 以 Command、Tool、Subagent、Approval、Error、Completion 分组；
- 默认只展开当前或选中 item；
- Completed group 可折叠成一行摘要，但审计事实可恢复；
- streaming/running 使用稳定行高，避免内容到达造成 viewport 跳动。

### Composer

- 附件、run config、cwd、model、reasoning/permission scope 均在提交前可见；
- running 时提交键转换为 stop；
- blocked/takeover 后保留原输入上下文，不自动伪造新任务；
- 配置文字必须可读，不只依赖图标或颜色。

### RightPanel

- 由中栏 typed selection 驱动；
- 标题、item 类型、状态、来源和时间必须与选中项一致；
- command 显示命令、cwd、live/final output、copy/rerun/stop；
- 文件、Git、Browser、Terminal、Workflow 维持既有 surface，不为 Conversation redesign 重构。

### Approval 与恢复

- approval 默认 inline，贴近触发项；
- blocked/error 保留 durable completed facts；
- retry、takeover、cancel 始终在错误附近可见；
- 有 ambiguous external side effect 时只显示 runtime 提供的 blocked/reconciliation 事实，不假设可以安全重试。

### Completion 与 continuity

- completion proof 至少包含结果、变更、验证与用时；
- Compact/reload 后不改写历史，不生成伪 tool output；
- restored/stale 必须是 typed facts；UI 不从 raw marker 猜测；
- stale 状态不可只用黄色图标，需显示数量或说明。

## 细化一：Init Context 生命周期

![Init Context lifecycle storyboard](assets/conversation-ui-redesign-v2/storyboard-init-context-lifecycle.png)

### 方案比较

| 方案 | 优点 | 问题 | 结论 |
| --- | --- | --- | --- |
| Inline fixed section | 初始化事实与对话时间顺序一致，reload 后容易定位 | 全量内容占据主线，长来源列表会压过用户任务 | 只保留摘要，不直接展开全文 |
| Turn-attached card | 容易说明 Init Context 属于哪个 turn | Init Context 是 thread initialization fact，不应伪装成用户或 assistant 消息；Compact 重注入也不自然隶属于普通 turn | 不推荐作为主要归属 |
| Dedicated inspector / RightPanel source view | provenance、来源、大小、token、截断与错误可以完整呈现；不打断阅读 | 必须有中栏选中态和明确返回路径 | 推荐作为详情层 |

**推荐组合：inline typed summary + RightPanel inspector。** Conversation 中保留一行稳定摘要；选中后在 RightPanel 展开完整来源、内容与恢复状态。Initialization Tools 使用相邻但独立的 typed row，绝不合并进 Init Context 正文。

### Story

#### I1 初始摘要

thread 初始化后先插入 `Init Context · Current · 42.8 KB · 10.7k tok · 6 sources`，下一行独立显示 `Initialization Tools · 8 tools`。用户消息和 assistant 输出从两行 typed initialization facts 之后开始。

参考：**暂无真实参考 UI**。当前安装态 Morpheus 证明这些 typed items 存在，但不作为外部参考 App。

#### I2 来源详情

用户选择 Init Context 摘要，Conversation 保持原位选中态；RightPanel 展示来源列表、canonical path、贡献字节、token、created-at、model/config layer、Copy content 与 Locate in workspace。

参考：`step-d-codex-output-panel.png`，采用 Codex 真实输出面板的来源分组与按需右栏；拒绝其品牌与漂浮卡形态。

#### I3 Compact 后重注入

Compact boundary 之后新增 `Init Context · Reinjected · Restored` typed item。旧 Init Context 保持审计可见并标记 Superseded；不得修改旧记录或把重注入伪装成原始初始化。

参考：**暂无真实参考 UI**。Claude 机制图不计作 App UI 证据。

#### I4 截断、错误与重试

截断态摘要显示实际大小、限制、遗漏字节与来源数量；仍允许查看 provenance 和复制现有内容。重注入失败时展示 typed error、Retry；只有 runtime 明确提供 durable previous context 时才显示 `Use last durable context`。

参考：**暂无真实参考 UI**。不得从 raw marker、assistant envelope 或缺失 output 猜测错误。

### Init Context 状态矩阵

| 状态 | Conversation 摘要 | RightPanel | 操作 | 折叠 |
| --- | --- | --- | --- | --- |
| Current | 来源数、bytes、tokens、Current | provenance、来源、内容 | Copy、Locate | 摘要可收起，状态不可隐藏 |
| Initialization Tools | 工具数、来源、完成/失败 | 工具清单与注入来源 | Copy、定位定义 | 与 Init Context 分开 |
| Reinjected | Reinjected、Compact boundary、时间 | 本次重注入来源与前一 revision | Copy、比较来源 | boundary 不可折叠 |
| Restored | Restored、revision、stale 数 | restore 来源与 freshness | Refresh 仅在 runtime 支持时 | stale 警告不可隐藏 |
| Superseded | 旧 revision、Superseded | 原始 provenance | Copy | 历史可折叠 |
| Truncated | limit、实际/保留 bytes、omitted | 来源级贡献、截断原因 | View sources、Copy retained | 摘要不可消失 |
| Failed | typed error、时间 | error type、source、retryability | Retry；有证据时使用 durable context | 不可折叠 |

### 与其他表面的关系

- Workspace tabs：Init Context 只属于当前选中 thread tab；切换文档/Terminal/Browser tab 不改变其语义。
- Conversation：它是 typed initialization fact，不是 user/assistant bubble，不参与普通消息引用样式。
- RightPanel：选中摘要后以 source inspector 展开；关闭详情不改变历史。
- Compact：每次 boundary 与 reinjection revision 形成新的审计事实。
- reload/restored：从 persisted typed history 投影；loaded/running thread 使用 live snapshot，不从 DOM 或 raw marker 重建。

## 细化二：Turn folding

![Hybrid turn folding storyboard](assets/conversation-ui-redesign-v2/storyboard-turn-hybrid-folding.png)

### 方案比较

| 方案 | 优点 | 问题 | 结论 |
| --- | --- | --- | --- |
| None / 完全不折叠 | 时间线最连续，所有审计事实立即可见 | 长 turn 和工具批量淹没用户问题、关键答案与当前工作 | 不推荐作为默认 |
| All / 全按 turn 折叠 | 高密度，历史定位快 | active、approval、blocked、error、completion proof 容易被隐藏；跨 turn 阅读断裂 | 不推荐 |
| Hybrid / 混合折叠 | 保留当前与异常状态，压缩冗长已完成过程 | 需要明确阈值和 restore 规则 | **推荐** |

### 默认规则

- active turn 永远展开；
- completed turn 在满足以下任一条件时，离开 active 后自动折叠：`>= 8 typed items`、内容高度预计超过 `480 px` 或 `>= 3 commands/inter-agent items`；
- 短 completed turn 保持展开，避免每条消息都变成手风琴；
- 用户手动展开/折叠偏好只作为 display preference；reload 后可恢复，但不能覆盖 mandatory-visible 状态；
- 同时最多一个历史长 turn 展开；展开历史时当前 active turn 保持锚定和可跳回；
- 不跨 Compact boundary 合并或折叠 turn。

### 永不自动折叠

- 当前 streaming/running/waiting item；
- approval 与完整确认范围；
- blocked、error、retry、takeover、cancel；
- ambiguous side effect / reconciliation 状态；
- Compact boundary 与当前 Init Context/reinjection；
- stale/restored 警告；
- 最新 completion proof；
- 用户或 assistant 当前选中的引用目标。

### Story

#### T1 Active 保持展开

用户发起任务后，当前 user message、assistant streaming、Commands 和 Inter-agent 状态连续展示；turn header 提供 Running、数量和 elapsed，但折叠控制不允许隐藏 live facts。

参考：`reference-codex-conversation-composer-output.png`，采用连续对话与 composer 锚定；拒绝深色品牌皮肤。

#### T2 历史 Turn 自适应折叠

短 completed turn 保持正文，长 completed turn 收为结果摘录、item 数、用时和状态。用户展开一个历史 turn 时，不改变 event 顺序，也不把不同 turn 合并。

参考：`step-a-dsh-long-conversation.png`，采用长会话导航与完成状态；拒绝仅靠 hover。

#### T3 关键状态不可折叠

Needs approval 与 Blocked/Error turn 即使已离开 active 也保持可见，直到用户确认、取消、重试或接管，或 runtime 给出终态。

参考：`step-e2-dsh-error.png`，采用 inline error 与恢复入口。

#### T4 Compact / Reload 连续

reload 后恢复历史 completed turn 的折叠偏好，同时保留 Compact boundary、Restored/Stale、当前 Init Context 与最新 completion proof。

参考：**暂无真实参考 UI**。

## 细化三：多个 Command items

![Multi-command storyboard](assets/conversation-ui-redesign-v2/storyboard-multi-command.png)

### 方案比较

| 方案 | 优点 | 问题 | 结论 |
| --- | --- | --- | --- |
| Flat stream | 少量命令自然、时间线直接 | 批量/并行时噪声大，日志把 assistant 输出切碎 | 仅用于 1–3 项 |
| Per-type groups | Command 语义清晰，状态计数稳定 | 少量 item 也套容器会增加层级 | 批量时使用 |
| Adaptive groups | 少量 flat、批量 group，兼顾连续阅读和密度 | 规则必须稳定，不可随 viewport 抖动 | **推荐** |

### 聚合规则

- 同一 turn 内 `1–3` 个 command 直接显示独立行；
- 第 `4` 个 command 到达时原位升级为 `Commands · N` typed group，不移动到 turn 外；
- group header 显示 running/success/failed/blocked/cancelled/queued 计数；
- 保持 event 原始顺序；不能为了把失败置顶而重排审计历史；
- 折叠态仍显示所有 running、blocked、failed 和最新 success，其他项目汇总为 `显示其余 N 项`；
- 并行 command 每项独立显示 elapsed/progress/exit；不把并行等同 agent parent-child；
- 一次只展开一个完整 command log；其余保持行级摘要；
- 选中行驱动 `Command details`，显示 command、cwd、session/PID（仅有 typed fact 时）、live/final output、开始/结束、exit、Copy、Open in Terminal、Stop；
- Terminal 是详情/继续观察表面，Live Commands 是监控索引；两者不拥有或重写 Conversation 的 typed history。

### Command 状态矩阵

| 状态 | 行级反馈 | RightPanel | 操作 |
| --- | --- | --- | --- |
| Queued | queued、序号 | 计划来源 | Cancel（若支持） |
| Running | spinner、elapsed、进度/最近输出 | live log、cwd、session | Stop、Open in Terminal |
| Success | exit 0、duration、结果摘录 | final output、产物 | Copy、Rerun |
| Failed | exit/error、duration | typed error、完整尾部日志 | Retry、Take over |
| Blocked | 原因、approval/reconciliation | scope、风险、side-effect evidence | Approve/Cancel/Take over |
| Cancelled | cancelled by、时间 | 已确认输出与未完成事实 | Rerun as new command |

### Story

- C1：1–3 项保持 flat；参考 **暂无真实参考 UI**。
- C2：达到 4 项后聚合；参考 **暂无真实参考 UI**。
- C3：并行项独立反馈，选中项联动 RightPanel/Terminal；参考 `step-d-codex-output-panel.png`。
- C4：failed/blocked/cancelled 不隐藏，恢复动作原位；参考 `step-e2-dsh-error.png`。

## 细化四：多个 Inter-agent items

![Multi-agent storyboard](assets/conversation-ui-redesign-v2/storyboard-multi-agent.png)

### 与 Command 的语义边界

| Command | Inter-agent |
| --- | --- |
| 一个 shell/tool execution | 一个有 identity、role、canonical path 与 lifecycle 的协作者 |
| 终态以 exit/output 为主 | 终态以 status、result、deliverable 与 child lifecycle 为主 |
| 并行是多条 execution lane | 并行和嵌套包含 parent-child/subtree |
| RightPanel 是 command、cwd、log | RightPanel 是 agent identity、parent、task、update、result |
| 可跳 Terminal/Live Commands | 可跳 agent conversation/history |

禁止用 generic Activity 抹平两者，也禁止用 command PID 推断 agent identity。

### 方案比较

| 方案 | 优点 | 问题 | 结论 |
| --- | --- | --- | --- |
| Flat stream | 1–2 个 child 容易读 | 3+ agent 与 parent-child 会失去层级 | 仅用于少量 direct child |
| Per-type groups | 统一 Inter-agent 入口 | 单 agent 也增加多余容器 | 批量使用 |
| Adaptive groups | 少量直出、批量聚合、嵌套保留树 | 需限制深度与展开数量 | **推荐** |

### 聚合与层级规则

- `1–2` 个 direct child 显示独立 Inter-agent card；
- 第 `3` 项起原位升级为 `Inter-agent · N` group；
- parent-child 永远显示连接线、canonical path 和 role；不能只靠缩进；
- inline 最多展示两层，更多层级显示 `查看子树`，RightPanel 展开完整路径；
- preserve spawn/event order；同 parent 的 children 连续展示，但不移动跨 parent item；
- running、waiting、blocked、failed 可见；completed/cancelled 折叠为一行 result summary；
- 一次只展开一个 agent 的长 update/result；
- parent notification 是 lifecycle/update signal，不等于 subtree complete；UI 必须依据 typed lifecycle；
- completion proof 汇总 delivered、failed、blocked、cancelled，并链接每个 agent 的 result。

### Inter-agent 状态矩阵

| 状态 | 行级反馈 | RightPanel | 操作 |
| --- | --- | --- | --- |
| pending/init | role、path、parent、任务 | spawn metadata | Cancel（若支持） |
| running | current task、last update、elapsed | identity、parent、latest update | Send follow-up、Take over |
| waiting | waiting reason/target | awaited event/child | Send input、Take over |
| completed | result/deliverable、timestamp | final result、evidence links | Open history |
| failed | typed failure、last durable update | failure、retriability | Retry as new agent（若支持） |
| blocked | reason、required input/reconciliation | blocker、side-effect evidence | Send input、Take over、Cancel |
| cancelled | cancelled by、time、retained result | retained evidence | Open history |

### Story

- A1：1–2 agent 直接展示 role、path 与 current work；参考 **暂无真实参考 UI**。
- A2：3+ 聚合，显示并行和 parent-child；参考 **暂无真实参考 UI**。
- A3：选中 agent 后 RightPanel 展开 identity、关系和 result；`reference-codex-workspace-output.png` 只参考来源/结果组织，不证明 agent 语义。
- A4：blocked 不隐藏，completion proof 按 agent result 汇总；`step-e2-dsh-error.png` 只参考 inline recovery placement。

## Workspace tabs 固定 shell 验收

每张新增主图或 storyboard 必须肉眼同时看到：

1. 中间 Workspace 顶部的 tab strip；
2. 选中 `/self` tab、状态点和关闭按钮；
3. 未选中的 `conversation-ui-redesign-v2.md` tab 和关闭按钮；
4. `+` Add workspace tab；
5. tabs 下方才是 Conversation；
6. 左栏仍是 Projects，右栏仍是 Thread Analysis/File Preview/Git/Browser/Terminal/Workflow。

窄宽度时 tabs 横向滚动并省略 label，不允许折成多行、挤入侧栏或变成 overflow 菜单后完全隐藏当前 tab。

## 实现 brief

1. 保持现有 Workspace tabs DOM/语义、位置、选中/关闭/增加/拖拽/横向滚动行为不变，在其下实现 Conversation 细化。
2. 在现有三栏 shell 内实现 sticky Conversation header、长对话位置提示和状态摘要。
3. 实现 Init Context inline typed summary、Initialization Tools 独立行与 RightPanel source inspector；所有状态来自 typed display contract。
4. 以 hybrid 规则折叠 historical completed turns，不允许隐藏 active/approval/blocked/error/Compact/completion proof。
5. 分别实现 Commands 与 Inter-agent adaptive groups，使用不同 icon、metadata、状态和 RightPanel details。
6. 建立 Conversation selection 与 RightPanel detail 的显式状态关系，reload 后仅从 typed item 恢复。
7. 统一 composer 的附件、运行配置、cwd、模型、权限和 send/stop 状态。
8. 为 approval、blocked/error、retry/takeover 添加 inline 状态，不用全局 modal 取代主线。
9. 将 completion proof 与 Compact/restored/stale continuity 放入真实 event/history 投影；不得解析 raw marker 补 UI。
10. 实现后除原 A–F2 外，逐步重放 I1–I4、T1–T4、C1–C4、A1–A4。

## 验收

- 所有帧保持同一三栏布局、视觉 token、thread 数据和组件层级；
- 所有帧保持 Workspace tabs 的真实位置、层级、状态与对象导航语义；
- 长对话中当前位置、当前状态和最终结果可在一次扫视中找到；
- activity 默认紧凑，任何时刻不超过一个详情常驻展开；
- 中栏选中项与 RightPanel 内容一一对应；
- approval、retry、takeover、cancel 都有明确入口；
- completion 同时给出结果、测试和变更证明；
- Compact/reload 后 completion、Init Context、Initialization Tools 与 restored/stale 事实可见；
- C 与 F2 的 reference 区明确标记“暂无真实参考 UI”，不出现机制图或伪截图；
- Browser 等既有 RightPanel surface 未被重新设计或语义替换。
- Commands 与 Inter-agent 从 icon、metadata、group title、层级和 RightPanel 内容上明确区分；
- 任何聚合/折叠都不重排 persisted event 顺序，不从 raw marker 生成 display item。

## 最终 ImageGen prompts

### 主设计图

```text
Use case: ui-mockup. Generate one complete, readable, realistic Morpheus desktop UI at 16:10 landscape. Preserve the current three-column shell: project/thread navigation left, Conversation center, contextual RightPanel right. Use a compact light desktop-tool visual system with neutral backgrounds, subtle borders, restrained teal/blue semantic accents, and no gradients. Show a long running engineering task with sticky header, Running, 12 / 38, Compact, Init Context, Initialization Tools; scan-friendly typed rows Command · Running, Tool · Completed, Subagent · 2 active; only one command expanded; a selected row linked to RightPanel Command details; and a bottom composer with attachment, run config, cwd, model, permission and stop/send. Represent only existing typed audit/runtime facts. Avoid giant bubbles, marketing UI, floating-card overload, all tools expanded, dark theme, fake Browser redesign, and invented runtime capabilities.
```

输入：两张 Morpheus baseline、A 的 DSH reference、B 的 Codex composer crop、D 的 Codex output crop。

### Storyboard A–D

```text
Create a readable 2×2 storyboard with complete three-column Morpheus frames labeled A 定位, B 发起, C 运行中, D 查看详情. All panels inherit exactly the same light visual system, project data, thread /self, components and layout as the main design. Each panel includes the complete Morpheus state, a small bordered reference inset, and one short Chinese caption. A uses the DSH long-conversation screenshot; B uses the Codex composer screenshot; C shows streaming assistant and typed Command/Tool/Subagent activity but its reference inset must say 暂无真实参考 UI / 不可用完成态代替 and contain no screenshot or diagram; D shows an explicit selected center item linked to RightPanel Command details and uses the Codex output-panel screenshot. Avoid isolated widgets, fake C evidence, different styles, long prose, giant bubbles and invented runtime capabilities.
```

输入：主设计图、A/B/D derived references。

### Storyboard E1–F2

```text
Create a readable 2×2 storyboard with complete three-column Morpheus frames labeled E1 确认, E2 恢复, F1 完成, F2 继续. All panels inherit exactly the same visual system and data. E1 shows inline approval attached to the triggering command with reason, scope and cancel/allow actions and uses the DSH confirmation screenshot. E2 shows the same turn Blocked with explicit 重试/接管/取消 and uses the DSH inline-error screenshot. F1 shows Completed with result, files, tests, duration and completed activity and uses the DSH completion screenshot. F2 shows Context compacted, Restored, 1 stale, compact boundary, collapsed Init Context and Initialization Tools, retained completion proof and ready composer; its reference inset must say 暂无真实参考 UI / 机制图不计作证据 and contain no screenshot or diagram. Do not add checkpoint restore, automatic rollback or unsupported recovery powers.
```

输入：主设计图、E1/E2/F1 derived references。

最终单点修正：仅将 F1 顶部 `Running` 改为 `Completed`，并将 `Subagent · 2 active` 改为 `Subagent · Completed`；其余画面、reference 和 F2 缺口说明保持不变。

### Tabs 细化主图 prompt

```text
Generate one complete 16:10 Morpheus desktop UI. Preserve the installed three-column shell and the 38px horizontal Workspace object tab strip exactly above Conversation: selected /self with lifecycle dot and close X, unselected conversation-ui-redesign-v2.md with close X, and circular + Add workspace tab. It remains a horizontally scrollable object-tab strip, never sidebar navigation or a filter. Show hybrid-folded turns, separate Commands and Inter-agent groups, Init Context and Initialization Tools as distinct typed rows, a Compact/reinjected/restored boundary, and a selected Init Context driving RightPanel provenance/source details. Keep Thread Analysis, File Preview, Git, Browser, Terminal and Workflow surfaces recognizable. Do not parse raw markers or invent runtime capabilities.
```

### Init Context storyboard prompt

```text
Create a 2×2 complete-Morpheus storyboard: I1 initial typed summary with separate Initialization Tools; I2 selected Init Context with RightPanel provenance/source details and Codex output-panel reference; I3 Context compacted plus a new Reinjected/Restored Init Context while the old one remains Superseded; I4 Truncated and Reinjection failed with typed error, Retry and durable-context action only when supported. Every frame preserves the exact Workspace tabs shell. Missing external references must say 暂无真实参考 UI.
```

### Hybrid turn folding storyboard prompt

```text
Create a 2×2 complete-Morpheus storyboard: T1 active turn remains fully open; T2 only long historical completed turns fold to metadata/result summaries; T3 approval and blocked/error/retry/takeover remain open; T4 reload restores fold preference but keeps Compact boundary, current Init Context, stale warning and latest completion proof visible. Never fold across Compact boundaries or reorder turns. Preserve Workspace tabs in every frame and label missing Compact/reload reference 暂无真实参考 UI.
```

### Multi-command storyboard prompt

```text
Create a 2×2 complete-Morpheus storyboard: C1 1–3 commands remain flat; C2 the fourth command upgrades in place to Commands · N with typed counts; C3 parallel commands show independent progress and selected Command details linked to Terminal; C4 failed/blocked/cancelled commands remain visible with retry/takeover/cancel. Preserve event order, one expanded log, command icons/monospace metadata, and Workspace tabs. Never use agent tree semantics or a generic Activity group.
```

### Multi-agent storyboard prompt

```text
Create a 2×2 complete-Morpheus storyboard: A1 1–2 agents remain direct cards with role/path/current work; A2 3+ aggregate as Inter-agent · N while preserving parent-child lines and parallel siblings; A3 selected agent drives Agent details with canonical path, role, parent, lifecycle, task and result; A4 running/completed/failed/blocked/cancelled coexist, blocked remains expanded and completion proof summarizes delivered results. Preserve Workspace tabs. Never use command/terminal icons, flatten parent-child, or invent unsupported restart/delete actions.
```

## 已知证据缺口与风险

- C 缺少真实外部 App running/tool/subagent UI。当前设计依据 Morpheus 已有 typed live 状态，不宣称有外部视觉证据。
- F2 缺少真实外部 App Compact/reload continuity UI。当前设计只使用 Morpheus 已确认的 Compact/restored/stale 事实。
- Init Context reinjection/truncation/failure、multi-command batching/parallel、multi-agent running/nesting 缺少对应外部真实 UI；storyboard 中均明确标缺口或限定参考只证明视觉组织模式。
- ImageGen 对极小字号并非确定性排版工具；图片内只承担短标签和视觉层级，准确交互文案与 contract 以本文为准。
- Storyboard 是实现目标，不是 runtime 能力证明。实现后必须在真实安装态重放与验收。
