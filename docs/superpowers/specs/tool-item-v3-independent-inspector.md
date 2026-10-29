# Conversation Tool Item V3 + 独立 Tool Inspector

状态：Ready for implementation
日期：2026-10-29
范围：UI 设计与实现 contract；不修改 runtime、schema、协议或持久化语义

## 2026-10-29 默认状态与内容列宽度修正

本节是后续实现的权威 amendment；若下方旧 storyboard 的展开前置与本节冲突，以本节为准。

![当前安装态 Tools group 宽度 baseline](tool-inspector-v3-contract/installed-tools-width-baseline-2026-10-29.png)

通过同一 Electron renderer 的真实 DOM 测量：

- `.tool-v3-cluster` 当前为 `x=278, width=959, right=1237`，占满整条 conversation row。
- 普通 agent message 的 `.message-main` 为 `x=334, width=903, right=1237`。
- 56px 差异恰好来自 message avatar 42px 与 row gap 14px。Tools group 因缺少等价的前导列而错误地向左多占一列。

修正 contract：

1. 每个新出现或首次加载的普通 Tools group 默认折叠；初次渲染不展示 transaction rows。
2. 用户在当前 conversation 生命周期内显式展开或折叠后，该选择持续保留。running → completed/error、条目内容更新与虚拟化卸载/重挂载不得自动改变选择。
3. 后续新增的 Tools group 默认折叠，但不得因此重置已有 group 的用户选择。切换 conversation 后，新 conversation 仍按默认折叠初始化。
4. 折叠只影响 transaction row 的可见性与 tab order；不得清除 transaction selection、关闭独立 Inspector、改变 RightPanel、取消 command 或修改 runtime 状态。
5. 普通 Tools group 的左右边界必须与普通 agent message 的内容列一致，即复用 message 的前导列/间距布局 contract；不得另写一个近似的固定像素宽度或独立 `max-width`。
6. Header 仍可显示总数、running/error/completed 摘要，保持 `aria-expanded` / `aria-controls` 正确。用户点击或键盘激活 header 后才展开 rows。
7. 全部为 inter-agent transaction 的既有专用投影不在本次视觉宽度修正范围内；不得为实现普通 Tools group 对齐而改变其交互语义。

修正后的第一步顺序为：首次出现是 S2 折叠状态；用户激活 header 后进入 S1 展开状态。S1/S2 的既有 Morpheus 状态图与 Linear 独立参考继续有效，不需要生成新的视觉语言。

## 权威决策

本文件取代 `tool-inspector-parameters-result.md` 中关于 Conversation 不变、Tool Inspector 属于 RightPanel view、切换 `activeRightPanelView`、previous-view restoration 和窄屏复用 RightPanel 的全部条款。

唯一合法 contract：

1. Conversation 的 Tools group 与 tool row 必须真实落地 `tool-item-redesign-v3`，不是只在 spec 中宣称“沿用”。
2. Tool Inspector 是由 conversation transaction selection 驱动的独立 surface，不注册为临时或永久 RightPanel view。
3. Inspector 出现期间，RightPanel 的 visible/collapsed 状态、active rail selection、文件树展开状态、scroll、selection 与各 view 内部状态完全不变。
4. Inspector 内容仍只有 `Parameters` 与 `Result` 两个一级区块。
5. Command Result 仍复用 ownership-free xterm output renderer；不得创建、附着或写入 Terminal session。

旧 `tool-item-redesign-v3/spec.html` 仅作为既有截图的来源索引，不再是权威文档；本 contract 的权威文本只在此 Markdown。

## 当前真实安装态 baseline

![2026-10-29 installed Electron baseline](tool-inspector-v3-contract/installed-baseline-2026-10-29.png)

来源：通过 Playwright CLI attach `http://127.0.0.1:9222` 捕获当前 `Root Worker Prototype` Electron renderer；UA 为 Electron 37.10.3，console 无 warning/error。

观察：

- Conversation 仍显示旧式 `2 tool calls` 摘要行，没有 v3 的 `Tools` group header、逐行状态点、摘要 badge 或 selected row。
- Tool Inspector 当前直接占用 RightPanel 内容区；rail 仍显示，但 File Preview、Thread Analysis 等 view 的内容会被替换。
- 当前 Inspector 的 `Parameters + Result` 与 command output 已安装，可继续作为内容结构 baseline；ownership 与 conversation 入口是本轮必须纠正的部分。
- 必须保留 Projects、workspace tab、Conversation、composer、RightPanel rail、三栏比例与现有视觉密度。

每个 storyboard 步骤均以这张真实 baseline 为当前产品对照。下列目标图是既有设计资产，不伪称已安装。

## 主设计

桌面宽屏的完整目标由两类现有状态图共同约束：

- Conversation group/row 视觉：`.morpheus/design/tool-item-redesign-v3/storyboard/`
- 独立 Inspector 与既有 RightPanel 同时存在：`context-inspector-panel-ownership/s1-open-inspector-right-of-thread-analysis.png`

![完整上下文主设计：Inspector 独立于既有 RightPanel](context-inspector-panel-ownership/s1-open-inspector-right-of-thread-analysis.png)

这张图只采用“独立 surface 与原 RightPanel 同时可见”的空间关系；其中旧 Context Inspector 文案、Init Context 入口和内容结构全部拒绝。Tool Inspector 的内容必须替换为现有 `Parameters + Result`，入口必须替换为 v3 tool row。

## Storyboard

### S1 — 展开 Tools group

前置：同一 assistant turn 内有连续 tool transactions，group 当前展开。
动作：用户扫描或用键盘进入 `Tools` group；不触发 Inspector。
动作后状态：

![S1 expanded Tools group](../../../.morpheus/design/tool-item-redesign-v3/storyboard/a.png)

当前 baseline：

![S1 baseline](tool-inspector-v3-contract/installed-baseline-2026-10-29.png)

独立参考：

![S1 Linear activity reference](../../../.morpheus/design/tool-item-redesign-v3/references/a-linear-cluster.png)

来源：Linear 官方公开 Agent Interaction 截图。采用紧凑 activity rows、清晰状态层级；拒绝 Linear 品牌、issue chrome 与 inline detail。下一动作可点击 group header 折叠，或点击单条 row 选择 transaction。

### S2 — 折叠 group，但保留风险与数量

前置：Tools group 已展开。
动作：点击 header 或在 header 上按 Enter/Space。
动作后状态：

![S2 collapsed Tools group](../../../.morpheus/design/tool-item-redesign-v3/storyboard/b.png)

当前 baseline：

![S2 baseline](tool-inspector-v3-contract/installed-baseline-2026-10-29.png)

独立参考：

![S2 Linear collapsed reference](../../../.morpheus/design/tool-item-redesign-v3/references/b-linear-collapsed.png)

来源：Linear 官方公开截图。采用低噪折叠摘要；拒绝隐藏 error/needs-action severity。Header 只 toggle group，不选择 transaction、不打开 Inspector、不改变 RightPanel。

### S3 — 选择 running ordinary tool

前置：File Preview 或任意 RightPanel view 可见；Tools group 展开且有 running row。
动作：点击 row，或在 row 上按 Enter/Space。
动作后状态：

![S3 selected running row](../../../.morpheus/design/tool-item-redesign-v3/storyboard/c.png)

当前 baseline：

![S3 baseline](tool-inspector-v3-contract/installed-baseline-2026-10-29.png)

独立参考：

![S3 Anthropic running reference](../../../.morpheus/design/tool-item-redesign-v3/references/c-anthropic-running.png)

来源：Anthropic 官方公开 Claude Code 截图。采用 running 可见性、elapsed 与持续 output；拒绝 terminal 品牌和把 PTY 当普通 tool stream。Row 进入明确 selected state，独立 Inspector 出现并显示 Parameters 与 pending/streaming Result；RightPanel active view 和内容不变。

### S4 — completed ordinary tool

前置：selected ordinary tool 已完成。
动作：result 到达，或用户选择一条 completed row。
动作后状态：

![S4 completed row](../../../.morpheus/design/tool-item-redesign-v3/storyboard/h.png)

当前 baseline：

![S4 baseline](tool-inspector-v3-contract/installed-baseline-2026-10-29.png)

独立参考：

![S4 Linear completed reference](../../../.morpheus/design/tool-item-redesign-v3/references/h-linear-completed.png)

来源：Linear 官方公开截图。采用低噪 completed 状态与结果优先层级；拒绝 issue 字段、artifact 操作和旧 v3 Inspector 的 Overview/Artifacts/Audit 区块。独立 Inspector 只显示 Parameters 与 typed Result；大型 JSON 内部滚动、范围提示、完整复制且不 silent truncate。

### S5 — failed ordinary tool

前置：tool 返回 typed failure。
动作：用户选择 failed row，或 selected running tool 转为 failed。
动作后状态：

![S5 failed row](../../../.morpheus/design/tool-item-redesign-v3/storyboard/f.png)

当前 baseline：

![S5 baseline](tool-inspector-v3-contract/installed-baseline-2026-10-29.png)

独立参考：

![S5 Anthropic retryable error reference](../../../.morpheus/design/tool-item-redesign-v3/references/f-anthropic-retry.png)

来源：Anthropic 官方公开截图。采用有边界的错误原因与 retained context；拒绝无 typed capability 的 Retry、Take over 或恢复承诺。Conversation row 保持 error 可扫读，Inspector 保留原 Parameters，并在 Result 显示 typed code、短消息、partial-result 状态与折叠 technical details。

### S6 — command tool 使用 ownership-free xterm

前置：command 已产生 stdout/stderr，可处于 running 或 terminal state。
动作：用户选择 command row。
动作后状态：

![S6 command selected](../../../.morpheus/design/tool-item-redesign-v3/storyboard/s5.png)

当前 baseline：

![S6 baseline](tool-inspector-v3-contract/installed-baseline-2026-10-29.png)

独立参考：

![S6 Claude terminal reference](../../../.morpheus/design/tool-item-redesign-v3/references/s5-claude-terminal-running.png)

来源：Claude Code 真实 terminal UI 截图。采用紧凑 streaming output 与运行进度；拒绝 shell prompt、terminal tab、session ownership 与产品品牌。Inspector 的 Result 复用纯展示 xterm renderer，支持 ANSI、stdout/stderr、auto-scroll pause、Copy、exit code/signal、duration 与 truncation marker；Terminal rail selection、badge、tab/session 数量均不变。

### S7 — Tool A → Tool B 原位更新，RightPanel 持续可见

前置：独立 Inspector 已显示 Tool A；File Preview/Thread Analysis 等 RightPanel view 可见。
动作：点击 Tool B row。
动作后状态：

![S7 independent Inspector alongside existing RightPanel](context-inspector-panel-ownership/s2-open-alongside-thread-analysis.png)

当前 baseline：

![S7 baseline](tool-inspector-v3-contract/installed-baseline-2026-10-29.png)

独立参考：

![S7 current Morpheus RightPanel reference](context-inspector-panel-ownership/baseline-current-installed-closed-2026-10-28.png)

来源：真实 Morpheus 安装态 RightPanel。采用 rail selection、固定 content owner 与既有 view state；拒绝图中旧 Context/Init Context 语义。Inspector surface identity 不变，只按 Tool B transaction id 原位替换 Parameters/Result 并重置内部 scroll；Tool A row 取消 selected，Tool B row 选中，RightPanel DOM 与 view model 不卸载。

### S8 — Close / Escape 与焦点恢复

前置：独立 Inspector 已打开，触发 row 仍在 conversation。
动作：点击 Inspector Close 或按 Escape。
动作后状态：

![S8 Inspector closed, existing RightPanel preserved](context-inspector-panel-ownership/s2-closed-thread-analysis-preserved.png)

当前 baseline：

![S8 baseline](tool-inspector-v3-contract/installed-baseline-2026-10-29.png)

独立参考：

![S8 Morpheus preserved-view reference](context-inspector-panel-ownership/baseline-closed-thread-analysis.png)

来源：真实 Morpheus shell 状态。采用既有 RightPanel 持续存在与 conversation focus ring；拒绝 previous-view restoration，因为 active RightPanel view 从未改变。Close/Escape 只关闭 Inspector，row 保留弱 selection，焦点返回最后触发 row；不得关闭/展开 RightPanel或修改 tool runtime。

### S9 — RightPanel collapsed

前置：用户已将 RightPanel collapsed；conversation 中存在可检查 tool。
动作：选择 tool row。
动作后状态：

![S9 selected tool while RightPanel remains collapsed](../../../.morpheus/design/tool-item-redesign-v3/storyboard/s3.png)

当前 baseline：

![S9 baseline](tool-inspector-v3-contract/installed-baseline-2026-10-29.png)

独立参考：

![S9 Linear activity reference](../../../.morpheus/design/tool-item-redesign-v3/references/s3-linear-activity.png)

来源：Linear 官方 activity screenshot。采用 selection 不抢占其他 navigation surface；拒绝其导航结构。Inspector 可独立显示，但不得为自己展开 RightPanel、选择 rail entry或制造 previous-view state；关闭后 RightPanel 仍 collapsed。

### S10 — 窄屏

前置：窗口宽度不足以并排容纳 Conversation、Inspector 与 RightPanel。
动作：用户选择 tool row。
动作后状态：

![S10 narrow independent Inspector](context-inspector-panel-ownership/s3-narrow-right-anchored-drawer.png)

当前 baseline：

![S10 baseline](tool-inspector-v3-contract/installed-baseline-2026-10-29.png)

独立参考：

![S10 Morpheus shell reference](context-inspector-panel-ownership/baseline-current-installed-closed-2026-10-28.png)

来源：真实 Morpheus desktop shell；没有合适的外部 App 截图能同时证明 Morpheus 的 RightPanel state ownership，这是明确参考缺口。采用目标图中的右侧临时覆盖几何，但把它定义为 Tool Inspector 自身的 responsive presentation，而不是 RightPanel drawer/view：underlay 的 RightPanel active view、展开状态和内部 state 必须原样保留；Close/Escape 后回到原布局与 row focus。

## 精确交互 contract

### Conversation group / row

- 同一 turn 内连续 tool transactions 投影为一个 `Tools` visual group；不得跨非-tool item 合并，也不得创造 persisted execution group。
- Header 是独立 button：只控制本地 expanded state，显示总数与 running/error/needs-action 等摘要；不选择 transaction。
- 每条 row 是独立 button/option：名称、短 target/summary、typed status、duration/elapsed；状态来自 typed lifecycle，不从颜色、tool name 或 output 文本推断。
- Running、completed、error、command 使用统一 row grammar；command 不以旧 command card 例外显示。
- selected row 用浅底色、左侧 accent 与可见 focus ring；折叠后 selected transaction 可以继续存在，但隐藏 row 不进入 tab order。
- 自动状态变化只更新 row、group summary 与 Inspector 内容，不自动打开 Inspector、不展开 group、不切换 RightPanel。

### 独立 Inspector ownership

- 唯一入口是可检查的 conversation tool row；不得新增 RightPanel rail entry或注册 `toolInspector` view。
- 宽屏时 Inspector 在 workspace 的独立临时 surface 层显示，与 RightPanel 并存；不得占用/替换 RightPanel content slot。
- Inspector 同时最多一个；Tool A → B 复用同一 surface identity。
- RightPanel visible 时：其 active rail entry、DOM/view model、scroll、selection、文件树 expanded nodes 和 Browser native view bounds持续保留。
- RightPanel collapsed 时：Inspector 不得强制展开它；关闭 Inspector 后仍 collapsed。
- 不允许“先替换 panel、关闭时恢复 previous view”伪装独立 ownership；不得维护 `previousRightPanelView`。

### Parameters + Result

- Body 只允许 `Parameters` 与 `Result` 两个一级区块；最小 identity/status/duration 可在 header。
- Parameters 始终存在；支持 typed scalar/object/array、redaction、完整 Copy 与 large-value full view。
- 普通 Result 按 `pending | empty | value | error | unknown` typed lifecycle 分派；pending、empty success 和 error 必须可明确区分。
- Unknown/raw fallback 明示格式未知，不猜 schema；reload/replay 从 typed call/result 恢复，不从 conversation 文案或 raw marker 反解。
- Command Result 只消费当前 command transaction 的 chunks/final status；ownership-free xterm renderer 不调用 Terminal open/create/attach API。

### Close / Escape / focus

- Close button与 Escape 执行同一动作：关闭独立 Inspector，不修改 RightPanel、不修改 tool runtime、不取消 command。
- 焦点回到最后触发 row；若 row 因 virtualization 暂不可挂载，先回到 Tools group header，并在 row 恢复挂载时保持 transaction selection。
- 直接点击另一 row 时不走 close/restore；selection 与 Inspector 内容原子更新，避免显示 Tool B header + Tool A result。
- group 折叠不自动关闭 Inspector；关闭 Inspector 不改变 group expanded state。

### 审计与完成证明

- Selection、Parameters、Result、command chunks、terminal status 均按 transaction id 关联。
- Conversation 是执行历史入口；Inspector 是详情展示，不拥有 runtime、persisted event/history 或 model-visible context。
- 完成必须由 persisted typed terminal result 证明；running stream、颜色、关闭 Inspector或 cold reload 均不构成完成。
- File Preview/Git/Browser/Terminal/Thread Analysis/Workflow 的 state preservation 是 UI 验收条件，不需要新 runtime schema。

## 实现 brief

1. 先将 v3 `Tools` group/header/row DOM 与 keyboard/ARIA contract 落到真实 Conversation，不用旧 summary card 只做 CSS 近似。
2. 将 selected transaction 提升为 Conversation 与独立 Inspector 共用的 UI state；按 stable transaction id 驱动。
3. 从 RightPanel view union/registry/switch 移除 Tool Inspector ownership；Inspector 由 workspace 独立 presentation layer 承载。
4. 复用现有 `ParametersSection`、ordinary result adapters 与 ownership-free `TerminalOutputView`；不重做内容 renderer。
5. 为宽屏并存、RightPanel collapsed 与窄屏临时覆盖定义同一 Inspector state；响应式变化不得改变 RightPanel owner/state。
6. 保持 Browser native view bounds、resizer、z-order、keyboard navigation 和 virtualization 可访问性。

## 验收矩阵

- [ ] 当前安装态旧 `N tool calls` summary 被 v3 `Tools` group + rows 替代。
- [ ] Group header 只折叠/展开；severity 与 count 折叠后仍可见。
- [ ] Running、completed、error、command、selected 状态逐项与 storyboard 对齐。
- [ ] 点击 ordinary/command row 打开独立 Inspector，RightPanel active view 与 rail selection不变。
- [ ] File Preview 打开且目录已展开时，Inspector 出现期间文件树持续在 DOM、可见且 expanded state 不丢。
- [ ] Tool A → B 原位更新，不叠加 surface、不串 transaction、不闪回旧 Result。
- [ ] Close/Escape 只关闭 Inspector并恢复触发 row focus；不执行 previous-view restoration。
- [ ] RightPanel collapsed 时选择 tool 不展开它；关闭后仍 collapsed。
- [ ] 窄屏只改变 Inspector presentation，underlay RightPanel state不变。
- [ ] Pending、empty success、value、error、unknown 语义明确；大 payload 不 silent truncate。
- [ ] Command ANSI/stream/stdout/stderr/auto-scroll/exit/signal/duration正确，Terminal session/tab count与 badge不变。
- [ ] Reload/replay 后内容来自 typed transaction；不从 raw marker、tool name、文案或 provider 分支猜测。

## 与旧 spec 的明确替换条款

| 旧条款 | 新条款 |
|---|---|
| “Conversation 沿用 v3，不改 Tools group / row” | v3 group/row 是本次必须真实实现的交付内容。 |
| “把现有 RightPanel active view 切到 Tool Inspector” | Inspector 不属于 RightPanel；active view、rail selection与内容持续不变。 |
| “同一 workspace tab 一个 Tool Inspector view” | 同一 workspace tab 一个独立 Inspector surface；不是 view registry member。 |
| “Back/Close 返回 previous RightPanel view” | 不记录 previous view；Close/Escape只关闭 Inspector并恢复 row focus。 |
| “关闭后 row 可保留弱选中并重新进入” | 保留；但重新进入仍不触碰 RightPanel。 |
| “窄屏复用现有 RightPanel 响应式模型” | 窄屏使用 Inspector 自身的 responsive presentation；RightPanel ownership/state不变。 |
| “切换 selected transaction 时保持同一个 RightPanel view identity” | 保持同一个独立 Inspector surface identity。 |
| “点击 ordinary row 后 RightPanel 只出现 Parameters/Result” | 点击 row 后独立 Inspector 只出现 Parameters/Result；RightPanel 原内容继续存在。 |

## 证据限制

- 当前安装态证明了旧 conversation UI 与错误 RightPanel ownership，尚未证明目标实现。
- 既有 v3 state images 的 Inspector 区仍表现旧 peer-view ownership；本文件只采用其中 Conversation group/row 部分。凡涉及 ownership，均以 S7/S8/S10 和本 contract 文本为准。
- `context-inspector-panel-ownership` 图片原为另一功能的探索资产；这里只复用其“两个 surface 同时可见/关闭后原 view 保留/窄屏临时覆盖”的几何证据，拒绝旧 Context Inspector 文案与 view-registry contract。
- 窄屏缺少一张能直接证明同等 Morpheus ownership 语义的外部参考 App 截图；实现验收必须以真实安装态交互和 state preservation 测试补足，不能把目标图当作运行证据。
