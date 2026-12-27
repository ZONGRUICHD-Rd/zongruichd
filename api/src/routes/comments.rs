//! Reader comments, one level of replies deep, and their moderation.

use axum::extract::{Path, State};
use axum::response::Response;
use chrono::Duration;
use rusqlite::{Connection, OptionalExtension, Row, ToSql, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppState;
use crate::error::{ApiError, ApiResult};
use crate::extract::{Address, Admin, AdminWrite, Body, Params, Validate};
use crate::routes::{created, no_store};
use crate::security;
use crate::services::{self, Article};
use crate::time::Ts;
use crate::validate;

struct Comment {
    id: String,
    parent_id: Option<String>,
    nickname: String,
    body: String,
    status: String,
    created_at: Ts,
}

impl Comment {
    const COLUMNS: &str = "c.id, c.parent_id, c.nickname, c.body, c.status, c.created_at";

    fn from_row(row: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            parent_id: row.get(1)?,
            nickname: row.get(2)?,
            body: row.get(3)?,
            status: row.get(4)?,
            created_at: row.get(5)?,
        })
    }

    /// Deleted comments stay as placeholders while they have replies; their
    /// words do not leave the server.
    fn public_json(&self, replies: Vec<Value>) -> Value {
        let deleted = self.status == "deleted";
        json!({
            "id": self.id,
            "parentId": self.parent_id,
            "nickname": if deleted { "已删除" } else { &self.nickname },
            "body": if deleted { "这条评论已删除。" } else { &self.body },
            "status": self.status,
            "createdAt": self.created_at,
            "replies": replies,
        })
    }
}

#[derive(Deserialize)]
pub struct ListQuery {
    status: Option<String>,
    cursor: Option<String>,
    limit: Option<i64>,
}

impl Validate for ListQuery {
    fn validate(&mut self) -> ApiResult<()> {
        self.status = self.status.take().filter(|status| !status.is_empty());
        if !matches!(self.status.as_deref(), None | Some("visible" | "hidden" | "deleted")) {
            return Err(ApiError::field(&["query", "status"], "unknown status"));
        }
        validate::within("query", "limit", self.limit.unwrap_or(20), 1, 100)
    }
}

fn published_article_id(db: &Connection, slug: &str) -> ApiResult<String> {
    Article::published(db, slug).map(|article| article.id)
}

pub async fn list(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Params(query): Params<ListQuery>,
) -> ApiResult<Response> {
    let value = state
        .db
        .read(move |db| {
            let article_id = published_article_id(db, &slug)?;
            let limit = query.limit.unwrap_or(20);
            let more = limit + 1;
            let position: Option<(Ts, String)> = services::decode_cursor(query.cursor.as_deref())?;
            let mut values: Vec<&dyn ToSql> = vec![&article_id, &more];
            let mut after = "";
            if let Some((created, id)) = &position {
                values.extend([created as &dyn ToSql, id]);
                after = "AND (c.created_at, c.id) > (?3, ?4)";
            }
            let sql = format!(
                "SELECT {} FROM comments c WHERE c.article_id = ?1 AND c.parent_id IS NULL
                 AND (c.status = 'visible' OR (c.status = 'deleted' AND EXISTS
                    (SELECT 1 FROM comments r WHERE r.parent_id = c.id AND r.status = 'visible')))
                 {after} ORDER BY c.created_at, c.id LIMIT ?2",
                Comment::COLUMNS
            );
            let rows: Vec<Comment> =
                db.prepare_cached(&sql)?.query_map(&values[..], Comment::from_row)?.collect::<Result<_, _>>()?;
            let (rows, next) =
                services::page(rows, limit as usize, |last| services::encode_cursor(&(last.created_at, &last.id)));

            let mut replies = db.prepare_cached(&format!(
                "SELECT {} FROM comments c WHERE c.parent_id = ?1 AND c.status = 'visible' ORDER BY c.created_at, c.id",
                Comment::COLUMNS
            ))?;
            let mut items = Vec::with_capacity(rows.len());
            for comment in rows {
                let children: Vec<Value> = replies
                    .query_map([&comment.id], |row| Ok(Comment::from_row(row)?.public_json(Vec::new())))?
                    .collect::<Result<_, _>>()?;
                items.push(comment.public_json(children));
            }
            Ok(json!({ "items": items, "nextCursor": next }))
        })
        .await?;
    Ok(no_store(value))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Create {
    nickname: String,
    body: String,
    parent_id: Option<String>,
    turnstile_token: String,
}

impl Validate for Create {
    fn validate(&mut self) -> ApiResult<()> {
        validate::line("nickname", &mut self.nickname, 1, 24)?;
        validate::paragraph("body", &mut self.body, 1, 2000)?;
        validate::exact("turnstileToken", &self.turnstile_token, 1, 4096)
    }
}

fn check_parent(db: &Connection, parent_id: &str, article_id: &str) -> ApiResult<()> {
    let status: Option<String> = db
        .query_row(
            "SELECT status FROM comments WHERE id = ?1 AND article_id = ?2 AND parent_id IS NULL",
            [parent_id, article_id],
            |row| row.get(0),
        )
        .optional()?;
    match status.as_deref() {
        None => Err(ApiError::invalid("replies may target only a top-level comment in this article")),
        Some("hidden") => Err(ApiError::invalid("cannot reply to a hidden comment")),
        Some(_) => Ok(()),
    }
}

pub async fn create(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Address(address): Address,
    Body(input): Body<Create>,
) -> ApiResult<Response> {
    let article_id = state.db.read(move |db| published_article_id(db, &slug)).await?;
    security::verify_turnstile(&state.http, &input.turnstile_token, &address, &state.settings).await?;
    let source = security::daily_source_hash(&address, &state.settings);
    let comment = state
        .db
        .write(move |db| {
            let now = Ts::now();
            let (recent, today): (i64, i64) = db.query_row(
                "SELECT COUNT(*) FILTER (WHERE created_at >= ?2), COUNT(*) FROM comments WHERE source_hash = ?1",
                params![source, now.minus(Duration::minutes(10))],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            if recent >= 5 || today >= 30 {
                let mut error = ApiError::new(axum::http::StatusCode::TOO_MANY_REQUESTS, "comment rate limit exceeded");
                error.retry_after = Some(600);
                return Err(error);
            }
            if let Some(parent) = &input.parent_id {
                check_parent(db, parent, &article_id)?;
            }
            let comment = Comment {
                id: services::new_id(),
                parent_id: input.parent_id,
                nickname: input.nickname,
                body: input.body,
                status: "visible".into(),
                created_at: now,
            };
            db.execute(
                "INSERT INTO comments (id, article_id, parent_id, nickname, body, status, source_hash, created_at,
                    updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
                params![
                    comment.id,
                    article_id,
                    comment.parent_id,
                    comment.nickname,
                    comment.body,
                    comment.status,
                    source,
                    comment.created_at
                ],
            )?;
            Ok(comment.public_json(Vec::new()))
        })
        .await?;
    Ok(created(json!({ "comment": comment })))
}

fn admin_row(row: &Row) -> rusqlite::Result<(Comment, Value)> {
    let comment = Comment::from_row(row)?;
    let value = json!({
        "id": comment.id,
        "parentId": comment.parent_id,
        "nickname": comment.nickname,
        "body": comment.body,
        "status": comment.status,
        "createdAt": comment.created_at,
        "replies": [],
        "article": {
            "id": row.get::<_, String>(6)?,
            "slug": row.get::<_, String>(7)?,
            "title": row.get::<_, String>(8)?,
        },
    });
    Ok((comment, value))
}

fn admin_select() -> String {
    format!("SELECT {}, a.id, a.slug, a.title FROM comments c JOIN articles a ON a.id = c.article_id", Comment::COLUMNS)
}

pub async fn admin_list(
    _: Admin,
    State(state): State<AppState>,
    Params(query): Params<ListQuery>,
) -> ApiResult<Response> {
    let value = state
        .db
        .read(move |db| {
            let limit = query.limit.unwrap_or(30);
            let more = limit + 1;
            let position: Option<(Ts, String)> = services::decode_cursor(query.cursor.as_deref())?;
            let mut values: Vec<&dyn ToSql> = vec![&query.status, &more];
            let mut before = "";
            if let Some((created, id)) = &position {
                values.extend([created as &dyn ToSql, id]);
                before = "AND (c.created_at, c.id) < (?3, ?4)";
            }
            let sql = format!(
                "{} WHERE (?1 IS NULL OR c.status = ?1) {before} ORDER BY c.created_at DESC, c.id DESC LIMIT ?2",
                admin_select()
            );
            let rows: Vec<(Comment, Value)> =
                db.prepare_cached(&sql)?.query_map(&values[..], admin_row)?.collect::<Result<_, _>>()?;
            let (rows, next) =
                services::page(rows, limit as usize, |(last, _)| services::encode_cursor(&(last.created_at, &last.id)));
            let items: Vec<Value> = rows.into_iter().map(|(_, value)| value).collect();
            Ok(json!({ "items": items, "nextCursor": next }))
        })
        .await?;
    Ok(no_store(value))
}

pub async fn moderate(
    _: AdminWrite,
    State(state): State<AppState>,
    Path((id, action)): Path<(String, String)>,
) -> ApiResult<Response> {
    let status = match action.as_str() {
        "hide" => "hidden",
        "restore" => "visible",
        "delete" => "deleted",
        _ => return Err(ApiError::not_found("not found")),
    };
    let comment = state
        .db
        .write(move |db| {
            let changed = db.execute(
                "UPDATE comments SET status = ?2, updated_at = ?3 WHERE id = ?1",
                params![id, status, Ts::now()],
            )?;
            if changed == 0 {
                return Err(ApiError::not_found("comment not found"));
            }
            let (_, comment) = db.query_row(&format!("{} WHERE c.id = ?1", admin_select()), [&id], admin_row)?;
            let details = json!({ "articleId": comment["article"]["id"] });
            services::audit(db, &format!("comment.{status}"), "comment", Some(&id), details)?;
            Ok(comment)
        })
        .await?;
    Ok(no_store(json!({ "comment": comment })))
}
