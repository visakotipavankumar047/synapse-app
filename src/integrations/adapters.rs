use std::{
    fs,
    path::{Path, PathBuf},
};

use chrono::{DateTime, Utc};
use serde::Deserialize;

use crate::models::{MessageRole, ToolCallStatus};

use super::{
    adapter::{
        AdapterError, AdapterResult, DiscoveredSource, ImportRequest, ProviderAdapter,
        ProviderCapabilities,
    },
    canonical::{
        CanonicalAttachment, CanonicalConversation, CanonicalMessage, CanonicalTokenUsage,
        CanonicalToolCall, CanonicalToolResult,
    },
};

#[derive(Deserialize)]
struct ExportFile {
    conversations: Vec<RawExportConversation>,
}

#[derive(Deserialize)]
struct RawExportConversation {
    session_id: String,
    #[serde(default)]
    title: String,
    working_directory: Option<String>,
    created_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
    model: Option<String>,
    token_usage: Option<CanonicalTokenUsage>,
    #[serde(default)]
    messages: Vec<RawExportMessage>,
    #[serde(default = "empty_object")]
    metadata: serde_json::Value,
}

#[derive(Deserialize)]
struct RawExportMessage {
    id: Option<String>,
    role: String,
    #[serde(default)]
    content: String,
    created_at: Option<DateTime<Utc>>,
    model: Option<String>,
    token_usage: Option<CanonicalTokenUsage>,
    #[serde(default)]
    attachments: Vec<CanonicalAttachment>,
    #[serde(default)]
    tool_calls: Vec<CanonicalToolCall>,
    #[serde(default)]
    tool_results: Vec<CanonicalToolResult>,
    #[serde(default = "empty_object")]
    metadata: serde_json::Value,
}

fn empty_object() -> serde_json::Value {
    serde_json::json!({})
}

fn parse_role(raw: &str) -> MessageRole {
    match raw.trim().to_lowercase().as_str() {
        "system" => MessageRole::System,
        "user" | "human" => MessageRole::User,
        "assistant" | "model" | "ai" => MessageRole::Assistant,
        "tool" | "function" => MessageRole::Tool,
        _ => MessageRole::User,
    }
}

/// Validates that `candidate` stays strictly within `authorized_root` after canonicalization.
pub fn ensure_within_authorized_root(
    candidate: &Path,
    authorized_root: &Path,
) -> AdapterResult<PathBuf> {
    let canonical_root = fs::canonicalize(authorized_root).map_err(|_| {
        AdapterError::Unauthorized(format!(
            "authorized root '{}' is inaccessible",
            authorized_root.display()
        ))
    })?;
    let canonical_target = fs::canonicalize(candidate)
        .map_err(|_| AdapterError::SourceNotFound(candidate.to_path_buf()))?;
    if !canonical_target.starts_with(&canonical_root) {
        return Err(AdapterError::Unauthorized(format!(
            "path '{}' escapes authorized root '{}'",
            candidate.display(),
            authorized_root.display()
        )));
    }
    Ok(canonical_target)
}

/// Adapter for documented, user-authorized JSON / JSONL conversation exports.
pub struct SupportedExportAdapter {
    id: &'static str,
    display_name: &'static str,
    provenance: &'static str,
}

impl SupportedExportAdapter {
    pub const fn new(
        id: &'static str,
        display_name: &'static str,
        provenance: &'static str,
    ) -> Self {
        Self {
            id,
            display_name,
            provenance,
        }
    }

    fn normalize_conversation(
        &self,
        raw: RawExportConversation,
        source_path: &Path,
        fallback_time: DateTime<Utc>,
    ) -> AdapterResult<CanonicalConversation> {
        if raw.session_id.trim().is_empty() {
            return Err(AdapterError::Parse {
                origin: source_path.display().to_string(),
                message: "conversation is missing session_id".to_owned(),
            });
        }
        let updated_at = raw.updated_at.or(raw.created_at).unwrap_or(fallback_time);
        let title = if raw.title.trim().is_empty() {
            raw.messages
                .iter()
                .find(|m| !m.content.trim().is_empty())
                .map(|m| m.content.trim().chars().take(60).collect())
                .unwrap_or_else(|| raw.session_id.clone())
        } else {
            raw.title.trim().to_owned()
        };

        let messages = raw
            .messages
            .into_iter()
            .enumerate()
            .map(|(idx, m)| {
                let tool_results = m
                    .tool_results
                    .into_iter()
                    .map(|mut r| {
                        // Ensure status is preserved verbatim.
                        if matches!(r.status, ToolCallStatus::Pending) && !r.output.is_null() {
                            r.status = ToolCallStatus::Succeeded;
                        }
                        r
                    })
                    .collect();
                CanonicalMessage {
                    source_message_id: m.id,
                    sequence_index: idx as u32,
                    role: parse_role(&m.role),
                    content: m.content,
                    created_at: m.created_at.unwrap_or(updated_at),
                    model: m.model,
                    token_usage: m.token_usage,
                    attachments: m.attachments,
                    tool_calls: m.tool_calls,
                    tool_results,
                    metadata: m.metadata,
                }
            })
            .collect();

        Ok(CanonicalConversation {
            provider: self.id.to_owned(),
            source_session_id: raw.session_id.trim().to_owned(),
            title,
            source_uri: Some(format!("file://{}", source_path.display())),
            source_provenance: self.provenance.to_owned(),
            working_directory: raw.working_directory,
            created_at: raw.created_at,
            updated_at,
            model: raw.model,
            token_usage: raw.token_usage,
            messages,
            metadata: raw.metadata,
        })
    }
}

impl ProviderAdapter for SupportedExportAdapter {
    fn id(&self) -> &'static str {
        self.id
    }

    fn display_name(&self) -> &'static str {
        self.display_name
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            local_discovery: true,
            file_import: true,
            incremental_sync: true,
            tool_calls: true,
            attachments: true,
            token_usage: true,
            working_directory_metadata: true,
        }
    }

    fn discover(&self, authorized_roots: &[PathBuf]) -> AdapterResult<Vec<DiscoveredSource>> {
        const MAX_DEPTH: usize = 6;
        const MAX_FILES: usize = 500;

        let mut found = Vec::new();
        let mut stack: Vec<(PathBuf, usize)> = authorized_roots
            .iter()
            .filter(|root| root.is_dir())
            .map(|root| (root.clone(), 0))
            .collect();

        while let Some((dir, depth)) = stack.pop() {
            if found.len() >= MAX_FILES {
                break;
            }
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if meta.is_dir() {
                    if depth < MAX_DEPTH {
                        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                        if !matches!(name, ".git" | "node_modules" | "target") {
                            stack.push((path, depth + 1));
                        }
                    }
                    continue;
                }
                if !meta.is_file() {
                    continue;
                }
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase());
                if !matches!(ext.as_deref(), Some("json" | "jsonl")) {
                    continue;
                }
                let modified_at = meta.modified().ok().map(DateTime::<Utc>::from);
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                found.push(DiscoveredSource {
                    source_id: format!("{}:{name}", self.id),
                    label: name,
                    path,
                    byte_size: meta.len(),
                    modified_at,
                    authorized: true,
                });
                if found.len() >= MAX_FILES {
                    break;
                }
            }
        }
        found.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(found)
    }

    fn parse_source(&self, request: &ImportRequest) -> AdapterResult<Vec<CanonicalConversation>> {
        if !request.source.authorized {
            return Err(AdapterError::Unauthorized(format!(
                "source '{}' is not user-authorized",
                request.source.path.display()
            )));
        }
        let path = if let Some(ref root) = request.authorized_root {
            ensure_within_authorized_root(&request.source.path, root)?
        } else if request.source.path.exists() {
            request.source.path.clone()
        } else {
            return Err(AdapterError::SourceNotFound(request.source.path.clone()));
        };

        let fallback_time = request.source.modified_at.unwrap_or_else(Utc::now);
        if request.source.source_id.starts_with("native:") {
            return super::native::parse(self.id, &path, &request.source.source_id, fallback_time);
        }
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
        {
            return super::exports::archive(self.id, &path, fallback_time);
        }
        let raw_text = fs::read_to_string(&path)?;
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());

        match ext.as_deref() {
            Some("jsonl") => {
                let mut conversations = Vec::new();
                for (line_no, line) in raw_text.lines().enumerate() {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let parsed: RawExportConversation =
                        serde_json::from_str(trimmed).map_err(|err| AdapterError::Parse {
                            origin: format!("{}:{}", path.display(), line_no + 1),
                            message: err.to_string(),
                        })?;
                    conversations.push(self.normalize_conversation(
                        parsed,
                        &path,
                        fallback_time,
                    )?);
                }
                Ok(conversations)
            }
            Some("json") => {
                let value: serde_json::Value = serde_json::from_str(&raw_text)?;
                if let Some(conversations) =
                    super::exports::provider_json(self.id, &value, &path, fallback_time)?
                {
                    return Ok(conversations);
                }
                if let Ok(single) = serde_json::from_str::<RawExportConversation>(&raw_text) {
                    return Ok(vec![self.normalize_conversation(
                        single,
                        &path,
                        fallback_time,
                    )?]);
                }
                let batch: ExportFile =
                    serde_json::from_str(&raw_text).map_err(|err| AdapterError::Parse {
                        origin: path.display().to_string(),
                        message: err.to_string(),
                    })?;
                batch
                    .conversations
                    .into_iter()
                    .map(|c| self.normalize_conversation(c, &path, fallback_time))
                    .collect()
            }
            _ => Err(AdapterError::UnsupportedFormat(path.display().to_string())),
        }
    }
}
