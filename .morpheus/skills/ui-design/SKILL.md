---
name: ui-design
description: "基于当前真实 UI baseline 和相关参考 App 设计 Morpheus UI story。适用于新 UI、组件状态、面板、工作流或整体重构。必须输出视觉 storyboard，且每一步交互都要附对应参考 App 的真实截图。"
---

# UI 设计

开始前读取
[`../../design/ui-preferences.md`](../../design/ui-preferences.md)。

每个 UI story 按以下流程进行：

1. 捕获当前真实 UI，作为 baseline。
   - Morpheus 使用 `self-debug`、`frontend-debug` 和 `playwright-cli`。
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
4. 基于 baseline 和参考截图生成一套连贯的 storyboard。

## Storyboard 要求

每一步交互都必须包含：

- 用户执行的操作；
- 操作完成后的完整 Morpheus UI 状态；
- 该步骤对应的参考 App 真实截图；
- 参考来源和采用的交互模式；
- 一到两句话说明状态变化和下一步操作。

不同步骤采用不同交互时，不能用一张通用参考截图代替全部步骤。如果某一步找不到合适参考，必须明确说明并请求参考，或将该步骤标记为暂无参考；不能虚构参考证据。

所有 Morpheus storyboard 画面必须位于当前产品上下文中，并使用同一套视觉系统。不能用文字、线框或孤立组件代替截图；不能复制其他 App 的品牌，也不能暗示 runtime 尚不具备的能力。

Storyboard 及其简短交互说明就是实现 brief。实现后，在真实 UI 中重放完整流程，并逐步对比每个操作后的状态。
