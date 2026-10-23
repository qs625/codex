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

必须保留：

- 三栏 shell 与 Conversation/composer 同列关系；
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

## 实现 brief

1. 在现有三栏 shell 内实现 sticky Conversation header、长对话位置提示和状态摘要。
2. 将连续 tool/command/subagent items 投影为 typed activity group，保持单项展开与可恢复审计。
3. 建立 Conversation selection 与 RightPanel detail 的显式状态关系，reload 后仅从 typed item 恢复。
4. 统一 composer 的附件、运行配置、cwd、模型、权限和 send/stop 状态。
5. 为 approval、blocked/error、retry/takeover 添加 inline 状态，不用全局 modal 取代主线。
6. 将 completion proof 与 Compact/restored/stale continuity 放入真实 event/history 投影；不得解析 raw marker 补 UI。
7. 实现后在安装态按 A、B、C、D、E1、E2、F1、F2 重放，并逐帧与 storyboard 比较。

## 验收

- 所有帧保持同一三栏布局、视觉 token、thread 数据和组件层级；
- 长对话中当前位置、当前状态和最终结果可在一次扫视中找到；
- activity 默认紧凑，任何时刻不超过一个详情常驻展开；
- 中栏选中项与 RightPanel 内容一一对应；
- approval、retry、takeover、cancel 都有明确入口；
- completion 同时给出结果、测试和变更证明；
- Compact/reload 后 completion、Init Context、Initialization Tools 与 restored/stale 事实可见；
- C 与 F2 的 reference 区明确标记“暂无真实参考 UI”，不出现机制图或伪截图；
- Browser 等既有 RightPanel surface 未被重新设计或语义替换。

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

## 已知证据缺口与风险

- C 缺少真实外部 App running/tool/subagent UI。当前设计依据 Morpheus 已有 typed live 状态，不宣称有外部视觉证据。
- F2 缺少真实外部 App Compact/reload continuity UI。当前设计只使用 Morpheus 已确认的 Compact/restored/stale 事实。
- ImageGen 对极小字号并非确定性排版工具；图片内只承担短标签和视觉层级，准确交互文案与 contract 以本文为准。
- Storyboard 是实现目标，不是 runtime 能力证明。实现后必须在真实安装态重放与验收。
