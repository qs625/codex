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
5. 在浏览器中验证 review board；交给 designer 自己的固定 reviewer，按阻塞项修订同一设计直到 PASS。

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
- 所有 storyboard、baseline 和参考图片都必须使用同一个内嵌 Lightbox 组件：点击图片或在图片获得焦点后按 Enter / Space 打开大图；Escape、Close 按钮或点击 backdrop 关闭；关闭后焦点返回原图片。图片本身使用可聚焦的 button/link 语义或等价的可访问实现，不能只绑定鼠标 click。
- 每份 `review.html` 只挂载一个共享 Lightbox `<dialog>` 实例，所有图片复用它；不要为每张图片创建独立 modal，也不要引入外部依赖。组件固定使用 `review-lightbox`、`review-lightbox__dialog`、`review-lightbox__image`、`review-lightbox__caption`、`review-lightbox__close` class，便于 reviewer 自动验证。
- Lightbox 必须在可用视口内完整展示原图：容器不超过 `96vw × 94vh`，图片使用 `max-width: 100%`、`max-height: 100%`、`object-fit: contain`，允许查看原始清晰度但不得裁切、拉伸或触发页面横向溢出。窄屏使用全屏 dialog。
- Lightbox caption 复用被点击图片的 `alt` 和可选来源说明；打开时锁定背景滚动，关闭后恢复。交付验证必须覆盖鼠标打开/关闭、Enter/Space、Escape、焦点返回、窄屏和 console 0 error。
- 一张图只表达一个状态。禁止 montage、inset、线框、孤立组件、品牌复制、虚构参考或暗示不存在的 runtime 能力。
- 交付前确认所有图片存在且非空，并验证加载、滚动、窄屏、键盘焦点、横向溢出和 console。需要批注时运行 `playwright-cli show --annotate`。
- Reviewer PASS 后，设计才可交付实现；实现完成后按 storyboard 在真实 UI 中逐步重放验收。
