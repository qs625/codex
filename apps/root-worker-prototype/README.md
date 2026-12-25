# Root Worker Prototype

Electron product shell for a root-agent plus worker-agent workspace.

## Run

```bash
pnpm install
pnpm --filter @my-codex/root-worker-prototype dev
```

This starts:

- Vite on `http://localhost:5173` for the Electron renderer
- Electron, which starts a bundled `app-server` when running from a packaged app; source-tree runs fall back to `../../codex-rs/target/debug/app-server`, `../../codex-rs/target/release/app-server`, then `app-server` from `PATH`
- the prototype defaults `MORPHEUS_HOME` to `~/.morpheus`

Use this only when you specifically want the Vite dev server flow.

You can override the app-server command, Morpheus home, or workspace with:

```bash
MORPHEUS_HOME=/tmp/my-codex-root-worker-ui-env/morpheus-home \
ROOT_WORKER_WORKSPACE=/tmp/my-codex-root-worker-ui-env/workspace \
APP_SERVER_CMD="app-server --listen stdio://" \
pnpm --filter @my-codex/root-worker-prototype dev
```

## Build

```bash
pnpm --filter @my-codex/root-worker-prototype build
```

## Web build (`dist-web/`)

The same React renderer also builds as a browser client for the hosted
Morpheus web console:

```bash
pnpm --filter @my-codex/root-worker-prototype build:web
```

This runs `vite build --mode web`, which:

- defines `__MORPHEUS_WEB__ = true` (so `isWebRuntime()` in
  `src/lib/runtimeMode.ts` switches the shell to cloud-only: no local tabs and
  no local tree; the right panel is rendered, but its rail only offers the
  cloud-backed Thread analysis and Init Context views — file preview, git,
  browser and terminal need the Electron bridge; the config workspace is
  backed by the selected cloud thread's sandbox app-server over its WebSocket,
  with local-only settings (open source file, OpenAI account sign-in, Android
  companion) hidden);
- swaps the `index.html` entry from `src/main.tsx` to `src/web-main.tsx`, which
  installs the browser `window.codexDesktop` bridge (`src/lib/webBridge.ts`)
  before rendering the same `App`;
- emits relative asset URLs (`base: "./"`) into `dist-web/`.

`dist-web/` contains `index.html` plus hashed `assets/*.js` and `assets/*.css`
(no inline script, no `eval`, so it works under the console's strict CSP:
`script-src 'self'; connect-src 'self'; style-src 'self' 'unsafe-inline';
img-src 'self' data: blob:`).

The web client has no local app-server and no local workspace state. It talks
to the control plane (`morpheus-control`) over same-origin HTTP with the
console session cookie:

- `GET {base}/api/me` — who is signed in;
- `GET/POST {base}/api/instances` — list / spawn cloud agents;
- `GET {base}/api/instances/{id}`, `POST .../resume`, `DELETE .../{id}` —
  poll / rebuild / delete one cloud instance;
- `POST {base}/api/bots/new`, `GET {base}/api/bots/new/{setupId}` — bot setup;
- `GET {base}/api/model-proxy/v1/models` — built-in model catalog for the
  cloud create wizard;
- `POST {base}/api/auth/logout` — sign out;
- `{base}/login` — sign-in redirect (the browser leaves the app for SSO and
  returns to the console home).

Per-thread app-server traffic (JSON-RPC: `initialize`, `thread/read`,
`thread/input`, `model/list`, `thread/runConfig/set`, `turn/interrupt`,
approvals, …) goes over one same-origin WebSocket per cloud thread:

```text
{base}/api/instances/{thread_id}/ws
```

That route is a control-plane proxy: the console authenticates the session
cookie and owns the upstream sandbox connect ticket, because the browser
cannot send the app-server's `Authorization: Bearer` header or omit `Origin`.
Proxy failure shapes the client must handle: `401` (session expired → the
bridge re-reads `/api/me` and the UI shows the sign-in prompt), `404` (not the
owner), `409 instance_not_running` (stopped instance → read-only history with
an explicit Rebuild action), `502 ws_proxy_unavailable` (upstream sandbox
unreachable).

### Hosting contract

The control plane serves the built bundle from TOS:

- `GET {base}/app` → `302 {base}/app/`;
- `GET {base}/app/` → `index.html` (no `<base>` tag; relative `./assets/...`
  resolve under `/app/`);
- `GET {base}/app/{*path}` → known files by content type (`assets/` with a
  content hash are cached immutably; a missing asset is a real 404); unknown
  non-asset paths fall back to `index.html` with
  `<base href="{base}/app/">` injected so deep links keep resolving assets;
- an unauthenticated request to `/app` redirects to `{base}/login`;
- publishing a new bundle is a TOS upload: `scripts/mirror_web_client_to_tos.py`
  in `morpheus-control` packs `dist-web/` into `web-client/<commit>/...` and
  points `web-client/latest.json` at that commit.

Post-login return path: the control plane's `/login` accepts
`?next=<same-origin path>` (under `{base}`, visible ASCII, no `//`, no `..`,
no encoded slashes/dots) and redirects there after SSO; an unauthenticated hit
on `{base}/app/` already 302s to `{base}/login?next={base}/app/`. The web
bridge builds its sign-in URL from `window.location.pathname + search`
(`loginUrlFromLocation` in `src/lib/runtimeMode.ts`), so clicking "Sign in"
from inside the web client returns to the current `/app/` deep link instead
of the console home. Unsafe locations fall back to a bare `{base}/login`.

## Package macOS

```bash
pnpm --filter @my-codex/root-worker-prototype package:mac
```

Windows and Linux package scripts run on their native CI runners:

```bash
pnpm --filter @my-codex/root-worker-prototype package:win
pnpm --filter @my-codex/root-worker-prototype package:linux
```

Those two scripts shell out through the internal `rtk` wrapper (`rtk pnpm ...`)
to run the renderer build and `@electron/packager`, so `rtk` must be on `PATH`
in addition to `pnpm` and Cargo.

The macOS package is a stable, read-only outer app whose entrypoint is
`Contents/MacOS/MorpheusLauncher`. The outer app also contains a complete,
signed Seed Runtime Capsule under `Contents/Resources/seed-capsule`; that
Capsule carries the full `Root Worker Runtime.app`, including Electron
main/preload/renderer, `app-server`, and default config. Packaging does not
bundle a repository source snapshot into the `.app` or `.dmg`.
When launched from Finder or Dock, the app prepares `MORPHEUS_HOME`, passes a
bounded desktop environment allowlist with `PATH`, and creates
`~/.morpheus/compact/COMPACT.md` only if that file is missing.
Model-visible instructions also include ordinary, non-hidden files directly
under `MORPHEUS_HOME/instructions/`, loaded in stable filename order and subject
to the normal instruction byte budget.
The optional source workspace is `~/.morpheus/source_workspace` unless
`ROOT_WORKER_WORKSPACE` is set. Packaged startup never clones, pulls, resets, or
otherwise creates source code automatically. Without a valid source workspace,
the Seed or current external Capsule still runs, while producing a new
candidate is reported as unsupported.
When a valid source workspace exists, the packaged app maintains
`~/.morpheus/instructions/morpheus-source-workspace.md` with its path and a
reminder to run relevant tests before calling `request_runtime_restart`.
Runtime Capsule 更新模型（中文说明）：

- Electron 完整产出候选 Capsule 后，只调用一次 Launcher
  `select-candidate`。Launcher 在 state lock 内导入、验证并原子更新
  `external_previous <- external_current` 与
  `external_current/selected <- candidate`。
- 选择成功后旧 Runtime 以显式重启退出码 `1` 退出；不再存在 ready marker、
  token、ack、payload self-registration、prepare/cancel/rollback 等多阶段
  握手。Launcher 直接监督 payload child，完成子进程组清理后，退出码
  `0` 表示正常退出并停止 Launcher；非零或信号退出按恢复策略及最新
  `selected` 重新启动。显式 relaunch 同样使用退出码 `1`。
- 已选择的 external Capsule 无法加载或 spawn 时，Launcher 在本地回退到
  `external_previous`；没有 previous 时回退只读 Seed，并持久化 failure
  evidence。Capsule schema v2 是唯一支持的 Capsule 格式，旧 v1
  Capsule 不再兼容。
- Runtime Capsule 是 cooperative best-effort contract，不是 hostile
  same-UID sandbox：manifest 禁止 daemonize、double-fork、`setsid` 和
  process-group escape，但 Launcher 不宣称 kernel-contained proof。若
  Launcher 异常退出，下一次启动会只在 PID、start identity 与 process
  group 都可精确归属时清理残留；身份不符、未跟踪 group member 或其他
  归属歧义绝不发信号，只记录诊断并释放旧记录，必要时由用户手工关闭残留。
  `spawn()` 成功但 identity 尚未来得及持久化时仍有一个有界的 best-effort
  残留窗口；不会用 sidecar、parent-death helper 或隐藏监控器扩大协议。
  That generated instruction file is updated only while it still carries the
  Morpheus managed marker; user-managed replacement content is left intact.
  It also maintains `~/.morpheus/self-project.json` as a system `/self` project
  record whose workspace is the same Morpheus source workspace. The Electron IPC
  contract exposes `getSelfProject` and `startSelfCommand` for a dedicated self
  command surface. Press Cmd+P in the desktop app to open that `/self` input;
  submitting it sends the provided task text to a `/self` project thread in the
  source workspace. App startup and thread-list refresh ensure a real `/self` root
  exists, and that root is shown in the ordinary project tree so it can be
  selected from the normal sidebar.

The packaged app uses the stable bundle id
`com.openai.root-worker-prototype.dev` for macOS privacy prompts. `Info.plist`
declares microphone, screen capture, and app automation usage descriptions.
Screen Recording and Accessibility approval are still granted by macOS to the
installed, signed app identity in System Settings; they are not replaced by
external computer-use permissions or by the cloned source workspace.

The desktop Computer Use entrypoint is the Swift-native authenticated HTTP MCP
server in `Root Worker Computer Use.app`. The helper app is the macOS
permission subject and owns the session map, policy/audit projection, and native
observe/action backend. The desktop requires an available stable helper app or
release-local helper resource; it starts the helper in `http-server` mode and
passes its loopback URL and bearer token privately to app-server. If no helper
is available, the desktop disables Computer Use.

The tracked `scripts/computer-use-helper.mjs build` command is a build-only gate.
On macOS it builds the raw helper executable when missing or older than its
Swift source or build script. The standard `dev`, `build`, and `start` package
commands run this gate up front; Windows and Linux skip it without invoking
Swift. Building the raw executable does not make it the desktop's selected
helper or start an MCP server. Neither the build script nor the Swift helper
provides an MCP stdio entrypoint.

The standard config loader ignores `mcp_servers` in repository project config,
including trusted projects. User, system, managed, and runtime configuration
remain separate supported MCP sources; treating this repository's `.morpheus`
directory as `MORPHEUS_HOME` makes it a user-config location instead, outside
that project-layer rule. This repository does not configure a standalone CLI
Computer Use server. These entrypoint descriptions do not imply that an
installed desktop currently has an available helper.

The MCP server exposes session, observation, text lookup, action, stop, and
permission-status tools backed by the Swift helper and native macOS backend.
Actions include `move`, `click`,
`doubleClick`, `rightClick`, `scroll`, `findText`, `clickText`, `pressText`,
`setText`, `key`, `hotkey`, `type`, `drag`, `wait`, and `stop`. `move` remains
agent-cursor evidence only and does not move the macOS system cursor. `wait`
records bounded timer evidence. `clickText` resolves a unique visible
pressable Accessibility control and performs `AXPress` directly on that
resolved target; ambiguous, missing, or non-pressable matches fail with
candidate evidence instead of guessing or falling back to coordinate input.

`pressText` is a semantic macOS Accessibility press: it performs `AXPress` on
one unique pressable AX element in the target app, including background targets
when real AX evidence is available, records target-bound proxy cursor/action
proof, and never sends background mouse events. `setText` is a semantic macOS
Accessibility write: it sets one unique writable AX value element in the target
app, including background targets when real AX evidence is available, records
target-bound proxy cursor/type proof, and never sends background keyboard
events. These semantic actions report `nativeExecution: "targetBoundAX"` in
`visualProof`; target visibility remains observation/audit evidence and is not
an execution mode.

Side effects require a matched target app, Accessibility permission must be
available, and native backend failures are reported as failed action results
rather than fake success. Background `observe` and `findText` may read real
target-window/AX evidence without activating the app. `pressText`, `clickText`,
`setText`, and controls that expose `AXConfirm` execute only through the
resolved Accessibility target and never activate the app. Fresh bound `click`,
`key`, `pressKey`, `hotkey`, `type`, and `typeText` actions may acquire a
temporary exact-window foreground lease. The helper revalidates the bound PID,
window id, geometry, recipient, and full visibility before dispatch, captures
post-target evidence, and restores the original exact window only while the
target still owns foreground. Unbound keyboard actions, `paste`, and
unsupported pointer actions (`doubleClick`, `rightClick`, `scroll`, `drag`)
fail closed with `dispatched: false`. Legacy
`executionMode` input is rejected instead of selecting a dispatch path.
Target observes include bounded perception facts when macOS exposes real
evidence: target window crop metadata/screenshot when available, and a limited
Accessibility element candidate list with screen-coordinate bounds/centers and
writable flags. The overlay bridge creates narrow target-bound agent cursor
feedback only while the exact target app is frontmost and its resolved window
is visible. The click-through, non-activating overlay is sized to that window
and ordered directly above its window id rather than globally always-on-top, so
other windows naturally occlude it and proxy pixels cannot leak into another
app or target window. Each visual proof host is destroyed after a bounded
900 ms lifetime. Later actions create a new host from newly observed target
geometry; ordinary observations can invalidate an existing proof but never
republish or extend it. Background/minimized/closed/invalid targets destroy the
overlay while the target-bound action still returns audit evidence; returning
frontmost does not replay a stale trail.

## Electron

```bash
pnpm --filter @my-codex/root-worker-prototype start
```

`start` now loads the built renderer from `dist/index.html` even when running from the source tree. If the build output is missing, Electron exits with an error telling you to run the build first.

For manual prototype iteration without Vite hot reload, use:

```bash
pnpm --filter @my-codex/root-worker-prototype build
pnpm --filter @my-codex/root-worker-prototype start
```
