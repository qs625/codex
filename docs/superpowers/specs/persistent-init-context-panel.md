# 持久化 Init Context RightPanel

状态：权威 UI 设计

范围：将由选择项驱动的 `Context Inspector` 替换为线程级、持久化的
`Init Context` RightPanel 视图。仅涉及 UI；不修改产品代码。

## 权威性与取代关系

本规格取代此前所有以下约定：上下文检查依赖选中的会话条目、未选择条目时禁用侧边栏、
显示关闭 X，或关闭后恢复此前的 RightPanel 视图。

权威归属如下：

- `Init Context` 是稳定的线程级 RightPanel 路由；
- 独立的 Tool Inspector 仍是临时工作区表面；
- 选择会话中的初始化上下文行，会深链到持久化视图，而不会创建临时面板；
- 普通会话选择绝不改变 RightPanel 路由；
- “持久化”表示始终可访问且保留状态，不表示每当上下文变化时都自动置于前台。

## 当前基线

### 已禁用的侧边栏，实时采集

![已禁用的侧边栏基线](persistent-init-context-panel/baseline-gray-rail-disabled.png)

该图于 2026-10-29 通过 Electron CDP 从已安装版本 `sha256:50aa76…`
实时采集。File Preview 激活时，未选择条目的 `Context Inspector` 处于禁用状态。

### 由选择项驱动的打开面板

![由选择项驱动的打开状态基线](persistent-init-context-panel/baseline-selection-driven-open-panel.png)

该图来自同一已安装 UI 系列，是经仓库验证的既有采集结果。当前面板包含选择项标识，
并采用关闭/恢复上一视图的语义。本次实时会话的活跃线程中没有 typed
injected-context 行，因此无法如实复现该点击；这里使用此前的真实采集图，而非模拟图。

代码证据与 UI 一致：

- 缺少 `contextInspectorItem` 时回退至 Skills；
- 没有条目时侧边栏被禁用；
- 点击会话条目会创建选择项并切换视图；
- 关闭后恢复 `previousContextInspectorView`。

## 参考

### Linear 活动时间线

![Linear 时间线参考](persistent-init-context-panel/reference-linear-activity-timeline.png)

采用：清晰的当前/终态标识，以及按时间顺序组织的活动层级。
不采用：议题专属的工作流操作，以及将多个事件合并为一个状态。

### OpenAI Codex 有界展开

![Codex 展开参考](persistent-init-context-panel/reference-codex-disclosure.png)

采用：紧凑的可展开集合与克制的信息密度。
不采用：通用工具分组、产品外壳，以及隐藏快照标识。

### Anthropic 运行/状态结构

![Anthropic 结构参考](persistent-init-context-panel/reference-devtool-running-structure.png)

采用：明确的加载/状态文案与结构化事实。
不采用：终端外壳，以及由临时任务持有状态。

> 图片中的英文来自现有产品或参考 UI 证据，不代表本轮产品本地化范围或最终文案。

## 交互契约

### 稳定路由

- 侧边栏始终展示可用的 `Init Context`。
- 激活后选择一个 RightPanel 路由；不显示关闭 X。
- 用户通过选择其他侧边栏视图离开。
- 没有 typed snapshot 时展示稳定空状态，绝不回退至 Skills。
- 切换线程和重新加载后，`Init Context` 仍保持为活跃路由。
- 在可行情况下，每个线程独立保存路由、所选快照、分区、滚动位置、展开状态，以及
  Structured/Exact 模式。
- 初始化上下文更新绝不抢夺焦点，也不会切换当前 RightPanel 视图。

### 快照标识

- 各快照保持为独立的持久化事实：Initial、post-compact 和 reinjection
  绝不合并为合成的“当前上下文”。
- 默认选择所选线程中最新的可见快照。
- 选择器标签展示种类、序号/原因和时间戳。
- 时间线顺序遵循 typed history；“当前”表示最新的可见快照，而非重新计算后的合并结果。
- 查看旧快照时若新快照到达，保持当前选择、分区和滚动位置，并显示有界的
  `New snapshot available` 提示。

### 内容

保留当前能力：

- 结构化事实与模型实际可见的精确文本；
- instructions、skills、tools、apps、workflows、permissions、schemas
  及其他 typed sections；
- complete / omitted / unavailable schema states；
- 对大型集合进行有界展开；
- 复制分区、值或精确文本；
- typed source、injection reason、timestamp、sizes、counts 和 visibility。

数据源仅限 typed `injectedContext`。绝不从消息文本、工具摘要、raw marker、
assistant JSON 或视觉邻近关系中推断。

### 会话深链

- 点击 Initialization Context 行会打开 `Init Context`、选择对应快照，
  并滚动至/聚焦所请求的分区。
- 点击分区入口会深链至该精确分区。
- 返回会话不会关闭或重置 RightPanel 视图。
- 如果引用的快照不可用，面板会显示 typed unavailable 状态和前往最新快照的路径；
  绝不静默替换为其他快照。

## 分镜

### 1. 稳定空状态

前置条件：线程没有 typed snapshots。操作：选择 `Init Context`。

基线：

![空状态基线](persistent-init-context-panel/baseline-gray-rail-disabled.png)

参考：

![状态参考](persistent-init-context-panel/reference-devtool-running-structure.png)

结果：

![空状态](persistent-init-context-panel/s1-empty.png)

侧边栏保持可用；面板解释当前为何没有内容，且不存在关闭或恢复上一视图的行为。
后续快照可直接填充同一路由。

### 2. 默认展示最新快照

前置条件：线程包含多个快照。操作：打开 `Init Context`。

基线：

![打开状态基线](persistent-init-context-panel/baseline-selection-driven-open-panel.png)

参考：

![时间线参考](persistent-init-context-panel/reference-linear-activity-timeline.png)

结果：

![默认最新快照](persistent-init-context-panel/s2-default-latest.png)

选择器明确标出最新可见快照；结构化事实、精确文本、复制和展开能力均保持可用。

### 3. 切换快照但不合并

前置条件：正在查看最新快照。操作：打开快照选择器。

基线：

![选择器打开状态基线](persistent-init-context-panel/baseline-selection-driven-open-panel.png)

参考：

![时间线参考](persistent-init-context-panel/reference-linear-activity-timeline.png)

结果：

![快照选择器](persistent-init-context-panel/s3-snapshot-selector.png)

Initial 和 post-compact 快照是彼此独立的时间线条目。选择其中一项会原子替换面板事实，
绝不跨条目合并分区。

### 4. 会话分区深链

前置条件：会话中包含 typed Initialization Context 行。操作：激活其中的 Schemas 分区。

基线：

![深链打开状态基线](persistent-init-context-panel/baseline-selection-driven-open-panel.png)

参考：

![展开参考](persistent-init-context-panel/reference-codex-disclosure.png)

结果：

![分区深链](persistent-init-context-panel/s4-section-deeplink.png)

持久化路由会选择该快照并聚焦 Schemas，同时保留 complete/omitted/unavailable states
与集合的有界展开。

### 5. 查看旧分区时出现新快照

前置条件：用户已在 post-compact #2 中滚动至较深位置。
操作：runtime 追加 post-compact #3。

基线：

![更新时的打开状态基线](persistent-init-context-panel/baseline-selection-driven-open-panel.png)

参考：

![时间线参考](persistent-init-context-panel/reference-linear-activity-timeline.png)

结果：

![新快照横幅](persistent-init-context-panel/s5-new-snapshot-banner.png)

选择项和滚动位置都不会跳动。用户通过 `View` 明确选择进入新快照；
关闭提示只会移除该提示。

### 6. 重新加载与线程切换

前置条件：`Init Context` 处于活跃状态。操作：重新加载，然后选择另一个线程。

基线：

![持久化路由基线](persistent-init-context-panel/baseline-gray-rail-disabled.png)

参考：

![时间线参考](persistent-init-context-panel/reference-linear-activity-timeline.png)

结果：

![重新加载与线程切换](persistent-init-context-panel/s6-reload-thread-switch.png)

路由保持活跃，并解析新线程自身的最新状态/线程级状态。切换回来后，
在已持久化的情况下恢复该线程的快照、分区和滚动位置。

### 7. 与独立 Tool Inspector 共存

前置条件：Init Context 已打开至某一分区。操作：在 Conversation 中选择一笔工具事务。

基线：

![共存时的打开状态基线](persistent-init-context-panel/baseline-selection-driven-open-panel.png)

参考：

![展开参考](persistent-init-context-panel/reference-codex-disclosure.png)

结果：

![Tool Inspector 共存](persistent-init-context-panel/s7-tool-inspector-coexist.png)

Tool Inspector 作为带关闭 X 的临时工作区表面打开。最右侧 Init Context 保留路由、
快照、模式、滚动位置和分区；普通会话选择绝不导航 RightPanel。

### 8. 窄幅布局

前置条件：应用宽度缩窄至约 1100px。操作：保持 Init Context 活跃。

基线：

![窄幅来源基线](persistent-init-context-panel/baseline-gray-rail-disabled.png)

参考：

![展开参考](persistent-init-context-panel/reference-codex-disclosure.png)

结果：

![窄幅布局](persistent-init-context-panel/s8-narrow.png)

Init Context 变为右侧锚定、可独立滚动的抽屉。切换侧边栏视图会隐藏抽屉，
但不会销毁路由状态；composer 仍可正常使用。

## 加载、异常、部分数据与恢复

- 加载中：保留标题/选择器外壳，使用有界骨架行，并显示“正在加载快照”状态；
  不展示上一线程的数据。
- typed payload 异常：显示“无法解码快照”、快照标识、typed error facts，
  在安全时允许复制原始证据，并提供 Retry reload。
- 部分 payload：渲染有效分区；无效或缺失的分区显示 `Unavailable`，
  绝不显示为空的成功状态。
- schemas 被省略：标为 Omitted 并显示 typed reason；内容缺失不等于 Complete。
- 重放后快照消失：保留所请求的标识并显示为 Unavailable，同时提供 `View latest`；
  绝不静默替换。
- 切换后线程无数据：显示稳定空状态。
- 其他侧边栏视图活跃时出现新快照：可更新徽标/指示器，但不切换视图或抢夺焦点。
- 关闭独立 Tool Inspector 后，将焦点恢复至其触发项，同时保持 Init Context 不变。

## 键盘与无障碍

- 侧边栏按钮始终可用，名称为“Init Context”，并报告活跃页面。
- 快照选择器使用 listbox/menu，当前项具有 checked 状态；无障碍名称包含完整的
  kind + timestamp。
- 时间线在 DOM 中按时间顺序排列，并单独播报 Current。
- 深链会聚焦分区标题，但不会困住焦点。
- `Tab` 顺序：选择器 → 时间线 → Structured/Exact → 分区/展开控件 → 复制控件。
- 展开控件使用 `aria-expanded`；计数和 schema states 使用文本表达，
  不仅依赖颜色。
- 新快照提示使用 polite live status，绝不移动焦点。
- 加载状态使用 `aria-busy`；异常/部分状态根据严重程度使用 status/alert。
- 复制成功后通过播报反馈，但不替换可见标签。

## 响应式规则

- ≥1440px：使用标准 RightPanel 宽度；Tool Inspector 可在工作区中共存。
- 1100–1439px：RightPanel 为 360px 的锚定抽屉，内部可滚动。
- <1100px：同一时间只显示一个辅助表面；打开 Tool Inspector 时可覆盖工作区，
  但 Init Context 状态仍保持挂载/持久化。
- 侧边栏始终可达；选择器标签可截断，但须提供 tooltip/无障碍名称，
  绝不能只显示时间戳。
- 大段精确文本与集合在面板内部换行/滚动，绝不撑宽工作区或遮盖 composer。

## Typed 归属

权威键：thread ID + injected-context item/snapshot ID。

Typed facts 持有：

- snapshot kind/reason/ordinal/timestamp；
- 模型实际可见的精确文本与 structured sections；
- complete/omitted/unavailable state and reason；
- counts、sizes、source、visibility 和 replay identity。

RightPanel 持有视图路由和线程级 UI 状态。Conversation 只持有其 typed row/deep-link
触发入口。独立 Tool Inspector 持有工具事务审计。任何层都不得从 prose 或 tool output
重建 injected context。

## 实现简报

1. 将 RightPanel 路由/侧边栏标签重命名为 `Init Context`；移除选择项 gate、
   disabled state、`effectiveActiveView` fallback、关闭操作和 previous-view ref。
2. 从 typed injected-context history 中解析所选线程的快照；提供稳定的
   loading/empty/error/partial states。
3. 增加快照选择器/时间线，支持原子标识选择，并默认选择最新快照。
4. 在支持范围内，跨线程切换/重新加载保存 RightPanel 路由及线程级
   snapshot/section/scroll/mode state。
5. 将会话点击行为改为路由 + snapshot/section deep-links。
6. 追加快照时，绝不自动切换路由或所选快照；仅当 Init Context 打开时显示有界更新提示。
7. 保留当前 structured/exact/schema/disclosure/copy renderers。
8. 独立维护 Tool Inspector 的生命周期与焦点恢复。
9. 增加响应式抽屉行为，且不重置面板状态。

## 验收矩阵

| 要求 | 验收标准 |
| --- | --- |
| 侧边栏始终可用 | 有无快照时均可用；S1 |
| 稳定空状态 | 不回退 Skills，按钮不禁用；S1 |
| 持久化路由 | 不提供关闭/恢复上一视图；S1–S8 |
| 默认最新快照 | 明确展示最新快照；S2 |
| 不合并快照 | 选择器条目渲染原子事实；S3 |
| 分区深链 | 聚焦正确的快照与分区；S4 |
| 既有能力 | Structured/exact、schema states、展开、复制；S2/S4 |
| 非干扰式更新 | 焦点/滚动/选择项不跳动；S5 |
| 重新加载/线程切换 | 路由保持；解析/恢复线程级状态；S6 |
| 不自动接管 | 其他视图中更新时仅显示徽标；需要测试 |
| Tool Inspector 共存 | 工作区 Inspector + 不变的 Init Context；S7 |
| 窄幅布局 | 保持抽屉/内部滚动/composer；S8 |
| 仅使用 typed source | `injectedContext` ID；不解析文本/工具输出 |
| 异常/部分数据 | 明确显示 error/unavailable，并保留有效分区 |
| 无障碍 | 可用的侧边栏、checked 选择器、可聚焦深链、文本+图标状态 |

## 素材生成记录

使用了内置 ImageGen。每个状态都以真实 Morpheus 基线和对应的经验证参考图作为实际图像输入。
S3–S8 还使用了此前生成的状态作为局部编辑目标，以保持外壳连续性。
所有图片都是独立的完整状态，而非拼贴图。

- S1：实时禁用侧边栏基线 + Anthropic 状态参考。
- S2/S3/S5/S6：打开面板基线 + Linear 时间线参考。
- S4/S7/S8：打开/实时基线 + Codex 展开参考。

示例快照名称、时间和计数用于表达信息架构；实现必须渲染持久化的 typed facts。
