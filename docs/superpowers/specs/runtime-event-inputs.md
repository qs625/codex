# Runtime event inputs — command and schedule story

## Outcome

Command output/exit 与 schedule trigger 本质是 runtime 注入给模型的新输入。它们在 conversation 使用右侧 input rail，但必须以 `Command event` / `Schedule event` source icon 和 label 明确区别于用户；正文只显示实际注入模型的 message，完整 event envelope 与消费事实归 RightPanel Inspector。

本 spec 只定义 UI；不改变 event、pending-input、subscription 或 persistence contract。

## Evidence and limits

### Baselines

- `assets/conversation-ui-redesign-v2/baseline-command-current.png`：真实 Morpheus command conversation shell。
- `tool-inspector-parameters-result/baseline-command-tool-inspector-2026-10-28.png`：真实 command Inspector ownership。
- 当前 Thread Analysis 中存在真实 schedule “Morpheus 磁盘清理 · Daily 01:00 Asia/Shanghai · Listening”，但当前 live thread 没有一次可捕获的 schedule trigger item。

因此 command story 由真实 command baseline 与 typed `commandExecutionNotification` fixture 支撑；schedule trigger story 由真实 schedule definition、typed event contract 与同一安装态 shell合成，不宣称为 live trigger capture。

### References

| Reference | Source | Adopt | Reject |
| --- | --- | --- | --- |
| `assets/conversation-ui-redesign-v2/state-command-c2.png` | 真实 Morpheus command state | 有界 output preview、运行态可扫读 | 每个 stream chunk 一张卡 |
| `tool-inspector-parameters-result/state-5-command-terminal-result.png` | 真实 command result design | 完整输出归 Inspector、conversation 留摘要 | 把 Terminal surface 直接塞进 input message |
| `tool-inspector-parameters-result/reference-linear-empty.png` | Linear 真实空/等待态 | 清晰 source/status 层级 | 把 scheduler 伪装成用户或成员 |

## Interaction contract

- event 进入右侧/input side，与 user/model-input 同方向；source icon/label 必须一直可见，不能只靠颜色。
- conversation 正文只显示实际注入模型的 message。event envelope、subscription ID、command ID、cwd、timeout、sequence/source metadata 与 JSON 全部隐藏。
- 选中 event 后 Inspector 展示 Parameters/Event facts、raw typed payload、received/consumed timestamps、result/consumption status 与 reload provenance。
- typed 状态只允许 `pending / received / consumed / error / cancelled / expired`；command 子状态可附 `running / exit N / signal`。禁止发明已读回执。
- event 不能出现在左侧 assistant output 流，也不能使用 `You` 头像或 user author label。
- event 与后续模型响应按 persisted order 展示；reload 后保持原顺序与 typed identity。

## Command merge contract

- 同一 command transaction 的 start、连续 output 与 exit 投影为一个 command event message。
- output 按 typed sequence/arrival order append；不得每个 stream chunk 刷一张卡。
- running preview 保留有界尾部/关键摘要并提供 `Show N more lines`；完整输出只在 Inspector。
- exit 更新同一 message 的 status 与最终注入 message，不创建脱离上下文的新卡。
- 如果 runtime 实际向模型注入了多条独立 pending input，则每条仍是独立可审计 item；视觉可共享 header，但不能伪合并 typed identity。
- sequence gap、truncation 或 out-of-order 只能显示 runtime 提供的 typed warning；不得由 UI 猜测丢包。

## Schedule trigger contract

- 一次 trigger 是 conversation event；recurring schedule definition 是 Inspector 中的 source context，两者不能混为同一个消息。
- source label 可显示 schedule label，例如 “Morpheus disk cleanup”；它不是模型输出，也不进入正文。
- cadence/timezone 作为轻量 source context；完整 RRULE、subscription ID、next-run state 归 Inspector。
- cancelled/expired schedule trigger 只有在 typed fact 存在时显示，且不伪装为模型已消费。

## Storyboard

### 1. Command output received while running

![command running](runtime-event-inputs/state-1-command-running.png)

runtime 注入 command 更新时，右侧出现单个 `Command event · received · running` message，并在同一 item 内按序累积有界输出。用户选择它查看完整 payload 与 consumption 状态；下一步仍更新同一 message。

Reference：Morpheus command C2。采用有界 preview；拒绝 chunk cards。

### 2. Same command exits

![command exit](runtime-event-inputs/state-2-command-exit.png)

exit 到达后，同一 message 更新为 `consumed · exit 1`，显示实际最终注入文本与短 stderr；随后模型回复出现在左侧，证明 input → model output 顺序。Inspector 提供完整 ordered output、exit code 与消费时间。

Reference：command terminal result。采用 Inspector 完整输出；拒绝把终端组件嵌入 conversation。

### 3. Schedule fires

![schedule trigger](runtime-event-inputs/state-3-schedule-trigger.png)

一次 schedule firing 以 `Schedule event` 进入右侧 input rail，正文只有实际注入指令；label 与 cadence 是 source context。选择后 Inspector 区分 trigger facts、recurring definition、raw payload 与 pending consumption。

Reference：Linear empty/waiting hierarchy。采用清晰等待态；拒绝把 scheduler 画成成员或用户。

## Keyboard and accessibility

- event message 是一个可选择的 conversation item；`Enter/Space` 打开 Inspector。
- output disclosure 是独立 control，具有 `aria-expanded`；折叠输出内不可聚焦。
- 屏幕阅读器名称包含 source 与 typed status，例如“Command event, received, running”，不朗读隐藏 ID。
- error、exit、cancelled 状态同时使用文本与图标，不只用红/绿。

## Implementation brief

1. 以 persisted typed event/item identity 投影 input-side event，不从 raw message、tool name 或 assistant JSON 判断 source。
2. 为 command transaction 建立 display-only merge key；保留每个 typed notification 的审计选择与原始顺序。
3. conversation renderer 新增 runtime-source input variant；禁止复用 user author 或 assistant/tool-card variant。
4. selection 继续驱动现有 RightPanel Tool Inspector；Parameters/Result 和 raw payload 不复制进正文。
5. reload 测试覆盖 start→output→exit 合并、模型响应顺序、schedule trigger 与 recurring definition 分离、pending→consumed/error/cancelled/expired。
6. 负向测试断言 conversation 不出现 command/subscription ID、timeout、cwd、event envelope、JSON，且不会为每个 chunk 创建 item。

## Image generation record

- `state-1-command-running.png`：输入 command baseline + Morpheus command C2 reference。
- `state-2-command-exit.png`：输入 command baseline + command terminal result reference。
- `state-3-schedule-trigger.png`：输入安装态 conversation baseline + Linear empty/waiting reference。

所有图均为独立完整 Morpheus 状态，不是 montage。图中的示例时间、output 与 Inspector 字段仅表达信息架构；实现必须使用 runtime 已有 typed facts。
