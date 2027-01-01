use std::sync::Arc;

use chrono::Utc;
use tokio::sync::Semaphore;

use crate::{
    database::{DatabaseClient, ImportRepo, ProjectRepo},
    models::{ImportReport, SyncStateRecord, SyncStatus},
};

use super::{
    adapter::{AdapterError, AdapterResult, ImportRequest, ProviderAdapter},
    hash::sha256_hex,
};

pub const DEFAULT_IMPORT_CONCURRENCY: usize = 2;

/// Bounded asynchronous import pipeline that keeps provider parsing separate
/// from SQLite repositories and Dioxus UI components.
pub async fn run_import_bounded(
    adapter: Arc<dyn ProviderAdapter>,
    db: &DatabaseClient,
    requests: Vec<ImportRequest>,
    max_concurrency: usize,
) -> AdapterResult<ImportReport> {
    let permits = max_concurrency.max(1);
    let semaphore = Arc::new(Semaphore::new(permits));
    let mut handles = Vec::with_capacity(requests.len());

    for request in requests {
        if !request.source.authorized {
            return Err(AdapterError::Unauthorized(format!(
                "source '{}' is not user-authorized",
                request.source.path.display()
            )));
        }
        let permit = semaphore
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| AdapterError::Persistence("import semaphore closed".to_owned()))?;
        let adapter = Arc::clone(&adapter);
        handles.push(tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let parsed = adapter.parse_source(&request)?;
            Ok::<_, AdapterError>((adapter, request, parsed))
        }));
    }

    let mut total_report = ImportReport::default();

    for handle in handles {
        let (adapter, request, canonical_batch) = handle
            .await
            .map_err(|err| AdapterError::Persistence(format!("import task panicked: {err}")))??;

        let now = Utc::now();
        let source_id = request.source.source_id.clone();
        let provider_id = adapter.id().to_owned();
        let imported_by = request.imported_by.clone();
        let cursor = super::sync::file_cursor(&request);

        let mut seen_hashes = std::collections::HashSet::new();
        let mut unique_items = Vec::with_capacity(canonical_batch.len());
        for conv in canonical_batch {
            let hash = conv.content_hash();
            if seen_hashes.insert(hash) {
                let project_hint = adapter.project_hint(&conv);
                unique_items.push((conv, project_hint));
            }
        }

        let batch_report = db
            .execute(move |conn| {
                let imported = unique_items
                    .into_iter()
                    .map(|(conv, hint)| {
                        let project_id = match hint {
                            Some(path) => ProjectRepo::matching_project_by_directory(conn, &path)?,
                            None => None,
                        };
                        Ok(conv.into_imported(project_id, &imported_by, now))
                    })
                    .collect::<crate::error::DbResult<Vec<_>>>()?;

                // Update incremental sync state atomically after successful import.
                let cursor_hash = cursor.unwrap_or_else(|| {
                    sha256_hex(
                        format!("{provider_id}|{source_id}|{}", now.timestamp_millis()).as_bytes(),
                    )
                });
                let sync_record = SyncStateRecord {
                    id: format!("{provider_id}:{source_id}"),
                    provider: provider_id,
                    source_key: source_id,
                    cursor: Some(cursor_hash),
                    last_synced_at: Some(now),
                    status: SyncStatus::Succeeded,
                    last_error: None,
                    updated_at: now,
                };
                ImportRepo::bulk_import_with_sync(conn, &imported, Some(&sync_record))
            })
            .await
            .map_err(|err| AdapterError::Persistence(err.to_string()))?;

        total_report.conversations_inserted += batch_report.conversations_inserted;
        total_report.conversations_skipped += batch_report.conversations_skipped;
        total_report.messages_inserted += batch_report.messages_inserted;
        total_report.messages_skipped += batch_report.messages_skipped;
        total_report.attachments_inserted += batch_report.attachments_inserted;
        total_report.tool_calls_inserted += batch_report.tool_calls_inserted;
        total_report.tool_calls_skipped += batch_report.tool_calls_skipped;
        total_report.token_usage_inserted += batch_report.token_usage_inserted;
    }

    Ok(total_report)
}

/// Associates imported conversations with projects strictly by verified working-directory metadata.
pub async fn associate_imported_projects(
    db: &DatabaseClient,
    pairs: Vec<(i64, String)>,
) -> AdapterResult<usize> {
    db.execute(move |conn| {
        let mut linked = 0usize;
        for (conv_id, working_dir) in pairs {
            if ProjectRepo::associate_by_working_directory(conn, conv_id, &working_dir)?.is_some() {
                linked += 1;
            }
        }
        Ok(linked)
    })
    .await
    .map_err(|err| AdapterError::Persistence(err.to_string()))
}
