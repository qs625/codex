-- Durable buffer for inbound messages that arrive while their thread is
-- offline (session unloaded, app-server restart, MCP idle release).
--
-- The consumer is a service-level channel for an app, independent of any MCP
-- session; it keeps running across session churn. When a routed thread has no
-- live peer, the message is stored here and delivered on the thread's next
-- registration, so nothing is lost during the gap.
CREATE TABLE IF NOT EXISTS pending_inputs (
    input_id     TEXT PRIMARY KEY,
    chat_id      TEXT NOT NULL,
    app_id       TEXT,
    payload      TEXT NOT NULL,   -- serialized InboundMessage
    created_at   TEXT NOT NULL,
    delivered_at TEXT
);

CREATE INDEX IF NOT EXISTS pending_inputs_chat ON pending_inputs (chat_id, created_at);
