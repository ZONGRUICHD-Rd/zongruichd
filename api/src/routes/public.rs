//! What readers see: article lists, articles and tags.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use rusqlite::{Connection, OptionalExtension, ToSql, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppState;
use crate::error::{ApiError, ApiResult};
use crate::extract::{Params, Validate};
use crate::services::{self, Article, PUBLISHED};
use crate::time::Ts;
use crate::validate;

const ORDER: &str = "ORDER BY a.is_pinned DESC, a.published_at DESC, a.id DESC";

#[derive(Deserialize)]
pub struct ListQuery {
    #[serde(default)]
    q: String,
    #[serde(default)]
    tag: String,
    cursor: Option<String>,
    /// Page number, starting at 1. An alternative to `cursor`.
    page: Option<i64>,
    limit: Option<i64>,
}

impl Validate for ListQuery {
    fn validate(&mut self) -> ApiResult<()> {
        self.q = self.q.trim().to_owned();
        validate::exact("q", &self.q, 0, 200)?;
        validate::exact("tag", &self.tag, 0, 64)?;
        validate::within("query", "page", self.page.unwrap_or(1), 1, 100_000)?;
        validate::within("query", "limit", self.limit.unwrap_or(12), 1, 50)
    }
}

fn like_pattern(term: &str) -> String {
    format!("%{}%", term.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"))
}

pub async fn list(State(state): State<AppState>, Params(query): Params<ListQuery>) -> ApiResult<Json<Value>> {
    let settings = state.settings.clone();
    let value = state
        .db
        .read(move |db| {
            let limit = query.limit.unwrap_or(12);
            let now = Ts::now();
            let pattern = like_pattern(&query.q);
            let mut wanted = format!("WHERE {PUBLISHED}");
            let mut values: Vec<&dyn ToSql> = vec![&now];
            if !query.q.is_empty() {
                values.push(&pattern);
                let n = values.len();
                wanted += &format!(
                    " AND (a.title LIKE ?{n} ESCAPE '\\' OR a.summary LIKE ?{n} ESCAPE '\\'
                       OR a.content_text LIKE ?{n} ESCAPE '\\')"
                );
            }
            if !query.tag.is_empty() {
                values.push(&query.tag);
                wanted += &format!(
                    " AND a.id IN (SELECT l.article_id FROM article_tags l JOIN tags t ON t.id = l.tag_id
                                   WHERE t.slug = ?{})",
                    values.len()
                );
            }
            let total: i64 =
                db.query_row(&format!("SELECT COUNT(*) FROM articles a {wanted}"), &values[..], |row| row.get(0))?;

            let position: Option<(bool, Ts, String)> = services::decode_cursor(query.cursor.as_deref())?;
            if let Some((pinned, published, id)) = &position {
                values.extend([pinned as &dyn ToSql, published, id]);
                let n = values.len();
                wanted += &format!(" AND (a.is_pinned, a.published_at, a.id) < (?{}, ?{}, ?{n})", n - 2, n - 1);
            }
            let offset = (query.page.unwrap_or(1) - 1) * limit;
            let more = limit + 1;
            values.extend([&more as &dyn ToSql, &offset]);
            let n = values.len();
            let rows = Article::query(db, &format!("{wanted} {ORDER} LIMIT ?{} OFFSET ?{n}", n - 1), &values)?;
            let (rows, next) = services::page(rows, limit as usize, |last| {
                services::encode_cursor(&(last.is_pinned, last.published_at, &last.id))
            });
            let items: Vec<Value> = rows.iter().map(|article| article.summary_json(&settings)).collect();
            Ok(json!({ "items": items, "nextCursor": next, "total": total }))
        })
        .await?;
    Ok(Json(value))
}

/// Every published article, newest first, with just enough for a timeline.
pub async fn archive(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let value = state
        .db
        .read(|db| {
            let mut statement = db.prepare_cached(&format!(
                "SELECT a.slug, a.title, a.published_at,
                        (SELECT json_group_array(t.name) FROM article_tags l JOIN tags t ON t.id = l.tag_id
                         WHERE l.article_id = a.id)
                 FROM articles a WHERE {PUBLISHED} ORDER BY a.published_at DESC, a.id DESC"
            ))?;
            let items = statement
                .query_map([Ts::now()], |row| {
                    let tags: String = row.get(3)?;
                    Ok(json!({
                        "slug": row.get::<_, String>(0)?,
                        "title": row.get::<_, String>(1)?,
                        "publishedAt": row.get::<_, Ts>(2)?,
                        "tags": serde_json::from_str::<Value>(&tags).unwrap_or_default(),
                    }))
                })?
                .collect::<Result<Vec<Value>, _>>()?;
            Ok(json!({ "items": items }))
        })
        .await?;
    Ok(Json(value))
}

pub async fn tags(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let value = state
        .db
        .read(|db| {
            let mut statement = db.prepare_cached(&format!(
                "SELECT t.name, t.slug, COUNT(*) FROM tags t JOIN article_tags l ON l.tag_id = t.id
                 JOIN articles a ON a.id = l.article_id WHERE {PUBLISHED} GROUP BY t.id ORDER BY t.name"
            ))?;
            let items = statement
                .query_map([Ts::now()], |row| {
                    Ok(json!({
                        "name": row.get::<_, String>(0)?,
                        "slug": row.get::<_, String>(1)?,
                        "count": row.get::<_, i64>(2)?,
                    }))
                })?
                .collect::<Result<Vec<Value>, _>>()?;
            Ok(json!({ "items": items }))
        })
        .await?;
    Ok(Json(value))
}

/// The article published just before or after this one.
fn neighbour(db: &Connection, article: &Article, compare: &str, order: &str) -> ApiResult<Value> {
    let found = db
        .query_row(
            &format!(
                "SELECT a.slug, a.title FROM articles a WHERE {PUBLISHED}
                 AND (a.published_at, a.id) {compare} (?2, ?3)
                 ORDER BY a.published_at {order}, a.id {order} LIMIT 1"
            ),
            params![Ts::now(), article.published_at, article.id],
            |row| Ok(json!({ "slug": row.get::<_, String>(0)?, "title": row.get::<_, String>(1)? })),
        )
        .optional()?;
    Ok(found.unwrap_or(Value::Null))
}

pub async fn show(State(state): State<AppState>, Path(slug): Path<String>) -> ApiResult<Response> {
    let settings = state.settings.clone();
    state
        .db
        .read(move |db| {
            let error = match Article::published(db, &slug) {
                Ok(article) => {
                    let value = json!({
                        "article": article.public_json(&settings),
                        "newer": neighbour(db, &article, ">", "ASC")?,
                        "older": neighbour(db, &article, "<", "DESC")?,
                    });
                    return Ok(Json(value).into_response());
                }
                Err(error) => error,
            };
            if error.status != StatusCode::NOT_FOUND {
                return Err(error);
            }
            let moved: Option<String> = db
                .query_row(
                    &format!(
                        "SELECT a.slug FROM slug_redirects r JOIN articles a ON a.id = r.article_id
                         WHERE r.old_slug = ?2 AND {PUBLISHED}"
                    ),
                    params![Ts::now(), slug],
                    |row| row.get(0),
                )
                .optional()?;
            match moved {
                Some(slug) => {
                    let location = format!("/api/v1/articles/{slug}");
                    Ok((StatusCode::PERMANENT_REDIRECT, [(header::LOCATION, location)]).into_response())
                }
                None => Err(ApiError::not_found("article not found")),
            }
        })
        .await
}
