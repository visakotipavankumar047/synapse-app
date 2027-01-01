BEGIN IMMEDIATE;

CREATE TABLE IF NOT EXISTS schema_migrations (
    version INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    applied_at INTEGER NOT NULL
);

INSERT OR IGNORE INTO schema_migrations (version, name, applied_at)
VALUES (1, '001_workspace', CAST(strftime('%s', 'now') AS INTEGER) * 1000);

CREATE TABLE IF NOT EXISTS providers (
    id TEXT PRIMARY KEY,
    display_name TEXT NOT NULL,
    kind TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

ALTER TABLE conversations ADD COLUMN source_session_id TEXT;
ALTER TABLE conversations ADD COLUMN source_uri TEXT;
ALTER TABLE conversations ADD COLUMN source_provenance TEXT;
ALTER TABLE conversations ADD COLUMN external_created_at INTEGER;
ALTER TABLE conversations ADD COLUMN imported_by TEXT;
ALTER TABLE conversations ADD COLUMN metadata_json TEXT NOT NULL DEFAULT '{}';

CREATE UNIQUE INDEX IF NOT EXISTS conversations_provider_source_unique
    ON conversations (provider, source_session_id)
    WHERE source_session_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS conversations_project_idx
    ON conversations (project_id, updated_at DESC, id DESC);

CREATE TABLE IF NOT EXISTS messages (
    id TEXT PRIMARY KEY,
    conversation_id INTEGER NOT NULL REFERENCES conversations (id) ON DELETE CASCADE,
    source_message_id TEXT,
    sequence_index INTEGER NOT NULL CHECK (sequence_index >= 0),
    role TEXT NOT NULL,
    content TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    metadata_json TEXT NOT NULL DEFAULT '{}'
);

CREATE UNIQUE INDEX IF NOT EXISTS messages_conv_source_unique
    ON messages (conversation_id, source_message_id)
    WHERE source_message_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS messages_conv_seq_idx
    ON messages (conversation_id, sequence_index ASC);

CREATE TABLE IF NOT EXISTS attachments (
    id TEXT PRIMARY KEY,
    message_id TEXT NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    name TEXT NOT NULL,
    mime_type TEXT,
    byte_size INTEGER CHECK (byte_size IS NULL OR byte_size >= 0),
    storage_path TEXT,
    content_sha256 TEXT,
    created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS attachments_message_idx
    ON attachments (message_id);

CREATE TABLE IF NOT EXISTS tool_calls (
    id TEXT PRIMARY KEY,
    message_id TEXT NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
    source_call_id TEXT,
    tool_name TEXT NOT NULL,
    arguments_json TEXT NOT NULL DEFAULT '{}',
    result_json TEXT,
    status TEXT NOT NULL,
    started_at INTEGER,
    finished_at INTEGER
);

CREATE UNIQUE INDEX IF NOT EXISTS tool_calls_msg_source_unique
    ON tool_calls (message_id, source_call_id)
    WHERE source_call_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS tool_calls_message_idx
    ON tool_calls (message_id);

CREATE TABLE IF NOT EXISTS token_usage (
    id TEXT PRIMARY KEY,
    conversation_id INTEGER NOT NULL REFERENCES conversations (id) ON DELETE CASCADE,
    message_id TEXT REFERENCES messages (id) ON DELETE SET NULL,
    provider TEXT NOT NULL,
    model TEXT,
    input_tokens INTEGER NOT NULL DEFAULT 0 CHECK (input_tokens >= 0),
    output_tokens INTEGER NOT NULL DEFAULT 0 CHECK (output_tokens >= 0),
    cached_tokens INTEGER NOT NULL DEFAULT 0 CHECK (cached_tokens >= 0),
    total_tokens INTEGER NOT NULL CHECK (total_tokens >= 0),
    recorded_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS token_usage_conv_idx
    ON token_usage (conversation_id, recorded_at DESC);

CREATE INDEX IF NOT EXISTS token_usage_msg_idx
    ON token_usage (message_id);

CREATE TABLE IF NOT EXISTS memories (
    id TEXT PRIMARY KEY,
    project_id INTEGER REFERENCES projects (id) ON DELETE SET NULL,
    conversation_id INTEGER REFERENCES conversations (id) ON DELETE SET NULL,
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    content TEXT NOT NULL,
    tags_json TEXT NOT NULL DEFAULT '[]',
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS memories_project_idx
    ON memories (project_id, updated_at DESC);

CREATE INDEX IF NOT EXISTS memories_conv_idx
    ON memories (conversation_id);

CREATE TABLE IF NOT EXISTS sync_state (
    id TEXT PRIMARY KEY,
    provider TEXT NOT NULL,
    source_key TEXT NOT NULL,
    cursor TEXT,
    last_synced_at INTEGER,
    status TEXT NOT NULL,
    last_error TEXT,
    updated_at INTEGER NOT NULL,
    UNIQUE (provider, source_key)
);

CREATE INDEX IF NOT EXISTS sync_state_provider_idx
    ON sync_state (provider, updated_at DESC);

CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

INSERT OR IGNORE INTO schema_migrations (version, name, applied_at)
VALUES (2, '002_persistence', CAST(strftime('%s', 'now') AS INTEGER) * 1000);

PRAGMA user_version = 2;
COMMIT;
