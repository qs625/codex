# Tool Inspector：Parameters + Result

状态：Superseded
日期：2026-10-28  
范围：UI 设计与实现 contract；不修改产品代码

> 本文关于 Conversation 保持不变、Tool Inspector 切换/占用 RightPanel view、previous-view restoration 与窄屏 ownership 的条款已废止。权威替代 contract 见 [Conversation Tool Item V3 + 独立 Tool Inspector](tool-item-v3-independent-inspector.md)。本文仅保留 `Parameters + Result` 内容 renderer、typed result 状态与 ownership-free command xterm 的历史设计证据。

## 决策

Conversation 沿用 `tool-item-redesign-v3`，不改 Tools group、tool row、状态点、摘要、选中态或密度。用户点击 conversation tool item 后，现有 RightPanel 切换到 Tool Inspector 并定位该 tool call。

Inspector 只允许两个一级区块：

1. **Parameters**
2. **Result**

删除上一版 Inspector 的 Overview、Active & Recent、Artifacts、Audit、provider metadata 和重复状态摘要。状态仍可出现在 header，但不得形成第三个内容区块。

Command tool 的 Parameters 与普通工具一致；Result 在 Inspector 内复用现有 Terminal output renderer 的视觉与渲染能力，包括 ANSI、stream、stdout/stderr、auto-scroll、复制、退出状态与 duration。它不创建 terminal session，不写入 Terminal store，不切换 Terminal rail view，也不显示 “Open in Terminal”。

## 基线选择

### 当前安装态：仅作为 shell 与 ownership 证据

普通 tool 当前展开态：

![当前普通 tool baseline](tool-inspector-parameters-result/baseline-ordinary-tool-inspector-2026-10-28.png)

Command tool 当前展开态：

![当前 command tool baseline](tool-inspector-parameters-result/baseline-command-tool-inspector-2026-10-28.png)

观察：

- Electron 37.10.3 的 Projects、Workspace、Conversation、Composer、RightPanel rail 和三栏比例必须保留。
- 当前安装态点击 tool item 只展开 conversation 详情，Context Inspector rail 仍 disabled；无法 live 重现目标 RightPanel Inspector。
- 因此这些截图只证明当前 shell、tool 内容和 RightPanel ownership，不伪称目标能力已安装。

### 权威视觉基线：`tool-item-redesign-v3`

选择 `.morpheus/design/tool-item-redesign-v3`，因为它是仓库内最新一版 tool-item redesign，且其 conversation Tools group 与单行 tool item 正是用户确认可保留的上一版设计。

保持不变：

- Projects、workspace tabs、conversation、composer 与 RightPanel rail。
- Tools group 的折叠方式、连续 turn 语义、tool row、状态点、摘要、时间与 selected row。
- RightPanel 的位置、宽度、resize、close/back 和 view ownership。

只修改：

- selected tool 对应的 RightPanel Inspector 内容结构。
- 普通 Result 的 pending、empty、error 与 large JSON 表达。
- Command Result 在 Inspector 内复用 Terminal output component。

使用的上一版基线：

- [普通完成态](tool-inspector-parameters-result/baseline-v3-ordinary-completed.png)
- [普通活动态](tool-inspector-parameters-result/baseline-v3-ordinary-active.png)
- [普通错误态](tool-inspector-parameters-result/baseline-v3-ordinary-error.png)
- [Command 态](tool-inspector-parameters-result/baseline-v3-command.png)

## 参考证据

### Linear：完成与空结果

![Linear completed reference](tool-inspector-parameters-result/reference-linear-completed.png)

采用：结果优先、低噪完成态、单一主信息层级。  
不采用：Linear 品牌、暗色主题、issue 字段与浮层通知。

![Linear empty reference](tool-inspector-parameters-result/reference-linear-empty.png)

采用：明确区分“成功但无结果”的空态，不让空白被误判为加载或故障。  
不采用：全页空态、Linear 导航与 issue 操作。

### Anthropic：运行与错误

![Anthropic running reference](tool-inspector-parameters-result/reference-anthropic-running.png)

采用：克制的运行反馈、明确的等待文案与 elapsed。  
不采用：Anthropic 品牌、chat chrome 与 terminal 专属结构。

![Anthropic error reference](tool-inspector-parameters-result/reference-anthropic-error.png)

采用：有边界的错误原因、typed code 与可展开 technical details。  
不采用：自动 retry 承诺、额外诊断区和外部产品视觉。

### Morpheus Terminal + Claude terminal

![Morpheus Terminal ANSI/exit reference](tool-inspector-parameters-result/reference-morpheus-terminal-ansi-exit-2026-10-28.png)

采用：现有 Terminal output renderer 的 monospace 密度、ANSI 色彩、滚动与真实输出表现。  
不采用：Terminal header、tab、shell prompt、New shell、session ownership 或 Terminal rail selection。

![Claude terminal running reference](tool-inspector-parameters-result/reference-claude-terminal-running.png)

采用：紧凑 streaming output 与命令进度可读性。  
不采用：Claude 品牌、chat layout 与外部 terminal ownership。

## Storyboard

### S1 — 普通工具完成，Result 为大型 JSON

前置：conversation 中 `list_agents` 已完成。  
动作：用户点击该 tool row。  
反馈：RightPanel 打开 Inspector；Parameters 显示调用参数，Result 显示格式化 JSON，并提供内部滚动、范围提示、Copy 与 Open full result。

![S1 ordinary large JSON](tool-inspector-parameters-result/state-1-ordinary-large-json.png)

对应基线：[普通完成态](tool-inspector-parameters-result/baseline-v3-ordinary-completed.png)  
对应参考：[Linear completed](tool-inspector-parameters-result/reference-linear-completed.png)

下一动作：用户点击另一 tool row，Inspector 原位替换 transaction 与内容，不叠加第二个 Inspector。

### S2 — 普通工具等待结果

前置：tool call 已开始但尚无 output。  
动作：用户点击 running tool row。  
反馈：Parameters 立即可见；Result 明确显示 “Waiting for result…”、“No output received yet.” 与 elapsed，不展示空 JSON，不误标为 empty。

![S2 ordinary pending](tool-inspector-parameters-result/state-2-ordinary-pending.png)

对应基线：[普通活动态](tool-inspector-parameters-result/baseline-v3-ordinary-active.png)  
对应参考：[Anthropic running](tool-inspector-parameters-result/reference-anthropic-running.png)

下一动作：首个 result chunk 或最终 result 到达后，只替换 Result 内容。

### S3 — 普通工具成功但返回空值

前置：tool 已成功结束，typed result 是空 list / empty object / null / no content。  
动作：用户查看 completed tool。  
反馈：Result 明确显示 “Completed with no result”，并用次级文案说明实际空值类型；它不是 pending，也不是 error。

![S3 ordinary empty](tool-inspector-parameters-result/state-3-ordinary-empty.png)

对应基线：[普通完成态](tool-inspector-parameters-result/baseline-v3-ordinary-completed.png)  
对应参考：[Linear empty](tool-inspector-parameters-result/reference-linear-empty.png)

下一动作：用户关闭 Inspector 或选择另一 tool。

### S4 — 普通工具失败

前置：tool 返回 typed failure。  
动作：用户点击 failed tool row。  
反馈：Parameters 保留原调用；Result 显示失败标题、typed error code、短消息、partial-result 状态与折叠 technical details。

![S4 ordinary error](tool-inspector-parameters-result/state-4-ordinary-error.png)

对应基线：[普通错误态](tool-inspector-parameters-result/baseline-v3-ordinary-error.png)  
对应参考：[Anthropic error](tool-inspector-parameters-result/reference-anthropic-error.png)

下一动作：用户复制错误，或选择另一 tool；本设计不新增 Retry 行为。

### S5 — Command tool Result 复用 Terminal renderer

前置：command 已产生 stdout、stderr 并以非零 exit 结束。  
动作：用户点击 Shell command row。  
反馈：Parameters 显示 command/workdir/timeout；Result 在 Inspector 内渲染 ANSI、stdout/stderr、滚动、exit code 与 duration。Terminal rail 保持未选中。

![S5 command terminal result](tool-inspector-parameters-result/state-5-command-terminal-result.png)

对应基线：[Command 态](tool-inspector-parameters-result/baseline-v3-command.png)  
对应参考：[Morpheus Terminal](tool-inspector-parameters-result/reference-morpheus-terminal-ansi-exit-2026-10-28.png) 与 [Claude terminal](tool-inspector-parameters-result/reference-claude-terminal-running.png)

下一动作：用户选择另一 tool 时，Inspector 替换内容；关闭/返回遵循现有 RightPanel ownership。

## 交互 contract

### Open 与 selection

- 入口仅为 conversation 中可检查的 tool item。
- 点击、Enter 或 Space 将该 transaction 设为 selected，并把现有 RightPanel active view 切到 Tool Inspector。
- 同一 workspace tab 同时最多一个 Tool Inspector view；选择新 tool 只替换 selected transaction。
- Conversation 自身不展开新的 Parameters/Result UI；沿用 v3 tool row。

### Close / back

- 复用现有 RightPanel close/back 状态模型，不创建 Tool Inspector 专属 dock、drawer 或 modal。
- Back 返回触发前 RightPanel view；previous view 缺失时使用现有默认 RightPanel view。
- Close 若现有 shell 定义为关闭 RightPanel，则继续该行为；不得顺带修改 tool runtime state。
- 关闭或切换 view 后，conversation selected row 可保留弱选中；重新进入时按 transaction id 恢复内容。

### Parameters

- 始终存在，即使参数为空、result pending 或 tool failed。
- 对 object/array 使用只读结构化 JSON；string/scalar 使用对应 typed value，不强制包成伪 JSON。
- 空参数显示 `{}` 与 “No parameters”，不隐藏整个区块。
- 默认格式化；Copy 复制完整原始参数，不复制被视觉截断的文本。
- 大参数使用区块内部滚动与 “Open full parameters”，不得撑高整个 RightPanel。
- secret/redacted 字段显示 typed redaction，不用空字符串冒充。

### Result：普通工具

- Pending：显示等待、elapsed 与是否已有 partial result；不显示 empty success。
- Empty success：明确写出成功但无结果，以及实际空值类型。
- Completed：按 typed result 渲染；JSON 格式化，文本保留换行，链接/文件只作为 result 内的 typed value。
- Large JSON：内部滚动、当前范围/总行数、Copy full 与 Open full result；不得 silent truncate。
- Error：保留 Parameters；Result 显示 typed code、短消息、partial-result 状态与折叠 technical details。
- Unknown/raw fallback：Result 显示只读 raw value，并标明格式未知；不得前端猜测 schema。

### Result：Command tool

- 复用 Terminal output renderer 的纯展示能力，而不是 Terminal session/container。
- 支持 ANSI、增量 stream、stdout/stderr、auto-scroll pause、Copy、exit code、signal、duration 与 truncation marker。
- Running 时 footer 显示 Running + elapsed；完成后显示 Exited + code/signal + duration。
- Result renderer 的数据源仍是当前 command tool transaction；不得订阅或写入 Terminal session store。
- 禁止自动切换 Terminal view、创建 terminal tab、出现 shell prompt、显示 “Open in Terminal”，或让 Terminal badge 因 Inspector 输出变化。

## 实现 brief

1. 保持 v3 conversation tool item 与 transaction-id selection contract。
2. 将现有 Tool Inspector body 收敛为固定 `ParametersSection` 与 `ResultSection`。
3. 将状态、tool name、duration 等最小识别信息放在 header；删除 body 中重复的 Overview/Activity/Audit。
4. 普通 Result 按 typed lifecycle 分派 `pending | empty | value | error | unknown` renderer。
5. 将 Terminal 的 output viewport 抽成无 session ownership 的展示组件，例如 `TerminalOutputView`；输入是 command transaction 的 chunks/final status。
6. Inspector command adapter 只映射 tool transaction → output view props；不得调用 Terminal open/create/attach API。
7. 切换 selected transaction 时保持同一个 RightPanel view identity，重置区块内部 scroll，并按 transaction id 读取正确结果。
8. Parameters/Result 的 Copy 必须复制完整 typed payload；large content 使用既有安全 full-view surface。

## 验收

- [ ] 点击任意 ordinary tool row 后，RightPanel 只出现 Parameters 与 Result 两个一级区块。
- [ ] Conversation Tools group 与 tool row 和 v3 baseline 一致。
- [ ] Pending、empty success、error 三者视觉和语义可明确区分。
- [ ] 大型 JSON 不撑破 panel、不 silent truncate，且可复制完整值。
- [ ] Command Parameters 与普通工具一致。
- [ ] Command Result 使用 Terminal output component，ANSI、stdout/stderr、stream、exit code/signal 与 duration 正确。
- [ ] 查看 command tool 时 Terminal rail 未选中，Terminal panel 未打开，Terminal tab/session 数量不变。
- [ ] 切换 tool item 原位替换内容，不叠加 Inspector，不串 transaction。
- [ ] Close/back 遵循现有 RightPanel ownership，不影响 tool runtime。
- [ ] Reload/replay 后 Inspector 内容来自 typed tool call/result，不从 conversation 文案或 raw marker 反解。

## 证据限制

- 当前安装态尚不能 live 打开目标 RightPanel Tool Inspector；当前 Context Inspector rail 为 disabled。因此状态图基于真实安装态 shell evidence 与最新 v3 设计 baseline 生成。
- Command 的 Terminal 视觉来自当前安装态真实 sandbox shell；状态图只复用 renderer，不表示输出进入 Terminal panel。
- 本设计不定义新的 runtime/schema/persistence contract，不实现 Retry、Cancel 或 Open in Terminal。

## ImageGen 输入映射

- S1：`baseline-v3-ordinary-completed.png` + `reference-linear-completed.png`
- S2：`baseline-v3-ordinary-active.png` + `reference-anthropic-running.png`
- S3：`baseline-v3-ordinary-completed.png` + `reference-linear-empty.png`
- S4：`baseline-v3-ordinary-error.png` + `reference-anthropic-error.png`
- S5：`baseline-v3-command.png` + `reference-morpheus-terminal-ansi-exit-2026-10-28.png` + `reference-claude-terminal-running.png`

生成模式：内置 ImageGen；所有最终图片已复制到本 spec 的项目资产目录。
