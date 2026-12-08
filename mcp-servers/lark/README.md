# morpheus-lark-mcp

Feishu/Lark IM tools backed by the locally installed `lark-cli`.

The server is a **standalone product**: its own workspace, its own state
directory, and its own process. It does **not** depend on Codex/Morpheus config
or state, and never writes under any host product's directories. The only thing
it shares is `lark-cli`'s own credential store (`~/.lark-cli`).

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
`127.0.0.1:8790`. Bind to loopback only; never `0.0.0.0`.

## State directory

The server owns `~/.lark-mcp/` (0700):

- `state.db` (0600) — SQLite: `thread_bindings` + `pending_auth`.
- `logs/lark-mcp.log` — durable log (also mirrored to stderr).

Resolution precedence: `LARK_MCP_HOME` → `XDG_STATE_HOME/lark-mcp` →
`~/.lark-mcp`. The directory and DB are created on first start with 0700/0600.

SQLite runs in WAL mode with a 5s busy timeout so concurrent sessions can read
and write safely. Deleting `state.db` returns every thread to `lark_not_bound`.

## Per-thread bot binding

Each MCP session is bound to a thread via `initialize`'s `meta.threadId`. The
server maps `thread → app_id` entirely on its own; the client never stores or
passes a bot/app identity.

- An IM tool on an **unbound** thread returns a typed `lark_not_bound` error
  (with the list of known `app_id`s), never a global default app.
- Two threads can bind different `app_id`s and never affect each other.

## Tools

IM tools (unchanged): `lark_send_message`, `lark_reply_message`,
`lark_list_messages`, `lark_search_messages`, `lark_get_chat`.

Auth tools (per thread):

- `lark_auth_status` — bound app + `lark-cli auth status` summary.
- `lark_auth_login({ app_id })` — starts device flow; returns
  `verification_url` + `device_code` + `expires_at` (10 min) and persists the
  pending authorization.
- `lark_auth_poll` — completes the pending device flow; on success writes the
  binding and clears the pending row atomically.

Typed error codes: `lark_not_bound`, `lark_auth_pending`, `lark_auth_failed`.

## Running under launchd (macOS)

`launchd/com.lark.mcp.plist` is a template. Replace `__LARK_MCP_BIN__` with the
installed binary path and `__LARK_MCP_HOME__` with `$HOME/.lark-mcp`, then:

```sh
cp launchd/com.lark.mcp.plist ~/Library/LaunchAgents/com.lark.mcp.plist
launchctl load -w ~/Library/LaunchAgents/com.lark.mcp.plist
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
