use std::{fs, path::PathBuf, thread};

use rusqlite::Connection;
use tokio::sync::{mpsc, oneshot};

use crate::error::{DbError, DbResult};

use super::migrations::run_migrations;

const WORKER_QUEUE_CAPACITY: usize = 64;
const DATABASE_FILE: &str = "workspace.sqlite3";

type Job = Box<dyn FnOnce(&mut Connection) + Send + 'static>;

/// Platform-specific local database path (`dirs::data_dir()/Synapse/workspace.sqlite3`).
pub fn default_database_path() -> DbResult<PathBuf> {
    let dir = dirs::data_dir()
        .ok_or(DbError::DataDirUnavailable)?
        .join("Synapse");
    Ok(dir.join(DATABASE_FILE))
}

/// Handle to a dedicated OS thread that owns the sole SQLite connection.
#[derive(Clone)]
pub struct DatabaseClient {
    tx: mpsc::Sender<Job>,
}

impl DatabaseClient {
    pub fn open_default() -> DbResult<Self> {
        Self::open(default_database_path()?)
    }

    pub fn open(path: PathBuf) -> DbResult<Self> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }

        let (tx, mut rx) = mpsc::channel::<Job>(WORKER_QUEUE_CAPACITY);
        let (init_tx, init_rx) = std::sync::mpsc::sync_channel::<DbResult<()>>(1);
        let worker_path = path;

        thread::Builder::new()
            .name("synapse-db".to_owned())
            .spawn(move || {
                let mut conn = match Connection::open(&worker_path)
                    .map_err(DbError::from)
                    .and_then(|mut c| {
                        run_migrations(&mut c)?;
                        Ok(c)
                    }) {
                    Ok(conn) => {
                        let _ = init_tx.send(Ok(()));
                        conn
                    }
                    Err(err) => {
                        let _ = init_tx.send(Err(err));
                        return;
                    }
                };

                while let Some(job) = rx.blocking_recv() {
                    job(&mut conn);
                }
            })
            .map_err(DbError::Io)?;

        init_rx.recv().map_err(|_| {
            DbError::TaskFailed("database worker exited during startup".to_owned())
        })??;

        Ok(Self { tx })
    }

    pub async fn execute<T, F>(&self, op: F) -> DbResult<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> DbResult<T> + Send + 'static,
    {
        let (reply_tx, reply_rx) = oneshot::channel();
        let job: Job = Box::new(move |conn| {
            let _ = reply_tx.send(op(conn));
        });
        self.tx.send(job).await.map_err(|_| DbError::WorkerClosed)?;
        reply_rx.await.map_err(|_| DbError::WorkerClosed)?
    }
}
