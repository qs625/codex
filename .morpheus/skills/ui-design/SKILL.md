---
name: ui-design
description: "基于当前真实 UI baseline 和相关参考 App 设计 Morpheus UI story。适用于新 UI、组件状态、面板、工作流或整体重构。必须输出视觉 storyboard，且每一步交互都要附对应参考 App 的真实截图。"
---

# UI 设计

先读取 [`../../design/ui-preferences.md`](../../design/ui-preferences.md)。

## 流程

1. 用 `self-debug`、`browser-use` 和 `playwright-cli` 捕获真实 Morpheus baseline，标明保留项和问题。
2. 为关键交互状态取得 1–3 个相关 App 的真实参考截图；优先实际运行，其次用户提供、官方或仓库可验证来源。记录 provenance、采用点和拒绝点。
3. 定义完整 contract：入口、反馈、确认/取消/接管、错误恢复、完成证明、键盘/无障碍、响应式和 typed ownership。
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
- HTML 必须包含标题/范围/状态目录、完整 contract、storyboard、错误恢复、a11y、响应式、typed ownership、实现 brief 和验收矩阵。
- 每一步使用独立 section 和稳定 `id` / `data-review-*`，写明前置状态、动作、状态变化和下一动作；紧邻展示三个独立 `<img>`：完整 Morpheus 状态、真实 baseline、对应参考图。图片提供描述性 `alt`。
- 一张图只表达一个状态。禁止 montage、inset、线框、孤立组件、品牌复制、虚构参考或暗示不存在的 runtime 能力。没有合适参考时明确标注证据缺口。
- 交付前确认所有图片存在且非空，并验证加载、滚动、窄屏、键盘焦点、横向溢出和 console。需要批注时运行 `playwright-cli show --annotate`。
- Reviewer PASS 后，设计才可交付实现；实现完成后按 storyboard 在真实 UI 中逐步重放验收。
