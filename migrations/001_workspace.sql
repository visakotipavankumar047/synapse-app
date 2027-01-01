BEGIN IMMEDIATE;

CREATE TABLE IF NOT EXISTS projects (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    updated_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS projects_recent ON projects (updated_at DESC, id DESC);

CREATE TABLE IF NOT EXISTS conversations (
    id INTEGER PRIMARY KEY,
    project_id INTEGER REFERENCES projects (id) ON DELETE SET NULL,
    title TEXT NOT NULL,
    provider TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    imported_at INTEGER,
    recorded_tokens INTEGER CHECK (recorded_tokens >= 0)
);

CREATE INDEX IF NOT EXISTS conversations_recent ON conversations (updated_at DESC, id DESC);

CREATE TABLE IF NOT EXISTS provider_connections (
    provider TEXT PRIMARY KEY,
    connected INTEGER NOT NULL CHECK (connected IN (0, 1))
);

PRAGMA user_version = 1;
COMMIT;
