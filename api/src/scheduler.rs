//! Work that happens by the clock.

use chrono::Duration;
use rusqlite::{Connection, params};
use serde_json::json;

use crate::db::Db;
use crate::error::ApiResult;
use crate::services::{Article, audit};
use crate::time::Ts;

/// Publishes articles whose time has come, and forgets where old comments
/// came from. Returns how many articles were published.
pub fn run_due(db: &Connection) -> ApiResult<usize> {
    let now = Ts::now();
    let due = Article::query(
        db,
        "WHERE a.status = 'scheduled' AND a.scheduled_at IS NOT NULL AND a.scheduled_at <= ?1",
        &[&now],
    )?;
    let count = due.len();
    for mut article in due {
        article.status = "published".into();
        article.published_at = article.published_at.or(Some(now));
        article.scheduled_at = None;
        article.revision += 1;
        article.updated_at = now;
        article.save(db)?;
        article.keep_revision(db, "scheduled-publish")?;
        let details = json!({ "revision": article.revision });
        audit(db, "article.scheduled-publish", "article", Some(&article.id), details)?;
    }
    db.execute(
        "UPDATE comments SET source_hash = NULL WHERE source_hash IS NOT NULL AND created_at < ?1",
        params![now.minus(Duration::hours(48))],
    )?;
    Ok(count)
}

pub async fn run_forever(db: Db) {
    let mut timer = tokio::time::interval(std::time::Duration::from_secs(30));
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        timer.tick().await;
        match db.write(|db| run_due(db)).await {
            Ok(0) => {}
            Ok(count) => tracing::info!("published {count} scheduled article(s)"),
            Err(error) => tracing::error!("scheduled work failed: {}", error.detail),
        }
    }
}
