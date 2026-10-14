ALTER TABLE threads ADD COLUMN title_initialized INTEGER NOT NULL DEFAULT 0
    CHECK (title_initialized IN (0, 1));

UPDATE threads
SET title_initialized = 1
WHERE TRIM(title) != ''
  AND (
    TRIM(first_user_message) = ''
    OR TRIM(title) != TRIM(first_user_message)
  );
