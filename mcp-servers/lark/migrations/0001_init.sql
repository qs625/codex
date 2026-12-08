-- Per-thread Feishu/Lark bot binding, owned entirely by the MCP server.
CREATE TABLE IF NOT EXISTS thread_bindings (
    thread_id   TEXT PRIMARY KEY,
    app_id      TEXT NOT NULL,
    bot_open_id TEXT,
    bound_at    TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

-- In-flight device-flow authorization, keyed by thread. Persisted (not just
-- in-memory) so a service restart keeps the 10-minute window alive.
CREATE TABLE IF NOT EXISTS pending_auth (
    thread_id        TEXT PRIMARY KEY,
    app_id           TEXT NOT NULL,
    device_code      TEXT NOT NULL,
    verification_url TEXT NOT NULL,
    expires_at       INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS pending_auth_expires_at ON pending_auth (expires_at);
