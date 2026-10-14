ALTER TABLE threads ADD COLUMN root_thread_mode TEXT
    CHECK (root_thread_mode IN ('chat', 'project'));
