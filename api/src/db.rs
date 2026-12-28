//! SQLite access: a small connection pool, and the schema.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior};

use crate::error::{ApiError, ApiResult};

/// The tables at version 1; the steps in `migrate` bring them up to date.
const SCHEMA: &str = include_str!("schema.sql");
/// Stored in SQLite's `user_version`. Add a step to `migrate` when it grows.
const SCHEMA_VERSION: i64 = 4;
/// The last Alembic revision of the Python backend; its tables are the same
/// as `schema.sql`, plus a `galgames` table this version neither reads nor
/// touches.
const PYTHON_HEAD: &str = "0009_v2_local_auth_and_content";
const MAX_IDLE: usize = 8;

#[derive(Clone)]
pub struct Db(Arc<Inner>);

struct Inner {
    path: PathBuf,
    idle: Mutex<Vec<Connection>>,
}

fn connect(path: &Path) -> rusqlite::Result<Connection> {
    let connection = Connection::open(path)?;
    connection.busy_timeout(Duration::from_secs(5))?;
    connection.pragma_update(None, "journal_mode", "WAL")?;
    connection.pragma_update(None, "synchronous", "NORMAL")?;
    connection.pragma_update(None, "foreign_keys", true)?;
    connection.set_prepared_statement_cache_capacity(64);
    Ok(connection)
}

impl Db {
    /// Opens the database and brings its schema up to date.
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
        }
        let mut connection = connect(path).map_err(|error| format!("{}: {error}", path.display()))?;
        migrate(&mut connection)?;
        Ok(Db(Arc::new(Inner { path: path.to_owned(), idle: Mutex::new(vec![connection]) })))
    }

    pub fn with<T>(&self, work: impl FnOnce(&mut Connection) -> ApiResult<T>) -> ApiResult<T> {
        let idle = self.0.idle.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).pop();
        let mut connection = match idle {
            Some(connection) => connection,
            None => connect(&self.0.path)?,
        };
        let result = work(&mut connection);
        let mut idle = self.0.idle.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if idle.len() < MAX_IDLE {
            idle.push(connection);
        }
        result
    }

    /// Runs `work` in a write transaction: committed on `Ok`, undone on `Err`.
    pub fn write_blocking<T>(&self, work: impl FnOnce(&Transaction) -> ApiResult<T>) -> ApiResult<T> {
        self.with(|connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let value = work(&transaction)?;
            transaction.commit()?;
            Ok(value)
        })
    }

    pub async fn read<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Connection) -> ApiResult<T> + Send + 'static,
    ) -> ApiResult<T> {
        let db = self.clone();
        blocking(move || db.with(|connection| work(connection))).await
    }

    pub async fn write<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Transaction) -> ApiResult<T> + Send + 'static,
    ) -> ApiResult<T> {
        let db = self.clone();
        blocking(move || db.write_blocking(work)).await
    }
}

/// Runs work that blocks (SQLite, hashing, image encoding) off the async
/// threads.
pub async fn blocking<T: Send + 'static>(work: impl FnOnce() -> ApiResult<T> + Send + 'static) -> ApiResult<T> {
    match tokio::task::spawn_blocking(work).await {
        Ok(result) => result,
        Err(error) => Err(ApiError::internal(error)),
    }
}

fn has_table(connection: &Connection, name: &str) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [name],
        |row| row.get(0),
    )
}

fn migrate(connection: &mut Connection) -> Result<(), String> {
    let text = |error: rusqlite::Error| error.to_string();
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(text)?;
    let version: i64 = transaction.query_row("PRAGMA user_version", [], |row| row.get(0)).map_err(text)?;
    if version == SCHEMA_VERSION {
        return Ok(());
    }
    if version > SCHEMA_VERSION {
        return Err(format!("the database is at schema {version}, newer than this program ({SCHEMA_VERSION})"));
    }
    if version == 0 {
        create(&transaction)?;
    }
    if version < 2 {
        transaction
            .execute_batch("ALTER TABLE projects ADD COLUMN translations_json TEXT NOT NULL DEFAULT '{}'")
            .map_err(text)?;
    }
    if version < 3 {
        transaction.execute_batch(include_str!("monitors.sql")).map_err(text)?;
    }
    if version < 4 {
        transaction.execute_batch(include_str!("github.sql")).map_err(text)?;
    }
    transaction.pragma_update(None, "user_version", SCHEMA_VERSION).map_err(text)?;
    transaction.commit().map_err(text)
}

/// Version 1: a new database, or the one the Python backend left behind.
fn create(transaction: &Transaction) -> Result<(), String> {
    let text = |error: rusqlite::Error| error.to_string();
    if has_table(transaction, "articles").map_err(text)? {
        let previous: Option<String> = if has_table(transaction, "alembic_version").map_err(text)? {
            transaction
                .query_row("SELECT version_num FROM alembic_version", [], |row| row.get(0))
                .optional()
                .map_err(text)?
        } else {
            None
        };
        if previous.as_deref() != Some(PYTHON_HEAD) {
            return Err(format!(
                "expected a database from the Python backend at revision {PYTHON_HEAD}, found {previous:?}"
            ));
        }
    } else {
        transaction.execute_batch(SCHEMA).map_err(text)?;
    }
    Ok(())
}

/// Writes a consistent copy of a live database and checks it.
pub fn snapshot(source: &Path, target: &Path) -> Result<(), String> {
    let text = |error: rusqlite::Error| error.to_string();
    let source = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(text)?;
    source.busy_timeout(Duration::from_secs(30)).map_err(text)?;
    let mut copy = Connection::open(target).map_err(text)?;
    rusqlite::backup::Backup::new(&source, &mut copy)
        .and_then(|backup| backup.run_to_completion(1000, Duration::from_millis(5), None))
        .map_err(text)?;
    let check: String = copy.query_row("PRAGMA integrity_check", [], |row| row.get(0)).map_err(text)?;
    if check == "ok" { Ok(()) } else { Err(format!("integrity check failed: {check}")) }
}
