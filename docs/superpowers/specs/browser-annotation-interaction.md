# Browser Annotation 交互说明

状态：待产品确认，确认前暂停开发  
日期：2026-10-22

## 目标

用户在 Morpheus 内部 Browser 浏览网页时，可以明确开启或关闭批注模式，选择一个真实页面组件，填写备注，并选择：

- `Add to prompt`：只加入当前 thread 的 Conversation composer，不发送。
- `Send now`：立即作为一次真实、typed、可 reload 的 thread 输入发送。

主 Conversation 始终是完整对话与审计事实源；Browser 只负责页面选择、编辑以及窄的 Browser Context 摘要。

## 参考与证据边界

### 当前 Morpheus baseline

![当前 Browser baseline](../../../generated_images/browser-annotation-baseline.png)

### 当前安装态失败现场

![Annotate 激活但 IPC handler 缺失](../../../generated_images/browser-annotation-installed-handler-error.png)

观察：`Annotate` 按钮显示 active，但页面组件不可 hover/选择，Browser Context 显示 `No handler registered for 'codex:browser:annotation'`。只读根因是 preload 对 `annotation:set` 的 channel 解析发生截断。此截图是当前真实运行态，不是预期效果。

### Codex UI 运行态参考

![Codex Browser workspace 参考](../../../generated_images/codex-browser-workspace-reference.png)

观察：Codex 把 Browser 内容作为顶层 workspace tab 展示，右侧 Browser 保持为控制/上下文表面。这个布局给网页真实 hover、选区和浮层编辑保留了足够空间。截图只证明运行时布局，不证明未实际执行过的批注细节。

### 预期交互总览 mockup

![Browser Annotation 预期总览](../../../generated_images/01a08b3c-f5de-7ae3-99e3-b72f4f0a6c7b/call_14de53c6686d46cd90c2ea5b5de67b1c.png)

该图是设计 mockup，不是已实现截图。后续各步骤均复用这张设计锚点，不另造视觉体系。

## 逐步交互

### Step 1：打开网页

当前截图：

![当前 Browser baseline](../../../generated_images/browser-annotation-baseline.png)

动作：

1. 用户点击 Conversation 中普通的 `http/https` 链接，或在 Browser 地址栏输入 URL。
2. 普通点击默认在内部 Browser 打开。
3. modifier click 或显式 `Open externally` 才打开系统浏览器。

结果截图：

![Codex workspace tab 参考](../../../generated_images/codex-browser-workspace-reference.png)

预期结果：

- 网页在可操作的 Browser workspace 中打开。
- 当前 tab、页面标题、域名和绑定 thread 在 Browser Context 中可见。
- 切换 tab 不丢失后台页面；不同 tab 的批注状态互不串线。

### Step 2：开启 Annotate

当前截图：

![当前安装态失败现场](../../../generated_images/browser-annotation-installed-handler-error.png)

动作：

1. 用户点击 `Annotate`。

结果截图：

![Annotate 模式预期总览](../../../generated_images/01a08b3c-f5de-7ae3-99e3-b72f4f0a6c7b/call_14de53c6686d46cd90c2ea5b5de67b1c.png)

预期结果：

- `Annotate` 进入清晰 active 状态，并变为可再次点击关闭的 toggle。
- 页面进入 selection mode；光标和 hover 反馈只存在于当前 active tab。
- Browser Context 显示“正在选择组件”，但不创建草稿、不发送内容。
- 如果 trusted preload 不可用，按钮不得假激活；应显示可恢复错误并回到 off。

### Step 3：hover 与选择组件

当前截图：

![当前安装态不可选现场](../../../generated_images/browser-annotation-installed-handler-error.png)

动作：

1. 用户移动鼠标经过页面组件。
2. 用户点击一个组件。

结果截图：

![组件高亮与浮层编辑器 mockup](../../../generated_images/01a08b3c-f5de-7ae3-99e3-b72f4f0a6c7b/call_14de53c6686d46cd90c2ea5b5de67b1c.png)

预期结果：

- hover 时只高亮当前候选组件，边框不遮挡页面内容。
- 点击后锁定选择，显示组件类型、可读文本摘要和页面 URL。
- 浮层编辑器靠近选区，但不能越出可见 viewport。
- 再点另一个组件会 reselect，而不是叠加多个编辑器。
- DOM mutation、scroll、resize 后重新计算锚点；无法可靠定位时显示 stale，并要求重新选择。
- 不跨 IPC 发送 raw DOM、HTML 或高频 mouse/scroll/mutation 事件。

### Step 4：关闭或取消 Annotate

当前截图：

![Annotate active 当前状态](../../../generated_images/browser-annotation-installed-handler-error.png)

动作：

- 再次点击 active 的 `Annotate`；或
- 按 `Esc`；或
- 在编辑器中点击 `Cancel`。

结果截图：

![关闭后的 Browser baseline](../../../generated_images/browser-annotation-baseline.png)

预期结果：

- Annotate 立即变为 off。
- 清除 hover、outline、locked selection、编辑器和未确认备注。
- 不创建 composer attachment，不发送 thread input。
- 关闭后网页恢复正常点击与滚动。
- 切 tab、reload、close tab 时采用同一 cleanup 语义。

### Step 5：填写备注

当前截图：

![组件选择后的 mockup](../../../generated_images/01a08b3c-f5de-7ae3-99e3-b72f4f0a6c7b/call_14de53c6686d46cd90c2ea5b5de67b1c.png)

动作：

1. 用户在浮层编辑器输入备注。

结果截图：

![填写备注后的 mockup](../../../generated_images/01a08b3c-f5de-7ae3-99e3-b72f4f0a6c7b/call_14de53c6686d46cd90c2ea5b5de67b1c.png)

预期结果：

- 编辑器同时展示所选组件摘要和用户备注。
- 空备注不能提交。
- 长文本有界展示，完整值仍进入确认后的 typed input。
- 输入期间不自动发送，不生成第二套 Browser 对话。

### Step 6A：Add to prompt

当前截图：

![批注编辑器 mockup](../../../generated_images/01a08b3c-f5de-7ae3-99e3-b72f4f0a6c7b/call_14de53c6686d46cd90c2ea5b5de67b1c.png)

动作：

1. 用户点击 `Add to prompt`。

结果截图：

![Composer attachment tray mockup](../../../generated_images/01a08b3c-f5de-7ae3-99e3-b72f4f0a6c7b/call_14de53c6686d46cd90c2ea5b5de67b1c.png)

预期结果：

- Conversation composer 上方新增一个可移除的 Browser Annotation attachment。
- 不触发发送，thread 中不新增用户消息。
- attachment 只属于当前 thread；切换 thread 不串线，返回后仍可恢复。
- 用户可移除 attachment；移除后 Browser Context 的 saved count 同步更新。
- 正常点击 composer Send 时，annotation 与用户文本走同一次 submission gate，恰好发送一次。

### Step 6B：Send now

当前截图：

![批注编辑器 mockup](../../../generated_images/01a08b3c-f5de-7ae3-99e3-b72f4f0a6c7b/call_14de53c6686d46cd90c2ea5b5de67b1c.png)

动作：

1. 用户点击 `Send now`。

结果截图：

![Conversation typed audit card mockup](../../../generated_images/01a08b3c-f5de-7ae3-99e3-b72f4f0a6c7b/call_14de53c6686d46cd90c2ea5b5de67b1c.png)

预期结果：

- 通过现有 thread submission gate 发送一次真实 `BrowserAnnotation` input。
- Conversation 立即出现 typed audit entry，包含页面、组件摘要、备注和来源 URL。
- Browser Context 只显示 latest delivery 和有限活动摘要，不复制完整对话。
- provider 实际看到的文本与 Conversation 展示的 typed input 同源。
- 成功后关闭 editor/selection；Annotate 模式回到 off。

### Step 7：发送失败与重试

当前截图：

![批注编辑器 mockup](../../../generated_images/01a08b3c-f5de-7ae3-99e3-b72f4f0a6c7b/call_14de53c6686d46cd90c2ea5b5de67b1c.png)

动作：

1. 用户点击 `Send now`，但 thread unavailable、权限失败或 transport 暂时失败。

结果截图：

![Browser Context 错误区域 mockup](../../../generated_images/01a08b3c-f5de-7ae3-99e3-b72f4f0a6c7b/call_14de53c6686d46cd90c2ea5b5de67b1c.png)

预期结果：

- 错误在 editor 与 Browser Context 中可见。
- 保留选择与备注，允许 retry 或 cancel。
- retry 复用同一用户意图，不生成重复 delivery。
- thread 已切换时必须明确显示目标变化，并要求重新确认，不能静默发到错误 thread。

### Step 8：reload、tab switch 与 stale

当前截图：

![Browser tab baseline](../../../generated_images/browser-annotation-baseline.png)

动作：

1. 在已选择组件后 reload、切换 tab、关闭 tab，或让页面动态替换该组件。

结果截图：

![Browser Annotation 总览 mockup](../../../generated_images/01a08b3c-f5de-7ae3-99e3-b72f4f0a6c7b/call_14de53c6686d46cd90c2ea5b5de67b1c.png)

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
  ├─ Add to prompt → SavedToComposer → Off
  ├─ Send now → Sending
  ├─ Cancel / click Annotate / Esc → Off
  └─ reload / stale → Stale

Sending
  ├─ success → Delivered → Off
  └─ failure → Editing(error, retryable)
```

## 必须满足的验收

- `Annotate` 可以开启，也可以通过再次点击关闭。
- `Esc`、Cancel、tab switch、reload、tab close 都执行完整 cleanup。
- 开启后真实页面组件可 hover 高亮并点击选择。
- active button 与页面真实 selection mode 必须一致，不能假激活。
- `Add to prompt` 不发送；`Send now` 恰好发送一次。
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
