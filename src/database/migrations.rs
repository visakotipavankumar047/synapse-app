use std::time::Duration;

use rusqlite::Connection;

use crate::error::{DbError, DbResult};

struct Migration {
    version: i64,
    name: &'static str,
    sql: &'static str,
}

const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "001_workspace",
        sql: include_str!("../../migrations/001_workspace.sql"),
    },
    Migration {
        version: 2,
        name: "002_persistence",
        sql: include_str!("../../migrations/002_persistence.sql"),
    },
    Migration {
        version: 3,
        name: "003_projects",
        sql: include_str!("../../migrations/003_projects.sql"),
    },
    Migration {
        version: 4,
        name: "004_conversations",
        sql: include_str!("../../migrations/004_conversations.sql"),
    },
];

#[allow(dead_code)]
pub const LATEST_VERSION: i64 = 4;

pub fn configure_connection(conn: &Connection) -> DbResult<()> {
    conn.busy_timeout(Duration::from_secs(3))?;
    conn.pragma_update(None, "foreign_keys", true)?;
    conn.execute_batch("PRAGMA journal_mode = WAL;")?;
    Ok(())
}

pub fn current_version(conn: &Connection) -> DbResult<i64> {
    Ok(conn.pragma_query_value(None, "user_version", |row| row.get(0))?)
}

pub fn run_migrations(conn: &mut Connection) -> DbResult<()> {
    configure_connection(conn)?;
    let applied = current_version(conn)?;
    for migration in MIGRATIONS {
        if applied < migration.version {
            conn.execute_batch(migration.sql)
                .map_err(|source| DbError::Migration {
                    version: migration.version,
                    name: migration.name,
                    source,
                })?;
        }
    }
    Ok(())
}
