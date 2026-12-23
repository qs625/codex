# morpheus-lark-mcp

Feishu/Lark IM tools backed by the locally installed `lark-cli`.

The server is a **standalone product**: its own workspace, its own state
directory, and its own process. It does **not** depend on Codex/Morpheus config
or state, and never writes under any host product's directories.

Apps that the MCP creates itself (`lark_auth_login` on an unbound thread) are
appended to the user's **real** `~/.lark-cli` config as a unique named profile
(`config init --new --name morpheus-bot-<unique>`), so many bots coexist without
colliding. Every later `lark-cli` call for that app targets it with
`--profile <name>`. Agent-context vars (`OPENCLAW_*`/`HERMES_*`) are stripped so
`config init` writes to the normal config (and, on macOS, the app secret goes to
the login Keychain — see the install-time note).

## Transports

- **HTTP (default)** — a single long-lived service that serves every thread:

  ```sh
  morpheus-lark-mcp --listen 127.0.0.1:8790
  ```

  It exposes the MCP endpoint at `http://127.0.0.1:8790/mcp` using the
  streamable-HTTP transport. One process serves all threads; the thread count
  never increases the number of lark processes.

- **stdio (legacy/tests)** — `morpheus-lark-mcp --stdio` (or `LARK_MCP_STDIO=1`).
  stdio sessions carry no thread identity, so every tool call (IM and auth)
  returns an `invalid_request` error; stdio is only useful for `tools/list` and
  transport-level tests.

### Listen address

Precedence: `--listen <addr>` / `--listen=<addr>` → `LARK_MCP_LISTEN` →
`127.0.0.1:8790`. The HTTP service has no authentication, so it refuses to
start on a non-loopback address (`0.0.0.0`, `::`, LAN IPs) and accepts only
loopback IPs or hostnames that resolve exclusively to loopback.

### Shutdown

`SIGTERM` / `SIGINT` (and Ctrl-C on non-Unix) cancel the HTTP server, close
active MCP sessions, and then run `AppCreator::shutdown()`, which kills any
in-flight `config init` process group before exiting.

## State directory

The server owns `~/.lark-mcp/` (0700):

- `state.db` (0600) — SQLite: `thread_bindings`, `pending_auth`, `chat_routes`,
  `pending_inputs`.
- `logs/lark-mcp.log` — durable log (also mirrored to stderr).
- `created-apps/config-init-*.log` — stdout/stderr of in-flight `config init`
  children (diagnostics only; safe to delete).

Resolution precedence: `LARK_MCP_HOME` → `XDG_STATE_HOME/lark-mcp` →
`~/.lark-mcp`. The directory and DB are created on first start with 0700/0600.

SQLite runs in WAL mode with a 5s busy timeout so concurrent sessions can read
and write safely. The DB file and its `-wal`/`-shm` sidecars are all tightened
to 0600. Deleting `state.db` returns every thread to `lark_not_bound`.

## Per-thread bot binding

Each MCP session is bound to a thread via `initialize`'s `meta.threadId`. The
server maps `thread → app_id` entirely on its own; the client never stores or
passes a bot/app identity.

- An IM tool on an **unbound** thread returns a typed `lark_not_bound` error
  telling the caller to run `lark_auth_login` (which creates a new bot), never a
  global default app.
- Two threads can bind different `app_id`s and never affect each other.

## Inbound consumer lifecycle

An inbound `event consume` consumer is a **service-level** channel for an app,
not a session-scoped resource: it is driven by the persisted `thread_bindings`
(the authoritative fact source), so it starts at server boot for every bound
app and keeps running while that thread's MCP session is offline (session
unload, app-server restart, MCP idle release). A session only decides the
current delivery target.

When a routed thread has no live peer, the message is buffered in
`pending_inputs` and delivered in order on the thread's next registration, so
session churn never loses inbound messages. Exactly one consumer per
`(app_id, profile_name)` is kept (lark-cli splits events across concurrent
consumers). Ordering is guaranteed within the buffered backlog; a live message
arriving during a flush may interleave with older buffered ones. Delivery is
at-least-once (a failed delivered-mark retries the row). Delivered rows and
undelivered rows older than 30 days are swept on startup, so archived/deleted
threads do not leave rows behind forever.

## Tools

IM tools: `lark_send_message`, `lark_reply_message`, `lark_add_reaction`,
`lark_list_messages`, `lark_search_messages`, `lark_get_messages`, `lark_get_chat`,
`lark_upload_file`.

`lark_search_messages` accepts `query` (may be empty when filters are given),
optional `chat_id`, `start`, and `end` (ISO 8601 with local timezone offset),
and `limit` (default 20, max 50). `lark_get_messages` fetches full messages by
id (`message_ids` array or `message_ids_csv`, up to 50 per call).

Inbound replies (messages carrying `reply_to`, or else `root_id`) are enriched
before delivery: the quoted parent is fetched with `lark-cli im +messages-mget`
(5s timeout, failures logged and ignored) and its compact facts are merged into
the structured `text` envelope under `quoted`.

`lark_add_reaction {message_id, emoji_type}` adds an emoji reaction to a
message — it is an acknowledgement, not a text reply. `emoji_type` is the
Feishu emoji enum name (`OnIt`, `OK`, `DONE`, `SMILE`, ...). Use
`lark_reply_message` when you need to send text.

`lark_send_message` / `lark_reply_message` accept exactly one content field:

- `text` — plain text.
- `markdown` — markdown, sent as a `post` message; may carry `attachments`.
- `post` — raw `post` content JSON (e.g. `{"zh_cn":{"title":"T","content":[...]}}`);
  may carry `attachments`.
- `interactive` — raw interactive-card JSON, sent with `--msg-type interactive`.
  The card JSON is passed through verbatim (no structured DSL).
- `image` / `file` / `video` / `audio` — an `img_...`/`file_...` key from
  `lark_upload_file`, or an http(s) URL. `video` also requires `video_cover`
  (an `img_...` key or http(s) URL). Local paths are rejected: upload first.

`attachments` (repeatable `file_...` keys) only applies to `markdown`/`post`.
`idempotency_key` (<= 50 chars) dedupes a send/reply within 1 hour.
`share_chat` / `share_user` message types are not exposed yet.

`lark_upload_file {path, kind, file_name?}` uploads a local file via the IM
endpoints and returns the key to pass to send/reply. `path` must be an existing
regular file under the current directory or the system temp dir:

- `kind: "image"` -> `img_...` (usable for `image` / `video_cover`).
- `kind: "file"` -> generic `file_...` attachment.
- `kind: "audio"` -> Opus voice `file_...`.
- `kind: "video"` -> MP4 `file_...`.

Argument validation failures for IM tools are returned as typed tool errors
(`lark_invalid_argument`, `lark_upload_invalid_path`) with a `message` that
explains the fix. (`lark_auth_login` rejects unknown arguments as a JSON-RPC
`invalid_params` error.)

Auth tools (per thread):

- `lark_auth_status` — bound app + `lark-cli auth status` summary. If the
  `lark-cli` call fails, `auth` is `null` and the payload carries an
  `auth_error` string instead of silently looking unauthorized.
- `lark_auth_login` — **takes no arguments**. The server checks the thread's
  binding: already bound → `status=already_bound` and creates nothing; unbound →
  creates a brand-new bot by running `lark-cli config init --new` against the real
  config with a unique profile name and returns `status=needs_setup` +
  `verification_url` + `expires_at`
  (10 min). The creation child is supervised (pid recorded; killed on timeout,
  shutdown, or a stale pending row reaped on startup) and creation is serialized
  (one child at a time). The returned `verification_url` carries an `addons`
  parameter (gzip + base64url JSON) requesting the bot's scopes and
  `im.message.receive_v1` event subscription at creation time.
- `lark_auth_poll` — completes the pending creation; success requires the child
  to exit 0 **and** `profile list` to show the new app, after which the binding
  is written, the profile name recorded, and inbound push re-targeted to the new
  app.

Typed error codes: `lark_not_bound`, `lark_auth_pending`, `lark_auth_failed`,
`lark_create_busy`.

`lark_not_bound` no longer returns `available_apps`; an unbound thread should
call `lark_auth_login` directly to create a bot.

## Install-time note: macOS Keychain

Because created apps live in the real `~/.lark-cli` config, on macOS the app
secret is stored in the login Keychain. If the MCP process runs in a context
where the login Keychain is not reachable, `config init` may prompt or fail.
The supported one-time fix (run once from an interactive Terminal) is
`lark-cli config keychain-downgrade`, which materializes the master key into
`~/Library/Application Support/lark-cli/master.key.file`. This is an install-time
operation, not something the MCP runs.

## Running under launchd (macOS)

`launchd/com.lark.mcp.plist` is a template. Replace `__LARK_MCP_BIN__` with the
installed binary path, `__LARK_MCP_HOME__` with `$HOME/.lark-mcp`, and
`__LARK_CLI_BIN_DIR__` with the directory holding `lark-cli` (for an fnm
install: `$HOME/.local/share/fnm/aliases/default/bin`; launchd's default PATH
does not include it), then:

```sh
cp launchd/com.lark.mcp.plist ~/Library/LaunchAgents/com.lark.mcp.plist
launchctl load -w ~/Library/LaunchAgents/com.lark.mcp.plist
```

`WorkingDirectory` is pinned to `$HOME/.lark-mcp/files`, which is the cwd
`lark_upload_file` accepts alongside the system temp dir. Create it before
loading the agent:

```sh
mkdir -p ~/.lark-mcp/files
```

`KeepAlive` restarts it on exit. To stop/restart:

```sh
launchctl unload ~/Library/LaunchAgents/com.lark.mcp.plist   # stop
launchctl load -w ~/Library/LaunchAgents/com.lark.mcp.plist  # start/restart
```

Logs: `~/.lark-mcp/logs/lark-mcp.log` (and launchd `.out/.err` logs).

## Client config

Point the client's `[mcp_servers.lark]` at the HTTP endpoint instead of a stdio
command:

```toml
[mcp_servers.lark]
url = "http://127.0.0.1:8790/mcp"
startup_timeout_sec = 30
tool_timeout_sec = 120
```

No client change is needed for thread identity: the client already sends
`meta.threadId` on `initialize`.
