# 代码清理首批交付

## 范围与验证

- 前端提交 `1e92ffe5a04bbf59ffad1254c864bfb89f356f98`：
  conversation.ts / conversationUserInput.ts 和对应两测试。
  按原 input index 只解析一次 Annotation，数组式 API 收窄为单项 parser；
  普通消息摘要只构造一次。保留宽输入校验、legacy identity、原始 Inspect
  对象、provenance、chronology/ids。固定 reviewer PASS；三文件 focused
  204/204、Vite build 和 diff check PASS。纯 TS，无 Cargo。
- 后端提交 `cb193f99105f07774e62821a5b6cd233eebffdbd`，
  merge `24552f33a39f5f023aa8880a45f25cea18d09d53`：
  仅 mcp_processor.rs。删除重复 loaded preflight 和宽 inspection 注入，
  唯一 availability 继续由 native MCP runtime 提供。执行期 lookup、
  UUID/权限/meta/OAuth/refresh 不变。固定 reviewer PASS；
  `--lib request_processors::mcp_processor::tests` 6/6，
  `--test all mcp_resource_read_returns_` 3/3，
  `--test all mcp_server_tool_call_returns_` 2/2，
  debug app-server build PASS。仅既有 linker/future-incompat 提醒。
  实际 resource/tool handler 回归验证前置通过后执行错误仍 targeted 路由：
  -32603、真实 ThreadNotFound 文案、data=None。gate 保持 -32600。
  fake 不证明真实竞态；internal/external-only 拒绝由未改 manager authority
  调用链审查证明，没有制造平行 loaded fixture。

## 安装态证据

canonical 完整 producer 成功，release
`sha256:f0064725d2e919ba059b470506f8ed73de4ab80c758ed5866ba9784ff10cf024`，
manifest source `24552f33a39f5f023aa8880a45f25cea18d09d53`。
候选及安装产物 deep/strict 签名校验 PASS。
control revision 548481，Launcher 22263，payload 51879，
app-server 51890 parent 51879；current/selected/directChild 一致，
lastDiagnostic=None（本次不同 release 切换，不宣称修复 same-release 诊断）。
app-server SHA256 与 manifest 一致：
`e8a0a0f5d4b8969d9d549d3284575a9425ceb11a8bec1a7babb2b28dcbe889fb`。

CDP9222 连接真实 f0064725 Electron renderer；普通恢复输入渲染正常，
renderer reload 后仍存在，Goal active 可见，console errors/warnings=0。
get_goal 确认原持续 objective 仍 active，本 /self 正常恢复继续。
未为 smoke 发送 Annotation 或调用有外部副作用的 MCP；Annotation/malformed
兼容由 focused tests 证明，MCP 操作由真实进程集成测试证明。

四个 Done 线程完整 durable status 及计数均不变：

| 线程 | task_started | user_message | turn_aborted |
| --- | ---: | ---: | ---: |
| /self/owner_dev | 6 | 1 | 0 |
| /self/owner_dev/reviewer | 5 | 1 | 0 |
| /self/owner_dev_3 | 9 | 3 | 0 |
| /self/owner_dev_3/reviewer | 10 | 1 | 0 |

原始现场：`/tmp/morpheus-code-health-capsule.json`、
`/tmp/morpheus-code-health-restart-before.json`、
`/tmp/morpheus-code-health-restart-after.json`。
无数据迁移，两个实现都可单 commit revert；用户设计资产全部保留。
