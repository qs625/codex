---
name: self-debug
description: "调试当前运行的 Morpheus/Root Worker 客户端、内置 Browser 网页及安装态问题。网页使用所属线程的 Browser MCP；客户端 UI 使用 Computer Use；运行版本、进程与日志使用只读本地检查。"
---

# Self Debug

## 选择入口

- 调试当前运行客户端，不默认另起 dev Electron 或外部浏览器。
- 内置网页使用 `morpheus_browser` MCP，先发现最新 schema。模型不传 thread 身份；Core 自动注入，工具只能操作所属线程创建的 tab。
- 客户端 UI 使用 Computer Use：inventory → start → 根据截图和 Accessibility 信息操作。没有可操作窗口时明确记录限制，不用网页 evaluate 操作 App。
- 安装版本、进程、端口、日志及 Capsule 完整性使用只读 shell 检查。先确认当前 selected release 与实际进程一致。
- 不依赖 `browser-use` 或强制加载 `playwright-cli`。仅在独立网页测试确实需要 Playwright 时使用该 skill。

## 内置网页

1. 先 `list`，只操作本次任务拥有的 tab；使用 `open` 打开允许的 HTTP(S) 页面。
2. 使用 `snapshot` 获取页面文本、snapshotId 与元素 ref。输出为 DOM-derived YAML，不是完整 ARIA 树或 Playwright auto-wait。
3. click/fill/press 使用当前 snapshotId 与 ref；导航、填入或 stale_reference 后重新 snapshot。fill 成功使旧 refs 失效，不自动读取新快照。
4. 特殊 DOM 读取或修改使用 `evaluate`，code 为函数表达式，支持 async。函数在该网页 isolated world 执行，不提供 Node、App preload 或 Playwright page。
5. 需要视觉证据时使用 screenshot；失败应保留 typed error。若 viewport 为 0×0、element_obscured 或 screenshot_unavailable，记录真实限制，不用 DOM 修改成功代替原生输入或截图通过。
6. 超时或取消可能已有副作用，不自动重试。execution_state_unknown 时按工具提示等确定恢复或关闭该 tab。
7. 关闭自己创建的测试 tab 与服务。关闭后旧 tabId 应返回 tab_not_found，不自动重开或改用其他 tab。

## 客户端 UI 与交付证据

- 操作前确认窗口与目标，遵循 Computer Use 最新截图及坐标规则；只关闭本次测试 tab。
- 用户 UI 关闭测试应覆盖：点击关闭 → 页面消失 → MCP 旧 ID 拒绝；内存监听器释放等内部事实由对应真实测试或日志证明，不从画面推断。
- 区分源码检查、fixture、隔离 dev 实例和安装态操作；共享关闭链 fixture 不等于实际点击安装客户端。
- 不开放 App 级 CDP，不通过 9222/9223、Playwright attach 或其他调试 target 操作客户端。内部由产品持有的 webContents.debugger 不等于公开 CDP。
- 不把 Vite 页面当完整客户端；Electron preload、IPC、app-server 与 Runtime Capsule 都可能影响结果。
- 汇报复现步骤、观察结果、错误、当前版本、证据与未验证项。保留失败记录，清理仅限本次创建的临时资源。
