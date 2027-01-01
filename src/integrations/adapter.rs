use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::canonical::CanonicalConversation;

pub type AdapterResult<T> = Result<T, AdapterError>;

#[derive(Debug, Error)]
pub enum AdapterError {
    #[error("unauthorized source access: {0}")]
    Unauthorized(String),

    #[error("source not found: {0}")]
    SourceNotFound(PathBuf),

    #[error("unsupported source format: {0}")]
    UnsupportedFormat(String),

    #[error("failed to parse source '{origin}': {message}")]
    Parse { origin: String, message: String },

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("persistence error: {0}")]
    Persistence(String),

    #[error("provider '{0}' was not found in the registry")]
    ProviderNotFound(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderCapabilities {
    pub local_discovery: bool,
    pub file_import: bool,
    pub incremental_sync: bool,
    pub tool_calls: bool,
    pub attachments: bool,
    pub token_usage: bool,
    pub working_directory_metadata: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntegrationStatus {
    NotConfigured,
    Available { source_count: usize },
    Connected,
    Unavailable { reason: String },
    Error { message: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredSource {
    pub source_id: String,
    pub label: String,
    pub path: PathBuf,
    pub byte_size: u64,
    pub modified_at: Option<DateTime<Utc>>,
    pub authorized: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncCursor {
    pub cursor: Option<String>,
    pub last_synced_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug)]
pub struct ImportRequest {
    pub source: DiscoveredSource,
    pub authorized_root: Option<PathBuf>,
    pub cursor: Option<SyncCursor>,
    pub imported_by: String,
}

/// Extensible contract for local-first AI provider adapters.
///
/// Adapters must only access user-authorized files, documented APIs, or supported exports.
/// They must never read browser cookies or bypass platform access controls.
pub trait ProviderAdapter: Send + Sync {
    fn id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn capabilities(&self) -> ProviderCapabilities;

    fn status(&self, authorized_roots: &[PathBuf]) -> IntegrationStatus {
        if authorized_roots.is_empty() {
            return IntegrationStatus::NotConfigured;
        }
        match self.discover(authorized_roots) {
            Ok(sources) if sources.is_empty() => IntegrationStatus::NotConfigured,
            Ok(sources) => IntegrationStatus::Available {
                source_count: sources.len(),
            },
            Err(err) => IntegrationStatus::Error {
                message: err.to_string(),
            },
        }
    }

    /// Discovers supported export files strictly inside caller-provided user-authorized roots.
    fn discover(&self, authorized_roots: &[PathBuf]) -> AdapterResult<Vec<DiscoveredSource>>;

    /// Parses a single user-authorized source into canonical conversations.
    fn parse_source(&self, request: &ImportRequest) -> AdapterResult<Vec<CanonicalConversation>>;

    /// Extracts verified working-directory metadata for project association (never merges by name).
    fn project_hint(&self, conversation: &CanonicalConversation) -> Option<String> {
        conversation.working_directory.clone()
    }
}
