//! Unique visitor and reader counts.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use rusqlite::{Connection, params};
use serde_json::{Value, json};

use crate::AppState;
use crate::error::ApiResult;
use crate::extract::Address;
use crate::security;
use crate::services::Article;

// These go into the visitor digests. Changing them would count everyone again.
const SITE_CONTEXT: &str = "statistics:site:v1";

fn article_context(id: &str) -> String {
    format!("statistics:article:{id}:v1")
}

fn hash(state: &AppState, headers: &HeaderMap, address: &str, context: &str) -> Option<String> {
    if security::counts_as_visit(headers, &state.settings) {
        security::visitor_hash(address, &state.settings, context)
    } else {
        None
    }
}

/// `counted` is whether this visitor is among them (when reading) or was just
/// added (when recording).
fn reply(visitors: i64, counted: bool, state: &AppState) -> Json<Value> {
    Json(json!({
        "uniqueVisitors": visitors,
        "counted": counted,
        "since": state.settings.statistics_started_at,
    }))
}

fn add_site_visitor(db: &Connection, hash: &str) -> ApiResult<bool> {
    Ok(db.execute("INSERT OR IGNORE INTO site_visitors (visitor_hash) VALUES (?1)", [hash])? == 1)
}

fn site_count(db: &Connection, hash: Option<&str>) -> ApiResult<(i64, bool)> {
    Ok(db.query_row(
        "SELECT (SELECT COUNT(*) FROM site_visitors), EXISTS (SELECT 1 FROM site_visitors WHERE visitor_hash = ?1)",
        [hash],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?)
}

fn reader_count(db: &Connection, article: &str, hash: Option<&str>) -> ApiResult<(i64, bool)> {
    Ok(db.query_row(
        "SELECT COUNT(*), COALESCE(MAX(visitor_hash = ?2), 0) FROM article_readers WHERE article_id = ?1",
        params![article, hash],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?)
}

pub async fn site(
    State(state): State<AppState>,
    Address(address): Address,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let hash = hash(&state, &headers, &address, SITE_CONTEXT);
    let (visitors, counted) = state.db.read(move |db| site_count(db, hash.as_deref())).await?;
    Ok(reply(visitors, counted, &state))
}

pub async fn record_site(
    State(state): State<AppState>,
    Address(address): Address,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let hash = hash(&state, &headers, &address, SITE_CONTEXT);
    let (visitors, known) = {
        let hash = hash.clone();
        state.db.read(move |db| site_count(db, hash.as_deref())).await?
    };
    // Most visits are repeat visits; those need no write.
    let Some(hash) = hash.filter(|_| !known) else { return Ok(reply(visitors, false, &state)) };
    let (visitors, added) = state
        .db
        .write(move |db| {
            let added = add_site_visitor(db, &hash)?;
            Ok((site_count(db, None)?.0, added))
        })
        .await?;
    Ok(reply(visitors, added, &state))
}

pub async fn article(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Address(address): Address,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let shared = state.clone();
    let (visitors, counted) = state
        .db
        .read(move |db| {
            let id = Article::published(db, &slug)?.id;
            reader_count(db, &id, hash(&shared, &headers, &address, &article_context(&id)).as_deref())
        })
        .await?;
    Ok(reply(visitors, counted, &state))
}

pub async fn record_article(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Address(address): Address,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let shared = state.clone();
    let (visitors, added) = state
        .db
        .write(move |db| {
            let id = Article::published(db, &slug)?.id;
            let site = hash(&shared, &headers, &address, SITE_CONTEXT);
            let reader = hash(&shared, &headers, &address, &article_context(&id));
            let mut added = false;
            if let (Some(site), Some(reader)) = (site, reader) {
                add_site_visitor(db, &site)?;
                added = db.execute(
                    "INSERT OR IGNORE INTO article_readers (article_id, visitor_hash) VALUES (?1, ?2)",
                    [&id, &reader],
                )? == 1;
            }
            Ok((reader_count(db, &id, None)?.0, added))
        })
        .await?;
    Ok(reply(visitors, added, &state))
}
