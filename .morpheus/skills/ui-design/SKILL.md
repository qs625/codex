---
name: ui-design
description: "my-codex 的 baseline-first UI 设计流程。适用于设计或实现新 UI、现有组件的新状态、root-worker 页面/面板/dashboard/前端交互，以及整体 App UI 重构；必须捕获当前真实 UI 和参考 App 的真实 UI 截图，再基于这些视觉证据生成自己的上下文 UI 图片，并用图片完整展示关键操作步骤及每一步之后的 UI 状态。"
---

# UI 设计流程

做 UI 任务时使用本 skill。目标是避免模型从需求直接跳到写代码，也避免把 image_gen 当成“凭空想 UI”的入口。稳定流程是：先观察当前真实 UI 并建立 baseline，再取得参考 App 的真实 UI 截图，明确产品语义和交互 contract，基于这些视觉证据生成自己的上下文 UI 图片与完整状态 storyboard，最后从 baseline、参考图和新稿的差异中提炼可执行 design brief。

在 Morpheus source workspace 中开始设计前，读取项目级
[`../../design/ui-preferences.md`](../../design/ui-preferences.md)。它记录稳定设计偏好；
当前运行 UI 和本次用户要求仍具有更高优先级。只有用户建立了可复用的新偏好时才更新该文档，
不要把单次 mockup 的偶然细节升级为全局规则。

## 核心规则

有意义的 UI 改动，不要从产品请求直接进入代码实现，也不要在产品语义还薄的时候直接调用 image_gen。

任何非平凡 UI 任务，都必须先获得当前 UI baseline 和参考 App 截图，再产出语义 contract、设计锚点与状态 storyboard：

1. 用当前运行中的产品、用户提供的截图或仓库里的最新可运行页面，捕获目标 surface 的真实截图和状态；不得用记忆、旧 mockup 或孤立组件代替可获得的当前 UI。
2. 选择 1–3 个与任务直接相关的参考 App，取得它们对应工作流的真实 UI 截图。优先实际运行并截图；其次使用用户提供、官方发布或仓库内可验证的截图。不得只用文字描述参考 App。
3. 把 baseline 与参考 App 截图放入同一 reference board 或可并排查看的图片集合，标注每张图的来源、采用模式与拒绝模式。
4. 记录 baseline 的布局、信息层级、尺寸/密度、滚动边界、已有组件模式、状态表达和主要问题。
5. 整理产品语义：用户任务、入口、运行中状态、确认/取消/接管、错误恢复、审计证据、完成证明、与现有界面的关系、禁止误导用户的表达。
6. 如果已有 design brief / pattern library，连同 baseline 一起复用；旧设计稿不能覆盖当前产品事实。
7. 基于 baseline、参考 App 截图和语义 contract，生成自己的 contextual UI 图片。图片必须保留真实产品上下文，不能只是文字 wireframe 或孤立组件。
8. 把完整操作流程拆为关键步骤，并为每一步生成操作后的 UI 状态图。可使用一张按顺序排列的 storyboard，也可使用继承同一设计系统的多张状态图；不能只用文字描述状态变化。

不要为多个组件分别生成互不相关的孤立图片。组件图和状态图必须属于同一 contextual design system，并能按操作顺序连成完整工作流。

## 强制图片交付

每次非平凡 UI 设计至少交付以下视觉证据：

1. 当前产品 baseline 截图。
2. 参考 App 的真实 UI 截图，通常 1–3 个。
3. 带来源、采用/拒绝标注的 reference comparison board。
4. 基于参考图生成的自己的完整上下文 UI 图片。
5. 覆盖关键操作步骤的 state storyboard；每一步必须同时写明触发动作并展示动作完成后的 UI。

缺少任一项时，UI 设计不能标记为完成。Markdown design brief、表格、线框或交互说明只能补充图片，不能替代图片。

## Baseline-first 规则

- 当前 UI 是 redesign 的起点，不等于必须保留所有视觉细节。先说明保留、调整、替换和删除什么，再生成新状态。
- 设计单个组件时，截图和生成稿必须包含它所在的真实页面、面板或 conversation 上下文；禁止只生成悬空 card、button 或 modal。
- 设计组件的新状态时，保留周围布局和既有产品语言，仅改变该组件及其必要的相邻反馈。
- 做整体 App UI 重构时，先覆盖当前主要 surface 和工作流，再改变全局布局、导航、密度和视觉 token；不能把现有产品替换成无关的通用 dashboard。
- baseline 中若存在功能缺失或错误状态，设计稿可以修正表达，但不能用前端 mockup 伪造不存在的 runtime/backend 事实。
- 如果无法取得当前 UI，明确说明缺失的 baseline、使用的替代来源及不确定性；不要假装已参考当前界面。
- image_gen 无法直接接收截图时，必须先实际查看截图，并把观察到的结构、尺寸比例、状态和视觉规则写进 prompt；不得退化成脱离 baseline 的泛化设计。
- Computer Use 观察到的其他 App 只能提供任务流、层级、状态反馈、密度和控件模式参考。不要复制品牌资产、专有文案或整套视觉；不要因竞品形态而改变当前产品的真实能力边界。

## 什么时候使用 image_gen

以下情况使用 `image_gen`：

- 新页面、主要面板、dashboard、inspector、timeline、graph、command center 或复杂工作流。
- 新组件会改变主要工作流，或引入新的视觉模式。
- 布局密度、信息层级、空态/加载/错误态、响应式行为还不明确。
- 如果直接实现，很容易产出泛化、粗糙或与现有产品不匹配的 UI。

以下情况跳过 `image_gen`：

- 组件很小，已有模式足够覆盖。
- 项目现有 UI 已经清楚定义了同类模式。
- 只是文案、间距 polish，或简单状态修复。

## 设计流程

### 1. 捕获并分析当前 UI baseline

优先级：

1. 对正在运行的 Morpheus/Root Worker 使用 `self-debug + frontend-debug + playwright-cli` 连接真实 Electron，定位目标 surface，截取 viewport 或目标区域，并检查 DOM 和状态。
2. 对普通 Web UI 使用 `frontend-debug + playwright-cli` 检查当前页面。
3. 用户已提供当前截图时，直接把它作为 baseline；必要时补充代码和运行态检查。
4. 无法运行时，使用仓库中最新截图、Storybook、测试 fixture 或已实现组件作为替代，并标注可信度。

baseline brief 至少记录：

- 当前 surface、viewport 和截图路径。
- 主要区域及比例、滚动边界、层级和组件关系。
- 当前任务涉及的 normal、active、loading、empty、error、disabled、stale/restored 状态。
- 应保留的产品结构和已建立模式。
- 当前 UI 的具体问题，而不是笼统写“需要更美观”。

### 2. 捕获参考 App 的真实 UI

每个非平凡 UI 任务都要选择有直接参考价值的 App，并在生成设计稿前做一次有目的的 comparative UI study。例如：

- IDE、代码 agent 或终端产品的 project/thread navigation、tool activity、diff、terminal 和 inspector。
- 浏览器、文件管理器或知识工具的多标签、搜索、历史、侧栏和详情面板。
- 任务、自动化或监控产品的 running、blocked、retry、approval 和 completion 状态。

执行规则：

1. 先完成 Morpheus 当前 UI baseline，再选择最多 1–3 个与当前功能直接相关的 App；不要无目标浏览。
2. 使用 Computer Use、浏览器/CDP 或参考 App 自带的运行环境查看真实窗口并截图；只做完成设计研究所需的最小交互。
3. 截图必须覆盖与本任务相同或相近的核心状态，不能只截首页、营销页或无关空态。
4. 记录每个参考 App 的具体功能、适用模式、不可迁移部分和原因。重点观察信息架构、交互序列、状态反馈、键盘/鼠标入口和错误恢复，不按“看起来漂亮”笼统评价。
5. 输出带真实截图的 reference board，并附简短 reference matrix：
   - `reference`
   - `screenshot / source`
   - `observed pattern`
   - `why it helps this task`
   - `adapt for Morpheus`
   - `reject / do not copy`
6. 将选中的模式翻译为 Morpheus 的产品语义和现有 design tokens；不得直接克隆其他 App。
7. 本机 App 不可访问时，改用用户提供、官方发布、仓库 fixture 或可验证网页截图，并明确来源与可信度。找不到可用参考截图时，先向用户说明缺口并请求参考；不得假装已完成参考研究。

### 3. 定义产品语义 contract

只记录实现真正需要的信息：

- 目标用户和要完成的任务。
- 核心工作流和成功标准。
- 需要展示的数据、支持的判断、主要操作。
- 必须覆盖的状态：空态、加载、active、选中、完成、失败、禁用；my-codex 场景还要考虑 stale/restored。
- 入口/触发方式：用户从哪里发起、是否需要确认、如何取消/接管。
- 运行中反馈：系统如何表达正在做什么、目标是谁、下一步是什么。
- 审计证据：哪些事实必须可见，哪些只能摘要展示，哪些不能长期保存。
- 错误与权限：权限不足、目标不匹配、风险动作、恢复/重试如何表达。
- 与现有 surface 的关系：conversation、RightPanel、Browser、Terminal、Live Commands、桌面 overlay 等各自承担什么，不承担什么。
- 禁止项：哪些 UI 形态或文案会误导用户，哪些实现路径会偷换产品语义。

这一节要先写成人能判断的 brief，再进入 image_gen。image_gen 的 prompt 应该是语义 contract 的压缩和视觉化，不应替代这个判断。

### 4. 选择输出尺度并生成上下文 UI 图片

先选择一种尺度：

- `component-state extension`：某个现有组件或局部工作流的新状态。必须把组件放回 baseline 的真实页面或面板上下文，周边 UI 保持可识别。
- `full-app redesign`：整体 App UI 重构。必须覆盖 baseline 中的主要导航、工作区、辅助 surface 和核心状态，形成完整窗口 composite mockup。

生成前必须已有 baseline brief、参考 App 截图和语义 contract。把 baseline 与参考截图作为 image input，prompt 必须明确引用要保留的结构、从每个参考中采用/拒绝的模式、允许改变的范围和目标新状态。

适合生成：

- 完整应用页面。
- 完整右侧面板。
- 带真实数据区域的 dashboard。
- timeline + inspector。
- 带实际控件的 settings / management surface。

避免生成：

- 脱离页面上下文的孤立 button、card、badge、modal。
- 分别生成 header / sidebar / card / modal。
- 给操作型工具生成装饰性 hero 图。

推荐 prompt：

```text
Create a contextual UI redesign for <component state / complete app>.
Baseline:
- Current surface and screenshot: <source>
- Preserve: <layout, workflow, component language>
- Change: <specific hierarchy, state, interaction, visual problems>
- Do not carry forward: <known baseline problems>
Comparative references:
- Adapt: <selected interaction/information pattern and source app>
- Reject: <brand-specific or semantically incompatible pattern>
Audience: <target user>.
Primary task: <task>.
Product semantics:
- <what the UI means and must not imply>
- <which real system/app the action affects>
- <what evidence/audit must be visible>
Workflow:
- Entry: <how user starts>
- Active state: <what feedback is shown>
- Control/override: <confirm/cancel/stop/takeover>
- Completion/error: <how result or failure is proven>
Show realistic data and these states: <states>.
Design constraints: operational product, high scanability, restrained visual style, compact but readable density, stable layout, no marketing hero, no decorative gradient/orb background.
Forbidden visuals or implications:
- <do not show misleading surface/relationship>
- <do not hide important state or safety evidence>
Output one cohesive design language for layout, spacing, typography, color, controls, status indicators, and interaction affordances.
```

### 5. 生成完整操作状态 storyboard

先把工作流写成 `动作 → 系统状态变化 → 用户下一步`，再用图片逐步表达。至少覆盖自然工作流中的关键节点：

- 入口 / 初始状态。
- 用户触发操作后的即时反馈。
- loading / running / streaming。
- 选中、展开、筛选或导航后的状态。
- confirmation / approval / permission。
- blocked / error / retry / takeover。
- completion 与结果证明。
- reload / restored / stale（如果产品支持持久化状态）。
- empty / disabled / narrow-width（如果它们会自然出现）。

每个步骤都必须包含：

- 操作名称与触发控件。
- 操作后的完整上下文 UI 图片。
- 相对上一步发生变化的组件。
- 下一步可执行操作。

优先用一张编号 storyboard 同时展示全部步骤，确保视觉语言和布局连续。状态较多或单张图不可读时，可生成多张，但后续图片必须明确继承第一张的布局、token、组件和数据，不能每一步重新设计。

### 6. 审图并提炼差异化 design brief

生成 mockup 后，不要直接照图写代码。先与 baseline 并排审图：确认它是否尊重语义 contract，是否保持应保留的工作流，是否误导用户，是否把某个 surface 的职责画错，是否过度装饰或过度庞大。只有通过审图的部分才能进入实现 brief；不符合语义的细节要明确剔除或改写。

必须包括：

- 产品气质和信息密度。
- 布局结构和滚动边界。
- 字体层级。
- 色彩 token 和语义状态色。
- 间距、圆角、边框、阴影规则。
- button、toolbar、tab、input、badge、table/list、card/panel 的样式规则。
- 交互状态和响应式行为。
- 明确禁止项。
- baseline 中保留的结构与模式。
- 相对 baseline 的新增、修改、删除清单。
- 从 comparative references 中采用和拒绝的模式及原因。
- 从 mockup 中保留的规则。
- 从 mockup 中拒绝的规则，以及拒绝原因。

这份 brief 才是实现依据。

### 7. 按 brief 实现

owner 实现时必须遵守 design brief 和项目现有模式。优先复用本地组件、CSS 习惯、图标体系和状态/数据流。

实现必须覆盖目标用户自然会遇到的状态，不能只做静态 mock。

### 8. 做视觉和行为验证

前端 UI 验证至少考虑：

- 相关 unit / component tests。
- 复杂 UI、响应式布局、canvas/视觉重组件要做截图或 Playwright 验证。
- 长文本、空态、加载、错误、窄屏。
- 如果 UI 依赖 persisted thread state，要检查 reload/restored path。
- 使用与 baseline 相同或可比较的 viewport 截取 after screenshot，并按 design brief 做 before/after 对照。
- 按设计 storyboard 重放完整操作序列，并为每个关键步骤截取实现后的 UI；逐图比较设计态与实现态，不能只验最终页面。

review 时先验设计，再看测试。测试通过不代表 UI 符合设计。

## 后续新增组件

不要为新增组件重新生成一套孤立风格。

先检查当前 UI baseline、design brief 或已有 pattern library 是否已经覆盖该组件：

- 已覆盖：直接按已有模式实现。
- 未覆盖：只允许用 `image_gen` 生成“当前 baseline 和同一设计系统下的扩展稿”。

扩展稿必须把新组件放在真实上下文中：右侧面板、timeline row、settings 页面、table、inspector 等。

扩展稿推荐 prompt：

```text
Extend this existing design system without changing its visual language.

Current UI baseline:
<screenshot and observed layout/state>

Existing design brief:
<brief>

New component:
<component and purpose>

Placement/context:
<where it appears in the existing UI>

Required data and states:
<states>

Keep the same color system, typography hierarchy, spacing density, border radius, controls, icon-button style, status badge treatment, and panel/list/table language.
Do not redesign the product. Produce a contextual extension mockup, not an isolated component.
```

生成扩展稿后，要把新增规则回写到 design brief 或 component pattern notes：

- 新增组件模式。
- 复用的 token 和控件规则。
- 新增语义状态样式。
- 只属于该组件的局部特例，不能误升级为全局规则。

## PM / Owner 交接

UI 任务的 PM brief 应包含：

- 项目级 `ui-preferences.md` 中与本任务相关的稳定偏好。
- 当前 UI baseline 的来源、截图和观察结论。
- 任务是 component-state extension 还是 full-app redesign。
- baseline 中必须保留、允许调整和明确删除的内容。
- 是否需要 Computer Use comparative study；需要时明确目标 App、待观察功能和研究边界。
- 参考 App 的真实截图来源，以及必须进入 reference board 的采用/拒绝模式。
- 要生成的 composite/extension UI 图片和完整 state storyboard。
- 操作步骤清单，以及每一步操作后必须展示的 UI 状态图。
- design brief，或要求 owner 在编码前先产出 design brief。
- 必须覆盖的状态和响应式检查。
- 需要遵循的现有项目 UI 文件。
- 禁止路径：孤立组件图、多次独立 image_gen、前端掩盖后端事实缺失、装饰性重设计、直接 code-first 实现。

owner 交付应包含：

- 使用的 baseline：当前 UI 截图、运行态和 viewport。
- 使用的 comparative references、reference matrix，以及采用/拒绝结论。
- reference board：必须包含参考 App 的真实截图。
- 使用的设计锚点：baseline、现有 design brief 和 `image_gen` mockup。
- 完整 state storyboard，逐步标注动作和操作后的 UI。
- 提炼或更新后的 design brief。
- 修改文件。
- 已做的视觉/状态验证。
- before/after 截图与差异说明。
- 为未来组件沉淀的新 pattern。

## Review 清单

接受 UI 工作前确认：

- 有可信的当前 UI baseline；新稿不是凭空生成。
- 若使用其他 App 作为参考，已说明采用/适配/拒绝，不存在直接克隆或语义偷换。
- reference board 实际包含参考 App 截图，而不是只有文字名称或描述。
- 组件稿位于真实上下文；整体重构覆盖现有核心工作流。
- 每个关键操作步骤都有操作后的 UI 图片；文字说明没有替代状态图。
- 实现遵守 design brief，而不是只满足文字需求。
- 新组件融入现有产品语言。
- 长内容和窄屏下布局稳定。
- 主操作、次操作、危险操作视觉层级清楚。
- 状态明确，不靠含糊文案糊过去。
- UI 没有掩盖后端/runtime 事实缺失。
- 没有夹带无关视觉重设计。
- 如果用了多次 `image_gen`，后续生成必须明确继承第一次的设计系统。
