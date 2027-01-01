use std::{fs, path::PathBuf, sync::Arc};

use chrono::Utc;
use uuid::Uuid;

use crate::database::{DatabaseClient, ProjectRepo, SyncStateRepo};

use super::{
    adapter::{
        AdapterError, AdapterResult, DiscoveredSource, ImportRequest, IntegrationStatus,
        ProviderAdapter, ProviderCapabilities,
    },
    canonical::CanonicalConversation,
    hash::sha256_hex,
    pipeline::{associate_imported_projects, run_import_bounded, DEFAULT_IMPORT_CONCURRENCY},
    registry::default_registry,
};

struct TempFixtureDir {
    path: PathBuf,
}

impl TempFixtureDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("synapse-adapter-{label}-{}", Uuid::new_v4()));
        fs::create_dir_all(&path).expect("create temp fixture dir");
        Self { path }
    }
}

impl Drop for TempFixtureDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct CustomTestAdapter;

impl ProviderAdapter for CustomTestAdapter {
    fn id(&self) -> &'static str {
        "custom-test"
    }

    fn display_name(&self) -> &'static str {
        "Custom Test Adapter"
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            file_import: true,
            ..Default::default()
        }
    }

    fn discover(&self, _authorized_roots: &[PathBuf]) -> AdapterResult<Vec<DiscoveredSource>> {
        Ok(Vec::new())
    }

    fn parse_source(&self, _request: &ImportRequest) -> AdapterResult<Vec<CanonicalConversation>> {
        Ok(Vec::new())
    }
}

#[test]
fn sha256_matches_nist_test_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn registry_supports_built_in_and_dynamic_adapters() {
    let mut registry = default_registry();
    for id in [
        "chatgpt",
        "codex",
        "claude-code",
        "claude",
        "gemini",
        "cursor",
    ] {
        let adapter = registry.get(id).expect("built-in adapter registered");
        assert_eq!(adapter.id(), id);
        assert_eq!(adapter.status(&[]), IntegrationStatus::NotConfigured);
    }
    registry.register(Arc::new(CustomTestAdapter));
    assert!(registry.get("custom-test").is_some());
    assert_eq!(registry.list().len(), 7);
}

#[test]
fn adapter_normalizes_synthetic_export_and_blocks_unauthorized_paths() {
    let authorized = TempFixtureDir::new("auth");
    let outside = TempFixtureDir::new("outside");
    let fixture_file = authorized.path.join("session.json");
    let outside_file = outside.path.join("secret.json");

    let synthetic = serde_json::json!({
        "session_id": "synthetic-sess-01",
        "title": "Synthetic Normalization Test",
        "working_directory": "/tmp/synapse-demo",
        "model": "demo-model-v1",
        "messages": [
            {
                "id": "m1",
                "role": "human",
                "content": "Run check",
                "attachments": [{
                    "kind": "file",
                    "name": "lib.rs",
                    "mime_type": "text/rust",
                    "byte_size": 128,
                    "storage_path": "/tmp/synapse-demo/src/lib.rs",
                    "content_sha256": null
                }]
            },
            {
                "id": "m2",
                "role": "assistant",
                "content": "Done.",
                "tool_calls": [{
                    "call_id": "tc1",
                    "tool_name": "cargo_check",
                    "arguments": { "all": true },
                    "started_at": null
                }],
                "tool_results": [{
                    "call_id": "tc1",
                    "output": { "exit_code": 0 },
                    "status": "succeeded",
                    "finished_at": null
                }],
                "token_usage": {
                    "model": "demo-model-v1",
                    "input_tokens": 20,
                    "output_tokens": 10,
                    "cached_tokens": 5,
                    "total_tokens": 35
                }
            }
        ]
    });
    fs::write(&fixture_file, synthetic.to_string()).expect("write synthetic fixture");
    fs::write(&outside_file, synthetic.to_string()).expect("write outside fixture");

    let registry = default_registry();
    let adapter = registry.get("claude-code").unwrap();

    let discovered = adapter.discover(&[authorized.path.clone()]).unwrap();
    assert_eq!(discovered.len(), 1);
    assert!(discovered[0].authorized);
    assert_eq!(
        adapter.status(&[authorized.path.clone()]),
        IntegrationStatus::Available { source_count: 1 }
    );

    let parsed = adapter
        .parse_source(&ImportRequest {
            source: discovered[0].clone(),
            authorized_root: Some(authorized.path.clone()),
            cursor: None,
            imported_by: "test".to_owned(),
        })
        .unwrap();
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].source_session_id, "synthetic-sess-01");
    assert_eq!(parsed[0].messages.len(), 2);
    assert_eq!(parsed[0].messages[0].role.as_str(), "user");
    assert_eq!(parsed[0].messages[0].attachments.len(), 1);
    assert_eq!(parsed[0].messages[1].tool_calls.len(), 1);
    assert_eq!(parsed[0].messages[1].tool_results.len(), 1);
    assert_eq!(
        adapter.project_hint(&parsed[0]).as_deref(),
        Some("/tmp/synapse-demo")
    );

    // Reject path escaping authorized root.
    let err = adapter
        .parse_source(&ImportRequest {
            source: DiscoveredSource {
                source_id: "escape".to_owned(),
                label: "secret.json".to_owned(),
                path: outside_file,
                byte_size: 10,
                modified_at: None,
                authorized: true,
            },
            authorized_root: Some(authorized.path.clone()),
            cursor: None,
            imported_by: "test".to_owned(),
        })
        .unwrap_err();
    assert!(matches!(err, AdapterError::Unauthorized(_)));
}

#[tokio::test]
async fn bounded_pipeline_imports_idempotently_and_tracks_sync_state() {
    let dir = TempFixtureDir::new("pipeline");
    let db_path = dir.path.join("test.sqlite3");
    let export_path = dir.path.join("export.jsonl");
    let project_dir = dir.path.join("repo");
    fs::create_dir_all(&project_dir).unwrap();

    let line = serde_json::json!({
        "session_id": "pipe-01",
        "title": "Pipeline Test Session",
        "working_directory": project_dir.to_string_lossy(),
        "messages": [
            { "id": "p1", "role": "user", "content": "Hello" },
            { "id": "p2", "role": "assistant", "content": "Hi there" }
        ]
    });
    fs::write(&export_path, format!("{line}\n")).unwrap();

    let db = DatabaseClient::open(db_path).unwrap();
    let proj_dir_str = project_dir.to_string_lossy().into_owned();
    db.execute(move |conn| {
        ProjectRepo::create_with_path(conn, "demo-repo", "Test", Some(&proj_dir_str), Utc::now())?;
        Ok(())
    })
    .await
    .unwrap();

    let registry = default_registry();
    let adapter = registry.get("codex").unwrap();
    let sources = adapter.discover(&[dir.path.clone()]).unwrap();
    let make_req = || ImportRequest {
        source: sources[0].clone(),
        authorized_root: Some(dir.path.clone()),
        cursor: None,
        imported_by: "unit-test".to_owned(),
    };

    let first = run_import_bounded(
        adapter.clone(),
        &db,
        vec![make_req()],
        DEFAULT_IMPORT_CONCURRENCY,
    )
    .await
    .unwrap();
    assert_eq!(first.conversations_inserted, 1);
    assert_eq!(first.messages_inserted, 2);

    let second = run_import_bounded(
        adapter.clone(),
        &db,
        vec![make_req()],
        DEFAULT_IMPORT_CONCURRENCY,
    )
    .await
    .unwrap();
    assert_eq!(second.conversations_inserted, 0);
    assert_eq!(second.conversations_skipped, 1);
    assert_eq!(second.messages_skipped, 2);

    let linked =
        associate_imported_projects(&db, vec![(1, project_dir.to_string_lossy().into_owned())])
            .await
            .unwrap();
    assert_eq!(linked, 1);

    let source_id = sources[0].source_id.clone();
    let sync = db
        .execute(move |conn| SyncStateRepo::get(conn, "codex", &source_id))
        .await
        .unwrap()
        .expect("sync state recorded");
    assert_eq!(sync.status.as_str(), "succeeded");
    assert!(sync.cursor.is_some());
}

#[test]
fn sync_detected_providers_updates_sqlite_from_local_presence() {
    use super::detect::{sync_detected_providers, DetectedTool};
    let mut conn = rusqlite::Connection::open_in_memory().unwrap();
    crate::database::run_migrations(&mut conn).unwrap();
    let sample = vec![
        DetectedTool {
            id: "codex",
            display_name: "Codex",
            installed: true,
            location: Some(PathBuf::from("/usr/local/bin/codex")),
            detail: "CLI",
        },
        DetectedTool {
            id: "gemini",
            display_name: "Gemini",
            installed: false,
            location: None,
            detail: "CLI",
        },
    ];
    sync_detected_providers(&conn, &sample).unwrap();
    let connected = crate::database::connected_providers(&conn).unwrap();
    assert_eq!(connected, ["codex"]);
    let gem = crate::database::ProviderRepo::get(&conn, "gemini")
        .unwrap()
        .unwrap();
    assert!(!gem.enabled);
}

#[test]
fn discover_finds_nested_json_and_jsonl_exports() {
    let dir = TempFixtureDir::new("nested");
    let nested = dir.path.join("2026").join("12").join("sessions");
    fs::create_dir_all(&nested).unwrap();
    fs::write(nested.join("chat.jsonl"), "{}\n").unwrap();
    fs::write(dir.path.join("ignored.txt"), "hello").unwrap();

    let registry = default_registry();
    let adapter = registry.get("codex").unwrap();
    let found = adapter.discover(std::slice::from_ref(&dir.path)).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].label, "chat.jsonl");
}
