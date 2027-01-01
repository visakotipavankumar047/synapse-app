use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::models::{
    ImportedAttachment, ImportedConversation, ImportedMessage, ImportedTokenUsage,
    ImportedToolCall, MessageRole, ToolCallStatus,
};

use super::hash::sha256_hex;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonicalTokenUsage {
    pub model: Option<String>,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cached_tokens: i64,
    pub total_tokens: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonicalAttachment {
    pub kind: String,
    pub name: String,
    pub mime_type: Option<String>,
    pub byte_size: Option<i64>,
    pub storage_path: Option<String>,
    pub content_sha256: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CanonicalToolCall {
    pub call_id: Option<String>,
    pub tool_name: String,
    pub arguments: serde_json::Value,
    pub started_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CanonicalToolResult {
    pub call_id: Option<String>,
    pub output: serde_json::Value,
    pub status: ToolCallStatus,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CanonicalMessage {
    pub source_message_id: Option<String>,
    pub sequence_index: u32,
    pub role: MessageRole,
    pub content: String,
    pub created_at: DateTime<Utc>,
    pub model: Option<String>,
    pub token_usage: Option<CanonicalTokenUsage>,
    pub attachments: Vec<CanonicalAttachment>,
    pub tool_calls: Vec<CanonicalToolCall>,
    pub tool_results: Vec<CanonicalToolResult>,
    pub metadata: serde_json::Value,
}

impl CanonicalMessage {
    /// Deterministic SHA-256 fingerprint for deduplication across repeated imports.
    pub fn content_hash(&self, provider: &str, session_id: &str) -> String {
        let seed = format!(
            "{provider}|{session_id}|{}|{}|{}|{}",
            self.sequence_index,
            self.role.as_str(),
            self.created_at.timestamp_millis(),
            self.content
        );
        sha256_hex(seed.as_bytes())
    }
}

/// Canonical, provider-independent conversation IR used between adapters and persistence.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CanonicalConversation {
    pub provider: String,
    pub source_session_id: String,
    pub title: String,
    pub source_uri: Option<String>,
    pub source_provenance: String,
    pub working_directory: Option<String>,
    pub created_at: Option<DateTime<Utc>>,
    pub updated_at: DateTime<Utc>,
    pub model: Option<String>,
    pub token_usage: Option<CanonicalTokenUsage>,
    pub messages: Vec<CanonicalMessage>,
    pub metadata: serde_json::Value,
}

impl CanonicalConversation {
    pub fn content_hash(&self) -> String {
        let mut seed = format!(
            "{}|{}|{}|{}",
            self.provider,
            self.source_session_id,
            self.updated_at.timestamp_millis(),
            self.messages.len()
        );
        for msg in &self.messages {
            seed.push('|');
            seed.push_str(&msg.content_hash(&self.provider, &self.source_session_id));
        }
        sha256_hex(seed.as_bytes())
    }

    pub fn into_imported(
        self,
        project_id: Option<i64>,
        imported_by: &str,
        imported_at: DateTime<Utc>,
    ) -> ImportedConversation {
        let provider = self.provider.clone();
        let session_id = self.source_session_id.clone();
        let mut usage_records = Vec::new();
        let mut imported_messages = Vec::with_capacity(self.messages.len());

        for msg in self.messages {
            let source_msg_id = msg
                .source_message_id
                .clone()
                .or_else(|| Some(msg.content_hash(&provider, &session_id)));

            if let Some(usage) = msg.token_usage {
                usage_records.push(ImportedTokenUsage {
                    message_source_id: source_msg_id.clone(),
                    model: usage
                        .model
                        .or_else(|| msg.model.clone())
                        .or_else(|| self.model.clone()),
                    input_tokens: usage.input_tokens,
                    output_tokens: usage.output_tokens,
                    cached_tokens: usage.cached_tokens,
                    total_tokens: usage.total_tokens,
                    recorded_at: msg.created_at,
                });
            }

            let attachments = msg
                .attachments
                .into_iter()
                .map(|att| ImportedAttachment {
                    kind: att.kind,
                    name: att.name,
                    mime_type: att.mime_type,
                    byte_size: att.byte_size,
                    storage_path: att.storage_path,
                    content_sha256: att.content_sha256,
                    created_at: msg.created_at,
                })
                .collect();

            let mut tool_calls: Vec<ImportedToolCall> = msg
                .tool_calls
                .into_iter()
                .map(|call| {
                    let matching_result = call.call_id.as_ref().and_then(|cid| {
                        msg.tool_results
                            .iter()
                            .find(|res| res.call_id.as_ref() == Some(cid))
                    });
                    ImportedToolCall {
                        source_call_id: call.call_id,
                        tool_name: call.tool_name,
                        arguments: call.arguments,
                        result: matching_result.map(|r| r.output.clone()),
                        status: matching_result
                            .map(|r| r.status)
                            .unwrap_or(ToolCallStatus::Pending),
                        started_at: call.started_at,
                        finished_at: matching_result.and_then(|r| r.finished_at),
                    }
                })
                .collect();

            // Preserve standalone tool results that weren't paired to a call in the same message.
            for res in msg.tool_results {
                let already_paired = res.call_id.as_ref().is_some_and(|cid| {
                    tool_calls
                        .iter()
                        .any(|c| c.source_call_id.as_ref() == Some(cid))
                });
                if !already_paired {
                    tool_calls.push(ImportedToolCall {
                        source_call_id: res.call_id,
                        tool_name: "tool_result".to_owned(),
                        arguments: serde_json::json!({}),
                        result: Some(res.output),
                        status: res.status,
                        started_at: None,
                        finished_at: res.finished_at,
                    });
                }
            }

            let mut metadata = msg.metadata;
            if let Some(model) = msg.model {
                if let Some(obj) = metadata.as_object_mut() {
                    obj.entry("model".to_owned())
                        .or_insert_with(|| serde_json::Value::String(model));
                }
            }

            imported_messages.push(ImportedMessage {
                source_message_id: source_msg_id,
                sequence_index: msg.sequence_index,
                role: msg.role,
                content: msg.content,
                created_at: msg.created_at,
                metadata,
                attachments,
                tool_calls,
            });
        }

        if let Some(session_usage) = self.token_usage {
            usage_records.push(ImportedTokenUsage {
                message_source_id: None,
                model: session_usage.model.or_else(|| self.model.clone()),
                input_tokens: session_usage.input_tokens,
                output_tokens: session_usage.output_tokens,
                cached_tokens: session_usage.cached_tokens,
                total_tokens: session_usage.total_tokens,
                recorded_at: self.updated_at,
            });
        }

        let recorded_tokens =
            (!usage_records.is_empty()).then(|| usage_records.iter().map(|u| u.total_tokens).sum());

        ImportedConversation {
            project_id,
            provider: self.provider,
            source_session_id: self.source_session_id,
            title: self.title,
            source_uri: self.source_uri,
            source_provenance: self.source_provenance,
            imported_by: Some(imported_by.to_owned()),
            external_created_at: self.created_at,
            updated_at: self.updated_at,
            imported_at,
            recorded_tokens,
            metadata: self.metadata,
            messages: imported_messages,
            token_usage: usage_records,
        }
    }
}
