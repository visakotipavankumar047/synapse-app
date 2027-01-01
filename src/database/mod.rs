use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension, Row};

#[cfg(test)]
use crate::models::ProjectPage;
use crate::{
    error::{DbError, DbResult},
    models::{Conversation, ConversationPage, OverviewData, Project},
};

pub mod migrations;
#[allow(dead_code)]
pub mod repositories;
pub mod worker;

#[allow(unused_imports)]
pub use migrations::{current_version, run_migrations, LATEST_VERSION};
#[allow(unused_imports)]
pub use repositories::{
    AttachmentRepo, ConversationRepo, ImportRepo, MemoryRepo, MessageRepo, ProjectRepo,
    ProviderRepo, SettingsRepo, SyncStateRepo, TokenUsageRepo, ToolCallRepo,
};
#[allow(unused_imports)]
pub use worker::{default_database_path, DatabaseClient};

pub const PROJECT_NAME_LIMIT: usize = 80;
pub const PROJECT_DESCRIPTION_LIMIT: usize = 240;

pub async fn worker_client() -> DbResult<DatabaseClient> {
    static WORKER: tokio::sync::OnceCell<DatabaseClient> = tokio::sync::OnceCell::const_new();
    let client = WORKER
        .get_or_try_init(|| async {
            tokio::task::spawn_blocking(DatabaseClient::open_default)
                .await
                .map_err(|error| DbError::TaskFailed(error.to_string()))?
        })
        .await?;
    Ok(client.clone())
}

#[cfg(test)]
fn initialize(db: &mut Connection) -> Result<()> {
    run_migrations(db)?;
    Ok(())
}

/// Runs a database closure on the dedicated Synapse SQLite worker thread.
pub async fn workspace<T: Send + 'static>(
    query: impl FnOnce(&mut Connection) -> Result<T> + Send + 'static,
) -> Result<T> {
    let client = worker_client().await?;
    client
        .execute(move |conn| {
            query(conn).map_err(|err| crate::error::DbError::TaskFailed(err.to_string()))
        })
        .await
        .map_err(Into::into)
}

pub fn overview(db: &mut Connection) -> Result<OverviewData> {
    let read = db.transaction()?;
    let project_count = read.query_row("SELECT COUNT(*) FROM projects", [], |row| row.get(0))?;
    let (conversation_count, recorded_tokens, conversations_with_tokens, last_import) = read
        .query_row(
            "SELECT COUNT(*), SUM(recorded_tokens), COUNT(recorded_tokens), MAX(imported_at)
             FROM conversations",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
    let mut activity_stmt = read.prepare(
        "SELECT strftime('%Y-%m-%d', updated_at / 1000, 'unixepoch') AS day, COUNT(*)
         FROM conversations
         WHERE updated_at >= (CAST(strftime('%s', 'now') AS INTEGER) - 365 * 86400) * 1000
         GROUP BY day
         ORDER BY day ASC",
    )?;
    let activity_days = activity_stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    Ok(OverviewData {
        project_count,
        conversation_count,
        connected: connected_providers(&read)?,
        recorded_tokens,
        conversations_with_tokens,
        last_import,
        projects: recent_projects(&read, 4)?,
        conversations: conversations(&read, None, 6)?.rows,
        activity_days,
    })
}

pub fn connected_providers(db: &Connection) -> Result<Vec<String>> {
    let mut statement = db.prepare(
        "SELECT provider FROM provider_connections WHERE connected = 1 ORDER BY provider",
    )?;
    let rows = statement.query_map([], |row| row.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn recent_projects(db: &Connection, limit: i64) -> Result<Vec<Project>> {
    let mut statement = db.prepare(
        "SELECT id, name, description, updated_at, root_path, archived
         FROM projects WHERE archived = 0 ORDER BY updated_at DESC, id DESC LIMIT ?1",
    )?;
    let rows = statement.query_map([limit], project_from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
pub fn projects(db: &Connection, before: Option<(i64, i64)>, limit: usize) -> Result<ProjectPage> {
    let (time, id) = before.unwrap_or((i64::MAX, i64::MAX));
    let mut statement = db.prepare(
        "SELECT id, name, description, updated_at, root_path, archived
         FROM projects
         WHERE (updated_at, id) < (?1, ?2)
         ORDER BY updated_at DESC, id DESC LIMIT ?3",
    )?;
    let mut rows = statement
        .query_map(params![time, id, limit as i64 + 1], project_from_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let next = if rows.len() > limit {
        rows.truncate(limit);
        rows.last().map(Project::cursor)
    } else {
        None
    };
    Ok(ProjectPage { rows, next })
}

pub fn project(db: &Connection, id: i64) -> Result<Option<Project>> {
    Ok(db
        .query_row(
            "SELECT id, name, description, updated_at, root_path, archived
             FROM projects WHERE id = ?1",
            [id],
            project_from_row,
        )
        .optional()?)
}

fn project_from_row(row: &Row<'_>) -> rusqlite::Result<Project> {
    Ok(Project {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        updated_at: row.get(3)?,
        root_path: row.get(4)?,
        archived: row.get::<_, i64>(5)? != 0,
    })
}

pub fn conversation(db: &Connection, id: i64) -> Result<Option<Conversation>> {
    Ok(db
        .query_row(
            "SELECT c.id, c.title, c.provider, p.name, c.updated_at, c.bookmarked
         FROM conversations c LEFT JOIN projects p ON p.id = c.project_id
         WHERE c.id = ?1",
            [id],
            conversation_from_row,
        )
        .optional()?)
}

pub fn search_workspace(db: &Connection, query: &str) -> Result<(Vec<Project>, Vec<Conversation>)> {
    const LIMIT: i64 = 6;
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }

    let mut projects = db.prepare(
        "SELECT id, name, description, updated_at, root_path, archived FROM projects
         WHERE instr(lower(name), ?1) > 0
            OR instr(lower(description), ?1) > 0
            OR instr(lower(COALESCE(root_path, '')), ?1) > 0
         ORDER BY updated_at DESC, id DESC LIMIT ?2",
    )?;
    let projects = projects
        .query_map(params![query, LIMIT], project_from_row)?
        .collect::<rusqlite::Result<_>>()?;

    let mut conversations = db.prepare(
        "SELECT c.id, c.title, c.provider, p.name, c.updated_at, c.bookmarked
         FROM conversations c LEFT JOIN projects p ON p.id = c.project_id
         WHERE instr(lower(c.title), ?1) > 0
            OR instr(lower(replace(c.provider, '-', ' ')), ?1) > 0
            OR instr(lower(p.name), ?1) > 0
         ORDER BY c.updated_at DESC, c.id DESC LIMIT ?2",
    )?;
    let conversations = conversations
        .query_map(params![query, LIMIT], conversation_from_row)?
        .collect::<rusqlite::Result<_>>()?;
    Ok((projects, conversations))
}

#[cfg(test)]
pub fn create_project(db: &Connection, name: &str, description: &str, now: i64) -> Result<()> {
    let name = name.trim();
    let description = description.trim();
    anyhow::ensure!(
        !name.is_empty() && name.chars().count() <= PROJECT_NAME_LIMIT,
        "Invalid project name"
    );
    anyhow::ensure!(
        description.chars().count() <= PROJECT_DESCRIPTION_LIMIT,
        "Project description is too long"
    );
    db.execute(
        "INSERT INTO projects (name, description, updated_at, created_at) VALUES (?1, ?2, ?3, ?3)",
        params![name, description, now],
    )?;
    Ok(())
}

pub fn conversations(
    db: &Connection,
    before: Option<(i64, i64)>,
    limit: usize,
) -> Result<ConversationPage> {
    let (time, id) = before.unwrap_or((i64::MAX, i64::MAX));
    let mut statement = db.prepare(
        "SELECT c.id, c.title, c.provider, p.name, c.updated_at, c.bookmarked
         FROM conversations c LEFT JOIN projects p ON p.id = c.project_id
         WHERE (c.updated_at, c.id) < (?1, ?2)
         ORDER BY c.updated_at DESC, c.id DESC LIMIT ?3",
    )?;
    let mut rows = statement
        .query_map(params![time, id, limit as i64 + 1], conversation_from_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let next = if rows.len() > limit {
        rows.truncate(limit);
        rows.last().map(Conversation::cursor)
    } else {
        None
    };
    Ok(ConversationPage { rows, next })
}

fn conversation_from_row(row: &Row<'_>) -> rusqlite::Result<Conversation> {
    Ok(Conversation {
        id: row.get(0)?,
        title: row.get(1)?,
        provider: row.get(2)?,
        project: row.get(3)?,
        updated_at: row.get(4)?,
        bookmarked: row.get::<_, i64>(5)? != 0,
    })
}

#[cfg(test)]
mod tests;
