# Spawn / follow-up 协作 UI

状态：权威 UI 设计

范围：`spawn_agent`（产品语言中可称为“派生子 agent”）、`followup_task`、子 agent 生命周期通知

基线：已安装 Runtime Capsule `sha256:50aa76…`，源码 HEAD `cb8712cc6`

## 权威性与取代关系

本文档取代 [`inter-agent-mentions.md`](inter-agent-mentions.md) 中与之冲突的 UI 归属说明。具体而言：

- 完整调用参数、结果、provider 事实和 replay 来源归属于**独立工作区 Tool Inspector**；
- 这些内容**不**属于 RightPanel；
- 打开 Tool Inspector 不得替换、跳转、重置或以其他方式改变当前 RightPanel 视图；
- 下一阶段计划中的常驻 Init Context 面板不在本 story 范围内。

较早的 typed-message contract 在不与本次归属修正冲突的部分仍然有效。

## 已安装基线审计

![已安装的厚重卡片基线](inter-agent-collaboration-ui/baseline-installed-heavy-card-2026-10-29.png)

2026-10-29 的 Electron/CDP 实机检查确认：

- renderer：`Root Worker Prototype`，Electron 37.10.3；
- `.inter-agent-card` 宽 903px，在所截取 thread 中高度约为 1072px / 2094px；
- `.inter-agent-audit` 高度约为 337px / 1143px；
- 身份标题、实际消息、生命周期摘要、参数和原始审计信息混杂在 conversation 中；
- 过大的界面区域遮蔽了消息顺序，使协作看起来像 tool 噪声。

保留：工作区 shell、tabs、左侧项目树、常规 agent-message 内容列、v3 Tools、composer、RightPanel 状态和深色紧凑布局。

变更：以聊天原生的协作消息 primitive 取代厚重卡片，并将完整审计信息移至独立 Tool Inspector。

## 已验证的参考

### Anthropic / Claude 运行中状态

![Claude 运行中参考](inter-agent-collaboration-ui/reference-claude-running.png)

来源：此前为 `tool-inspector-parameters-result` 截取、并已通过仓库验证的截图。采用紧凑而明确的运行中状态和清晰可读的进度；不采用终端式外框，也不暗示正在输入或在线状态。

### Linear 已完成活动

![Linear 已完成活动参考](inter-agent-collaboration-ui/reference-linear-completed.png)

来源：已通过仓库验证的 Linear 截图。采用紧凑的最终状态层级和清晰可读的活动顺序；不采用 issue 专属元数据和 workflow 控件。

### OpenAI Codex 折叠的 tools

![Codex 折叠状态参考](inter-agent-collaboration-ui/reference-codex-collapsed.png)

来源：2026-10-23 截取、并已通过仓库验证的 OpenAI Codex 截图。采用有界展开和安静紧凑的密度；不采用其产品品牌、通用 tool 分组和 shell。

### Morpheus 独立 Inspector 归属基线

![独立 Inspector 与 RightPanel 基线](inter-agent-collaboration-ui/baseline-independent-inspector-and-rightpanel.png)

这不是外部参考，而是现有 Morpheus 归属 contract。Tool Inspector 是 Conversation 旁的工作区界面，RightPanel 则保持独立可见。

> 图片中的英文来自现有产品或参考 UI 证据，不代表本轮要对产品进行本地化。

## 交互 contract

Conversation 只回答以下问题：

1. 谁向谁发言；
2. 实际发送或回报了哪些有序内容；
3. typed 生命周期状态是什么；
4. 发生时间。

### Conversation 中可见

- 发出的 spawn 任务或 follow-up 消息；
- 收到的子 agent 回报/状态消息；
- 成员 mention、方向和时间戳；
- typed 生命周期文本及非颜色图标；
- 存在时显示 typed external-provider badge；
- 有序的文本/图片 content parts；
- 对长消息进行有界展开。

### Conversation 中绝不显示

- 原始/canonical agent path；
- model 或 reasoning effort；
- checkout/cwd；
- 调用参数或结果 envelope；
- JSON、provider payload、replay ID、transaction ID；
- 从状态推断出的过期历史结果；
- 虚构的在线、输入中、送达/已读回执或完成状态。

完整参数、结果、provider 和 replay 事实仍可在独立 Tool Inspector 中选择查看，并可在 reload 后恢复。

### 对齐与分组

- 普通用户输入保持现有对齐方式；
- 普通 model 消息保持现有左侧内容列；
- 发出的 inter-agent 消息在同一有界列内右对齐；
- 收到的生命周期/回报消息与普通 agent 内容一样左对齐；
- inter-agent 行绝不进入普通 v3 Tools 分组；
- 连续的同一发送者更新可以共用 avatar/header 间距，但每个 typed transaction 都保留独立的焦点、选择和审计身份；
- 不同发送者之间的基础间距为 20px；同一发送者的连续消息间距为 8px；
- 消息正文从身份行下方 8px 处开始。

### 选择与导航

- 点击消息正文/状态会选择 typed transaction，并打开独立 Tool Inspector；
- 点击 `@member` 会跳转到对应 thread，且不选择审计 transaction；
- 两者是独立的点击区域和键盘停靠点；
- Tool Inspector 打开时不得改变 RightPanel 的 route、宽度状态、选择、滚动位置或内容。

## Storyboard（分镜）

每一步都将同一份已安装基线及其实际参考输入并排展示在生成的完整产品状态旁。

### 1. Spawn 任务开始

前置条件：用户/model 调用 `spawn_agent`；runtime 中已有 typed in-progress 调用，但尚无 active 子 agent 生命周期。

基线：

![Spawn 开始时的基线](inter-agent-collaboration-ui/baseline-installed-heavy-card-2026-10-29.png)

参考：

![运行中参考](inter-agent-collaboration-ui/reference-claude-running.png)

操作：调用进入 starting。

![Spawn 正在开始](inter-agent-collaboration-ui/s1-spawn-starting.png)

实际初始任务以安静的已发出协作消息呈现，并明确显示 `Starting`；行内不包含审计 payload。接下来，runtime 可以将子 agent 发布为 active，或返回 typed failure。

### 2. Spawn 变为 active

前置条件：同一 spawn transaction 已解析出子 agent，typed 生命周期变为 active。

基线：

![Spawn active 时的基线](inter-agent-collaboration-ui/baseline-installed-heavy-card-2026-10-29.png)

参考：

![Active 状态参考](inter-agent-collaboration-ui/reference-claude-running.png)

操作：生命周期从 starting 变为 active。

![Spawn active](inter-agent-collaboration-ui/s2-spawn-active.png)

发出的任务保留其身份，随后按顺序出现一条收到的 active 更新。状态只来自 typed facts；不虚构在线或输入中指示。

### 3. 包含有序 parts 和多个收件人的 Follow-up

前置条件：已有一个或多个子 agent target。

基线：

![Follow-up 基线](inter-agent-collaboration-ui/baseline-installed-heavy-card-2026-10-29.png)

参考：

![折叠内容参考](inter-agent-collaboration-ui/reference-codex-collapsed.png)

操作：用户/model 向多个收件人发送包含“文本 → 图片 → 文本”的 `followup_task`。

![Follow-up 已发送](inter-agent-collaboration-ui/s3-followup-sent-parts-recipients.png)

该行保持 content-part 顺序，最多显示两个收件人及 `+N`，并展示 typed external-provider badge。`Sent` 表示 typed 调用已完成，并非已读回执。

### 4. Waiting 和 blocked 均不是 final

前置条件：子 agent 仍处于存活状态，但当前无法完成。

基线：

![非 final 状态基线](inter-agent-collaboration-ui/baseline-installed-heavy-card-2026-10-29.png)

参考：

![非 final 状态参考](inter-agent-collaboration-ui/reference-claude-running.png)

操作：runtime 发布 waiting 和 blocked 生命周期更新。

![Waiting 和 blocked](inter-agent-collaboration-ui/s4-waiting-blocked.png)

两行均使用图标和明确文本，并在视觉上保持非 final。UI 不得将 parent-side notification 或 waiting 状态转译为“completed”。

### 5. Final：completed、error 和 cancelled

前置条件：runtime 发出 typed final 生命周期结果。

基线：

![Final 状态基线](inter-agent-collaboration-ui/baseline-installed-heavy-card-2026-10-29.png)

参考：

![Final 活动参考](inter-agent-collaboration-ui/reference-linear-completed.png)

操作：每个子 agent 到达一种 terminal 状态。

![Final 状态](inter-agent-collaboration-ui/s5-final-states.png)

completed、error 和 cancelled 是彼此不同的 final 变体。仅在产品具有真实 retry 入口时才显示 `Retry`；否则由 Inspector 提供证据，conversation 只作描述。

### 6. 长回报保持有界

前置条件：子 agent 回报超出预览预算。

基线：

![长回报基线](inter-agent-collaboration-ui/baseline-installed-heavy-card-2026-10-29.png)

参考：

![有界展开参考](inter-agent-collaboration-ui/reference-codex-collapsed.png)

操作：final 回报到达。

![长回报已折叠](inter-agent-collaboration-ui/s6-long-collapsed.png)

显示四行内容并以柔和渐隐收尾，同时提供 `Show full message`；有界消息行保持 conversation 顺序。随后用户可以展开它。

### 7. 长回报在行内展开

前置条件：回报处于折叠状态。

基线：

![展开回报基线](inter-agent-collaboration-ui/baseline-installed-heavy-card-2026-10-29.png)

参考：

![展开交互参考](inter-agent-collaboration-ui/reference-codex-collapsed.png)

操作：用户触发 `Show full message`。

![长回报已展开](inter-agent-collaboration-ui/s7-long-expanded.png)

完整回报在文本流中展开，并保持普通消息宽度；它绝不会变为审计卡片。`Show less` 可返回有界状态。

### 8. 选择 transaction；独立 Inspector 打开

前置条件：一条协作消息可见，且 RightPanel Graph 已打开。

基线：

![独立归属基线](inter-agent-collaboration-ui/baseline-independent-inspector-and-rightpanel.png)

参考：

![已选择活动参考](inter-agent-collaboration-ui/reference-linear-completed.png)

操作：用户点击消息正文或状态。

![已选择消息与独立 Inspector](inter-agent-collaboration-ui/s8-selected-independent-inspector.png)

消息获得安静的选择描边，独立 Tool Inspector 打开并显示完整 Parameters/Result。RightPanel Graph 保持可见且不变；若点击 `@reviewer`，则改为跳转 thread。

所选行上方可见的无关历史消息继承自现有 Inspector 归属基线。它只是背景 shell 证据，不定义或实现计划中的常驻 Init Context 面板。

### 9. Reload 与 replay 恢复身份

前置条件：已持久化所选择的协作 transaction 和打开的 Inspector。

基线：

![Replay 归属基线](inter-agent-collaboration-ui/baseline-independent-inspector-and-rightpanel.png)

参考：

![持久化 final 状态参考](inter-agent-collaboration-ui/reference-linear-completed.png)

操作：reload 工作区/thread。

![Reload 后已恢复](inter-agent-collaboration-ui/s9-reload-replay-restored.png)

持久化 item identity 恢复消息、生命周期、选择和审计记录，无需解析可见文本。可以显示有界的恢复提示；不推断已读回执或在线状态。

与 S8 相同，无关的历史 conversation 内容只是继承的基线上下文，不属于本 story。

## 错误与恢复

- 子 agent 解析前 spawn 失败：保留实际任务，显示 typed `Error`，原始错误只在 Inspector 中展示；
- target 缺失/过期：显示 typed error/cancelled 消息；绝不合成收件人或成功状态；
- replay 后图片不可用：保留有序 part，并用 `Image unavailable` 占位符表示；审计附件身份显示在 Inspector 中；
- provider 不可用：仅在有 typed fact 时显示 provider badge；错误消息必须是实际的子 agent/runtime 回报；
- replay 过期或不完整：保留 durable completed items，省略无法恢复的不完整 display facts，并使用 runtime recovery marker，不虚构结果；
- Inspector 加载失败时，不得擦除或改变 conversation item 或 RightPanel；重试入口位于 Inspector 内。

## 键盘与无障碍

- 每行 tab 顺序：`@member` → 消息/状态选择 → 展开/操作；
- 在成员上按 `Enter`/`Space` 跳转 thread；在正文/状态上按键打开 Inspector；在展开控件上按键切换展开状态；
- 折叠内容中的链接/图片从 tab 顺序移除；展开后恢复其原生可聚焦性；
- focus outline、selected outline、hover 和生命周期颜色必须彼此可区分；
- 每个状态都包含文本和图标，绝不只依赖颜色；
- accessible name 包含方向、成员、生命周期和时间，例如：“来自 reviewer 的收到状态，waiting，下午 1:14”；
- 隐藏的原始审计事实不得重复进入该行的 accessible name。

## 响应式行为

- ≥1440px：Conversation、独立 Tool Inspector 和 RightPanel 可以并存；
- 1100–1439px：Inspector 覆盖/叠放于工作区边缘，同时 RightPanel 状态仍保持 mounted 且不变；
- <1100px：一次只显示一个辅助界面，但打开 Inspector 不得跳转或重置 RightPanel；关闭 Inspector 后恢复完全相同的 RightPanel；
- 发出/收到的消息行保持在普通内容列中，绝不扩展到 viewport 全宽；
- 收件人溢出时折叠为 `+N`；状态文本绝不折叠为只以颜色表示的圆点；
- composer 始终锚定，不被展开内容遮挡。

## Typed facts 与来源边界

只使用 typed display/history facts：

- 内容：持久化的 prompt/content parts 或子 agent 回报；
- 方向：发送者/收件人关系；
- 身份：item/transaction ID；
- 生命周期：typed starting/active/waiting/blocked/final result；
- provider badge：typed provider surface；
- 时间：持久化 event timestamp；
- 审计：原始调用、结果、生命周期、provider 和 replay 来源。

不得通过解析消息文本、legacy titles、assistant JSON、DOM 内容、tool name 字符串或视觉顺序来推导生命周期/provider/收件人/选择。Native 和 external provider surface 保持区分；external badge 不暗示人类身份。

## 实现简述

1. 引入一个聊天原生协作行 primitive，由 spawn、follow-up、收到的回报和生命周期通知变体共用。
2. 从现有 typed inter-agent presentation 和 transaction IDs 投影；保持有序的 `contentParts`。
3. 协作行保持在普通 v3 Tools 聚类之外，同时复用普通 agent-message 的前导/内容列尺寸。
4. 分离成员导航控件与 transaction 选择控件。
5. 删除 conversation 所属的 `.inter-agent-audit`；将选择操作路由至独立工作区 Tool Inspector。
6. Inspector 打开、关闭或在 reload 后恢复时，保留 RightPanel 的 route/selection/scroll/width。
7. 在当前产品持久化能力支持的范围内持久化/恢复所选 transaction 和展开状态；绝不从文本重建。
8. 限制折叠 DOM/内容预算，并使隐藏的交互后代元素不进入 tab 顺序。
9. 测试 native 和 external providers、多收件人溢出、所有生命周期变体、图片缺失 replay 和窄布局。

## 验收矩阵

| 要求 | 验收证据 |
| --- | --- |
| Shell/tabs/三列/composer 不漂移 | 所有九种状态均与已安装基线进行像素对比 |
| RightPanel 保持不变 | S1–S9 均保留 Graph；S8/S9 显示 Graph 与 Inspector 并存 |
| Inspector 归属独立 | 选择正文会打开工作区 Tool Inspector，绝不跳转到 RightPanel route |
| Conversation 以消息为先 | 仅显示身份、实际内容、typed 状态和时间 |
| 不泄漏原始审计信息 | conversation DOM 或 accessible name 中无 path/model/reasoning/JSON/params/result |
| Spawn starting → active | S1 和 S2 使用同一个 transaction/message，并发生 typed 状态变化 |
| 有序的 follow-up parts | S3 保持“文本 → 图片 → 文本”顺序 |
| 多收件人/provider | S3 显示两个收件人、`+N` 和 typed provider badge |
| Waiting/blocked 保持非 final | S4 绝不使用 completed 样式或标签 |
| Final 变体彼此不同 | S5 覆盖 completed/error/cancelled，且均有文本 + 图标 |
| 长内容有界且可展开 | S6/S7 保持同一个 item identity 和普通内容宽度 |
| 独立成员导航 | `@member` 和正文/状态是独立的键盘/点击 target |
| Typed transaction 保持可选择 | S8 Inspector 显示所选 spawn/follow-up 的审计身份 |
| Reload/replay | S9 恢复 item、生命周期、选择、Inspector facts 和未改变的 RightPanel |
| 不虚构社交状态 | 没有 typed fact 时，不显示输入中、在线或已读回执 |
| 响应式归属 | 窄视图隐藏/覆盖界面时不重置 RightPanel |

## 素材生成记录

使用了内置 ImageGen。每个 Morpheus 状态都将已安装基线和所列真实参考作为实际图片输入；S8/S9 还使用了 Morpheus 独立 Inspector 归属基线。生成的截图是完整产品状态，而非拼贴图。

- S1/S2/S4：已安装基线 + Claude 运行中参考。
- S3/S6/S7：已安装基线 + Codex 折叠参考。
- S5：已安装基线 + Linear 已完成参考。
- S8/S9：已安装基线 + 独立 Inspector 基线 + Linear 已完成参考。

示例文案、时间戳和审计值仅用于说明信息架构。生产 UI 必须渲染 runtime 持久化的 typed facts。
