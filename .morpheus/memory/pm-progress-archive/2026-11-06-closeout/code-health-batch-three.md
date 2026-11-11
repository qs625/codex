# 第三批：如实类型边界与最小缺陷修复

## 提交与边界

- `1e48b2497`：renderer Thread view provider 为现有 runtime overlay 如实声明
  string|null，App/controller 复用 selection 型。后端 wire/persisted string
  与 reject-null 不变，没有 runtime 表达式改动。review PASS，79 项
  focused/Electron turnStart 测试、Vite PASS；tsc 9→8，仅目标 TS2322 删除。
- `8101ba8bd`：system category 纳入 Entry，图标仍 CodeIcon；raw Inspect
  直接索引既有 userMessage.content 元素型，不把原对象伪装为 normalized DTO。
  `d39749e0f` 独立 bugfix：Related Thread 的 runtimeRestartInterrupted
  标签从遗漏返回 undefined 补为既有 Interrupted。整体 review PASS，
  206 测试/Vite PASS；tsc 8→5，仅目标三项删除，无新增。
- `e3e51dda6`：单次调用的 restart supervision 投影移回原 kind gate，
  删除丢失缩窄证明的 helper；旧 fixture 对齐既有 notification shape。
  review PASS，10/10，目标三项诊断删除。previous=null 精确 identity、
  missing/unobserved/sticky/legacy 等均有覆盖。没有改变 Launcher 或 producer；
  当前源码未找到该兼容 supervision 字段的生产赋值点，不冒称在线 shape 验证。
- `95c71c540` + `0cce790a0` 是必须整体交付的依赖提交：
  helper 如实接现代/DOMStringList/arraylike types，属性收窄替代 cast；
  read 保留 raw kind-only 形状和 JSON 具体/active 默认行为，返回型反映两者。
  App/RightPanel 派生 read 返回型。独立 bugfix：无具体 ID 返回只切换/
  展开面板，不按 undefined 关闭 workspace tab 或发无效 focus。
  真正 ID 仍关闭/返回同一对象。PM 删除了新增但冗余的 truthiness 检查，
  因上游 normalizer 已处理 JSON 空 ID，只需 in guard。
  review PASS，helper4/4、consumer4/4、Vite PASS，目标两诊断删除，无新增。
  首提交不能单独称为 typecheck 绿或独立安装。测试使用 TypeScript AST
  执行真实 handler，不把 mock 闭包称为完整 React/浏览器 E2E。
  一项过强 DOMStringList fixture 标注产生的新诊断已去除并复审/复测。

各 owner 检查用不同基线，不能将其剩余诊断计数相加；PM 在完整合并后的
canonical `02b58345aebcd440463eab58cb0c936f76af377a` 执行：

- `pnpm exec tsc --noEmit --pretty false`：exit0，零诊断。
  `/tmp/pm-type-boundaries-final-tsc.log` 为空。
- 相关 10 文件集成 `tsx --test`：396/396，无 skipped/cancelled。
  `/tmp/pm-type-boundaries-focused-tests.log`。
- 标准完整 Capsule producer（含 production frontend 与 release app-server）
  成功，候选及安装 deep/strict 签名 PASS。没有以关闭 strict/cast/新兜底取绿。

## 安装验收

release `sha256:34932d7e8b5f718c52dd7e7afed0022ee2feb65ce03e4d01b52d01f503ef4755`，
source `02b58345aebcd440463eab58cb0c936f76af377a`。control548487，
Launcher22263，payload61009，app-server61020 parent61009；实际路径、
current/selected/directChild 一致，lastDiagnostic=None。
app-server SHA256 与 manifest 一致：
`7bd400702a7cbe10b80d087138e93dba0d001f0c386ae4b1fa656a12aac54a9a`。

真实 Electron CDP9222 指向34932d7e。DOM dispatch 验收：

- raw browser 拖入 workspace 保留未绑定占位；实际 workspace 导航后，
  从真实 dragstart payload 观察到绑定 browser-tab-2。
- raw 返回保持 workspace tab；具体 payload 返回移除该 workspace tab，
  从右侧被选 tab 的真实 dragstart payload 确认仍是 browser-tab-2。
- 两个临时 Browser tab 最终归零，workspace 恢复只有 /self，
  原 Thread Analysis 面板恢复。临时 localhost HTTP 服务已 Ctrl-C 正常退出。
- 两次按预想页面标题等待的自动化超时不记 PASS；实际 tab 标题保持 Browser，
  最终以真实 tab ID 验证通过。没有证据支持把该标题假设失败归为产品故障。
- 这是当前 Electron 的合成 DOM 拖放事件，不宣称原生系统拖动手势。
  Terminal 同逻辑由真实 handler 测试覆盖，未操作用户已有 Terminal。
- Reload 前后实际只读 thread identity 均 openai / gpt-6.1-sol，
  Goal active 保持，console errors/warnings=0。未发送测试模型输入或 DeepSeek 请求。
  Related label/原始 Inspect/recovery row 的特殊输入由 focused 测试证明，
  未在安装态伪造 interruption、annotation 或 provider 断链。

六个 Done 线程完整状态和计数保持不变：

| 线程 | task_started | user_message | turn_aborted |
| --- | ---: | ---: | ---: |
| owner_dev | 12 | 1 | 0 |
| owner_dev/reviewer | 7 | 1 | 0 |
| owner_dev_2 | 4 | 0 | 0 |
| owner_dev_2/reviewer | 20 | 1 | 0 |
| owner_dev_3 | 14 | 3 | 0 |
| owner_dev_3/reviewer | 13 | 1 | 0 |

现场 `/tmp/morpheus-code-health-batch-three-{capsule,before,after}.json`。
原持续 goal 保持 active，未改 objective 或称全项目清理完成。
