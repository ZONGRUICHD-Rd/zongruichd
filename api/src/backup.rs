//! Checks that a restored backup is complete.

use std::fs;
use std::path::Path;

use rusqlite::{Connection, OpenFlags};

use crate::security::sha256_hex;

const TABLES: &[&str] = &[
    "admin_users",
    "article_readers",
    "article_revisions",
    "articles",
    "comments",
    "gallery_images",
    "media",
    "projects",
    "site_profile",
    "site_visitors",
];

/// Returns the number of media files checked.
pub fn verify(database: &Path, media_dir: &Path) -> Result<usize, String> {
    let text = |error: rusqlite::Error| error.to_string();
    let db = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(text)?;
    let check: String = db.query_row("PRAGMA integrity_check", [], |row| row.get(0)).map_err(text)?;
    if check != "ok" {
        return Err(format!("integrity check failed: {check}"));
    }
    for table in TABLES {
        db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get::<_, i64>(0)).map_err(text)?;
    }
    let mut statement = db.prepare("SELECT path, sha256 FROM media").map_err(text)?;
    let rows = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))).map_err(text)?;
    let mut checked = 0;
    for row in rows {
        let (path, expected) = row.map_err(text)?;
        if path.starts_with('/') || path.split('/').any(|part| part == "..") {
            return Err(format!("unsafe media path: {path}"));
        }
        let bytes = fs::read(media_dir.join(&path)).map_err(|error| format!("{path}: {error}"))?;
        if sha256_hex(&bytes) != expected {
            return Err(format!("checksum does not match: {path}"));
        }
        checked += 1;
    }
    Ok(checked)
}
