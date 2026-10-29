---
name: ui-design
description: "基于当前真实 UI baseline 和相关参考 App 设计 Morpheus UI story。适用于新 UI、组件状态、面板、工作流或整体重构。必须输出视觉 storyboard，且每一步交互都要附对应参考 App 的真实截图。"
---

# UI 设计

开始前读取
[`../../design/ui-preferences.md`](../../design/ui-preferences.md)。

每个 UI story 按以下流程进行：

1. 捕获当前真实 UI，作为 baseline。
   - Morpheus 使用 `self-debug`、`browser-use` 和 `playwright-cli`。
   - 记录必须保留的内容、需要改变的内容和当前问题。
2. 捕获 1–3 个相关参考 App 的真实截图。
   - 截图应展示相同或高度相关的交互状态。
   - 优先使用实际运行的 App；否则使用用户提供、官方发布或仓库内可验证的截图。
   - 说明采用什么，以及明确不复制什么。
3. 简要定义用户交互：
   - 入口操作；
   - 系统反馈；
   - 必要的确认、取消、重试或接管；
   - 错误与恢复；
   - 完成结果。
4. 基于 baseline 和参考截图生成一套连贯的状态序列。
   - 生成或编辑状态图时，必须把当前 Morpheus baseline 和该步骤采用的真实参考截图作为实际图像输入；不能只在文字 prompt 中描述它们。
   - 优先在 baseline 上做局部编辑，保留真实 shell、布局比例、导航、tabs、面板、字体层级和控件密度；不得从通用桌面模板重新发明产品外观。

## Storyboard 要求

Storyboard 是“用户动作 → 独立 UI 状态图 → 下一动作”的有序序列，不是把多步状态拼成一张大图。一张图片只能表现一个步骤完成后的一个 UI 状态。

## 文档格式

- 每个 UI design 只输出一份权威 HTML review board（`.html`）；不生成 Markdown spec、Markdown gallery 或额外设计说明文件。
- HTML 同时承载 storyboard 索引、交互 contract、实现 brief、验收矩阵和 annotate review surface。
- 所有 UI 设计产物统一存放在 `.morpheus/design/<requirement-slug>/`；每个需求使用一个独立、稳定、可识别的 kebab-case 子目录。
- 每个需求目录只维护最终权威 `review.html` 和 `assets/` 图片目录。图片必须作为独立文件存放在 `assets/`，并由 `review.html` 使用相对路径引用。
- 不在需求目录外散落该设计的新 HTML、图片、gallery 或说明；不保留 `v2`、`final-final` 等并行版本，修订始终更新同一份 `review.html`，历史交给 Git。
- 既有设计不因本规则批量迁移；继续修改的 active design 在下一次权威修订时迁入上述目录，并同步修正相对图片引用。
- 如果需要会随交互变化的状态，用多个按步骤编号的 HTML section 和独立状态图表达；可以提供导航、缩放和批注布局，但不能用 JavaScript 状态机或内嵌交互原型替代独立状态图。

### HTML review board

- 使用固定文件名 `review.html`；需求身份由父目录 `<requirement-slug>` 表达。
- 使用自包含 HTML/CSS；可以引用 spec 目录内的相对图片资产，不依赖构建服务、CDN 或外部脚本。
- 顶部提供设计标题、范围、权威状态、baseline、参考来源和状态目录。
- 每个 storyboard 步骤必须是独立 section，包含：前置状态、用户动作、动作后 Morpheus 状态图、对应 baseline、独立参考图、采用/拒绝说明和下一动作。
- 状态图、baseline 和参考图必须保持为三个独立 `<img>`，不得合成为一张 montage；HTML 布局可并排展示以便比较。
- 为每个步骤和关键决策使用稳定的 `id` 与 `data-review-*` 属性，方便 annotate 定位，例如 `id="step-3"`、`data-review-kind="storyboard-step"`。
- 图片必须提供描述性 `alt`，状态/结论不能只依赖颜色。
- HTML 内必须完整写明交互 contract、错误与恢复、键盘/无障碍、响应式规则、typed ownership、实现 brief 和验收矩阵；不得依赖另一份文档补全设计事实。
- 生成后通过浏览器打开 HTML，检查图片加载、滚动、窄屏和 console；需要用户批注时运行 `playwright-cli show --annotate`。

每一步交互都必须分别交付：

- 用户执行的操作；
- 操作完成后的完整 Morpheus UI 状态，且该状态单独保存为一张图片；
- 该部分对应的当前 Morpheus 真实 baseline 截图，且在 spec 中紧邻状态序列展示；
- 该步骤对应的参考 App 真实截图，且参考截图单独保存为另一张图片；
- 参考来源和采用的交互模式；
- 一到两句话说明状态变化和下一步操作。

禁止把两个或更多步骤放进同一张图片；禁止 2×2、横向长图、前后对比拼图或其他 montage。禁止把参考 App 截图作为 inset、角标或拼贴嵌入 Morpheus 状态图。Morpheus 状态图和参考图必须是两个独立文件，并在 spec 中通过步骤编号建立对应关系。

不同步骤采用不同交互时，不能用一张通用参考截图代替全部步骤。如果某一步找不到合适参考，必须明确说明并请求参考，或将该步骤标记为暂无参考；不能虚构参考证据。

所有 Morpheus 状态图必须位于当前产品上下文中，并使用同一套视觉系统。不能用文字、线框或孤立组件代替截图；不能在状态图中放置“暂无参考”占位框；不能复制其他 App 的品牌，也不能暗示 runtime 尚不具备的能力。

验收时必须逐张把状态图与 baseline 对比；如果 Workspace shell、tabs、三栏比例、RightPanel 导航、composer 或视觉密度明显漂移，即使交互内容正确也不得通过。

HTML review board 必须按顺序列出每一步的前置状态、用户动作、动作后状态图、独立参考图、状态变化和下一动作。Storyboard 及其交互说明就是实现 brief。实现后，在真实 UI 中重放完整流程，并逐步对比每个操作后的独立状态图。

修改设计事实后直接更新同一需求目录中的 `review.html`，并在交付前检查所有 HTML 图片引用均存在且非空，同时确认提交中没有把该需求的产物散落到目录外。
