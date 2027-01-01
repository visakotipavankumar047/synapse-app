use thiserror::Error;

pub type DbResult<T> = Result<T, DbError>;

#[derive(Debug, Error)]
pub enum DbError {
    #[error("application data directory could not be resolved on this platform")]
    DataDirUnavailable,

    #[error("database I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("JSON serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("migration v{version} ({name}) failed: {source}")]
    Migration {
        version: i64,
        name: &'static str,
        #[source]
        source: rusqlite::Error,
    },

    #[allow(dead_code)]
    #[error("validation error: {0}")]
    Validation(String),

    #[allow(dead_code)]
    #[error("{entity} '{id}' was not found")]
    NotFound { entity: &'static str, id: String },

    #[error("database worker channel is closed")]
    WorkerClosed,

    #[error("database worker failed: {0}")]
    TaskFailed(String),
}
