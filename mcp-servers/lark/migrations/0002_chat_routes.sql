-- Feishu chat -> Morpheus thread routing for inbound push.
--
-- lark-cli allows exactly one `event consume` subscriber per app, so a single
-- process-wide consumer must decide which MCP session (thread) each inbound
-- message belongs to. One Feishu chat is pinned to exactly one thread; the pin
-- is persisted so routing survives a restart and never depends on memory.
CREATE TABLE IF NOT EXISTS chat_routes (
    chat_id    TEXT PRIMARY KEY,
    thread_id  TEXT NOT NULL,
    app_id     TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS chat_routes_thread ON chat_routes (thread_id);
