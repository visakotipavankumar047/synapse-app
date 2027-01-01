use std::collections::HashMap;

use chrono::{DateTime, TimeZone, Utc};
use rusqlite::{params, Connection, OptionalExtension, Row, TransactionBehavior};
use uuid::Uuid;

use crate::{
    error::{DbError, DbResult},
    models::{
        AttachmentRecord, Conversation, ConversationDetailData, ConversationFilter,
        ConversationListItem, ImportReport, ImportedConversation, MemoryKind, MemoryRecord,
        MessageRecord, MessageRole, Project, ProjectDetailsData, ProjectFilter, ProjectSort,
        ProjectSummary, ProviderRecord, SettingRecord, SyncStateRecord, SyncStatus,
        TokenUsageRecord, ToolCallRecord, ToolCallStatus,
    },
};

use super::{PROJECT_DESCRIPTION_LIMIT, PROJECT_NAME_LIMIT};

fn ts_ms(dt: DateTime<Utc>) -> i64 {
    dt.timestamp_millis()
}

fn from_ms(ms: i64) -> DbResult<DateTime<Utc>> {
    Utc.timestamp_millis_opt(ms)
        .single()
        .ok_or_else(|| DbError::Validation(format!("invalid epoch millis timestamp: {ms}")))
}

fn from_ms_opt(ms: Option<i64>) -> DbResult<Option<DateTime<Utc>>> {
    ms.map(from_ms).transpose()
}

fn parse_uuid(value: String, field: &str) -> DbResult<Uuid> {
    Uuid::parse_str(&value)
        .map_err(|err| DbError::Validation(format!("invalid {field} UUID: {err}")))
}

fn parse_json(raw: String, field: &str) -> DbResult<serde_json::Value> {
    serde_json::from_str(&raw)
        .map_err(|err| DbError::Validation(format!("invalid JSON in {field}: {err}")))
}

fn validate_project_fields(name: &str, description: &str) -> DbResult<()> {
    let name = name.trim();
    let description = description.trim();
    if name.is_empty() || name.chars().count() > PROJECT_NAME_LIMIT {
        return Err(DbError::Validation(format!(
            "project name must be 1..={PROJECT_NAME_LIMIT} characters"
        )));
    }
    if description.chars().count() > PROJECT_DESCRIPTION_LIMIT {
        return Err(DbError::Validation(format!(
            "project description must be <= {PROJECT_DESCRIPTION_LIMIT} characters"
        )));
    }
    Ok(())
}

/// Normalizes a local directory path for safe duplicate checks and boundary-aware matching.
pub fn normalize_directory_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let normalized = std::fs::canonicalize(trimmed)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| trimmed.to_owned());
    let cleaned = if normalized.len() > 1 {
        normalized.trim_end_matches('/').to_owned()
    } else {
        normalized
    };
    (!cleaned.is_empty()).then_some(cleaned)
}

fn path_matches_project_root(root: &str, candidate: &str) -> bool {
    if candidate == root {
        return true;
    }
    let Some(rest) = candidate.strip_prefix(root) else {
        return false;
    };
    root == "/" || rest.starts_with('/')
}

pub struct ProjectRepo;

impl ProjectRepo {
    pub fn create(
        conn: &Connection,
        name: &str,
        description: &str,
        now: DateTime<Utc>,
    ) -> DbResult<Project> {
        Self::create_with_path(conn, name, description, None, now)
    }

    pub fn create_with_path(
        conn: &Connection,
        name: &str,
        description: &str,
        root_path: Option<&str>,
        now: DateTime<Utc>,
    ) -> DbResult<Project> {
        validate_project_fields(name, description)?;
        let name = name.trim();
        let description = description.trim();
        let root_path = root_path.and_then(normalize_directory_path);
        let updated_at = ts_ms(now);
        conn.execute(
            "INSERT INTO projects (name, description, updated_at, created_at, root_path, archived)
             VALUES (?1, ?2, ?3, ?3, ?4, 0)",
            params![name, description, updated_at, root_path],
        )?;
        Ok(Project {
            id: conn.last_insert_rowid(),
            name: name.to_owned(),
            description: description.to_owned(),
            updated_at,
            root_path,
            archived: false,
        })
    }

    pub fn get(conn: &Connection, id: i64) -> DbResult<Option<Project>> {
        Ok(conn
            .query_row(
                "SELECT id, name, description, updated_at, root_path, archived
                 FROM projects WHERE id = ?1",
                [id],
                |row| {
                    Ok(Project {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        description: row.get(2)?,
                        updated_at: row.get(3)?,
                        root_path: row.get(4)?,
                        archived: row.get::<_, i64>(5)? != 0,
                    })
                },
            )
            .optional()?)
    }

    pub fn update(
        conn: &Connection,
        id: i64,
        name: &str,
        description: &str,
        now: DateTime<Utc>,
    ) -> DbResult<Project> {
        let existing = Self::get(conn, id)?.ok_or_else(|| DbError::NotFound {
            entity: "project",
            id: id.to_string(),
        })?;
        validate_project_fields(name, description)?;
        let name = name.trim();
        let description = description.trim();
        let updated_at = ts_ms(now);
        conn.execute(
            "UPDATE projects SET name = ?1, description = ?2, updated_at = ?3 WHERE id = ?4",
            params![name, description, updated_at, id],
        )?;
        Ok(Project {
            id,
            name: name.to_owned(),
            description: description.to_owned(),
            updated_at,
            root_path: existing.root_path,
            archived: existing.archived,
        })
    }

    pub fn set_directory(
        conn: &Connection,
        id: i64,
        root_path: Option<&str>,
        now: DateTime<Utc>,
    ) -> DbResult<Project> {
        let existing = Self::get(conn, id)?.ok_or_else(|| DbError::NotFound {
            entity: "project",
            id: id.to_string(),
        })?;
        let root_path = root_path.and_then(normalize_directory_path);
        let updated_at = ts_ms(now);
        conn.execute(
            "UPDATE projects SET root_path = ?1, updated_at = ?2 WHERE id = ?3",
            params![root_path, updated_at, id],
        )?;
        Ok(Project {
            root_path,
            updated_at,
            ..existing
        })
    }

    pub fn set_archived(
        conn: &Connection,
        id: i64,
        archived: bool,
        now: DateTime<Utc>,
    ) -> DbResult<()> {
        let changed = conn.execute(
            "UPDATE projects SET archived = ?1, updated_at = ?2 WHERE id = ?3",
            params![i64::from(archived), ts_ms(now), id],
        )?;
        if changed == 0 {
            return Err(DbError::NotFound {
                entity: "project",
                id: id.to_string(),
            });
        }
        Ok(())
    }

    pub fn delete(conn: &Connection, id: i64) -> DbResult<bool> {
        Ok(conn.execute("DELETE FROM projects WHERE id = ?1", [id])? > 0)
    }

    pub fn list_summaries(
        conn: &Connection,
        search: &str,
        filter: ProjectFilter,
        sort: ProjectSort,
    ) -> DbResult<Vec<ProjectSummary>> {
        let term = search.trim().to_lowercase();
        let archived_clause = match filter {
            ProjectFilter::Active => "p.archived = 0",
            ProjectFilter::Archived => "p.archived = 1",
            ProjectFilter::All => "1 = 1",
        };
        let order_clause = match sort {
            ProjectSort::Recent => "last_activity_at DESC, p.id DESC",
            ProjectSort::Name => "lower(p.name) ASC, p.id DESC",
            ProjectSort::Conversations => {
                "conversation_count DESC, last_activity_at DESC, p.id DESC"
            }
        };
        let sql = format!(
            "SELECT
                p.id,
                p.name,
                p.description,
                p.updated_at,
                p.root_path,
                p.archived,
                (SELECT COUNT(*) FROM conversations c WHERE c.project_id = p.id) AS conversation_count,
                (SELECT COUNT(*) FROM memories m WHERE m.project_id = p.id) AS memory_count,
                COALESCE(
                    (SELECT MAX(c.updated_at) FROM conversations c WHERE c.project_id = p.id),
                    p.updated_at
                ) AS last_activity_at
             FROM projects p
             WHERE {archived_clause}
               AND (?1 = ''
                    OR instr(lower(p.name), ?1) > 0
                    OR instr(lower(p.description), ?1) > 0
                    OR instr(lower(COALESCE(p.root_path, '')), ?1) > 0)
             ORDER BY {order_clause}"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map(params![term], |row| {
                Ok((
                    Project {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        description: row.get(2)?,
                        updated_at: row.get(3)?,
                        root_path: row.get(4)?,
                        archived: row.get::<_, i64>(5)? != 0,
                    },
                    row.get::<_, i64>(6)?,
                    row.get::<_, i64>(7)?,
                    row.get::<_, i64>(8)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let mut prov_stmt = conn.prepare(
            "SELECT DISTINCT provider FROM conversations WHERE project_id = ?1 ORDER BY provider",
        )?;
        let mut summaries = Vec::with_capacity(rows.len());
        for (project, conversation_count, memory_count, last_activity_at) in rows {
            let providers = prov_stmt
                .query_map([project.id], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            summaries.push(ProjectSummary {
                project,
                conversation_count,
                memory_count,
                last_activity_at,
                providers,
            });
        }
        Ok(summaries)
    }

    pub fn details(conn: &Connection, id: i64) -> DbResult<Option<ProjectDetailsData>> {
        let Some(project) = Self::get(conn, id)? else {
            return Ok(None);
        };
        let mut conv_stmt = conn.prepare(
            "SELECT c.id, c.title, c.provider, p.name, c.updated_at, c.bookmarked
             FROM conversations c LEFT JOIN projects p ON p.id = c.project_id
             WHERE c.project_id = ?1
             ORDER BY c.updated_at DESC, c.id DESC",
        )?;
        let conversations = conv_stmt
            .query_map([id], |row| {
                Ok(Conversation {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    provider: row.get(2)?,
                    project: row.get(3)?,
                    updated_at: row.get(4)?,
                    bookmarked: row.get::<_, i64>(5)? != 0,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let mut unassigned_stmt = conn.prepare(
            "SELECT id, title, provider, NULL, updated_at, bookmarked
             FROM conversations WHERE project_id IS NULL
             ORDER BY updated_at DESC, id DESC LIMIT 30",
        )?;
        let unassigned_conversations = unassigned_stmt
            .query_map([], |row| {
                Ok(Conversation {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    provider: row.get(2)?,
                    project: row.get(3)?,
                    updated_at: row.get(4)?,
                    bookmarked: row.get::<_, i64>(5)? != 0,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let memories = MemoryRepo::list_by_project(conn, id)?;
        let connected_providers = super::connected_providers(conn).unwrap_or_default();

        let mut providers: Vec<String> = conversations.iter().map(|c| c.provider.clone()).collect();
        providers.sort();
        providers.dedup();
        let last_activity_at = conversations
            .first()
            .map(|c| c.updated_at)
            .unwrap_or(project.updated_at)
            .max(project.updated_at);
        let summary = ProjectSummary {
            conversation_count: conversations.len() as i64,
            memory_count: memories.len() as i64,
            last_activity_at,
            providers,
            project,
        };
        Ok(Some(ProjectDetailsData {
            summary,
            conversations,
            unassigned_conversations,
            memories,
            connected_providers,
        }))
    }

    /// Explicit user assignment or unassignment of a conversation to a project.
    pub fn assign_conversation(
        conn: &Connection,
        conversation_id: i64,
        project_id: Option<i64>,
    ) -> DbResult<()> {
        let changed = conn.execute(
            "UPDATE conversations SET project_id = ?1 WHERE id = ?2",
            params![project_id, conversation_id],
        )?;
        if changed == 0 {
            return Err(DbError::NotFound {
                entity: "conversation",
                id: conversation_id.to_string(),
            });
        }
        Ok(())
    }

    /// Associates a conversation strictly using verified working-directory metadata.
    /// Picks the longest matching project `root_path` on a path boundary; never merges by name.
    pub fn associate_by_working_directory(
        conn: &Connection,
        conversation_id: i64,
        working_dir: &str,
    ) -> DbResult<Option<i64>> {
        let best = Self::matching_project_by_directory(conn, working_dir)?;
        if let Some(project_id) = best {
            Self::assign_conversation(conn, conversation_id, Some(project_id))?;
        }
        Ok(best)
    }

    pub(crate) fn matching_project_by_directory(
        conn: &Connection,
        working_dir: &str,
    ) -> DbResult<Option<i64>> {
        let Some(candidate) = normalize_directory_path(working_dir) else {
            return Ok(None);
        };
        let mut stmt =
            conn.prepare("SELECT id, root_path FROM projects WHERE root_path IS NOT NULL")?;
        let roots = stmt
            .query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        Ok(roots
            .into_iter()
            .filter(|(_, root)| path_matches_project_root(root, &candidate))
            .max_by_key(|(_, root)| root.len())
            .map(|(id, _)| id))
    }
}

pub struct ProviderRepo;

impl ProviderRepo {
    pub fn upsert(conn: &Connection, record: &ProviderRecord) -> DbResult<()> {
        if record.id.trim().is_empty() {
            return Err(DbError::Validation(
                "provider id cannot be empty".to_owned(),
            ));
        }
        conn.execute(
            "INSERT INTO providers (id, display_name, kind, enabled, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
                 display_name = excluded.display_name,
                 kind = excluded.kind,
                 enabled = excluded.enabled,
                 updated_at = excluded.updated_at",
            params![
                record.id,
                record.display_name,
                record.kind,
                i64::from(record.enabled),
                ts_ms(record.created_at),
                ts_ms(record.updated_at),
            ],
        )?;
        Ok(())
    }

    pub fn get(conn: &Connection, id: &str) -> DbResult<Option<ProviderRecord>> {
        let row = conn
            .query_row(
                "SELECT id, display_name, kind, enabled, created_at, updated_at
                 FROM providers WHERE id = ?1",
                [id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, i64>(4)?,
                        row.get::<_, i64>(5)?,
                    ))
                },
            )
            .optional()?;
        row.map(
            |(id, display_name, kind, enabled, created_at, updated_at)| {
                Ok(ProviderRecord {
                    id,
                    display_name,
                    kind,
                    enabled: enabled != 0,
                    created_at: from_ms(created_at)?,
                    updated_at: from_ms(updated_at)?,
                })
            },
        )
        .transpose()
    }

    pub fn list(conn: &Connection) -> DbResult<Vec<ProviderRecord>> {
        let mut stmt = conn.prepare(
            "SELECT id, display_name, kind, enabled, created_at, updated_at
             FROM providers ORDER BY display_name ASC, id ASC",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, i64>(5)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(
                |(id, display_name, kind, enabled, created_at, updated_at)| {
                    Ok(ProviderRecord {
                        id,
                        display_name,
                        kind,
                        enabled: enabled != 0,
                        created_at: from_ms(created_at)?,
                        updated_at: from_ms(updated_at)?,
                    })
                },
            )
            .collect()
    }

    pub fn set_connected(conn: &Connection, provider_id: &str, connected: bool) -> DbResult<()> {
        conn.execute(
            "INSERT INTO provider_connections (provider, connected)
             VALUES (?1, ?2)
             ON CONFLICT(provider) DO UPDATE SET connected = excluded.connected",
            params![provider_id, i64::from(connected)],
        )?;
        Ok(())
    }
}

pub type ConversationListPage = (Vec<ConversationListItem>, Option<(i64, i64)>);

pub struct ConversationRepo;

impl ConversationRepo {
    pub fn list_providers(conn: &Connection) -> DbResult<Vec<String>> {
        let mut stmt =
            conn.prepare("SELECT DISTINCT provider FROM conversations ORDER BY provider ASC")?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn list_filtered(
        conn: &Connection,
        filter: &ConversationFilter,
        before: Option<(i64, i64)>,
        limit: usize,
    ) -> DbResult<ConversationListPage> {
        let (time, id) = before.unwrap_or((i64::MAX, i64::MAX));
        let term = filter.search.trim().to_lowercase();
        let provider = filter.provider.as_deref().unwrap_or("");
        let bookmarked_only = i64::from(filter.bookmarked_only);

        let mut stmt = conn.prepare(
            "SELECT
                c.id,
                c.title,
                c.provider,
                p.name,
                c.updated_at,
                c.bookmarked,
                (SELECT COUNT(*) FROM messages m WHERE m.conversation_id = c.id) AS message_count,
                c.recorded_tokens
             FROM conversations c
             LEFT JOIN projects p ON p.id = c.project_id
             WHERE (c.updated_at, c.id) < (?1, ?2)
               AND (?3 = '' OR c.provider = ?3)
               AND (?4 = 0 OR c.bookmarked = 1)
               AND (?5 = ''
                    OR instr(lower(c.title), ?5) > 0
                    OR instr(lower(replace(c.provider, '-', ' ')), ?5) > 0
                    OR instr(lower(COALESCE(p.name, '')), ?5) > 0)
             ORDER BY c.updated_at DESC, c.id DESC
             LIMIT ?6",
        )?;
        let mut items = stmt
            .query_map(
                params![time, id, provider, bookmarked_only, term, limit as i64 + 1],
                |row| {
                    Ok(ConversationListItem {
                        conversation: Conversation {
                            id: row.get(0)?,
                            title: row.get(1)?,
                            provider: row.get(2)?,
                            project: row.get(3)?,
                            updated_at: row.get(4)?,
                            bookmarked: row.get::<_, i64>(5)? != 0,
                        },
                        message_count: row.get(6)?,
                        recorded_tokens: row.get(7)?,
                    })
                },
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let next = if items.len() > limit {
            items.truncate(limit);
            items.last().map(|item| item.conversation.cursor())
        } else {
            None
        };
        Ok((items, next))
    }

    pub fn set_bookmarked(conn: &Connection, id: i64, bookmarked: bool) -> DbResult<()> {
        let changed = conn.execute(
            "UPDATE conversations SET bookmarked = ?1 WHERE id = ?2",
            params![i64::from(bookmarked), id],
        )?;
        if changed == 0 {
            return Err(DbError::NotFound {
                entity: "conversation",
                id: id.to_string(),
            });
        }
        Ok(())
    }

    pub fn details(
        conn: &Connection,
        id: i64,
        message_limit: usize,
        message_offset: usize,
    ) -> DbResult<Option<ConversationDetailData>> {
        let header = conn
            .query_row(
                "SELECT c.id, c.title, c.provider, p.name, c.updated_at, c.bookmarked,
                        c.project_id, c.source_session_id, c.source_uri, c.source_provenance,
                        c.imported_by, c.external_created_at, c.imported_at, c.recorded_tokens
                 FROM conversations c
                 LEFT JOIN projects p ON p.id = c.project_id
                 WHERE c.id = ?1",
                [id],
                |row| {
                    Ok((
                        Conversation {
                            id: row.get(0)?,
                            title: row.get(1)?,
                            provider: row.get(2)?,
                            project: row.get(3)?,
                            updated_at: row.get(4)?,
                            bookmarked: row.get::<_, i64>(5)? != 0,
                        },
                        row.get::<_, Option<i64>>(6)?,
                        row.get::<_, Option<String>>(7)?,
                        row.get::<_, Option<String>>(8)?,
                        row.get::<_, Option<String>>(9)?,
                        row.get::<_, Option<String>>(10)?,
                        row.get::<_, Option<i64>>(11)?,
                        row.get::<_, Option<i64>>(12)?,
                        row.get::<_, Option<i64>>(13)?,
                    ))
                },
            )
            .optional()?;

        let Some((
            conversation,
            project_id,
            source_session_id,
            source_uri,
            source_provenance,
            imported_by,
            external_created_at,
            imported_at,
            recorded_tokens,
        )) = header
        else {
            return Ok(None);
        };

        let total_messages: i64 = conn.query_row(
            "SELECT COUNT(*) FROM messages WHERE conversation_id = ?1",
            [id],
            |r| r.get(0),
        )?;

        let mut msg_stmt = conn.prepare(
            "SELECT id, conversation_id, source_message_id, sequence_index, role, content, created_at, metadata_json
             FROM messages
             WHERE conversation_id = ?1
             ORDER BY sequence_index ASC, id ASC
             LIMIT ?2 OFFSET ?3",
        )?;
        let raw_messages = msg_stmt
            .query_map(
                params![id, message_limit as i64, message_offset as i64],
                message_raw,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let messages = raw_messages
            .into_iter()
            .map(message_from_raw)
            .collect::<DbResult<Vec<_>>>()?;

        let mut attachments = Vec::new();
        let mut tool_calls = Vec::new();
        for msg in &messages {
            attachments.extend(AttachmentRepo::list_by_message(conn, msg.id)?);
            tool_calls.extend(ToolCallRepo::list_by_message(conn, msg.id)?);
        }

        let token_usage = TokenUsageRepo::list_by_conversation(conn, id)?;
        let mut models: Vec<String> = token_usage
            .iter()
            .filter_map(|u| u.model.clone())
            .filter(|m| !m.trim().is_empty())
            .collect();
        models.sort();
        models.dedup();

        let mut file_stmt = conn.prepare(
            "SELECT DISTINCT COALESCE(NULLIF(a.storage_path, ''), a.name)
             FROM attachments a
             JOIN messages m ON m.id = a.message_id
             WHERE m.conversation_id = ?1
             ORDER BY 1 ASC",
        )?;
        let referenced_files = file_stmt
            .query_map([id], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let mut proj_stmt = conn.prepare(
            "SELECT id, name, description, updated_at, root_path, archived
             FROM projects
             WHERE archived = 0 OR id = ?1
             ORDER BY lower(name) ASC",
        )?;
        let available_projects = proj_stmt
            .query_map([project_id.unwrap_or(-1)], |row| {
                Ok(Project {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    description: row.get(2)?,
                    updated_at: row.get(3)?,
                    root_path: row.get(4)?,
                    archived: row.get::<_, i64>(5)? != 0,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        Ok(Some(ConversationDetailData {
            conversation,
            project_id,
            source_session_id,
            source_uri,
            source_provenance,
            imported_by,
            external_created_at,
            imported_at,
            recorded_tokens,
            messages,
            total_messages,
            attachments,
            tool_calls,
            token_usage,
            models,
            referenced_files,
            available_projects,
        }))
    }

    pub fn export_markdown(conn: &Connection, id: i64) -> DbResult<Option<String>> {
        let Some(data) = Self::details(conn, id, 10_000, 0)? else {
            return Ok(None);
        };
        let mut out = format!("# {}\n\n", data.conversation.title);
        out.push_str(&format!("- **Provider:** {}\n", data.conversation.provider));
        if let Some(ref project) = data.conversation.project {
            out.push_str(&format!("- **Project:** {project}\n"));
        }
        if let Some(ref session) = data.source_session_id {
            out.push_str(&format!("- **Source session ID:** `{session}`\n"));
        }
        if let Some(ref provenance) = data.source_provenance {
            out.push_str(&format!("- **Provenance:** {provenance}\n"));
        }
        if !data.models.is_empty() {
            out.push_str(&format!("- **Models:** {}\n", data.models.join(", ")));
        }
        if let Some(tokens) = data.recorded_tokens {
            out.push_str(&format!("- **Recorded tokens:** {tokens}\n"));
        }
        out.push_str("\n---\n\n");
        for msg in &data.messages {
            out.push_str(&format!(
                "### {} ({})\n\n{}\n\n",
                msg.role.as_str().to_uppercase(),
                msg.created_at.to_rfc3339(),
                msg.content
            ));
        }
        Ok(Some(out))
    }

    pub fn export_json(conn: &Connection, id: i64) -> DbResult<Option<String>> {
        let Some(data) = Self::details(conn, id, 10_000, 0)? else {
            return Ok(None);
        };
        let payload = serde_json::json!({
            "id": data.conversation.id,
            "title": data.conversation.title,
            "provider": data.conversation.provider,
            "project": data.conversation.project,
            "bookmarked": data.conversation.bookmarked,
            "source_session_id": data.source_session_id,
            "source_uri": data.source_uri,
            "source_provenance": data.source_provenance,
            "imported_by": data.imported_by,
            "external_created_at": data.external_created_at,
            "updated_at": data.conversation.updated_at,
            "imported_at": data.imported_at,
            "recorded_tokens": data.recorded_tokens,
            "models": data.models,
            "referenced_files": data.referenced_files,
            "messages": data.messages,
            "attachments": data.attachments,
            "tool_calls": data.tool_calls,
            "token_usage": data.token_usage,
        });
        Ok(Some(serde_json::to_string_pretty(&payload)?))
    }
}

pub struct MessageRepo;

impl MessageRepo {
    pub fn insert(conn: &Connection, msg: &MessageRecord) -> DbResult<()> {
        let metadata_json = serde_json::to_string(&msg.metadata)?;
        conn.execute(
            "INSERT INTO messages
             (id, conversation_id, source_message_id, sequence_index, role, content, created_at, metadata_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                msg.id.to_string(),
                msg.conversation_id,
                msg.source_message_id,
                i64::from(msg.sequence_index),
                msg.role.as_str(),
                msg.content,
                ts_ms(msg.created_at),
                metadata_json,
            ],
        )?;
        Ok(())
    }

    pub fn list_by_conversation(
        conn: &Connection,
        conversation_id: i64,
    ) -> DbResult<Vec<MessageRecord>> {
        let mut stmt = conn.prepare(
            "SELECT id, conversation_id, source_message_id, sequence_index, role, content, created_at, metadata_json
             FROM messages WHERE conversation_id = ?1 ORDER BY sequence_index ASC, id ASC",
        )?;
        let rows = stmt
            .query_map([conversation_id], message_raw)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(message_from_raw).collect()
    }

    pub fn delete(conn: &Connection, id: Uuid) -> DbResult<bool> {
        Ok(conn.execute("DELETE FROM messages WHERE id = ?1", [id.to_string()])? > 0)
    }
}

type RawMessage = (
    String,
    i64,
    Option<String>,
    i64,
    String,
    String,
    i64,
    String,
);

fn message_raw(row: &Row<'_>) -> rusqlite::Result<RawMessage> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
        row.get(7)?,
    ))
}

fn message_from_raw(raw: RawMessage) -> DbResult<MessageRecord> {
    let (
        id,
        conversation_id,
        source_message_id,
        sequence_index,
        role,
        content,
        created_at,
        metadata_json,
    ) = raw;
    Ok(MessageRecord {
        id: parse_uuid(id, "message.id")?,
        conversation_id,
        source_message_id,
        sequence_index: u32::try_from(sequence_index)
            .map_err(|_| DbError::Validation("negative message sequence_index".to_owned()))?,
        role: role
            .parse::<MessageRole>()
            .map_err(|e| DbError::Validation(e.to_owned()))?,
        content,
        created_at: from_ms(created_at)?,
        metadata: parse_json(metadata_json, "messages.metadata_json")?,
    })
}

pub struct AttachmentRepo;

impl AttachmentRepo {
    pub fn insert(conn: &Connection, att: &AttachmentRecord) -> DbResult<()> {
        conn.execute(
            "INSERT INTO attachments
             (id, message_id, kind, name, mime_type, byte_size, storage_path, content_sha256, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                att.id.to_string(),
                att.message_id.to_string(),
                att.kind,
                att.name,
                att.mime_type,
                att.byte_size,
                att.storage_path,
                att.content_sha256,
                ts_ms(att.created_at),
            ],
        )?;
        Ok(())
    }

    pub fn list_by_message(conn: &Connection, message_id: Uuid) -> DbResult<Vec<AttachmentRecord>> {
        let mut stmt = conn.prepare(
            "SELECT id, message_id, kind, name, mime_type, byte_size, storage_path, content_sha256, created_at
             FROM attachments WHERE message_id = ?1 ORDER BY created_at ASC, id ASC",
        )?;
        let rows = stmt
            .query_map([message_id.to_string()], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, Option<i64>>(5)?,
                    row.get::<_, Option<String>>(6)?,
                    row.get::<_, Option<String>>(7)?,
                    row.get::<_, i64>(8)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(
                |(
                    id,
                    message_id,
                    kind,
                    name,
                    mime_type,
                    byte_size,
                    storage_path,
                    content_sha256,
                    created_at,
                )| {
                    Ok(AttachmentRecord {
                        id: parse_uuid(id, "attachment.id")?,
                        message_id: parse_uuid(message_id, "attachment.message_id")?,
                        kind,
                        name,
                        mime_type,
                        byte_size,
                        storage_path,
                        content_sha256,
                        created_at: from_ms(created_at)?,
                    })
                },
            )
            .collect()
    }
}

pub struct ToolCallRepo;

impl ToolCallRepo {
    pub fn insert(conn: &Connection, call: &ToolCallRecord) -> DbResult<()> {
        let args_json = serde_json::to_string(&call.arguments)?;
        let result_json = call
            .result
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        conn.execute(
            "INSERT INTO tool_calls
             (id, message_id, source_call_id, tool_name, arguments_json, result_json, status, started_at, finished_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                call.id.to_string(),
                call.message_id.to_string(),
                call.source_call_id,
                call.tool_name,
                args_json,
                result_json,
                call.status.as_str(),
                call.started_at.map(ts_ms),
                call.finished_at.map(ts_ms),
            ],
        )?;
        Ok(())
    }

    pub fn list_by_message(conn: &Connection, message_id: Uuid) -> DbResult<Vec<ToolCallRecord>> {
        let mut stmt = conn.prepare(
            "SELECT id, message_id, source_call_id, tool_name, arguments_json, result_json, status, started_at, finished_at
             FROM tool_calls WHERE message_id = ?1 ORDER BY started_at ASC, id ASC",
        )?;
        let rows = stmt
            .query_map([message_id.to_string()], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, Option<i64>>(7)?,
                    row.get::<_, Option<i64>>(8)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(
                |(
                    id,
                    message_id,
                    source_call_id,
                    tool_name,
                    args_json,
                    result_json,
                    status,
                    started_at,
                    finished_at,
                )| {
                    Ok(ToolCallRecord {
                        id: parse_uuid(id, "tool_call.id")?,
                        message_id: parse_uuid(message_id, "tool_call.message_id")?,
                        source_call_id,
                        tool_name,
                        arguments: parse_json(args_json, "tool_calls.arguments_json")?,
                        result: result_json
                            .map(|s| parse_json(s, "tool_calls.result_json"))
                            .transpose()?,
                        status: status
                            .parse::<ToolCallStatus>()
                            .map_err(|e| DbError::Validation(e.to_owned()))?,
                        started_at: from_ms_opt(started_at)?,
                        finished_at: from_ms_opt(finished_at)?,
                    })
                },
            )
            .collect()
    }
}

pub struct TokenUsageRepo;

impl TokenUsageRepo {
    pub fn insert(conn: &Connection, usage: &TokenUsageRecord) -> DbResult<()> {
        conn.execute(
            "INSERT INTO token_usage
             (id, conversation_id, message_id, provider, model, input_tokens, output_tokens, cached_tokens, total_tokens, recorded_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                usage.id.to_string(),
                usage.conversation_id,
                usage.message_id.map(|id| id.to_string()),
                usage.provider,
                usage.model,
                usage.input_tokens,
                usage.output_tokens,
                usage.cached_tokens,
                usage.total_tokens,
                ts_ms(usage.recorded_at),
            ],
        )?;
        Ok(())
    }

    pub fn list_by_conversation(
        conn: &Connection,
        conversation_id: i64,
    ) -> DbResult<Vec<TokenUsageRecord>> {
        let mut stmt = conn.prepare(
            "SELECT id, conversation_id, message_id, provider, model, input_tokens, output_tokens, cached_tokens, total_tokens, recorded_at
             FROM token_usage WHERE conversation_id = ?1 ORDER BY recorded_at DESC, id ASC",
        )?;
        let rows = stmt
            .query_map([conversation_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, i64>(6)?,
                    row.get::<_, i64>(7)?,
                    row.get::<_, i64>(8)?,
                    row.get::<_, i64>(9)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(
                |(
                    id,
                    conversation_id,
                    message_id,
                    provider,
                    model,
                    input_tokens,
                    output_tokens,
                    cached_tokens,
                    total_tokens,
                    recorded_at,
                )| {
                    Ok(TokenUsageRecord {
                        id: parse_uuid(id, "token_usage.id")?,
                        conversation_id,
                        message_id: message_id
                            .map(|s| parse_uuid(s, "token_usage.message_id"))
                            .transpose()?,
                        provider,
                        model,
                        input_tokens,
                        output_tokens,
                        cached_tokens,
                        total_tokens,
                        recorded_at: from_ms(recorded_at)?,
                    })
                },
            )
            .collect()
    }
}

pub struct MemoryRepo;

impl MemoryRepo {
    pub fn upsert(conn: &Connection, memory: &MemoryRecord) -> DbResult<()> {
        if memory.title.trim().is_empty() {
            return Err(DbError::Validation(
                "memory title cannot be empty".to_owned(),
            ));
        }
        let tags_json = serde_json::to_string(&memory.tags)?;
        conn.execute(
            "INSERT INTO memories
             (id, project_id, conversation_id, kind, title, content, tags_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
                 project_id = excluded.project_id,
                 conversation_id = excluded.conversation_id,
                 kind = excluded.kind,
                 title = excluded.title,
                 content = excluded.content,
                 tags_json = excluded.tags_json,
                 updated_at = excluded.updated_at",
            params![
                memory.id.to_string(),
                memory.project_id,
                memory.conversation_id,
                memory.kind.as_str(),
                memory.title.trim(),
                memory.content,
                tags_json,
                ts_ms(memory.created_at),
                ts_ms(memory.updated_at),
            ],
        )?;
        Ok(())
    }

    pub fn get(conn: &Connection, id: Uuid) -> DbResult<Option<MemoryRecord>> {
        let row = conn
            .query_row(
                "SELECT id, project_id, conversation_id, kind, title, content, tags_json, created_at, updated_at
                 FROM memories WHERE id = ?1",
                [id.to_string()],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<i64>>(1)?,
                        row.get::<_, Option<i64>>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, String>(6)?,
                        row.get::<_, i64>(7)?,
                        row.get::<_, i64>(8)?,
                    ))
                },
            )
            .optional()?;
        row.map(
            |(
                id,
                project_id,
                conversation_id,
                kind,
                title,
                content,
                tags_json,
                created_at,
                updated_at,
            )| {
                Ok(MemoryRecord {
                    id: parse_uuid(id, "memory.id")?,
                    project_id,
                    conversation_id,
                    kind: kind
                        .parse::<MemoryKind>()
                        .map_err(|e| DbError::Validation(e.to_owned()))?,
                    title,
                    content,
                    tags: serde_json::from_str(&tags_json)?,
                    created_at: from_ms(created_at)?,
                    updated_at: from_ms(updated_at)?,
                })
            },
        )
        .transpose()
    }

    pub fn delete(conn: &Connection, id: Uuid) -> DbResult<bool> {
        Ok(conn.execute("DELETE FROM memories WHERE id = ?1", [id.to_string()])? > 0)
    }

    pub fn list_all(conn: &Connection, search: &str) -> DbResult<Vec<MemoryRecord>> {
        let term = search.trim().to_lowercase();
        let mut stmt = conn.prepare(
            "SELECT id, project_id, conversation_id, kind, title, content, tags_json, created_at, updated_at
             FROM memories
             WHERE (?1 = ''
                    OR instr(lower(title), ?1) > 0
                    OR instr(lower(content), ?1) > 0
                    OR instr(lower(tags_json), ?1) > 0)
             ORDER BY updated_at DESC, id ASC",
        )?;
        let rows = stmt
            .query_map([term], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<i64>>(1)?,
                    row.get::<_, Option<i64>>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, i64>(7)?,
                    row.get::<_, i64>(8)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(
                |(
                    id,
                    project_id,
                    conversation_id,
                    kind,
                    title,
                    content,
                    tags_json,
                    created_at,
                    updated_at,
                )| {
                    Ok(MemoryRecord {
                        id: parse_uuid(id, "memory.id")?,
                        project_id,
                        conversation_id,
                        kind: kind
                            .parse::<MemoryKind>()
                            .map_err(|e| DbError::Validation(e.to_owned()))?,
                        title,
                        content,
                        tags: serde_json::from_str(&tags_json)?,
                        created_at: from_ms(created_at)?,
                        updated_at: from_ms(updated_at)?,
                    })
                },
            )
            .collect()
    }

    pub fn list_by_project(conn: &Connection, project_id: i64) -> DbResult<Vec<MemoryRecord>> {
        let mut stmt = conn.prepare(
            "SELECT id, project_id, conversation_id, kind, title, content, tags_json, created_at, updated_at
             FROM memories WHERE project_id = ?1 ORDER BY updated_at DESC, id ASC",
        )?;
        let rows = stmt
            .query_map([project_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<i64>>(1)?,
                    row.get::<_, Option<i64>>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, i64>(7)?,
                    row.get::<_, i64>(8)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(
                |(
                    id,
                    project_id,
                    conversation_id,
                    kind,
                    title,
                    content,
                    tags_json,
                    created_at,
                    updated_at,
                )| {
                    Ok(MemoryRecord {
                        id: parse_uuid(id, "memory.id")?,
                        project_id,
                        conversation_id,
                        kind: kind
                            .parse::<MemoryKind>()
                            .map_err(|e| DbError::Validation(e.to_owned()))?,
                        title,
                        content,
                        tags: serde_json::from_str(&tags_json)?,
                        created_at: from_ms(created_at)?,
                        updated_at: from_ms(updated_at)?,
                    })
                },
            )
            .collect()
    }
}

pub struct SyncStateRepo;

impl SyncStateRepo {
    pub fn upsert(conn: &Connection, state: &SyncStateRecord) -> DbResult<()> {
        conn.execute(
            "INSERT INTO sync_state
             (id, provider, source_key, cursor, last_synced_at, status, last_error, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(provider, source_key) DO UPDATE SET
                 cursor = excluded.cursor,
                 last_synced_at = excluded.last_synced_at,
                 status = excluded.status,
                 last_error = excluded.last_error,
                 updated_at = excluded.updated_at",
            params![
                state.id,
                state.provider,
                state.source_key,
                state.cursor,
                state.last_synced_at.map(ts_ms),
                state.status.as_str(),
                state.last_error,
                ts_ms(state.updated_at),
            ],
        )?;
        Ok(())
    }

    pub fn get(
        conn: &Connection,
        provider: &str,
        source_key: &str,
    ) -> DbResult<Option<SyncStateRecord>> {
        let row = conn
            .query_row(
                "SELECT id, provider, source_key, cursor, last_synced_at, status, last_error, updated_at
                 FROM sync_state WHERE provider = ?1 AND source_key = ?2",
                params![provider, source_key],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, Option<String>>(3)?,
                        row.get::<_, Option<i64>>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, Option<String>>(6)?,
                        row.get::<_, i64>(7)?,
                    ))
                },
            )
            .optional()?;
        row.map(
            |(id, provider, source_key, cursor, last_synced_at, status, last_error, updated_at)| {
                Ok(SyncStateRecord {
                    id,
                    provider,
                    source_key,
                    cursor,
                    last_synced_at: from_ms_opt(last_synced_at)?,
                    status: status
                        .parse::<SyncStatus>()
                        .map_err(|e| DbError::Validation(e.to_owned()))?,
                    last_error,
                    updated_at: from_ms(updated_at)?,
                })
            },
        )
        .transpose()
    }
}

pub struct SettingsRepo;

impl SettingsRepo {
    pub fn set(
        conn: &Connection,
        key: &str,
        value: &serde_json::Value,
        now: DateTime<Utc>,
    ) -> DbResult<()> {
        if key.trim().is_empty() {
            return Err(DbError::Validation(
                "setting key cannot be empty".to_owned(),
            ));
        }
        let value_json = serde_json::to_string(value)?;
        conn.execute(
            "INSERT INTO settings (key, value_json, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET
                 value_json = excluded.value_json,
                 updated_at = excluded.updated_at",
            params![key.trim(), value_json, ts_ms(now)],
        )?;
        Ok(())
    }

    pub fn get(conn: &Connection, key: &str) -> DbResult<Option<SettingRecord>> {
        let row = conn
            .query_row(
                "SELECT key, value_json, updated_at FROM settings WHERE key = ?1",
                [key],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()?;
        row.map(|(key, value_json, updated_at)| {
            Ok(SettingRecord {
                key,
                value: parse_json(value_json, "settings.value_json")?,
                updated_at: from_ms(updated_at)?,
            })
        })
        .transpose()
    }

    pub fn delete(conn: &Connection, key: &str) -> DbResult<bool> {
        Ok(conn.execute("DELETE FROM settings WHERE key = ?1", [key])? > 0)
    }
}

pub struct ImportRepo;

impl ImportRepo {
    /// Transaction-safe, idempotent bulk import preserving provider identity,
    /// source session ID, timestamps, and provenance.
    pub fn bulk_import(
        conn: &mut Connection,
        batch: &[ImportedConversation],
    ) -> DbResult<ImportReport> {
        Self::bulk_import_with_sync(conn, batch, None)
    }

    pub(crate) fn bulk_import_with_sync(
        conn: &mut Connection,
        batch: &[ImportedConversation],
        sync: Option<&SyncStateRecord>,
    ) -> DbResult<ImportReport> {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut report = ImportReport::default();

        for conv in batch {
            if conv.provider.trim().is_empty() || conv.source_session_id.trim().is_empty() {
                return Err(DbError::Validation(
                    "imported conversation requires non-empty provider and source_session_id"
                        .to_owned(),
                ));
            }
            if conv.source_provenance.trim().is_empty() {
                return Err(DbError::Validation(
                    "imported conversation requires non-empty source_provenance".to_owned(),
                ));
            }

            let metadata_json = serde_json::to_string(&conv.metadata)?;
            let inserted = tx.execute(
                "INSERT OR IGNORE INTO conversations
                 (project_id, title, provider, updated_at, imported_at, recorded_tokens,
                  source_session_id, source_uri, source_provenance, external_created_at, imported_by, metadata_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    conv.project_id,
                    conv.title,
                    conv.provider,
                    ts_ms(conv.updated_at),
                    ts_ms(conv.imported_at),
                    conv.recorded_tokens,
                    conv.source_session_id,
                    conv.source_uri,
                    conv.source_provenance,
                    conv.external_created_at.map(ts_ms),
                    conv.imported_by,
                    metadata_json,
                ],
            )?;

            let conversation_id: i64 = if inserted > 0 {
                report.conversations_inserted += 1;
                tx.last_insert_rowid()
            } else {
                report.conversations_skipped += 1;
                let id = tx.query_row(
                    "SELECT id FROM conversations WHERE provider = ?1 AND source_session_id = ?2",
                    params![conv.provider, conv.source_session_id],
                    |row| row.get::<_, i64>(0),
                )?;
                tx.execute(
                    "UPDATE conversations SET title = ?1, updated_at = ?2,
                     imported_at = ?3, recorded_tokens = COALESCE(?4, recorded_tokens),
                     source_uri = COALESCE(?5, source_uri)
                     WHERE id = ?6 AND updated_at < ?2",
                    params![
                        conv.title,
                        ts_ms(conv.updated_at),
                        ts_ms(conv.imported_at),
                        conv.recorded_tokens,
                        conv.source_uri,
                        id
                    ],
                )?;
                id
            };

            let mut message_ids_by_source: HashMap<&str, Uuid> = HashMap::new();

            for msg in &conv.messages {
                let msg_id = Uuid::new_v4();
                let msg_meta = serde_json::to_string(&msg.metadata)?;
                let msg_inserted = tx.execute(
                    "INSERT OR IGNORE INTO messages
                     (id, conversation_id, source_message_id, sequence_index, role, content, created_at, metadata_json)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        msg_id.to_string(),
                        conversation_id,
                        msg.source_message_id,
                        i64::from(msg.sequence_index),
                        msg.role.as_str(),
                        msg.content,
                        ts_ms(msg.created_at),
                        msg_meta,
                    ],
                )?;

                let effective_msg_id = if msg_inserted > 0 {
                    report.messages_inserted += 1;
                    msg_id
                } else {
                    report.messages_skipped += 1;
                    match &msg.source_message_id {
                        Some(source_id) => {
                            let existing: String = tx.query_row(
                                "SELECT id FROM messages WHERE conversation_id = ?1 AND source_message_id = ?2",
                                params![conversation_id, source_id],
                                |row| row.get(0),
                            )?;
                            parse_uuid(existing, "message.id")?
                        }
                        None => continue,
                    }
                };

                if let Some(source_id) = &msg.source_message_id {
                    message_ids_by_source.insert(source_id.as_str(), effective_msg_id);
                }

                if msg_inserted > 0 {
                    for att in &msg.attachments {
                        tx.execute(
                            "INSERT INTO attachments
                             (id, message_id, kind, name, mime_type, byte_size, storage_path, content_sha256, created_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                            params![
                                Uuid::new_v4().to_string(),
                                effective_msg_id.to_string(),
                                att.kind,
                                att.name,
                                att.mime_type,
                                att.byte_size,
                                att.storage_path,
                                att.content_sha256,
                                ts_ms(att.created_at),
                            ],
                        )?;
                        report.attachments_inserted += 1;
                    }
                }

                for call in &msg.tool_calls {
                    let args_json = serde_json::to_string(&call.arguments)?;
                    let result_json = call
                        .result
                        .as_ref()
                        .map(serde_json::to_string)
                        .transpose()?;
                    let call_inserted = tx.execute(
                        "INSERT OR IGNORE INTO tool_calls
                         (id, message_id, source_call_id, tool_name, arguments_json, result_json, status, started_at, finished_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                        params![
                            Uuid::new_v4().to_string(),
                            effective_msg_id.to_string(),
                            call.source_call_id,
                            call.tool_name,
                            args_json,
                            result_json,
                            call.status.as_str(),
                            call.started_at.map(ts_ms),
                            call.finished_at.map(ts_ms),
                        ],
                    )?;
                    if call_inserted > 0 {
                        report.tool_calls_inserted += 1;
                    } else {
                        report.tool_calls_skipped += 1;
                    }
                }
            }

            if inserted > 0 {
                for usage in &conv.token_usage {
                    let linked_msg = usage
                        .message_source_id
                        .as_deref()
                        .and_then(|source_id| message_ids_by_source.get(source_id).copied());
                    tx.execute(
                        "INSERT INTO token_usage
                         (id, conversation_id, message_id, provider, model, input_tokens, output_tokens, cached_tokens, total_tokens, recorded_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                        params![
                            Uuid::new_v4().to_string(),
                            conversation_id,
                            linked_msg.map(|id| id.to_string()),
                            conv.provider,
                            usage.model,
                            usage.input_tokens,
                            usage.output_tokens,
                            usage.cached_tokens,
                            usage.total_tokens,
                            ts_ms(usage.recorded_at),
                        ],
                    )?;
                    report.token_usage_inserted += 1;
                }
            }
        }

        if let Some(state) = sync {
            SyncStateRepo::upsert(&tx, state)?;
        }
        tx.commit()?;
        Ok(report)
    }
}
