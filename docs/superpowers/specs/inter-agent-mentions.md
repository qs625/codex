# Inter-agent mentions — chat-native collaboration story

## Outcome

`spawn_agent`、`followup_task` 与 child lifecycle notification 在 conversation 中改为轻量聊天消息：正文只呈现真实发送或回报给模型的 message，辅以 `@成员` 和 typed status。完整调用参数、原始结果与 provider/lifecycle 事实继续由现有 RightPanel Tool Inspector 审计。

本 spec 只定义 UI；不改变 runtime、schema、协议或持久化语义。

## Evidence and limits

### Installed baseline

![当前安装态 followup 大卡片](inter-agent-mentions/baseline-followup-current-2026-10-28.png)

观察：当前 item 以 tool card 为主，header、状态、正文与展开审计共处一个重容器；真实 message 的聊天关系不够直接。当前 live thread 未出现可独立捕获的 spawn item，因此 spawn storyboard 使用已验证 typed fixture 与同一安装态 shell，不宣称为 live capture。

补充真实 baseline：

- `assets/conversation-ui-redesign-v2/baseline-inter-agent-current.png`：旧 inter-agent 聚合卡片。
- `context-inspector-panel-ownership/baseline-current-installed-closed-2026-10-28.png`：安装态 child completion 大卡片。

### References

| Reference | Source | Adopt | Reject |
| --- | --- | --- | --- |
| `tool-inspector-parameters-result/reference-linear-completed.png` | Linear 真实 completed activity | 小型状态、清晰完成层级、正文优先 | 把协作消息变成 issue activity row |
| `assets/browser-annotation/codex-browser-linked-chat.png` | 真实 linked-chat UI | 连续对话节奏、轻量身份关系 | 浏览器专属 chrome 与引用结构 |
| 当前 Morpheus Tool Inspector | 安装态 baseline | 参数/结果审计归右栏，selection 驱动 | 在 conversation 重复原始 payload |

## Interaction contract

- Conversation 只显示：
  - spawn：实际发送给 child 的初始 task message。
  - followup：实际发送内容，保持 text/image parts 顺序。
  - status/completion：child 实际回报 message。
  - typed fact 存在时可显示成员、provider badge 与 `starting / sent / active / waiting / blocked / completed / error / cancelled`。
- Conversation 永不显示调用参数、JSON、agent path、model、reasoning effort、checkout、tool metadata、result envelope。
- 点击正文或 status 选择 typed transaction，并在 Tool Inspector 展示完整 Parameters、Event facts、Result、provider 与 replay provenance。selection 必须使用 item/transaction identity，禁止从文本反解。
- 点击 `@成员` 打开对应 child thread；它与“选择该消息审计”是两个独立 hit target。
- 长 message 使用聊天式 clamp 和 `Show full message`；展开仍在文本流内，不变成 tool card。折叠时正文内 link/image 不进入 tab order，展开后恢复。
- native Morpheus member 与 external provider 只按 typed provider fact 区分；external 显示如 `Claude Code` / `Codex CLI` 的小 badge，不伪装成 native 成员或真人。
- child notification 是 lifecycle/status signal。只有 typed final result 才标 `completed/error/cancelled`；waiting、blocked 等不得写成严格 subtree completion。
- 不发明 presence、typing、已读或 delivery receipt。`sent/received` 也只能来自现有 typed transaction 状态。
- item、message、selection 与完整审计 payload 必须经 typed history 在 reload 后恢复。

## Storyboard

### 1. Spawn starts

![spawn starting](inter-agent-mentions/state-1-spawn-starting.png)

用户发起 `spawn_agent` 后，conversation 右侧出现 `You · to @reviewer` 和真实 task 文本，typed status 为 `starting`。点击消息后 Inspector 展示 spawn 参数与 in-progress result；下一步等待 child status。

Reference：Linear completed hierarchy。采用紧凑状态与正文优先；拒绝 issue activity 容器。

### 2. Follow-up and active reply

![followup and status](inter-agent-mentions/state-2-followup-status.png)

用户发送 followup 后，它与 child 的 active status 按时序形成连续聊天；incoming reply 只显示实际回报文本。选择任一 item 只切换 Inspector 的对应 typed transaction；下一步等待 final 或 blocked signal。

Reference：linked-chat。采用轻量 mention 与连续关系；拒绝 browser-only 引用 chrome。

### 3. Final completion and non-final blocked signal

![completion and blocked](inter-agent-mentions/state-3-completion-blocked.png)

typed final result 显示 `@reviewer · completed`，正文是最终 report；另一个 child 的 `blocked` 保持独立非 final signal，不冒充 completion。选择完成消息后 Inspector 展示 raw result 与 reload provenance。

Reference：Linear completed activity。采用完成态可扫读性；拒绝把 blocked 和 completed 合并进一个 summary card。

## Multi-member and error rules

- 连续相邻、同 sender、同 lifecycle phase 的 status 可共享 avatar/header，但每个 typed transaction 仍可独立选择。
- 多 recipient 的 outgoing message 显示最多两个 `@成员`，其余为 `+N`；Inspector 保留完整 recipient list。
- error/cancelled 保留 child 实际 message；无 message 时仅显示 typed status 与“没有回报正文”，不得生成解释。
- group collapse 仅按视觉连续性，不把不同 item 合成一个不可审计 transaction。

## Keyboard and accessibility

- `Tab` 依次进入 `@成员`、message selection、`Show full message`；折叠内容中的链接与图片不在 tab order。
- `Enter/Space` 选择消息并打开 Inspector；在 `@成员` 上则导航 child thread。
- 选中态、hover、focus 必须各自可辨，不能只依赖颜色；status 同时有文本。
- 屏幕阅读器名称使用“Outgoing task to reviewer, starting”“Reviewer status, active”等，不朗读隐藏参数。

## Implementation brief

1. 复用现有 `interAgent.kind/direction/primaryPath/status/contentParts`，将 conversation projection 改为 chat-native row；不要从 `toolDetails` 或 summary text 反解。
2. `spawn/followup/incoming/status/completion` 共享 message primitive，direction、typed status 与 provider badge 是受控变体。
3. 保持现有 ordered content parts、bounded preview 与 selected entry ID；审计内容只投影到 RightPanel Inspector。
4. reload 测试覆盖 message、selection、expanded state 的合理恢复，以及完整 Parameters/Result 未丢失。
5. 测试显式断言 conversation 不包含 model、reasoning effort、raw path、JSON、agent states 或 stale previous result。

## Image generation record

- `state-1-spawn-starting.png`：输入安装态 followup baseline + Linear completed reference。
- `state-2-followup-status.png`：输入安装态 followup baseline + linked-chat reference。
- `state-3-completion-blocked.png`：输入安装态 child completion baseline + Linear completed reference。

所有图均为独立完整 Morpheus 状态，不是 montage。生成图中的示例时间、ID 与 Inspector 字段仅表达信息架构；实现必须绑定真实 typed facts。
