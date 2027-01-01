use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub updated_at: i64,
    pub root_path: Option<String>,
    pub archived: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProjectFilter {
    #[default]
    Active,
    Archived,
    All,
}

impl ProjectFilter {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Archived => "archived",
            Self::All => "all",
        }
    }
}

impl std::str::FromStr for ProjectFilter {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "active" => Ok(Self::Active),
            "archived" => Ok(Self::Archived),
            "all" => Ok(Self::All),
            _ => Err(()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProjectSort {
    #[default]
    Recent,
    Name,
    Conversations,
}

impl ProjectSort {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Recent => "recent",
            Self::Name => "name",
            Self::Conversations => "conversations",
        }
    }
}

impl std::str::FromStr for ProjectSort {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "recent" => Ok(Self::Recent),
            "name" => Ok(Self::Name),
            "conversations" => Ok(Self::Conversations),
            _ => Err(()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProjectViewMode {
    #[default]
    Grid,
    List,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectSummary {
    pub project: Project,
    pub conversation_count: i64,
    pub memory_count: i64,
    pub last_activity_at: i64,
    pub providers: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectDetailsData {
    pub summary: ProjectSummary,
    pub conversations: Vec<Conversation>,
    pub unassigned_conversations: Vec<Conversation>,
    pub memories: Vec<MemoryRecord>,
    pub connected_providers: Vec<String>,
}

#[cfg(test)]
impl Project {
    pub fn cursor(&self) -> (i64, i64) {
        (self.updated_at, self.id)
    }
}

#[cfg(test)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectPage {
    pub rows: Vec<Project>,
    pub next: Option<(i64, i64)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conversation {
    pub id: i64,
    pub title: String,
    pub provider: String,
    pub project: Option<String>,
    pub updated_at: i64,
    pub bookmarked: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConversationFilter {
    pub search: String,
    pub provider: Option<String>,
    pub bookmarked_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConversationListItem {
    pub conversation: Conversation,
    pub message_count: i64,
    pub recorded_tokens: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConversationDetailData {
    pub conversation: Conversation,
    pub project_id: Option<i64>,
    pub source_session_id: Option<String>,
    pub source_uri: Option<String>,
    pub source_provenance: Option<String>,
    pub imported_by: Option<String>,
    pub external_created_at: Option<i64>,
    pub imported_at: Option<i64>,
    pub recorded_tokens: Option<i64>,
    pub messages: Vec<MessageRecord>,
    pub total_messages: i64,
    pub attachments: Vec<AttachmentRecord>,
    pub tool_calls: Vec<ToolCallRecord>,
    pub token_usage: Vec<TokenUsageRecord>,
    pub models: Vec<String>,
    pub referenced_files: Vec<String>,
    pub available_projects: Vec<Project>,
}

impl Conversation {
    pub fn cursor(&self) -> (i64, i64) {
        (self.updated_at, self.id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConversationPage {
    pub rows: Vec<Conversation>,
    pub next: Option<(i64, i64)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverviewData {
    pub project_count: i64,
    pub conversation_count: i64,
    pub connected: Vec<String>,
    pub recorded_tokens: Option<i64>,
    pub conversations_with_tokens: i64,
    pub last_import: Option<i64>,
    pub projects: Vec<Project>,
    pub conversations: Vec<Conversation>,
    pub activity_days: Vec<(String, i64)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    ChatGpt,
    Codex,
    ClaudeCode,
    Claude,
    Gemini,
    Cursor,
}

impl Provider {
    pub const ALL: [Self; 6] = [
        Self::ChatGpt,
        Self::Codex,
        Self::ClaudeCode,
        Self::Claude,
        Self::Gemini,
        Self::Cursor,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::ChatGpt => "chatgpt",
            Self::Codex => "codex",
            Self::ClaudeCode => "claude-code",
            Self::Claude => "claude",
            Self::Gemini => "gemini",
            Self::Cursor => "cursor",
        }
    }

    pub fn display_name(id: &str) -> &str {
        match id.parse::<Self>() {
            Ok(provider) => provider.label(),
            Err(_) => id,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ChatGpt => "ChatGPT",
            Self::Codex => "Codex",
            Self::ClaudeCode => "Claude Code",
            Self::Claude => "Claude",
            Self::Gemini => "Gemini",
            Self::Cursor => "Cursor",
        }
    }
}

impl std::fmt::Display for Provider {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.id())
    }
}

impl std::str::FromStr for Provider {
    type Err = &'static str;

    fn from_str(id: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|provider| provider.id() == id)
            .ok_or("unknown provider")
    }
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderRecord {
    pub id: String,
    pub display_name: String,
    pub kind: String,
    pub enabled: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageRole {
    System,
    User,
    Assistant,
    Tool,
}

#[allow(dead_code)]
impl MessageRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::Tool => "tool",
        }
    }
}

impl std::str::FromStr for MessageRole {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "system" => Ok(Self::System),
            "user" => Ok(Self::User),
            "assistant" => Ok(Self::Assistant),
            "tool" => Ok(Self::Tool),
            _ => Err("unknown message role"),
        }
    }
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolCallStatus {
    Pending,
    Succeeded,
    Failed,
    Cancelled,
}

#[allow(dead_code)]
impl ToolCallStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

impl std::str::FromStr for ToolCallStatus {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "pending" => Ok(Self::Pending),
            "succeeded" => Ok(Self::Succeeded),
            "failed" => Ok(Self::Failed),
            "cancelled" => Ok(Self::Cancelled),
            _ => Err("unknown tool call status"),
        }
    }
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryKind {
    Fact,
    Decision,
    Note,
    Preference,
}

#[allow(dead_code)]
impl MemoryKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fact => "fact",
            Self::Decision => "decision",
            Self::Note => "note",
            Self::Preference => "preference",
        }
    }
}

impl std::str::FromStr for MemoryKind {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "fact" => Ok(Self::Fact),
            "decision" => Ok(Self::Decision),
            "note" => Ok(Self::Note),
            "preference" => Ok(Self::Preference),
            _ => Err("unknown memory kind"),
        }
    }
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncStatus {
    Idle,
    Running,
    Succeeded,
    Failed,
}

#[allow(dead_code)]
impl SyncStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
        }
    }
}

impl std::str::FromStr for SyncStatus {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "idle" => Ok(Self::Idle),
            "running" => Ok(Self::Running),
            "succeeded" => Ok(Self::Succeeded),
            "failed" => Ok(Self::Failed),
            _ => Err("unknown sync status"),
        }
    }
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MessageRecord {
    pub id: Uuid,
    pub conversation_id: i64,
    pub source_message_id: Option<String>,
    pub sequence_index: u32,
    pub role: MessageRole,
    pub content: String,
    pub created_at: DateTime<Utc>,
    pub metadata: serde_json::Value,
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentRecord {
    pub id: Uuid,
    pub message_id: Uuid,
    pub kind: String,
    pub name: String,
    pub mime_type: Option<String>,
    pub byte_size: Option<i64>,
    pub storage_path: Option<String>,
    pub content_sha256: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCallRecord {
    pub id: Uuid,
    pub message_id: Uuid,
    pub source_call_id: Option<String>,
    pub tool_name: String,
    pub arguments: serde_json::Value,
    pub result: Option<serde_json::Value>,
    pub status: ToolCallStatus,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenUsageRecord {
    pub id: Uuid,
    pub conversation_id: i64,
    pub message_id: Option<Uuid>,
    pub provider: String,
    pub model: Option<String>,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cached_tokens: i64,
    pub total_tokens: i64,
    pub recorded_at: DateTime<Utc>,
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryRecord {
    pub id: Uuid,
    pub project_id: Option<i64>,
    pub conversation_id: Option<i64>,
    pub kind: MemoryKind,
    pub title: String,
    pub content: String,
    pub tags: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncStateRecord {
    pub id: String,
    pub provider: String,
    pub source_key: String,
    pub cursor: Option<String>,
    pub last_synced_at: Option<DateTime<Utc>>,
    pub status: SyncStatus,
    pub last_error: Option<String>,
    pub updated_at: DateTime<Utc>,
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingRecord {
    pub key: String,
    pub value: serde_json::Value,
    pub updated_at: DateTime<Utc>,
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImportedAttachment {
    pub kind: String,
    pub name: String,
    pub mime_type: Option<String>,
    pub byte_size: Option<i64>,
    pub storage_path: Option<String>,
    pub content_sha256: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImportedToolCall {
    pub source_call_id: Option<String>,
    pub tool_name: String,
    pub arguments: serde_json::Value,
    pub result: Option<serde_json::Value>,
    pub status: ToolCallStatus,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImportedMessage {
    pub source_message_id: Option<String>,
    pub sequence_index: u32,
    pub role: MessageRole,
    pub content: String,
    pub created_at: DateTime<Utc>,
    pub metadata: serde_json::Value,
    pub attachments: Vec<ImportedAttachment>,
    pub tool_calls: Vec<ImportedToolCall>,
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImportedTokenUsage {
    pub message_source_id: Option<String>,
    pub model: Option<String>,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cached_tokens: i64,
    pub total_tokens: i64,
    pub recorded_at: DateTime<Utc>,
}

/// Preserves original provider identity, source session ID, timestamps, and provenance.
#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImportedConversation {
    pub project_id: Option<i64>,
    pub provider: String,
    pub source_session_id: String,
    pub title: String,
    pub source_uri: Option<String>,
    pub source_provenance: String,
    pub imported_by: Option<String>,
    pub external_created_at: Option<DateTime<Utc>>,
    pub updated_at: DateTime<Utc>,
    pub imported_at: DateTime<Utc>,
    pub recorded_tokens: Option<i64>,
    pub metadata: serde_json::Value,
    pub messages: Vec<ImportedMessage>,
    pub token_usage: Vec<ImportedTokenUsage>,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportReport {
    pub conversations_inserted: usize,
    pub conversations_skipped: usize,
    pub messages_inserted: usize,
    pub messages_skipped: usize,
    pub attachments_inserted: usize,
    pub tool_calls_inserted: usize,
    pub tool_calls_skipped: usize,
    pub token_usage_inserted: usize,
}
