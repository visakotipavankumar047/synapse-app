use std::{
    collections::HashSet,
    env, fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::Arc,
};

use chrono::{DateTime, Utc};
use tokio::task::JoinSet;

use crate::{
    database::{self, DatabaseClient, SyncStateRepo},
    models::SyncStatus,
};

use super::{
    adapter::{AdapterError, AdapterResult, DiscoveredSource, ImportRequest, ProviderAdapter},
    default_registry, native, run_import_bounded, DEFAULT_IMPORT_CONCURRENCY,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConversationSyncReport {
    pub checked: usize,
    pub processed: usize,
    pub unchanged: usize,
    pub conversations_added: usize,
    pub messages_added: usize,
    pub failures: usize,
}

#[derive(Clone, Copy)]
enum Store {
    Codex,
    ClaudeCode,
    Gemini,
    CursorTranscripts,
    CursorDatabase,
}

impl Store {
    fn provider(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::ClaudeCode => "claude-code",
            Self::Gemini => "gemini",
            Self::CursorTranscripts | Self::CursorDatabase => "cursor",
        }
    }

    fn matches(self, path: &Path) -> bool {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            return false;
        };
        let within = |folder| {
            path.components()
                .any(|component| component.as_os_str() == folder)
        };
        match self {
            Self::Codex => {
                name.starts_with("rollout-")
                    && (name.ends_with(".jsonl") || name.ends_with(".jsonl.zst"))
            }
            Self::ClaudeCode => {
                name.ends_with(".jsonl")
                    && (name.starts_with("agent-")
                        || path
                            .file_stem()
                            .and_then(|stem| stem.to_str())
                            .is_some_and(|stem| uuid::Uuid::parse_str(stem).is_ok()))
            }
            Self::Gemini => {
                within("chats")
                    && name.starts_with("session-")
                    && (name.ends_with(".json") || name.ends_with(".jsonl"))
            }
            Self::CursorTranscripts => within("agent-transcripts") && name.ends_with(".jsonl"),
            Self::CursorDatabase => false,
        }
    }
}

struct LocalSource {
    provider: &'static str,
    request: ImportRequest,
    fallback: Option<ImportRequest>,
}

fn defaults(home: &Path, cursor_data: Option<PathBuf>) -> Vec<(Store, PathBuf)> {
    let codex = env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".codex"));
    let claude = env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".claude"));
    let gemini_home = env::var_os("GEMINI_CLI_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.to_owned());
    let mut roots = vec![
        (Store::Codex, codex.join("sessions")),
        (Store::Codex, codex.join("archived_sessions")),
        (Store::ClaudeCode, claude.join("projects")),
        (Store::Gemini, gemini_home.join(".gemini/tmp")),
        (Store::Gemini, gemini_home.join(".cache/.gemini/tmp")),
        (Store::CursorTranscripts, home.join(".cursor/projects")),
    ];
    if let Some(data) = cursor_data {
        roots.push((
            Store::CursorDatabase,
            data.join("Cursor/User/globalStorage/state.vscdb"),
        ));
    }
    roots
}

fn request(
    provider: &'static str,
    root: &Path,
    path: PathBuf,
    source_id: String,
    metadata: &fs::Metadata,
) -> LocalSource {
    LocalSource {
        provider,
        fallback: None,
        request: ImportRequest {
            source: DiscoveredSource {
                source_id,
                label: path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                path,
                byte_size: metadata.len(),
                modified_at: metadata.modified().ok().map(DateTime::<Utc>::from),
                authorized: true,
            },
            authorized_root: Some(root.to_owned()),
            cursor: None,
            imported_by: "synapse-local-sync".to_owned(),
        },
    }
}

fn discover(roots: Vec<(Store, PathBuf)>) -> (Vec<LocalSource>, usize) {
    let mut sources = Vec::new();
    let mut seen = HashSet::new();
    let mut failures = 0;
    for (store, root) in roots {
        let root = match fs::canonicalize(root) {
            Ok(root) => root,
            Err(error) => {
                if error.kind() != ErrorKind::NotFound {
                    failures += 1;
                }
                continue;
            }
        };
        if matches!(store, Store::CursorDatabase) {
            match (fs::metadata(&root), native::cursor_composers(&root)) {
                (Ok(metadata), Ok(ids)) => {
                    let mut wal = root.as_os_str().to_owned();
                    wal.push("-wal");
                    let wal = fs::metadata(PathBuf::from(wal)).ok();
                    for id in ids {
                        let key = format!("{}{id}", native::CURSOR_DB_PREFIX);
                        if seen.insert(key.clone()) {
                            let mut source =
                                request(store.provider(), &root, root.clone(), key, &metadata);
                            if let Some(wal) = &wal {
                                let marker = &mut source.request.source;
                                marker.byte_size = marker.byte_size.saturating_add(wal.len());
                                marker.modified_at = marker
                                    .modified_at
                                    .max(wal.modified().ok().map(DateTime::<Utc>::from));
                            }
                            sources.push(source);
                        }
                    }
                }
                _ => failures += 1,
            }
            continue;
        }

        let mut directories = vec![root.clone()];
        while let Some(directory) = directories.pop() {
            let entries = match fs::read_dir(&directory) {
                Ok(entries) => entries,
                Err(_) => {
                    failures += 1;
                    continue;
                }
            };
            for entry in entries {
                let Ok(entry) = entry else {
                    failures += 1;
                    continue;
                };
                let Ok(kind) = entry.file_type() else {
                    failures += 1;
                    continue;
                };
                let path = entry.path();
                if kind.is_dir() {
                    directories.push(path);
                } else if kind.is_file() && store.matches(&path) {
                    let key = format!("native:{}:{}", store.provider(), path.display());
                    if seen.insert(key.clone()) {
                        let Ok(metadata) = entry.metadata() else {
                            failures += 1;
                            continue;
                        };
                        sources.push(request(store.provider(), &root, path, key, &metadata));
                    }
                }
            }
        }
    }
    // A Cursor session can exist in both stores. Try the JSONL transcript if the
    // corresponding Composer record has no readable messages.
    let composer_ids = sources
        .iter()
        .filter_map(|item| {
            item.request
                .source
                .source_id
                .strip_prefix(native::CURSOR_DB_PREFIX)
                .map(str::to_owned)
        })
        .collect::<HashSet<_>>();
    let mut fallbacks = std::collections::HashMap::new();
    sources.retain(|item| {
        if item.provider == "cursor"
            && !item
                .request
                .source
                .source_id
                .starts_with(native::CURSOR_DB_PREFIX)
        {
            if let Some(id) = item
                .request
                .source
                .path
                .file_stem()
                .and_then(|name| name.to_str())
            {
                if composer_ids.contains(id) {
                    fallbacks.insert(id.to_owned(), item.request.clone());
                    return false;
                }
            }
        }
        true
    });
    for item in &mut sources {
        if let Some(id) = item
            .request
            .source
            .source_id
            .strip_prefix(native::CURSOR_DB_PREFIX)
        {
            item.fallback = fallbacks.remove(id);
        }
    }
    (sources, failures)
}

pub async fn sync_local() -> AdapterResult<ConversationSyncReport> {
    let home = dirs::home_dir()
        .ok_or_else(|| AdapterError::Persistence("home folder unavailable".to_owned()))?;
    let data = if cfg!(target_os = "linux") {
        dirs::config_dir()
    } else {
        dirs::data_dir()
    };
    let client = database::worker_client()
        .await
        .map_err(|error| AdapterError::Persistence(error.to_string()))?;
    let (sources, failures) = tokio::task::spawn_blocking(move || discover(defaults(&home, data)))
        .await
        .map_err(|error| AdapterError::Persistence(error.to_string()))?;
    Ok(sync_sources(&client, sources, failures).await)
}

async fn sync_sources(
    client: &DatabaseClient,
    sources: Vec<LocalSource>,
    failures: usize,
) -> ConversationSyncReport {
    let mut summary = ConversationSyncReport {
        checked: sources.len(),
        failures,
        ..Default::default()
    };
    let registry = default_registry();
    let mut work = sources.into_iter();
    let mut active = JoinSet::new();
    loop {
        while active.len() < DEFAULT_IMPORT_CONCURRENCY {
            let Some(source) = work.next() else { break };
            let Some(adapter) = registry.get(source.provider) else {
                summary.failures += 1;
                continue;
            };
            let client = client.clone();
            active.spawn(async move {
                let result = sync_source(Arc::clone(&adapter), &client, source.request).await;
                match (result, source.fallback) {
                    (Err(_), Some(fallback)) => sync_source(adapter, &client, fallback).await,
                    (result, _) => result,
                }
            });
        }
        match active.join_next().await {
            Some(Ok(Ok(Some(report)))) => {
                summary.processed += 1;
                summary.conversations_added += report.conversations_inserted;
                summary.messages_added += report.messages_inserted;
            }
            Some(Ok(Ok(None))) => summary.unchanged += 1,
            Some(Ok(Err(error))) => {
                tracing::warn!(%error, "Conversation source could not be imported");
                summary.failures += 1;
            }
            Some(Err(error)) => {
                tracing::warn!(%error, "Conversation import task did not complete");
                summary.failures += 1;
            }
            None => break,
        }
    }
    summary
}

pub(super) fn file_cursor(request: &ImportRequest) -> Option<String> {
    Some(format!(
        "file:{}:{}",
        request.source.byte_size,
        request.source.modified_at?.to_rfc3339()
    ))
}

async fn sync_source(
    adapter: Arc<dyn ProviderAdapter>,
    client: &DatabaseClient,
    request: ImportRequest,
) -> AdapterResult<Option<crate::models::ImportReport>> {
    if let Some(cursor) = file_cursor(&request) {
        let source = request.source.source_id.clone();
        let provider = adapter.id();
        let unchanged = client
            .execute(move |db| {
                Ok(
                    SyncStateRepo::get(db, provider, &source)?.is_some_and(|state| {
                        state.status == SyncStatus::Succeeded
                            && state.cursor.as_deref() == Some(cursor.as_str())
                    }),
                )
            })
            .await
            .map_err(|error| AdapterError::Persistence(error.to_string()))?;
        if unchanged {
            return Ok(None);
        }
    }
    run_import_bounded(adapter, client, vec![request], 1)
        .await
        .map(Some)
}

pub fn export_request(provider: &str, path: PathBuf) -> AdapterResult<ImportRequest> {
    let path = fs::canonicalize(path)?;
    let metadata = fs::metadata(&path)?;
    if !metadata.is_file() {
        return Err(AdapterError::UnsupportedFormat(
            "select an export file".to_owned(),
        ));
    }
    let id = format!("export:{provider}:{}", path.display());
    Ok(request("export", &path, path.clone(), id, &metadata).request)
}

pub async fn sync_exports(
    provider: String,
    paths: Vec<PathBuf>,
) -> AdapterResult<ConversationSyncReport> {
    let client = database::worker_client()
        .await
        .map_err(|error| AdapterError::Persistence(error.to_string()))?;
    let (sources, failures) = tokio::task::spawn_blocking(move || {
        let registry = default_registry();
        let adapter = registry
            .get(&provider)
            .ok_or(AdapterError::ProviderNotFound(provider))?;
        let mut sources = Vec::new();
        let mut failures = 0;
        for path in paths {
            match export_request(adapter.id(), path) {
                Ok(request) => sources.push(LocalSource {
                    provider: adapter.id(),
                    request,
                    fallback: None,
                }),
                Err(_) => failures += 1,
            }
        }
        Ok::<_, AdapterError>((sources, failures))
    })
    .await
    .map_err(|error| AdapterError::Persistence(error.to_string()))??;
    Ok(sync_sources(&client, sources, failures).await)
}

#[cfg(test)]
mod tests {
    use std::{fs::File, io::Write};

    use super::*;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("synapse-sync-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn write(&self, name: &str, text: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            path
        }

        fn client(&self) -> DatabaseClient {
            DatabaseClient::open(self.0.join("workspace.sqlite3")).unwrap()
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    async fn syncs_native_histories_and_keeps_going_after_a_bad_file() {
        let fixture = Fixture::new();
        let codex = fixture.write("codex/rollout-plain.jsonl", concat!(
            r#"{"type":"session_meta","timestamp":"2030-01-01T12:00:00Z","payload":{"id":"codex-live","cwd":"/example"}}"#, "\n",
            r#"{"type":"event_msg","timestamp":"2030-01-01T12:00:01Z","payload":{"type":"user_message","message":"Codex prompt"}}"#, "\n",
            r#"{"type":"response_item","timestamp":"2030-01-01T12:00:01Z","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Codex prompt"}]}}"#, "\n",
            r#"{"type":"response_item","timestamp":"2030-01-01T12:00:02Z","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Codex reply"}]}}"#, "\n",
        ));
        fixture.write("codex/rollout-broken.jsonl", "not a record\n");
        let archived = fixture.write("archived/rollout-compressed.jsonl.zst", "");
        fs::write(&archived, zstd::stream::encode_all(concat!(
            r#"{"type":"session_meta","payload":{"id":"codex-archived"}}"#, "\n",
            r#"{"type":"event_msg","payload":{"type":"user_message","message":"Archived prompt"}}"#, "\n",
        ).as_bytes(), 1).unwrap()).unwrap();
        fixture.write("claude/project/4dab4f89-4957-4cb2-b141-db8dc0462ab3.jsonl", concat!(
            r#"{"type":"user","sessionId":"claude-local","uuid":"claude-1","message":{"role":"user","content":"Claude prompt"}}"#, "\n",
            r#"{"type":"assistant","uuid":"claude-2","message":{"role":"assistant","content":[{"type":"text","text":"Claude reply"}]}}"#, "\n",
        ));
        fixture.write("gemini/project/chats/session-legacy.json",
            r#"{"sessionId":"gemini-legacy","messages":[{"id":"g1","type":"user","content":"Gemini prompt"},{"id":"g2","type":"gemini","content":[{"text":"Gemini reply"}]}]}"#);
        fixture.write(
            "gemini/project/chats/session-current.jsonl",
            concat!(
                r#"{"sessionId":"gemini-current","projectHash":"example"}"#,
                "\n",
                r#"{"id":"g3","type":"user","content":[{"text":"Original prompt"}]}"#,
                "\n",
                r#"{"$patch":{"updates":[{"id":"g3","content":[{"text":"Edited prompt"}]}]}}"#,
                "\n",
                r#"{"id":"g4","type":"model","content":"Current Gemini reply"}"#,
                "\n",
            ),
        );
        fixture.write("gemini/project/checkpoints/session-ignore.json",
            r#"{"sessionId":"ignored","messages":[{"id":"g0","type":"user","content":"Ignore this checkpoint"}]}"#);
        fixture.write(
            "cursor/project/agent-transcripts/fallback/fallback.jsonl",
            r#"{"role":"user","message":{"content":[{"type":"text","text":"Cursor fallback"}]}}"#,
        );
        fixture.write("cursor/project/agent-transcripts/db-session/db-session.jsonl",
            r#"{"role":"user","message":{"content":[{"type":"text","text":"Duplicate Cursor transcript"}]}}"#);
        let cursor_db = fixture.0.join("cursor.vscdb");
        {
            let connection = rusqlite::Connection::open(&cursor_db).unwrap();
            connection.execute_batch(
                r#"CREATE TABLE cursorDiskKV (key TEXT PRIMARY KEY, value TEXT);
                 INSERT INTO cursorDiskKV VALUES
                 ('composerData:db-session','{"name":"Cursor DB","fullConversationHeadersOnly":[{"bubbleId":"b1"}]}'),
                 ('bubbleId:db-session:b1','{"type":1,"text":"Cursor DB prompt"}'),
                 ('composerData:fallback','{"name":"Cursor without bubbles"}');"#
            ).unwrap();
        }
        let roots = vec![
            (Store::Codex, fixture.0.join("codex")),
            (Store::Codex, fixture.0.join("archived")),
            (Store::ClaudeCode, fixture.0.join("claude")),
            (Store::Gemini, fixture.0.join("gemini")),
            (Store::CursorTranscripts, fixture.0.join("cursor")),
            (Store::CursorDatabase, cursor_db),
        ];
        let client = fixture.client();
        let (sources, failures) = discover(roots.clone());
        let first = sync_sources(&client, sources, failures).await;
        assert_eq!(first.checked, 8);
        assert_eq!(first.failures, 1);
        assert_eq!(first.conversations_added, 7);
        assert_eq!(first.messages_added, 11);

        fs::OpenOptions::new().append(true).open(codex).unwrap().write_all(
            concat!(r#"{"type":"event_msg","timestamp":"2030-01-02T12:00:01Z","payload":{"type":"user_message","message":"Another turn"}}"#,"\n").as_bytes()
        ).unwrap();
        let (sources, failures) = discover(roots);
        let second = sync_sources(&client, sources, failures).await;
        assert_eq!(second.unchanged, 6);
        assert_eq!(second.conversations_added, 0);
        assert_eq!(second.messages_added, 1);
        assert_eq!(second.failures, 1);

        let records = client
            .execute(|db| {
                let mut query = db.prepare("SELECT content FROM messages ORDER BY content")?;
                let rows = query.query_map([], |row| row.get::<_, String>(0))?;
                Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
            })
            .await
            .unwrap();
        assert!(records.contains(&"Edited prompt".to_owned()));
        assert!(records.contains(&"Another turn".to_owned()));
        assert!(!records
            .iter()
            .any(|text| text.contains("Duplicate") || text.contains("checkpoint")));
    }

    #[test]
    fn discovers_more_than_the_old_folder_limit() {
        let fixture = Fixture::new();
        for id in 0..510 {
            fixture.write(&format!("sessions/day-{id}/rollout-{id}.jsonl"), "");
        }
        let (sources, failures) = discover(vec![(Store::Codex, fixture.0.join("sessions"))]);
        assert_eq!(sources.len(), 510);
        assert_eq!(failures, 0);
    }

    #[tokio::test]
    async fn imports_native_account_exports_without_extracting_the_archive() {
        let fixture = Fixture::new();
        let chatgpt = fixture.0.join("chatgpt.zip");
        let mut archive = zip::ZipWriter::new(File::create(&chatgpt).unwrap());
        archive
            .start_file(
                "conversations-000.json",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
        archive.write_all(br#"[{"id":"chat-1","title":"ChatGPT session","current_node":"answer","mapping":{"prompt":{"message":{"author":{"role":"user"},"content":{"parts":["A question"]}}},"answer":{"parent":"prompt","message":{"author":{"role":"assistant"},"content":{"parts":["An answer"]}}},"other":{"parent":"prompt","message":{"author":{"role":"assistant"},"content":{"parts":["Unused alternative"]}}}}}]"#).unwrap();
        archive
            .start_file("user.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        archive.write_all(b"not conversation data").unwrap();
        archive.finish().unwrap();
        let claude = fixture.write("claude.json", r#"[{"uuid":"claude-cloud","name":"Claude account chat","chat_messages":[{"uuid":"1","sender":"human","text":"Hello"},{"uuid":"2","sender":"assistant","content":[{"type":"text","text":"Hi"}]}]}]"#);
        let client = fixture.client();
        let registry = default_registry();
        for (provider, path) in [("chatgpt", chatgpt), ("claude", claude)] {
            let report = sync_source(
                registry.get(provider).unwrap(),
                &client,
                export_request(provider, path).unwrap(),
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(report.conversations_inserted, 1);
            assert_eq!(report.messages_inserted, 2);
        }
        assert!(!fixture.0.join("user.json").exists());
        assert!(!fixture.0.join("conversations-000.json").exists());
    }
}
