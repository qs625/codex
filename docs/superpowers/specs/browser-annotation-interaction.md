# Browser Annotation 交互说明

状态：待产品确认，确认前暂停开发  
日期：2026-10-22

## 当前交付切片

用户于 2026-10-22 明确决定：**Browser 关联聊天框暂不实现**。

本轮产品代码只交付 Annotate toggle、真实页面 hover/select/reselect、行内批注编辑器，以及再次点击、`Esc`、Cancel、tab switch、reload、tab close 和错误路径的完整 cleanup。本文后续“Browser 关联聊天”内容用于记录官方 Codex 的真实行为与后续候选方向，不属于当前验收或 owner 实现范围。现有中央 Conversation 的提交路径可保持兼容，但本轮不新增或重构聊天入口。

## 目标

用户在 Morpheus 内部 Browser 浏览网页时，可以明确开启或关闭批注模式，选择一个真实页面组件并填写备注。确认备注后，批注加入 Browser 自己的关联聊天草稿；用户可以继续输入总体要求，再从该聊天框统一发送到它明确绑定的 thread。

Browser 关联聊天框是同一 thread 的第二个输入表面，不是第二套对话：

- 它显示当前绑定 thread，并允许用户在发送前明确切换或确认目标。
- 已确认的页面批注以可移除的 comment chip 加入该聊天草稿，确认批注本身不发送。
- 用户点击关联聊天框的 Send 后，文本和全部 browser comments 通过同一次 submission gate 恰好发送一次。
- 主 Conversation 始终是完整对话与持久审计事实源；Browser 不复制完整 transcript。

## 参考与证据边界

### 当前 Morpheus baseline

![当前 Browser baseline](assets/browser-annotation/browser-baseline.png)

### 当前安装态失败现场

![Annotate 激活但 IPC handler 缺失](assets/browser-annotation/installed-handler-error.png)

观察：`Annotate` 按钮显示 active，但页面组件不可 hover/选择，Browser Context 显示 `No handler registered for 'codex:browser:annotation'`。只读根因是 preload 对 `annotation:set` 的 channel 解析发生截断。此截图是当前真实运行态，不是预期效果。

### 官方 Codex 真实交互证据

以下图片来自 2026-10-22 对官方 Codex 客户端的真实操作，不是静态分析或推测：

| 状态 | 真实截图 | 已验证行为 |
| --- | --- | --- |
| Selecting / hover | ![Codex hover](assets/browser-annotation/codex-annotation-hover.png) | `批注` 为 active；hover 元素显示蓝色 outline、锚点和元素信息 |
| Locked selection | ![Codex selected](assets/browser-annotation/codex-annotation-selected.png) | 点击后锁定元素，并在锚点旁打开行内评论入口 |
| Comment editing | ![Codex comment entry](assets/browser-annotation/codex-annotation-comment-entry.png) | 评论在页面上下文中编辑，提交前不离开 Browser |
| Confirmed | ![Codex comment added](assets/browser-annotation/codex-annotation-comment-added.png) | 确认后关闭编辑器并清除临时 outline |
| Esc cleanup | ![Codex Esc cleanup](assets/browser-annotation/codex-annotation-escape-cleanup.png) | `Esc` 将 `批注` 恢复为 off，并清除 outline、锚点和编辑器 |
| Browser 关联聊天框 | ![Codex Browser linked chat](assets/browser-annotation/codex-browser-linked-chat.png) | 页面右下角提供与当前 conversation 绑定的浮动聊天框；批注与总体要求从这里统一发送 |

运行态观察确认聊天框 header 显示当前 conversation 名称并提供切换入口，输入区带附件、语音和发送控制。shipped artifact 的静态证据进一步显示提交结构包含 `browser_annotations`，并在模型上下文中形成 `# Browser comments:`；这支持“批注是关联聊天提交的结构化上下文”，不支持另起一套 Browser transcript。

Codex 的整体 workspace 壳不是 Morpheus 的设计目标；这里采用已经真实验证的 toggle、hover、locked selection、anchored editor、linked chat 和 cleanup 语义。

### 当前 Morpheus 安装态与预期状态图

![当前 Morpheus 安装态 baseline](assets/browser-annotation/morpheus-installed-baseline-2026-10-22.png)

上图通过 CDP 附着当前安装态 renderer 获取，是本轮设计的唯一布局 baseline。

![Morpheus Selecting 状态图](assets/browser-annotation/morpheus-expected-selecting.png)

![Morpheus Editing 状态图](assets/browser-annotation/morpheus-expected-editing.png)

![Morpheus Browser 关联聊天状态图](assets/browser-annotation/morpheus-browser-linked-chat.png)

三张图是基于当前安装态 baseline 的预期状态 mockup，不是已实现截图。它们保留现有三栏、Conversation、右侧 Browser/Browser Context、toolbar 和紧凑密度，只增加批注状态反馈与 Browser 关联聊天框。

## 逐步交互

### Step 1：打开网页

当前截图：

![当前 Browser baseline](assets/browser-annotation/browser-baseline.png)

动作：

1. 用户点击 Conversation 中普通的 `http/https` 链接，或在 Browser 地址栏输入 URL。
2. 普通点击默认在内部 Browser 打开。
3. modifier click 或显式 `Open externally` 才打开系统浏览器。

结果截图：

![当前 Morpheus 安装态](assets/browser-annotation/morpheus-installed-baseline-2026-10-22.png)

预期结果：

- 网页在可操作的 Browser workspace 中打开。
- 当前 tab、页面标题、域名和绑定 thread 在 Browser Context 中可见。
- 切换 tab 不丢失后台页面；不同 tab 的批注状态互不串线。

### Step 2：开启 Annotate

当前截图：

![当前安装态失败现场](assets/browser-annotation/installed-handler-error.png)

动作：

1. 用户点击 `Annotate`。

结果截图：

![Annotate Selecting 状态](assets/browser-annotation/morpheus-expected-selecting.png)

预期结果：

- `Annotate` 进入清晰 active 状态，并变为可再次点击关闭的 toggle。
- 页面进入 selection mode；光标和 hover 反馈只存在于当前 active tab。
- Browser Context 显示“正在选择组件”，但不创建草稿、不发送内容。
- 如果 trusted preload 不可用，按钮不得假激活；应显示可恢复错误并回到 off。

### Step 3：hover 与选择组件

当前截图：

![当前安装态不可选现场](assets/browser-annotation/installed-handler-error.png)

动作：

1. 用户移动鼠标经过页面组件。
2. 用户点击一个组件。

结果截图：

![组件 hover 状态 mockup](assets/browser-annotation/morpheus-expected-selecting.png)

预期结果：

- hover 时只高亮当前候选组件，边框不遮挡页面内容。
- 点击后锁定选择，显示组件类型、可读文本摘要和页面 URL。
- 浮层编辑器靠近选区，但不能越出可见 viewport。
- 再点另一个组件会 reselect，而不是叠加多个编辑器。
- DOM mutation、scroll、resize 后重新计算锚点；无法可靠定位时显示 stale，并要求重新选择。
- 不跨 IPC 发送 raw DOM、HTML 或高频 mouse/scroll/mutation 事件。

### Step 4：关闭或取消 Annotate

当前截图：

![Annotate active 当前状态](assets/browser-annotation/installed-handler-error.png)

动作：

- 再次点击 active 的 `Annotate`；或
- 按 `Esc`；或
- 在编辑器中点击 `Cancel`。

结果截图：

![关闭后的 Browser baseline](assets/browser-annotation/browser-baseline.png)

预期结果：

- Annotate 立即变为 off。
- 清除 hover、outline、locked selection、编辑器和未确认备注。
- 不创建 composer attachment，不发送 thread input。
- 关闭后网页恢复正常点击与滚动。
- 切 tab、reload、close tab 时采用同一 cleanup 语义。

### Step 5：填写备注

当前截图：

![组件选择后的 mockup](assets/browser-annotation/morpheus-expected-editing.png)

动作：

1. 用户在浮层编辑器输入备注。

结果截图：

![填写备注的编辑器 mockup](assets/browser-annotation/morpheus-expected-editing.png)

预期结果：

- 编辑器同时展示所选组件摘要和用户备注。
- 空备注不能提交。
- 长文本有界展示，完整值仍进入确认后的 browser comment。
- 输入期间不自动发送，不生成第二套 Browser 对话。

### Step 6：确认批注并加入 Browser 关联聊天

> 后续候选，当前交付不实现。

当前截图：

![批注编辑器 mockup](assets/browser-annotation/morpheus-expected-editing.png)

动作：

1. 用户点击浮层编辑器的确认按钮。

结果截图：

![Morpheus Browser 关联聊天](assets/browser-annotation/morpheus-browser-linked-chat.png)

预期结果：

- 关闭行内编辑器，将批注作为可移除 comment chip 加入当前 Browser tab 的关联聊天草稿。
- 关联聊天框 header 明确显示绑定 thread；不得只依赖隐含的“当前 thread”。
- comment chip 显示编号、页面/组件摘要和备注预览；点击可回看，`×` 可移除。
- 确认批注不触发发送，thread 中不新增用户消息，也不启动 turn。
- 页面 selection marker 保留，便于继续添加多个批注；再次点击 `Annotate` 或 `Esc` 退出选择模式，但已确认的 comment chips 保留在聊天草稿。
- draft 按 Browser tab + thread 绑定；切 tab 或 thread 不得串线。

### Step 7：在关联聊天框补充要求并发送

> 后续候选，当前交付不实现。

当前截图：

![Morpheus Browser 关联聊天草稿](assets/browser-annotation/morpheus-browser-linked-chat.png)

动作：

1. 用户可在关联聊天框输入总体要求。
2. 用户确认 header 中的目标 thread。
3. 用户点击关联聊天框的 Send。

结果截图：

![发送前的 Browser 关联聊天状态](assets/browser-annotation/morpheus-browser-linked-chat.png)

预期结果：

- 用户文本、页面 URL、页面证据和全部 browser comments 组成同一次 typed submission。
- 通过现有 thread submission gate 发送到 header 显示的绑定 thread，恰好一次。
- Conversation 立即出现 typed audit entry，包含页面、组件摘要、备注和来源 URL。
- Browser Context 只显示 latest delivery 和有限活动摘要，不复制完整对话。
- provider 实际收到的用户要求与结构化 browser comments，必须和 Conversation 展示的 typed input 同源。
- 成功后清空该 Browser 关联聊天草稿及已发送 markers；Annotate 模式回到 off。

### Step 8：发送失败与重试

> 后续候选，当前交付不实现。

当前截图：

![Browser 关联聊天草稿](assets/browser-annotation/morpheus-browser-linked-chat.png)

动作：

1. 用户从关联聊天框发送，但 thread unavailable、权限失败或 transport 暂时失败。

结果截图：

![Browser 关联聊天错误所在位置](assets/browser-annotation/morpheus-browser-linked-chat.png)

预期结果：

- 错误在关联聊天框与 Browser Context 中可见。
- 保留用户文本、comment chips 与 markers，允许 retry、移除单条 comment 或取消整个草稿。
- retry 复用同一用户意图，不生成重复 delivery。
- thread 已切换时必须明确显示目标变化，并要求重新确认，不能静默发到错误 thread。

### Step 9：reload、tab switch 与 stale

当前截图：

![Browser tab baseline](assets/browser-annotation/browser-baseline.png)

动作：

1. 在已选择组件后 reload、切换 tab、关闭 tab，或让页面动态替换该组件。

结果截图：

![Browser Annotation Selecting 状态](assets/browser-annotation/morpheus-expected-selecting.png)

预期结果：

- reload 产生新 generation，旧 selection 不得继续提交。
- tab switch 后每个 tab 只恢复自己的状态。
- close tab 清除其 selection/editor/context。
- stale selection 显示“需要重新选择”，不能用旧 DOM 锚点或猜测最近元素。

## 状态契约

```text
Off
  └─ click Annotate → Selecting

Selecting
  ├─ hover → Selecting(candidate)
  ├─ click component → Editing(locked selection)
  ├─ click Annotate / Esc → Off
  └─ preload unavailable → Error → Off

Editing
  ├─ reselect component → Editing(new locked selection)
  ├─ confirm comment → LinkedChatDraft(comment chip)
  ├─ Cancel / click Annotate / Esc → Off
  └─ reload / stale → Stale

LinkedChatDraft
  ├─ add another comment → Selecting
  ├─ remove comment → LinkedChatDraft
  ├─ type overall request → LinkedChatDraft
  ├─ Send → Sending
  └─ switch bound thread → ReconfirmDestination

Sending
  ├─ success → Delivered → Off
  └─ failure → LinkedChatDraft(error, retryable)
```

## 必须满足的验收

- `Annotate` 可以开启，也可以通过再次点击关闭。
- `Esc`、Cancel、tab switch、reload、tab close 都执行完整 cleanup。
- 开启后真实页面组件可 hover 高亮并点击选择。
- active button 与页面真实 selection mode 必须一致，不能假激活。
- 当前切片不实现 Browser 关联聊天框；相关 draft、thread selector、comment chips 和 Send 行为不作为本轮验收项。
- live Conversation 与 reload 后 typed audit 一致。
- tab/thread/generation 绑定明确；stale 不允许提交。
- main/preload sender、top-frame、tab 与 generation 安全校验保持。
- Browser Context 在窄宽度下仍可用，不遮挡网页选区和 editor。
- 安装态 console/alerts 为 0。

## 开发门禁

在本文件获得产品确认前：

- 不继续产品代码修改。
- 不把当前未提交 follow-up 视为可交付实现。
- 确认后由原 Browser owner 继续，固定 reviewer 按本文件逐项验收。
- PM merge 后重新构建完整 Runtime Capsule、full restart，并按本文逐步补齐真实 before/after 安装态截图。
