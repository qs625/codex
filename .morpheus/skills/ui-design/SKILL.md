---
name: ui-design
description: "基于当前真实 UI baseline 和相关参考 App 设计 Morpheus UI story。适用于新 UI、组件状态、面板、工作流或整体重构。必须输出视觉 storyboard，且每一步交互都要附对应参考 App 的真实截图。"
---

# UI 设计

先读取 [`../../design/ui-preferences.md`](../../design/ui-preferences.md)。

## 流程

1. 用 `self-debug`、`browser-use` 和 `playwright-cli` 捕获真实 Morpheus baseline，标明保留项和问题。
2. 为关键交互状态取得 1–3 个相关 App 的真实参考截图；优先实际运行，其次用户提供、官方或仓库可验证来源。记录 provenance、采用点和拒绝点。
3. 只定义本需求实际需要的交互 contract。入口、反馈、确认/取消/接管、错误恢复、完成证明、键盘/无障碍、响应式和 typed ownership 都是检查维度，不要求为了凑齐章节而添加与任务无关的内容。
4. 生成“用户动作 → 独立状态图 → 下一动作”的 storyboard。生成状态图时必须把该步骤的 baseline 和参考截图作为真实图像输入，并保留 Morpheus shell、布局与视觉密度。
5. 静态检查 review board 的结构、图片、引用和交互实现，并交给 designer 自己的固定 reviewer 做独立视觉与 contract 审查，按阻塞项原地修订直到 PASS。产物验证不要求启动浏览器、CDP、Computer Use 或 installed host，不把这些运行验证设为设计交付门禁。

## 交付

每个需求只维护：

```text
.morpheus/design/<requirement-slug>/
├── review.html
└── assets/
```

- `<requirement-slug>` 使用稳定 kebab-case。只更新同一份 `review.html`；不生成 Markdown、gallery、并行版本或目录外产物。Active 旧设计在下次修订时迁入此结构。
- `review.html` 使用自包含 HTML/CSS 和相对图片路径，不依赖 CDN、外部脚本或另一份说明文档。
- HTML 不要求固定包含标题、范围、状态目录、完整 contract、错误恢复、a11y、响应式、typed ownership、实现 brief、验收矩阵等全部章节。只保留理解和实现当前交互所必需的信息；相关风险确实存在时再加入对应说明。
- HTML 固定使用极简双栏格式：左侧是简短、可点击、可滚动的步骤目录，右侧是设计内容。左栏保持窄且稳定，右栏只承载当前需求的 UI story；窄屏时目录可折叠或移到内容顶部。不要使用大标题区、重复摘要、状态 chip 墙、装饰性卡片、冗长表格或重复说明。
- Storyboard 是唯一必需的主体。每一个真实交互步骤都使用独立 section 和稳定 `id` / `data-review-*`，清楚表达“用户动作 → 动作后的完整 UI → 下一动作”。
- 每一个交互步骤必须紧邻展示该步骤的完整 Morpheus UI 状态图和对应参考 App 的真实截图。真实 baseline 可在全局只展示一次，也可在确有比较价值的步骤复用；不要求每一步机械放置三张图片。
- 每一步的文字只解释图片无法直接表达的状态变化、约束或取舍，优先使用一到三句短文。避免把实现规格、验收条目和同一交互描述重复写进多个章节。
- 所有图片提供描述性 `alt`。参考图必须标明来源，并简短说明采用点；没有合适参考时明确标注证据缺口，不得用文字或虚构图片冒充参考。
- 所有 storyboard、baseline 和参考图片触发器都必须声明 `data-morpheus-review-image="assets/<exact-file>"`；值必须与 img trigger 自身的 `src`，或 button/image-button trigger 内唯一 child img 的 `src` 精确一致，并配合描述性 `alt`、可选 `data-caption` 与 `data-source` display metadata。触发器使用可聚焦的 button/image-button 语义，支持真实 click、Enter 与 Space，不能只绑定鼠标 click。
- Host-first：只有 exact canonical `.morpheus/design/<slug>/review.html` top-frame trusted local review host 会消费 marker，并复用 Conversation `ZoomableImage` 的缩放、复制、关闭和焦点体验。marker 不能自授权；普通 Browser panel 网页无发行或调用能力。typed reject 必须 fail closed，禁止 fallback、Open anyway、提权或路径泄露。
- Standalone fallback：普通浏览器或 host capability absent/unsupported 时，每份 `review.html` 只挂载一个共享 `<dialog class="review-lightbox">`，所有图片复用它；不要为每张图创建 modal。固定使用 `review-lightbox`、`review-lightbox__dialog`、`review-lightbox__image`、`review-lightbox__caption`、`review-lightbox__close` class。fallback 只打开浏览器已经正常加载的同 document 图片，不得成为 host typed reject 的绕过路径。
- Fallback 必须在可用视口内完整展示原图：容器不超过 `96vw × 94vh`，图片使用 `max-width:100%`、`max-height:100%`、`object-fit:contain`，不得裁切、拉伸或触发横向溢出；窄屏全屏。caption 复用 `alt` 和可选来源说明；打开时锁定背景滚动，关闭后恢复并把焦点返回原触发器。
- 设计产物验证采用静态检查：marker/ref/alt/metadata 一致性、图片存在且可解码、每页恰好一个 fallback dialog、键盘/关闭/焦点返回与窄屏约束的实现检查；固定 reviewer 独立核对最终图像、层级与交互 contract。不要求浏览器操作、console 检查、installed host 工具栏或 typed reject 运行测试。未实际运行的交互不得写成运行验证 PASS。
- 一张图只表达一个状态。禁止 montage、inset、线框、孤立组件、品牌复制、虚构参考或暗示不存在的 runtime 能力。
- 浏览器仍可按需用于真实 baseline 或参考 App 取证；这与设计产物验证分开。用户明确要求演示、浏览器批注或运行交互测试时才为该要求使用浏览器，不再例行为产物验证启动浏览器或申请 host/CU 槽。产品实现后的真实安装态验收保持独立职责。
- Reviewer PASS 后，设计才可交付实现；实现完成后按 storyboard 在真实 UI 中逐步重放验收。
