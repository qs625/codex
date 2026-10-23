# Morpheus Conversation UI Redesign v2

## 0. 全局固定约束

- Workspace tabs 是中间 Workspace 顶部的固定对象导航：保留原位、`role=tablist`、选中/未选中、状态点、关闭、增加、拖拽、label ellipsis 与横向滚动语义。Conversation 始终位于 tabs 下方。
- 一张状态图只表现一个用户动作完成后的一个完整 Morpheus UI 状态。禁止 montage、前后对比、多步骤同图、reference inset 和“暂无参考”占位框。
- 真实参考 App 截图必须是独立文件，并在对应步骤中单独链接；没有可核验参考时只写“暂无真实参考 UI”。
- 展示只消费 typed `EventMsg -> ThreadItem`、live runtime snapshot 与 persisted typed history。不得从 raw marker、assistant envelope、DOM、command PID 或 legacy parser 反解 UI 事实。
- 状态图是实现目标，不是能力证明。Retry、Take over、Refresh、Rerun、Use durable context 等操作只有 runtime 提供相应 typed capability 时才出现。
- loaded/running thread 使用 provider-neutral live runtime 的完整单快照；unloaded/cold restore 才读取 persisted history。UI 不自行合并或伪造两类来源。

当前固定 shell 证据：

- [Workspace tabs 安装态 baseline](assets/conversation-ui-redesign-v2/baseline-workspace-tabs-2026-10-23.png)
- [Conversation 顶部与 Compact baseline](assets/conversation-ui-redesign-v2/baseline-current-top-compact.png)
- [Conversation 底部与 composer baseline](assets/conversation-ui-redesign-v2/baseline-current-bottom.png)

---

## 1. Init Context

### 用户任务与问题

用户需要知道模型实际收到哪些初始化内容、来源是否完整、Compact 后是否重注入，以及 reload 后是否 restored/stale。当前长内容若全部进入主线会淹没任务；只显示一个模糊标记又无法审计来源、截断和失败。

### 当前 baseline / 必须保留

- 当前产品已有 Init Context、Initialization Tools、Compact、Restored、Stale 等 typed 事实；必须保留其时间顺序和审计身份。
- Init Context 是 thread initialization fact，不是 user/assistant bubble，也不属于普通 turn。
- Initialization Tools 是相邻但独立的 typed row，不能并入 Init Context 正文。
- Workspace tabs 固定 shell、Conversation 主线和现有 RightPanel surfaces 保持不变。

### 方案比较与推荐

| 方案 | 优点 | 风险 | 结论 |
| --- | --- | --- | --- |
| Inline 全文 | 时间顺序直接 | 大量来源内容压过任务 | 拒绝 |
| Turn-attached card | 容易关联某次请求 | 错误暗示它属于普通 turn | 拒绝 |
| 仅 RightPanel | 主线最简 | 初始化事实难发现 | 拒绝 |
| Inline typed summary + RightPanel inspector | 主线可扫读，详情可审计 | 需要稳定 selection contract | **推荐** |

### 信息架构 / 视觉层级

1. Conversation 主线：一行 Init Context 状态、revision、bytes、tokens、source count。
2. 相邻主线：独立 Initialization Tools 行。
3. RightPanel：canonical path、来源贡献、created-at、revision、freshness、typed error 与 runtime 提供的操作。
4. Compact boundary：新 reinjection revision 位于 boundary 之后；旧 revision 保留并标记 Superseded。

### 状态矩阵

| 状态 | Conversation 摘要 | RightPanel | 可见操作 | 折叠规则 |
| --- | --- | --- | --- | --- |
| Current | bytes、tokens、sources、Current | provenance 与来源贡献 | Copy、Locate | 摘要可收起，状态不可消失 |
| Initialization Tools | tools 数与完成状态 | 工具定义来源 | Copy、Locate | 与 Init Context 分开 |
| Reinjected / Restored | revision、boundary、restored/stale | 本次来源与 previous revision | Copy、Compare | 当前 boundary 不折叠 |
| Superseded | 旧 revision | 原始 provenance | Copy | 历史可折叠 |
| Truncated | retained、omitted、limit | 来源级截断原因 | View sources、Copy retained | 警告不可隐藏 |
| Failed | typed error、time、retryability | error source 与 durable evidence | Retry；有证据时才显示 durable context | 不可折叠 |

### 有序交互步骤

#### I1 · 初始摘要

- 前置状态：thread 刚完成初始化，尚未出现第一条用户消息。
- 用户动作：打开该 thread。
- 动作后独立 UI 状态图：![I1 Init Context 初始摘要](assets/conversation-ui-redesign-v2/state-i1.png)
- 独立真实参考 App 截图：暂无真实参考 UI。
- 采用 / 拒绝：采用 Morpheus 已有 typed initialization facts 与固定三栏 shell；拒绝把 Init Context 伪装成消息 bubble 或把 Initialization Tools 合并进去。
- 状态变化：主线先出现 `Init Context · Current` 和独立 `Initialization Tools`，之后才进入用户/assistant 内容。
- 下一动作：选择 Init Context 摘要查看来源。

#### I2 · 来源详情

- 前置状态：I1 的 Current 摘要可见，RightPanel 未显示该 item 详情。
- 用户动作：选择 Init Context 摘要行。
- 动作后独立 UI 状态图：![I2 Init Context 来源详情](assets/conversation-ui-redesign-v2/state-i2.png)
- 独立真实参考 App 截图：![Codex 输出面板真实截图](assets/conversation-ui-redesign-v2/step-d-codex-output-panel.png)
  来源为官方 Codex 桌面实际截图，2026-10-23 核验，非破坏性裁自同目录 `reference-codex-conversation-composer-output.png`。
- 采用 / 拒绝：采用独立右栏、来源分组和按需详情；拒绝 Codex 品牌、漂浮卡形态，以及由该参考推断 Init Context runtime 语义。
- 状态变化：中栏行进入明确选中态，RightPanel 同步显示 canonical sources、贡献大小、revision 与 Copy/Locate。
- 下一动作：继续任务，或在 Compact 后检查新 revision。

#### I3 · Compact 后重注入

- 前置状态：已有 revision 3，runtime 产生 Compact boundary 与 typed reinjection。
- 用户动作：在 Compact 后继续 thread。
- 动作后独立 UI 状态图：![I3 Compact 后重注入](assets/conversation-ui-redesign-v2/state-i3.png)
- 独立真实参考 App 截图：暂无真实参考 UI。
- 采用 / 拒绝：采用 boundary 后新增 revision、旧 revision 保留的审计结构；拒绝修改旧记录或用机制图冒充真实产品 UI。
- 状态变化：revision 3 标为 Superseded；boundary 后出现 `Reinjected · Restored · revision 4`。
- 下一动作：选择 revision 4 比较来源，或继续对话。

#### I4 · 截断与失败

- 前置状态：初始化来源超过预算，且一次 reinjection 返回 typed retryable failure。
- 用户动作：查看异常 Init Context 行。
- 动作后独立 UI 状态图：![I4 Init Context 截断与失败](assets/conversation-ui-redesign-v2/state-i4.png)
- 独立真实参考 App 截图：暂无真实参考 UI。
- 采用 / 拒绝：采用 retained/omitted/source count 与 typed error；拒绝从 raw marker 猜测失败，或无 durable evidence 时显示 `Use last durable context`。
- 状态变化：Truncated 与 Reinjection failed 均保持可见；RightPanel 显示真实错误类型和 retained evidence。
- 下一动作：仅在 runtime 标记 retryable 时选择 Retry。

### 与既有表面的关系

- Workspace tabs：Init Context 只属于当前选中 thread tab；切换文档、Terminal 或 Browser tab 不改变其历史语义。
- Conversation：承载 typed summary、boundary、revision 与异常，不展示全文。
- RightPanel：承载 sources、provenance、revision 与错误详情；关闭面板不改变 selection 对应的历史事实。
- Terminal / Live Commands：与初始化内容无所有权关系，不展示或重写 Init Context。

### Runtime typed facts 与尚未支持能力

需要 typed facts：state、revision、source canonical path、contributed bytes、token estimate、created-at、config/model layer、truncation limit、retained/omitted bytes、error type、retryability、restored/stale、previous revision。

未确认能力：来源级 Refresh、Compare content、Use last durable context。只有 runtime capability 明确存在时才显示；设计不要求 UI 自行实现恢复或解析正文。

### 实现 brief 与逐状态验收

- 实现 inline typed summary、独立 Initialization Tools row、selection-driven source inspector。
- 以 I1 验收初始化顺序；I2 验收中栏 selection 与 RightPanel 一致；I3 验收 boundary/revision 不改写历史；I4 验收截断与错误不可隐藏。
- 四个状态均须保持 tabs、三栏、composer 和既有 surfaces；不得出现 reference inset 或多状态拼图。

---

## 2. Command item

### 用户任务与问题

用户需要在同一 turn 内理解少量、批量和并行 command 的顺序、状态、输出与恢复动作。全部平铺会让日志淹没回答；始终分组又会让 1–3 个 command 产生无意义层级。

### 当前 baseline / 必须保留

- Command 是 typed execution item；状态、cwd、session/PID、output、exit、duration 只显示 runtime 已提供事实。
- event 原始顺序不变；失败项不能为“醒目”而被重排。
- Conversation 保存审计主线；RightPanel、Terminal、Live Commands 只提供详情或监控，不拥有历史。
- Workspace tabs、composer、三栏结构和当前 turn 的连续阅读保持不变。

### 方案比较与推荐

| 方案 | 优点 | 风险 | 结论 |
| --- | --- | --- | --- |
| 始终 flat | 少量自然 | 4+ 或并行时噪声高 | 仅用于 1–3 项 |
| 始终 per-type group | 计数稳定 | 少量 item 层级过重 | 拒绝作为默认 |
| Adaptive group | 少量直出、批量压缩 | 升级阈值必须稳定 | **推荐：第 4 项原位升级** |

### 信息架构 / 视觉层级

1. 1–3 项：独立 command 行，显示 status、摘要、elapsed/exit。
2. 第 4 项到达：原位升级为 `Commands · N`，header 显示各状态计数。
3. 展开组：保持事件顺序；一次只展开一个完整 log。
4. RightPanel：选中行的 command、cwd、typed session、live/final output、timing、exit 与允许操作。
5. 异常：failed、blocked、cancelled 即使 group 收起也必须可见。

### 状态矩阵

| 状态 | 行级反馈 | RightPanel | 可见操作 |
| --- | --- | --- | --- |
| Queued | queued、序号 | 计划来源 | Cancel（若支持） |
| Running | spinner、elapsed、最近输出/进度 | live log、cwd、typed session | Stop、Open in Terminal |
| Success | exit 0、duration、结果摘要 | final output、产物 | Copy、Rerun（若支持） |
| Failed | exit/error、duration | typed error、尾部日志 | Retry、Take over（若支持） |
| Blocked | 原因、approval/reconciliation | scope、风险、side-effect evidence | Approve、Cancel、Take over |
| Cancelled | cancelled by、time | 已确认输出与未完成事实 | Rerun as new（若支持） |

### 有序交互步骤

#### C1 · 1–3 项保持 flat

- 前置状态：当前 turn 已产生两个 command，第三个 command 到达。
- 用户动作：继续观察当前 turn。
- 动作后独立 UI 状态图：![C1 少量 Commands 平铺](assets/conversation-ui-redesign-v2/state-command-c1.png)
- 独立真实参考 App 截图：暂无真实参考 UI。
- 采用 / 拒绝：采用 typed command 独立行和事件顺序；拒绝少量 command 也套 group container。
- 状态变化：三项继续 flat，分别显示 Success、Running、Queued。
- 下一动作：等待第四项到达，或选择某一行查看详情。

#### C2 · 第 4 项原位聚合

- 前置状态：同一 turn 已有三项 flat command。
- 用户动作：runtime 投递第 4 个 command item。
- 动作后独立 UI 状态图：![C2 Commands 原位聚合](assets/conversation-ui-redesign-v2/state-command-c2.png)
- 独立真实参考 App 截图：暂无真实参考 UI。
- 采用 / 拒绝：采用稳定阈值与原位升级；拒绝把 group 移出 turn 或按状态重新排序。
- 状态变化：三行在原位置升级为 `Commands · 4`，header 显示 running/success/queued 计数。
- 下一动作：展开 group 或选择 running command。

#### C3 · 并行状态与详情联动

- 前置状态：group 内有两个并行 running command，RightPanel 未选中具体 lane。
- 用户动作：选择 Command A。
- 动作后独立 UI 状态图：![C3 并行 Command 与详情联动](assets/conversation-ui-redesign-v2/state-command-c3.png)
- 独立真实参考 App 截图：![Codex 输出面板真实截图](assets/conversation-ui-redesign-v2/step-d-codex-output-panel.png)
  来源为官方 Codex 桌面实际截图，2026-10-23 核验，非破坏性裁自同目录 `reference-codex-conversation-composer-output.png`。
- 采用 / 拒绝：采用按需右栏、来源/输出层级和明确 selection；拒绝漂浮详情、用 command PID 推断 agent identity，或把并行 command 画成 agent tree。
- 状态变化：Command A 进入选中态；RightPanel 显示对应 cwd、progress、elapsed 与 Terminal/Stop 能力。
- 下一动作：Open in Terminal、Stop，或选择 Command B。

#### C4 · 异常状态与恢复

- 前置状态：group 内同时存在 failed、blocked 与 cancelled command。
- 用户动作：查看异常 group。
- 动作后独立 UI 状态图：![C4 Command 异常与恢复](assets/conversation-ui-redesign-v2/state-command-c4.png)
- 独立真实参考 App 截图：![DeepSeek Harness inline error 真实截图](assets/conversation-ui-redesign-v2/step-e2-dsh-error.png)
  来源为本地真实运行 DSH UI，2026-10-23 核验，非破坏性裁自同目录 `reference-dsh-session-completion-error.png`。
- 采用 / 拒绝：采用错误靠近失败项和原位恢复入口；拒绝只显示红字、隐藏 completed facts 或把恢复动作藏进 overflow。
- 状态变化：三类异常保持可见，RightPanel 按 typed capability 呈现 Retry、Approve、Take over 或 Rerun as new。
- 下一动作：选择允许的恢复动作，或保留审计事实并取消。

### 与既有表面的关系

- Workspace tabs：command 属于当前 thread tab；切换 tab 不改变 command 的 typed history。
- Conversation：拥有时间顺序、group 与恢复事实。
- RightPanel：显示选中 command 的完整详情，不重排主线。
- Terminal：继续观察或操作 runtime 已暴露的 session；不复制或改写 Conversation 记录。
- Live Commands：跨 thread 监控索引；返回 Conversation 时仍以 typed item 为权威。

### Runtime typed facts 与尚未支持能力

需要 typed facts：command text、cwd、status、queued order、started/ended、elapsed、progress、live/final output、exit、typed session/PID、cancelled by、approval/reconciliation、retryability、side-effect evidence。

未确认能力：Rerun、Retry、Take over、Open in Terminal、Cancel queued command。每项按 capability 显示；无 capability 时只展示证据，不提供伪按钮。

### 实现 brief 与逐状态验收

- 实现 1–3 flat、第 4 项原位 adaptive group、稳定计数、单 log 展开和 selection-driven Command details。
- 以 C1 验收 flat；C2 验收不重排的阈值升级；C3 验收并行 lane 与 RightPanel/Terminal；C4 验收异常不可隐藏与 capability-gated recovery。
- 四图均须完整显示三栏与 Workspace tabs，且每图只有一个动作后状态。

---

## 3. Inter-agent item

### 用户任务与问题

用户需要区分 collaborator 的 identity、role、canonical path、parent-child、lifecycle、update 与 deliverable。Inter-agent 不是 command；若合并为 generic Activity，会丢失关系、等待原因和 subtree completion 语义。

### 当前 baseline / 必须保留

- agent path 位于统一虚拟 `/` namespace；展示 canonical path，不能以 command PID 或 UI label 替代 identity。
- parent notification 是 lifecycle/update signal，不等于 subtree complete；终态依据 typed lifecycle。
- spawn/event order 保持不变；同 parent children 可连续展示，但不能跨 parent 重排。
- Conversation 保存协作审计；RightPanel 打开 identity、关系、update/result；Workspace tabs 和三栏 shell 不变。

### 方案比较与推荐

| 方案 | 优点 | 风险 | 结论 |
| --- | --- | --- | --- |
| 始终 flat | 1–2 child 易读 | 3+ 与嵌套关系丢失 | 仅用于 1–2 direct child |
| 始终 group | 汇总统一 | 单 agent 层级过重 | 拒绝作为默认 |
| Adaptive group + bounded tree | 少量直出，批量保留关系 | 需限制 inline 深度 | **推荐：第 3 项起聚合，inline 最多两层** |

### 信息架构 / 视觉层级

1. 1–2 direct child：独立 card，显示 role、path、current work、status。
2. 第 3 项起：`Inter-agent · N` group，显示 lifecycle 计数。
3. parent-child：连接线 + canonical path + role；inline 两层，更多层级进入 `查看子树`。
4. RightPanel：identity、parent、task、latest update、waiting target、result、evidence links。
5. completion proof：按 delivered、failed、blocked、cancelled 汇总并链接每个 result。

### 状态矩阵

| 状态 | 行级反馈 | RightPanel | 可见操作 |
| --- | --- | --- | --- |
| Pending / init | role、path、parent、task | spawn metadata | Cancel（若支持） |
| Running | current task、last update、elapsed | identity、parent、latest update | Send follow-up、Take over |
| Waiting | reason/target | awaited event/child | Send input、Take over |
| Completed | result/deliverable、time | final result、evidence | Open history |
| Failed | typed failure、last durable update | retriability、failure | Retry as new（若支持） |
| Blocked | reason、required input/reconciliation | blocker、side-effect evidence | Send input、Take over、Cancel |
| Cancelled | cancelled by、retained result | retained evidence | Open history |

### 有序交互步骤

#### A1 · 1–2 Agents 直接展示

- 前置状态：当前 turn 已启动两个 direct child。
- 用户动作：查看协作进度。
- 动作后独立 UI 状态图：![A1 少量 Agents 直接展示](assets/conversation-ui-redesign-v2/state-agent-a1.png)
- 独立真实参考 App 截图：暂无真实参考 UI。
- 采用 / 拒绝：采用 role、canonical path、current work 与 lifecycle；拒绝 generic activity row 或用 PID 充当 agent identity。
- 状态变化：两个 child 以独立 card 展示 Running 与 Waiting。
- 下一动作：等待更新，或选择一个 agent。

#### A2 · 3+ 聚合并保留层级

- 前置状态：第三个 direct/nested agent 到达，存在 parent-child 关系。
- 用户动作：展开 Inter-agent group。
- 动作后独立 UI 状态图：![A2 Agents 聚合与层级](assets/conversation-ui-redesign-v2/state-agent-a2.png)
- 独立真实参考 App 截图：暂无真实参考 UI。
- 采用 / 拒绝：采用 typed path、连接线、role 和两层 inline tree；拒绝无限深缩进、隐藏 path 或把 agent tree 画成 command lanes。
- 状态变化：原位升级为 `Inter-agent · 4`，保留两层关系和 lifecycle 计数。
- 下一动作：选择 agent，或进入完整 subtree。

#### A3 · Identity / Update / Result 详情

- 前置状态：group 中有 running 与 completed agents，RightPanel 未选中具体 agent。
- 用户动作：选择 `/self/ui_design`。
- 动作后独立 UI 状态图：![A3 Agent identity 与详情](assets/conversation-ui-redesign-v2/state-agent-a3.png)
- 独立真实参考 App 截图：![Codex workspace output 真实截图](assets/conversation-ui-redesign-v2/reference-codex-workspace-output.png)
  来源为官方 Codex 桌面实际 App 截图，2026-10-23 核验。
- 采用 / 拒绝：采用来源、结果与详情的组织层级；拒绝由该参考推断 agent identity、parent-child 或 lifecycle，也不复制品牌视觉。
- 状态变化：选中 card 与 RightPanel 同步展示 role、path、parent、latest update 和允许的 follow-up/takeover。
- 下一动作：发送 follow-up、打开 history，或选择 completed agent 的 result。

#### A4 · Blocked 与 completion 汇总

- 前置状态：部分 agents 已交付，另一个 agent Blocked。
- 用户动作：查看 completion proof 中的 blocker。
- 动作后独立 UI 状态图：![A4 Agent 阻塞与完成汇总](assets/conversation-ui-redesign-v2/state-agent-a4.png)
- 独立真实参考 App 截图：![DeepSeek Harness inline error 真实截图](assets/conversation-ui-redesign-v2/step-e2-dsh-error.png)
  来源为本地真实运行 DSH UI，2026-10-23 核验，非破坏性裁自同目录 `reference-dsh-session-completion-error.png`。
- 采用 / 拒绝：采用 inline blocker 与附近恢复动作；拒绝把 parent notification 当成 subtree complete，或隐藏已交付 results。
- 状态变化：completion proof 显示 Delivered/Blocked/Cancelled；blocked child 保持可选择，已交付证据不丢失。
- 下一动作：Send input、Take over、Cancel，或等待新的 typed lifecycle。

### 与既有表面的关系

- Workspace tabs：agent activity 属于当前 thread Conversation；agent identity 不由 tab label 推断。
- Conversation：保存 spawn/event order、lifecycle、update、result 与 completion proof。
- RightPanel：显示选中 agent 的 identity、关系、等待目标和证据。
- Terminal / Live Commands：不承载 agent tree；agent 内部 command 仍作为独立 Command item 展示。

### Runtime typed facts 与尚未支持能力

需要 typed facts：canonical path、role、parent、task、spawn order、lifecycle、current work、latest update、waiting reason/target、result/deliverable、failure、blocked evidence、cancelled by、timestamps、subtree status。

未确认能力：Send follow-up、Send input、Take over、Cancel、Retry as new agent、Open history。显示必须受 provider-neutral capability 与真实 lifecycle 约束。

### 实现 brief 与逐状态验收

- 实现 1–2 direct cards、第 3 项起 adaptive group、两层 inline tree、完整 path/role 与 agent-specific RightPanel。
- 以 A1 验收 direct cards；A2 验收 parent-child 与 bounded depth；A3 验收 selection/identity/result；A4 验收 blocker、completion proof 与 retained results。
- 禁止 Commands 与 Inter-agent 合并为同一 generic group。

---

## 4. Turn 是否折叠

### 用户任务与问题

用户需要在长对话中快速找到当前工作和关键结果，同时不能因为折叠丢失 approval、blocked/error、Compact boundary、restored/stale 或最新 completion proof。完全展开噪声过高；全部折叠会破坏连续性和恢复路径。

### 当前 baseline / 必须保留

- user、assistant 与 typed items 的 event 顺序不变。
- active turn 与 running/waiting facts 持续可见。
- approval、blocked/error、ambiguous side effect/reconciliation、Compact boundary、当前 Init Context、restored/stale、最新 completion proof 不可自动折叠。
- reload 可恢复 display preference，但 preference 不能覆盖 mandatory-visible 状态。
- Workspace tabs、Conversation、composer 与 RightPanel selection 不因折叠改变语义。

### 方案比较与推荐

| 方案 | 优点 | 风险 | 结论 |
| --- | --- | --- | --- |
| None | 时间线最连续 | 长 turn 淹没问题与结果 | 拒绝作为默认 |
| All | 密度最高 | live/recovery/proof 被隐藏 | 拒绝 |
| Hybrid | 压缩冗长已完成过程，保留关键状态 | 需要明确阈值 | **推荐** |

默认规则：

- active turn 永远展开；
- completed turn 在满足以下任一条件时，离开 active 后自动折叠：`>= 8 typed items`、预计内容高度 `> 480 px`、`>= 3 command/inter-agent items`；
- 短 completed turn 保持展开；
- 同时最多一个历史长 turn 展开，当前 active turn 始终可跳回；
- 不跨 Compact boundary 合并或折叠 turn。

### 信息架构 / 视觉层级

1. Turn header：status、item count、elapsed、摘要、折叠 affordance。
2. Active：user、assistant streaming、Commands 与 Inter-agent 连续显示。
3. Historical collapsed：结果摘录、item count、elapsed 与异常计数。
4. Mandatory-visible：approval、blocked/error/reconciliation、boundary、restored/stale、latest proof 固定展开。
5. RightPanel：展示选中 turn 或 mandatory-visible typed item，不拥有折叠状态。

### 状态矩阵

| Turn 状态 | 默认 | 可手动折叠 | Reload |
| --- | --- | --- | --- |
| Active / Running / Waiting | 展开 | 否 | 以 live snapshot 为准 |
| Short completed | 展开 | 是 | 恢复 preference |
| Long completed，满足任一阈值 | 折叠 | 是 | 恢复 preference |
| Needs approval / Blocked / Error / Reconciliation | 展开 | 否，直到 typed 终态 | 保持可见 |
| 含 Compact boundary / current Init Context / Restored / Stale | 关键行展开 | 不可隐藏关键行 | persisted typed facts |
| 最新 completion proof | 展开 | 否 | 保持可见 |

### 有序交互步骤

#### T1 · Active Turn 保持展开

- 前置状态：用户刚提交任务，assistant、Commands 与 Inter-agent 正在运行。
- 用户动作：查看当前 turn。
- 动作后独立 UI 状态图：![T1 Active Turn 展开](assets/conversation-ui-redesign-v2/state-t1.png)
- 独立真实参考 App 截图：![Codex conversation/composer 真实截图](assets/conversation-ui-redesign-v2/reference-codex-conversation-composer-output.png)
  来源为官方 Codex 桌面实际 App 截图，2026-10-23 核验。
- 采用 / 拒绝：采用连续 conversation 与 composer 锚定；拒绝深色品牌皮肤和用折叠隐藏 live facts。
- 状态变化：turn header 显示 Running、数量与 elapsed；collapse 不可用。
- 下一动作：等待完成，或选择 running item 查看详情。

#### T2 · 历史 Turn 自适应折叠

- 前置状态：历史中同时存在短 completed turn、满足阈值的长 completed turn 和当前 active turn。
- 用户动作：展开一个历史长 turn。
- 动作后独立 UI 状态图：![T2 历史 Turn 自适应折叠](assets/conversation-ui-redesign-v2/state-t2.png)
- 独立真实参考 App 截图：![DeepSeek Harness 长会话真实截图](assets/conversation-ui-redesign-v2/step-a-dsh-long-conversation.png)
  来源为本地真实运行 DSH UI，2026-10-23 核验，非破坏性裁自同目录 `reference-dsh-session-completion-error.png`。
- 采用 / 拒绝：采用长会话位置感和完成状态；拒绝 hover-only 导航、跨 turn 合并或重排事件。
- 状态变化：选中的历史长 turn 展开；其他长历史 turn 保持摘要，active turn 仍可跳回。
- 下一动作：折叠历史 turn 或跳回当前工作。

#### T3 · 关键状态不可折叠

- 前置状态：历史中有未解决 Approval 与 Blocked/Reconciliation。
- 用户动作：离开该 turn 后返回查看恢复入口。
- 动作后独立 UI 状态图：![T3 关键状态不可折叠](assets/conversation-ui-redesign-v2/state-t3.png)
- 独立真实参考 App 截图：![DeepSeek Harness inline error 真实截图](assets/conversation-ui-redesign-v2/step-e2-dsh-error.png)
  来源为本地真实运行 DSH UI，2026-10-23 核验，非破坏性裁自同目录 `reference-dsh-session-completion-error.png`。
- 采用 / 拒绝：采用 inline error 与附近恢复入口；拒绝把异常收进折叠摘要、只靠颜色表达，或无 capability 时显示伪操作。
- 状态变化：Approval、Blocked 与恢复控件继续展开，auto-fold disabled。
- 下一动作：Approve、Cancel、Retry 或 Take over，取决于 typed capability。

#### T4 · Compact / Reload 连续

- 前置状态：用户曾折叠历史 completed turn，随后发生 Compact 与 reload。
- 用户动作：重新打开 thread。
- 动作后独立 UI 状态图：![T4 Compact / Reload 折叠连续](assets/conversation-ui-redesign-v2/state-t4.png)
- 独立真实参考 App 截图：暂无真实参考 UI。
- 采用 / 拒绝：采用 persisted display preference 与 typed boundary/restored/stale/proof；拒绝机制图、普通完成态或 DOM 推断作为证据。
- 状态变化：历史折叠偏好恢复，但 Compact boundary、Restored/Stale、当前 Init Context 和最新 proof 仍可见。
- 下一动作：继续输入，或检查 stale 来源。

### 与既有表面的关系

- Workspace tabs：折叠是当前 thread tab 的 display preference，不改变 tab lifecycle 或对象导航。
- Conversation：拥有 turn grouping、阈值、mandatory-visible 与 preference。
- RightPanel：selection 改变详情，不改变 event 顺序或折叠规则。
- Terminal / Live Commands：不控制 turn folding；其 command 状态回投 typed history 后由 Conversation 展示。

### Runtime typed facts 与尚未支持能力

需要 typed facts：turn identity、lifecycle、ordered item count、command/inter-agent count、approval/block/error/reconciliation、Compact boundary、Init Context revision、restored/stale、completion proof、loaded/running snapshot 与 persisted display preference。

预计高度 `> 480 px` 是客户端稳定布局计算，不是 runtime 事实；必须避免因 streaming 内容或 viewport resize 来回抖动。折叠 preference 可持久化，但不得写回 model-visible context。

### 实现 brief 与逐状态验收

- 实现 hybrid folding、三个 OR 阈值、单历史长 turn 展开、active anchor 与 mandatory-visible gate。
- 以 T1 验收 active 不可折叠；T2 分别命中 `>= 8 items`、`> 480 px`、`>= 3 command/inter-agent`；T3 验收关键状态；T4 验收 Compact/reload continuity。
- 每个状态使用独立完整三栏图验收；禁止 montage、reference inset、跨 boundary 折叠和 persisted/live 客户端拼接。
