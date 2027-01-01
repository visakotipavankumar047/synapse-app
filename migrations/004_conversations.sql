BEGIN IMMEDIATE;

ALTER TABLE conversations ADD COLUMN bookmarked INTEGER NOT NULL DEFAULT 0 CHECK (bookmarked IN (0, 1));

CREATE INDEX IF NOT EXISTS conversations_bookmarked_idx
    ON conversations (bookmarked, updated_at DESC, id DESC);

INSERT OR IGNORE INTO schema_migrations (version, name, applied_at)
VALUES (4, '004_conversations', CAST(strftime('%s', 'now') AS INTEGER) * 1000);

PRAGMA user_version = 4;
COMMIT;
