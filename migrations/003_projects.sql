BEGIN IMMEDIATE;

ALTER TABLE projects ADD COLUMN root_path TEXT;
ALTER TABLE projects ADD COLUMN archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1));
ALTER TABLE projects ADD COLUMN created_at INTEGER;

UPDATE projects SET created_at = updated_at WHERE created_at IS NULL;

CREATE UNIQUE INDEX IF NOT EXISTS projects_root_path_unique
    ON projects (root_path)
    WHERE root_path IS NOT NULL;

CREATE INDEX IF NOT EXISTS projects_archived_updated_idx
    ON projects (archived, updated_at DESC, id DESC);

INSERT OR IGNORE INTO schema_migrations (version, name, applied_at)
VALUES (3, '003_projects', CAST(strftime('%s', 'now') AS INTEGER) * 1000);

PRAGMA user_version = 3;
COMMIT;
