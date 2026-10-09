CREATE TABLE agent_deletion_states (
    thread_id TEXT PRIMARY KEY NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('deleting', 'blocked', 'deleted')),
    updated_at_ms INTEGER NOT NULL
);

CREATE INDEX idx_agent_deletion_states_state
    ON agent_deletion_states(state);
