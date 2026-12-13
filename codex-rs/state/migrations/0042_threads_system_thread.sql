ALTER TABLE threads ADD COLUMN system_thread TEXT
    CHECK (system_thread IN ('selfProject'));
