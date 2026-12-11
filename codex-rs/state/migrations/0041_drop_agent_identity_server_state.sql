PRAGMA auto_vacuum = INCREMENTAL;

DROP TABLE IF EXISTS thread_spawn_edges;

ALTER TABLE threads DROP COLUMN agent_path;
