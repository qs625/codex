---
name: self-debug
description: "调试当前运行的 Morpheus/Root Worker 客户端、内置 Browser 网页及安装态问题。网页与客户端 UI 都使用所属线程的 Browser MCP（app-ui tab）；Computer Use 仅在 browser 无法表达的原生交互时使用；运行版本、进程与日志使用只读本地检查。"
---

# Self Debug

## 选择入口

- 调试当前运行客户端，不默认另起 dev Electron 或外部浏览器。
- 内置网页使用 `morpheus_browser` MCP，先发现最新 schema。模型不传 thread 身份；Core 自动注入，工具只能操作所属线程创建的 tab。
- **客户端 UI 也优先用 `morpheus_browser` 的 `app-ui` tab**：`evaluate` 读 DOM / 计算样式 / 几何，`screenshot` 截图。`app-ui` 就是真实 renderer，多个 agent 可同时使用，不占全局资源。
- **Computer Use 是最后手段**：它是全局单例 scope，多 agent 并发会互相阻塞，泄漏后 `stop` 需要 256-bit capability 而无法自行释放。只在 browser 无法表达的原生交互（真实鼠标/键盘事件、系统权限弹窗、窗口层级）时使用；用前确认无人占用，用完立刻 `stop`。
  - **scope 泄漏的恢复办法**：scope 由 `Root Worker Computer Use http-server` helper 进程持有（`pgrep -f 'Root Worker Computer Use http-server'`）。`kill` 该 pid 后主进程会自动重新拉起一个新 helper，scope 随之清空。这是唯一可靠的释放方式——不要反复试 `computer_stop`。
  - 已知缺陷：当前版本的 `computer_start` / `computer_observe` 响应可能不返回 `scopeRef`，此时 `computer_act` 与 `computer_stop` 都不可用（只能观察）。遇到这种情况直接用 `app-ui` 的 `evaluate` 做 DOM 操作，不要卡在 Computer Use 上。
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

- 操作前确认窗口与目标。用 `app-ui` 时通过 `evaluate` 读取 DOM 与几何、`screenshot` 取视觉证据；`app-ui` 只反映 renderer，preload/IPC 行为仍需真实测试或日志证明。仅当需要真实鼠标/键盘事件或系统弹窗时才用 Computer Use，且遵循其最新截图及坐标规则。只关闭本次测试 tab。
- 用户 UI 关闭测试应覆盖：点击关闭 → 页面消失 → MCP 旧 ID 拒绝；内存监听器释放等内部事实由对应真实测试或日志证明，不从画面推断。
- 区分源码检查、fixture、隔离 dev 实例和安装态操作；共享关闭链 fixture 不等于实际点击安装客户端。
- 不开放 App 级 CDP，不通过 9222/9223、Playwright attach 或其他调试 target 操作客户端。内部由产品持有的 webContents.debugger 不等于公开 CDP。
- 不把 Vite 页面当完整客户端；Electron preload、IPC、app-server 与 Runtime Capsule 都可能影响结果。
- 汇报复现步骤、观察结果、错误、当前版本、证据与未验证项。保留失败记录，清理仅限本次创建的临时资源。
