use std::{fs, path::PathBuf};

use anyhow::Result;
use chrono::{TimeZone, Utc};
use serde_json::json;
use uuid::Uuid;

use crate::models::{
    AttachmentRecord, ConversationFilter, ImportedAttachment, ImportedConversation,
    ImportedMessage, ImportedTokenUsage, ImportedToolCall, MemoryKind, MemoryRecord, MessageRecord,
    MessageRole, ProjectFilter, ProjectSort, ProviderRecord, SyncStateRecord, SyncStatus,
    TokenUsageRecord, ToolCallRecord, ToolCallStatus,
};

use super::*;

struct TempDb {
    path: PathBuf,
}

impl TempDb {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("synapse-db-test-{label}-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).expect("create temp test dir");
        Self {
            path: dir.join("workspace.sqlite3"),
        }
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        if let Some(dir) = self.path.parent() {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

fn sample_import(extra_message: bool) -> ImportedConversation {
    let created = Utc.timestamp_millis_opt(1_700_000_000_000).unwrap();
    let updated = Utc.timestamp_millis_opt(1_700_000_120_000).unwrap();
    let imported = Utc.timestamp_millis_opt(1_700_000_240_000).unwrap();

    let mut messages = vec![
        ImportedMessage {
            source_message_id: Some("msg-1".to_owned()),
            sequence_index: 0,
            role: MessageRole::User,
            content: "Review migration plan".to_owned(),
            created_at: created,
            metadata: json!({ "origin": "cli" }),
            attachments: vec![ImportedAttachment {
                kind: "file".to_owned(),
                name: "schema.sql".to_owned(),
                mime_type: Some("application/sql".to_owned()),
                byte_size: Some(1024),
                storage_path: Some("/local/schema.sql".to_owned()),
                content_sha256: Some("abc123".to_owned()),
                created_at: created,
            }],
            tool_calls: Vec::new(),
        },
        ImportedMessage {
            source_message_id: Some("msg-2".to_owned()),
            sequence_index: 1,
            role: MessageRole::Assistant,
            content: "Checking constraints.".to_owned(),
            created_at: updated,
            metadata: json!({}),
            attachments: Vec::new(),
            tool_calls: vec![ImportedToolCall {
                source_call_id: Some("call-1".to_owned()),
                tool_name: "sql_check".to_owned(),
                arguments: json!({ "strict": true }),
                result: Some(json!({ "ok": true })),
                status: ToolCallStatus::Succeeded,
                started_at: Some(created),
                finished_at: Some(updated),
            }],
        },
    ];

    if extra_message {
        messages.push(ImportedMessage {
            source_message_id: Some("msg-3".to_owned()),
            sequence_index: 2,
            role: MessageRole::User,
            content: "Follow-up question".to_owned(),
            created_at: imported,
            metadata: json!({}),
            attachments: Vec::new(),
            tool_calls: Vec::new(),
        });
    }

    ImportedConversation {
        project_id: None,
        provider: "claude-code".to_owned(),
        source_session_id: "sess-xyz-001".to_owned(),
        title: "SQLite Migration Review".to_owned(),
        source_uri: Some("file:///Users/dev/.claude/sessions/sess-xyz-001.jsonl".to_owned()),
        source_provenance: "claude-code-local-jsonl-v1".to_owned(),
        imported_by: Some("synapse-desktop".to_owned()),
        external_created_at: Some(created),
        updated_at: updated,
        imported_at: imported,
        recorded_tokens: Some(450),
        metadata: json!({ "branch": "main" }),
        messages,
        token_usage: vec![ImportedTokenUsage {
            message_source_id: Some("msg-2".to_owned()),
            model: Some("claude-sonnet".to_owned()),
            input_tokens: 300,
            output_tokens: 150,
            cached_tokens: 50,
            total_tokens: 450,
            recorded_at: updated,
        }],
    }
}

#[test]
fn overview_distinguishes_unreported_tokens_from_recorded_zero() -> Result<()> {
    let mut db = Connection::open_in_memory()?;
    initialize(&mut db)?;
    let empty = overview(&mut db)?;
    assert_eq!(empty.recorded_tokens, None);
    assert_eq!(empty.project_count, 0);
    assert!(empty.connected.is_empty());

    assert!(create_project(&db, "  ", "", 1000).is_err());
    create_project(&db, "  Synapse  ", "", 1000)?;
    db.execute_batch(
        "INSERT INTO conversations (title, provider, updated_at, imported_at, recorded_tokens)
         VALUES ('First', 'codex', 1000, 2000, NULL), ('Second', 'codex', 1000, NULL, 0);
         INSERT INTO provider_connections VALUES ('codex', 1), ('cursor', 0);",
    )?;
    let stored = overview(&mut db)?;
    assert_eq!(stored.project_count, 1);
    assert_eq!(stored.projects[0].name, "Synapse");
    assert_eq!(stored.conversation_count, 2);
    assert_eq!(stored.recorded_tokens, Some(0));
    assert_eq!(stored.conversations_with_tokens, 1);
    assert_eq!(stored.last_import, Some(2000));
    assert_eq!(stored.connected, ["codex"]);
    Ok(())
}

#[test]
fn workspace_search_returns_only_stored_records_and_treats_queries_literally() -> Result<()> {
    let mut db = Connection::open_in_memory()?;
    initialize(&mut db)?;
    create_project(&db, "First % literal", "Index work", 1000)?;
    create_project(&db, "Unrelated", "", 2000)?;
    db.execute(
        "INSERT INTO conversations (project_id, title, provider, updated_at)
         VALUES (1, 'Investigate disk usage', 'claude-code', 3000)",
        [],
    )?;
    let (projects, conversations) = search_workspace(&db, " % ")?;
    assert_eq!(projects[0].name, "First % literal");
    assert_eq!(conversations[0].title, "Investigate disk usage");
    assert_eq!(search_workspace(&db, "CLAUDE CODE")?.1.len(), 1);
    assert!(search_workspace(&db, "' OR 1=1 --")?.0.is_empty());
    assert!(search_workspace(&db, "")?.1.is_empty());
    assert_eq!(project(&db, 1)?.unwrap().id, projects[0].id);
    assert_eq!(conversation(&db, 1)?.unwrap().id, conversations[0].id);
    assert!(conversation(&db, 99)?.is_none());
    Ok(())
}

#[test]
fn history_pages_do_not_skip_conversations_with_equal_timestamps() -> Result<()> {
    let mut db = Connection::open_in_memory()?;
    initialize(&mut db)?;
    for _ in 0..5 {
        db.execute(
            "INSERT INTO conversations (title, provider, updated_at) VALUES ('Session', 'codex', 1000)",
            [],
        )?;
    }
    let newest = conversations(&db, None, 2)?;
    let middle = conversations(&db, newest.next, 2)?;
    let oldest = conversations(&db, middle.next, 2)?;
    assert_eq!(oldest.next, None);
    let ids: Vec<_> = newest
        .rows
        .into_iter()
        .chain(middle.rows)
        .chain(oldest.rows)
        .map(|row| row.id)
        .collect();
    assert_eq!(ids, [5, 4, 3, 2, 1]);
    Ok(())
}

#[test]
fn project_pages_do_not_skip_projects_with_equal_timestamps() -> Result<()> {
    let mut db = Connection::open_in_memory()?;
    initialize(&mut db)?;
    for index in 1..=5 {
        create_project(&db, &format!("Project {index}"), "", 1000)?;
    }
    let newest = projects(&db, None, 2)?;
    let middle = projects(&db, newest.next, 2)?;
    let oldest = projects(&db, middle.next, 2)?;
    assert_eq!(oldest.next, None);
    let ids: Vec<_> = newest
        .rows
        .into_iter()
        .chain(middle.rows)
        .chain(oldest.rows)
        .map(|row| row.id)
        .collect();
    assert_eq!(ids, [5, 4, 3, 2, 1]);
    Ok(())
}

#[test]
fn migrations_upgrade_v1_database_and_create_all_tables() -> Result<()> {
    let temp = TempDb::new("migrate-v1");
    let mut conn = Connection::open(&temp.path)?;
    conn.execute_batch(include_str!("../../migrations/001_workspace.sql"))?;
    conn.execute(
        "INSERT INTO projects (name, description, updated_at) VALUES ('Existing', 'Keep me', 100)",
        [],
    )?;
    conn.execute(
        "INSERT INTO conversations (project_id, title, provider, updated_at) VALUES (1, 'Legacy Session', 'codex', 200)",
        [],
    )?;

    run_migrations(&mut conn)?;
    assert_eq!(current_version(&conn)?, LATEST_VERSION);
    let fk: i64 = conn.pragma_query_value(None, "foreign_keys", |r| r.get(0))?;
    let journal: String = conn.pragma_query_value(None, "journal_mode", |r| r.get(0))?;
    assert_eq!(fk, 1);
    assert_eq!(journal.to_lowercase(), "wal");

    // Re-running migrations must be a no-op.
    run_migrations(&mut conn)?;
    assert_eq!(current_version(&conn)?, LATEST_VERSION);

    for table in [
        "projects",
        "providers",
        "provider_connections",
        "conversations",
        "messages",
        "attachments",
        "tool_calls",
        "token_usage",
        "memories",
        "sync_state",
        "settings",
        "schema_migrations",
    ] {
        let exists: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |r| r.get(0),
        )?;
        assert_eq!(exists, 1, "expected table '{table}' to exist");
    }

    assert_eq!(ProjectRepo::get(&conn, 1)?.unwrap().name, "Existing");
    assert_eq!(conversation(&conn, 1)?.unwrap().title, "Legacy Session");
    Ok(())
}

#[test]
fn repositories_support_full_crud_with_foreign_keys() -> Result<()> {
    let mut conn = Connection::open_in_memory()?;
    run_migrations(&mut conn)?;
    let now = Utc.timestamp_millis_opt(1_700_000_000_000).unwrap();

    let created = ProjectRepo::create(&conn, "  Core  ", "Persistence", now)?;
    let updated = ProjectRepo::update(&conn, created.id, "Core v2", "Updated", now)?;
    assert_eq!(updated.name, "Core v2");
    assert!(ProjectRepo::delete(&conn, created.id)?);
    assert!(ProjectRepo::get(&conn, created.id)?.is_none());

    let provider = ProviderRecord {
        id: "claude-code".to_owned(),
        display_name: "Claude Code".to_owned(),
        kind: "cli".to_owned(),
        enabled: true,
        created_at: now,
        updated_at: now,
    };
    ProviderRepo::upsert(&conn, &provider)?;
    ProviderRepo::set_connected(&conn, &provider.id, true)?;
    assert_eq!(ProviderRepo::get(&conn, "claude-code")?, Some(provider));
    assert_eq!(ProviderRepo::list(&conn)?.len(), 1);
    assert_eq!(connected_providers(&conn)?, ["claude-code"]);

    let conv_id = {
        conn.execute(
            "INSERT INTO conversations (title, provider, updated_at) VALUES ('CRUD test', 'claude-code', ?1)",
            [now.timestamp_millis()],
        )?;
        conn.last_insert_rowid()
    };

    let msg_id = Uuid::new_v4();
    MessageRepo::insert(
        &conn,
        &MessageRecord {
            id: msg_id,
            conversation_id: conv_id,
            source_message_id: Some("m-1".to_owned()),
            sequence_index: 0,
            role: MessageRole::User,
            content: "Hello".to_owned(),
            created_at: now,
            metadata: json!({"k": "v"}),
        },
    )?;
    assert_eq!(MessageRepo::list_by_conversation(&conn, conv_id)?.len(), 1);

    let att = AttachmentRecord {
        id: Uuid::new_v4(),
        message_id: msg_id,
        kind: "file".to_owned(),
        name: "notes.md".to_owned(),
        mime_type: Some("text/markdown".to_owned()),
        byte_size: Some(42),
        storage_path: None,
        content_sha256: None,
        created_at: now,
    };
    AttachmentRepo::insert(&conn, &att)?;
    assert_eq!(AttachmentRepo::list_by_message(&conn, msg_id)?, [att]);

    let call = ToolCallRecord {
        id: Uuid::new_v4(),
        message_id: msg_id,
        source_call_id: Some("c-1".to_owned()),
        tool_name: "read_file".to_owned(),
        arguments: json!({"path": "README.md"}),
        result: Some(json!({"bytes": 120})),
        status: ToolCallStatus::Succeeded,
        started_at: Some(now),
        finished_at: Some(now),
    };
    ToolCallRepo::insert(&conn, &call)?;
    assert_eq!(ToolCallRepo::list_by_message(&conn, msg_id)?, [call]);

    let usage = TokenUsageRecord {
        id: Uuid::new_v4(),
        conversation_id: conv_id,
        message_id: Some(msg_id),
        provider: "claude-code".to_owned(),
        model: Some("sonnet".to_owned()),
        input_tokens: 10,
        output_tokens: 20,
        cached_tokens: 0,
        total_tokens: 30,
        recorded_at: now,
    };
    TokenUsageRepo::insert(&conn, &usage)?;
    assert_eq!(
        TokenUsageRepo::list_by_conversation(&conn, conv_id)?,
        [usage]
    );

    let memory = MemoryRecord {
        id: Uuid::new_v4(),
        project_id: None,
        conversation_id: Some(conv_id),
        kind: MemoryKind::Decision,
        title: "Use WAL".to_owned(),
        content: "Better local concurrency".to_owned(),
        tags: vec!["sqlite".to_owned()],
        created_at: now,
        updated_at: now,
    };
    MemoryRepo::upsert(&conn, &memory)?;
    assert_eq!(MemoryRepo::get(&conn, memory.id)?, Some(memory.clone()));
    assert!(MemoryRepo::delete(&conn, memory.id)?);

    let sync = SyncStateRecord {
        id: Uuid::new_v4().to_string(),
        provider: "claude-code".to_owned(),
        source_key: "default".to_owned(),
        cursor: Some("cursor-42".to_owned()),
        last_synced_at: Some(now),
        status: SyncStatus::Succeeded,
        last_error: None,
        updated_at: now,
    };
    SyncStateRepo::upsert(&conn, &sync)?;
    assert_eq!(
        SyncStateRepo::get(&conn, "claude-code", "default")?,
        Some(sync)
    );

    SettingsRepo::set(&conn, "appearance.theme", &json!("dark"), now)?;
    assert_eq!(
        SettingsRepo::get(&conn, "appearance.theme")?.unwrap().value,
        json!("dark")
    );
    assert!(SettingsRepo::delete(&conn, "appearance.theme")?);

    // Deleting the message cascades to attachments and tool calls.
    assert!(MessageRepo::delete(&conn, msg_id)?);
    assert!(AttachmentRepo::list_by_message(&conn, msg_id)?.is_empty());
    assert!(ToolCallRepo::list_by_message(&conn, msg_id)?.is_empty());
    Ok(())
}

#[test]
fn bulk_import_is_idempotent_preserves_provenance_and_rolls_back_on_error() -> Result<()> {
    let mut conn = Connection::open_in_memory()?;
    run_migrations(&mut conn)?;

    let first = ImportRepo::bulk_import(&mut conn, &[sample_import(false)])?;
    assert_eq!(first.conversations_inserted, 1);
    assert_eq!(first.messages_inserted, 2);
    assert_eq!(first.attachments_inserted, 1);
    assert_eq!(first.tool_calls_inserted, 1);
    assert_eq!(first.token_usage_inserted, 1);

    // Re-importing the exact same session must skip duplicates.
    let second = ImportRepo::bulk_import(&mut conn, &[sample_import(false)])?;
    assert_eq!(second.conversations_inserted, 0);
    assert_eq!(second.conversations_skipped, 1);
    assert_eq!(second.messages_inserted, 0);
    assert_eq!(second.messages_skipped, 2);
    assert_eq!(second.tool_calls_inserted, 0);
    assert_eq!(second.tool_calls_skipped, 1);
    assert_eq!(second.attachments_inserted, 0);
    assert_eq!(second.token_usage_inserted, 0);

    // Re-importing with one new message appends only the new message.
    let third = ImportRepo::bulk_import(&mut conn, &[sample_import(true)])?;
    assert_eq!(third.conversations_skipped, 1);
    assert_eq!(third.messages_inserted, 1);
    assert_eq!(third.messages_skipped, 2);

    // Verify provenance fields were preserved intact.
    let (provider, session_id, provenance, source_uri): (String, String, String, String) = conn
        .query_row(
            "SELECT provider, source_session_id, source_provenance, source_uri FROM conversations WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
    assert_eq!(provider, "claude-code");
    assert_eq!(session_id, "sess-xyz-001");
    assert_eq!(provenance, "claude-code-local-jsonl-v1");
    assert!(source_uri.ends_with("sess-xyz-001.jsonl"));

    // Invalid second entry in a batch must roll back the first entry too.
    let mut good = sample_import(false);
    good.source_session_id = "sess-should-rollback".to_owned();
    let mut bad = sample_import(false);
    bad.source_session_id = "   ".to_owned();
    assert!(ImportRepo::bulk_import(&mut conn, &[good, bad]).is_err());

    let count: i64 = conn.query_row("SELECT COUNT(*) FROM conversations", [], |r| r.get(0))?;
    assert_eq!(count, 1);
    Ok(())
}

#[tokio::test]
async fn worker_persists_data_across_reopens_on_temp_database() -> Result<()> {
    let temp = TempDb::new("persistence");
    let now = Utc.timestamp_millis_opt(1_700_000_000_000).unwrap();

    {
        let client = DatabaseClient::open(temp.path.clone())?;
        client
            .execute(move |conn| {
                ProjectRepo::create(conn, "Persistent", "Across restarts", now)?;
                SettingsRepo::set(conn, "ui.density", &json!("compact"), now)?;
                ImportRepo::bulk_import(conn, &[sample_import(false)])?;
                Ok(())
            })
            .await?;
    }

    let reopened = DatabaseClient::open(temp.path.clone())?;
    let (project_name, setting, msg_count) = reopened
        .execute(|conn| {
            let p = ProjectRepo::get(conn, 1)?.unwrap();
            let s = SettingsRepo::get(conn, "ui.density")?.unwrap();
            let msgs = MessageRepo::list_by_conversation(conn, 1)?;
            Ok((p.name, s.value, msgs.len()))
        })
        .await?;

    assert_eq!(project_name, "Persistent");
    assert_eq!(setting, json!("compact"));
    assert_eq!(msg_count, 2);
    Ok(())
}

#[test]
fn project_directory_matching_and_filters_do_not_merge_similar_names() -> Result<()> {
    let mut conn = Connection::open_in_memory()?;
    run_migrations(&mut conn)?;
    let t1 = Utc.timestamp_millis_opt(1_700_000_000_000).unwrap();
    let t2 = Utc.timestamp_millis_opt(1_700_000_100_000).unwrap();

    let app = ProjectRepo::create_with_path(&conn, "app", "Main app", Some("/dev/app/"), t1)?;
    let app_v2 =
        ProjectRepo::create_with_path(&conn, "app-v2", "Rewrite", Some("/dev/app-v2"), t2)?;
    let archived = ProjectRepo::create_with_path(&conn, "legacy", "Old", None, t1)?;
    ProjectRepo::set_archived(&conn, archived.id, true, t2)?;

    conn.execute(
        "INSERT INTO conversations (title, provider, updated_at) VALUES ('Fix bug', 'codex', ?1)",
        [t2.timestamp_millis()],
    )?;
    let conv_id = conn.last_insert_rowid();

    // Must match `/dev/app-v2/src` strictly on path boundary, NOT `/dev/app`!
    let matched = ProjectRepo::associate_by_working_directory(&conn, conv_id, "/dev/app-v2/src")?;
    assert_eq!(matched, Some(app_v2.id));

    // Unrelated directory matches nothing even if name is similar.
    assert_eq!(
        ProjectRepo::associate_by_working_directory(&conn, conv_id, "/other/app")?,
        None
    );

    let active_recent =
        ProjectRepo::list_summaries(&conn, "", ProjectFilter::Active, ProjectSort::Conversations)?;
    assert_eq!(active_recent.len(), 2);
    assert_eq!(active_recent[0].project.id, app_v2.id);
    assert_eq!(active_recent[0].conversation_count, 1);

    let only_archived =
        ProjectRepo::list_summaries(&conn, "", ProjectFilter::Archived, ProjectSort::Name)?;
    assert_eq!(only_archived.len(), 1);
    assert_eq!(only_archived[0].project.id, archived.id);

    let by_path = ProjectRepo::list_summaries(
        &conn,
        "/dev/app-v2",
        ProjectFilter::All,
        ProjectSort::Recent,
    )?;
    assert_eq!(by_path.len(), 1);
    assert_eq!(by_path[0].project.id, app_v2.id);

    // Deleting a project preserves the conversation (sets project_id = NULL).
    assert!(ProjectRepo::delete(&conn, app_v2.id)?);
    assert!(ProjectRepo::get(&conn, app.id)?.is_some());
    let project_id: Option<i64> = conn.query_row(
        "SELECT project_id FROM conversations WHERE id = ?1",
        [conv_id],
        |r| r.get(0),
    )?;
    assert_eq!(project_id, None);
    Ok(())
}

#[test]
fn conversation_repo_filters_bookmarks_details_and_exports() -> Result<()> {
    let mut conn = Connection::open_in_memory()?;
    run_migrations(&mut conn)?;

    ImportRepo::bulk_import(&mut conn, &[sample_import(false)])?;
    let conv_id = 1;

    ConversationRepo::set_bookmarked(&conn, conv_id, true)?;
    let filter = ConversationFilter {
        search: "migration".to_owned(),
        provider: Some("claude-code".to_owned()),
        bookmarked_only: true,
    };
    let (items, next) = ConversationRepo::list_filtered(&conn, &filter, None, 20)?;
    assert_eq!(next, None);
    assert_eq!(items.len(), 1);
    assert!(items[0].conversation.bookmarked);
    assert_eq!(items[0].message_count, 2);

    let detail = ConversationRepo::details(&conn, conv_id, 10, 0)?.unwrap();
    assert_eq!(detail.total_messages, 2);
    assert_eq!(detail.models, ["claude-sonnet"]);
    assert_eq!(detail.referenced_files, ["/local/schema.sql"]);
    assert_eq!(detail.tool_calls.len(), 1);

    let md = ConversationRepo::export_markdown(&conn, conv_id)?.unwrap();
    assert!(md.contains("SQLite Migration Review"));
    assert!(md.contains("Review migration plan"));

    let json_text = ConversationRepo::export_json(&conn, conv_id)?.unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&json_text)?;
    assert_eq!(parsed["provider"], "claude-code");
    assert_eq!(parsed["bookmarked"], true);
    assert_eq!(parsed["messages"].as_array().unwrap().len(), 2);
    Ok(())
}
