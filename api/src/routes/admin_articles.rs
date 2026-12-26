//! Writing, publishing and restoring articles.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use chrono::Duration;
use rusqlite::{Connection, OptionalExtension, ToSql, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::Url;

use crate::AppState;
use crate::config::Settings;
use crate::error::{ApiError, ApiResult};
use crate::extract::{Admin, AdminWrite, Body, Params, Validate};
use crate::routes::no_store;
use crate::services::{self, Article, audit};
use crate::time::Ts;
use crate::translation;
use crate::validate::{self, present};

#[derive(Deserialize, Serialize, Clone, Copy, Default)]
enum WritingMode {
    #[default]
    #[serde(rename = "horizontal")]
    Horizontal,
    #[serde(rename = "vertical-rl")]
    Vertical,
}

impl WritingMode {
    fn as_str(self) -> &'static str {
        match self {
            Self::Horizontal => "horizontal",
            Self::Vertical => "vertical-rl",
        }
    }
}

#[derive(Deserialize, Serialize, Clone, Copy, Default)]
enum Language {
    #[default]
    #[serde(rename = "zh-CN")]
    Simplified,
    #[serde(rename = "zh-Hant")]
    Traditional,
}

impl Language {
    fn as_str(self) -> &'static str {
        match self {
            Self::Simplified => "zh-CN",
            Self::Traditional => "zh-Hant",
        }
    }
}

#[derive(Deserialize, Serialize, Clone, Copy, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Reason {
    #[default]
    Manual,
    Autosave,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Create {
    title: String,
    slug: Option<String>,
    #[serde(default)]
    is_pinned: bool,
    #[serde(default)]
    summary: String,
    cover_media_id: Option<String>,
    cover_url: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    writing_mode: WritingMode,
    #[serde(default)]
    content_language: Language,
    content_json: Value,
    // Sent by the editor for every save; a new article always keeps revision 1.
    #[serde(default, rename = "reason")]
    _reason: Reason,
    #[serde(default, rename = "checkpoint")]
    _checkpoint: bool,
}

impl Validate for Create {
    fn validate(&mut self) -> ApiResult<()> {
        validate::line("title", &mut self.title, 1, 200)?;
        validate::paragraph("summary", &mut self.summary, 0, 500)?;
        validate::tags("tags", &mut self.tags, 12, 50)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Patch {
    revision: i64,
    title: Option<String>,
    slug: Option<String>,
    #[serde(default, deserialize_with = "present")]
    is_pinned: Option<bool>,
    summary: Option<String>,
    #[serde(default, deserialize_with = "present")]
    cover_media_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    cover_url: Option<Option<String>>,
    #[serde(default)]
    clear_cover: bool,
    tags: Option<Vec<String>>,
    writing_mode: Option<WritingMode>,
    content_language: Option<Language>,
    content_json: Option<Value>,
    #[serde(default)]
    reason: Reason,
    #[serde(default)]
    checkpoint: bool,
}

impl Validate for Patch {
    fn validate(&mut self) -> ApiResult<()> {
        validate::within("body", "revision", self.revision, 1, i64::MAX)?;
        if let Some(title) = &mut self.title {
            validate::line("title", title, 1, 200)?;
        }
        if let Some(summary) = &mut self.summary {
            validate::paragraph("summary", summary, 0, 500)?;
        }
        if let Some(tags) = &mut self.tags {
            validate::tags("tags", tags, 12, 50)?;
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Revision {
    revision: i64,
}

impl Validate for Revision {
    fn validate(&mut self) -> ApiResult<()> {
        validate::within("body", "revision", self.revision, 1, i64::MAX)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Schedule {
    revision: i64,
    scheduled_at: Ts,
}

impl Validate for Schedule {
    fn validate(&mut self) -> ApiResult<()> {
        validate::within("body", "revision", self.revision, 1, i64::MAX)?;
        if self.scheduled_at <= Ts::now() {
            return Err(ApiError::invalid("scheduledAt must be in the future"));
        }
        Ok(())
    }
}

fn reply(status: StatusCode, article: &Article, settings: &Settings) -> Response {
    let mut response = no_store(json!({ "article": article.admin_json(settings) }));
    *response.status_mut() = status;
    if let Ok(etag) = HeaderValue::from_str(&format!("\"revision-{}\"", article.revision)) {
        response.headers_mut().insert(header::ETAG, etag);
    }
    response
}

/// The id of an uploaded image, given by id or by its address.
fn cover_id(db: &Connection, id: Option<&str>, url: Option<&str>, settings: &Settings) -> ApiResult<Option<String>> {
    let (id, url) = (id.filter(|id| !id.is_empty()), url.map(str::trim).filter(|url| !url.is_empty()));
    let find = |column: &str, value: &str| -> ApiResult<Option<String>> {
        let sql = format!("SELECT id FROM media WHERE {column} = ?1");
        Ok(db.query_row(&sql, [value], |row| row.get(0)).optional()?)
    };
    match (id, url) {
        (None, None) => Ok(None),
        (Some(_), Some(_)) => Err(ApiError::invalid("send coverMediaId or coverUrl, not both")),
        (Some(id), None) => match find("id", id)? {
            Some(id) => Ok(Some(id)),
            None => Err(ApiError::invalid("cover media does not exist")),
        },
        (None, Some(url)) => {
            let prefix = format!("{}/", settings.media_public_base_url);
            let path = url.strip_prefix(&prefix).filter(|_| Url::parse(url).is_ok());
            match path.map(|path| find("path", path)).transpose()?.flatten() {
                Some(id) => Ok(Some(id)),
                None => Err(ApiError::invalid("coverUrl does not match uploaded media")),
            }
        }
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
        if !matches!(self.status.as_deref(), None | Some("draft" | "scheduled" | "published" | "archived")) {
            return Err(ApiError::field(&["query", "status"], "unknown status"));
        }
        validate::within("query", "limit", self.limit.unwrap_or(20), 1, 50)
    }
}

pub async fn list(_: Admin, State(state): State<AppState>, Params(query): Params<ListQuery>) -> ApiResult<Response> {
    let settings = state.settings.clone();
    let value = state
        .db
        .read(move |db| {
            let limit = query.limit.unwrap_or(20);
            let more = limit + 1;
            let position: Option<(Ts, String)> = services::decode_cursor(query.cursor.as_deref())?;
            let mut wanted = "WHERE (?1 IS NULL OR a.status = ?1)".to_owned();
            let mut values: Vec<&dyn ToSql> = vec![&query.status, &more];
            if let Some((updated, id)) = &position {
                values.extend([updated as &dyn ToSql, id]);
                wanted += " AND (a.updated_at, a.id) < (?3, ?4)";
            }
            let rows =
                Article::query(db, &format!("{wanted} ORDER BY a.updated_at DESC, a.id DESC LIMIT ?2"), &values)?;
            let (rows, next) =
                services::page(rows, limit as usize, |last| services::encode_cursor(&(last.updated_at, &last.id)));
            let items: Vec<Value> = rows.iter().map(|article| article.admin_json(&settings)).collect();
            Ok(json!({ "items": items, "nextCursor": next }))
        })
        .await?;
    Ok(no_store(value))
}

pub async fn show(_: Admin, State(state): State<AppState>, Path(id): Path<String>) -> ApiResult<Response> {
    let article = state.db.read(move |db| Article::load(db, &id)).await?;
    Ok(reply(StatusCode::OK, &article, &state.settings))
}

pub async fn create(_: AdminWrite, State(state): State<AppState>, Body(input): Body<Create>) -> ApiResult<Response> {
    let settings = state.settings.clone();
    let article = state
        .db
        .write(move |db| {
            let body = services::render(&input.content_json, &settings)?;
            let slug = match input.slug.as_deref().filter(|slug| !slug.trim().is_empty()) {
                Some(slug) => services::unique_slug(db, slug, None)?,
                None => services::unique_slug(db, &services::generated_slug(&input.title), None)?,
            };
            let cover = cover_id(db, input.cover_media_id.as_deref(), input.cover_url.as_deref(), &settings)?;
            let now = Ts::now();
            let mut article = Article {
                id: services::new_id(),
                slug,
                status: "draft".into(),
                is_pinned: input.is_pinned,
                title: input.title,
                summary: input.summary,
                cover_media_id: cover,
                cover_path: None,
                content_json: String::new(),
                content_html: String::new(),
                content_text: String::new(),
                writing_mode: input.writing_mode.as_str().into(),
                content_language: input.content_language.as_str().into(),
                reading_minutes: 1,
                revision: 1,
                published_at: None,
                scheduled_at: None,
                created_at: now,
                updated_at: now,
                tags: Vec::new(),
            };
            article.set_body(body);
            article.save(db)?;
            services::set_tags(db, &article.id, &input.tags)?;
            let article = Article::load(db, &article.id)?;
            article.keep_revision(db, "manual")?;
            audit(db, "article.create", "article", Some(&article.id), json!({ "revision": 1 }))?;
            Ok(article)
        })
        .await?;
    Ok(reply(StatusCode::CREATED, &article, &state.settings))
}

/// Saves the article as its next revision and reads it back.
fn commit(db: &Connection, mut article: Article, tags: Option<&[String]>) -> ApiResult<Article> {
    article.revision += 1;
    article.updated_at = Ts::now();
    article.save(db)?;
    if let Some(tags) = tags {
        services::set_tags(db, &article.id, tags)?;
    }
    Article::load(db, &article.id)
}

fn checkpoint_due(db: &Connection, article_id: &str) -> ApiResult<bool> {
    let latest: Option<Ts> = db.query_row(
        "SELECT MAX(created_at) FROM article_revisions WHERE article_id = ?1 AND reason = 'autosave'",
        [article_id],
        |row| row.get(0),
    )?;
    Ok(latest.is_none_or(|latest| latest <= Ts::now().minus(Duration::minutes(5))))
}

pub async fn update(
    _: AdminWrite,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(patch): Body<Patch>,
) -> ApiResult<Response> {
    let settings = state.settings.clone();
    let article = state
        .db
        .write(move |db| {
            let mut article = Article::load(db, &id)?;
            article.expect_revision(patch.revision)?;
            if let Some(title) = patch.title {
                article.title = title;
            }
            if let Some(summary) = patch.summary {
                article.summary = summary;
            }
            if let Some(pinned) = patch.is_pinned {
                article.is_pinned = pinned;
            }
            if let Some(document) = &patch.content_json {
                article.set_body(services::render(document, &settings)?);
            }
            if let Some(mode) = patch.writing_mode {
                article.writing_mode = mode.as_str().into();
            }
            if let Some(language) = patch.content_language {
                article.content_language = language.as_str().into();
            }
            if patch.clear_cover {
                article.cover_media_id = None;
            } else if patch.cover_media_id.is_some() || patch.cover_url.is_some() {
                let id = patch.cover_media_id.flatten();
                let url = patch.cover_url.flatten();
                article.cover_media_id = cover_id(db, id.as_deref(), url.as_deref(), &settings)?;
            }
            if let Some(slug) = &patch.slug {
                article.move_to(db, slug)?;
            }
            let article = commit(db, article, patch.tags.as_deref())?;
            if patch.reason == Reason::Manual {
                article.keep_revision(db, "manual")?;
            } else if patch.checkpoint && checkpoint_due(db, &article.id)? {
                article.keep_revision(db, "autosave")?;
            }
            let details = json!({ "revision": article.revision, "reason": patch.reason });
            audit(db, "article.update", "article", Some(&article.id), details)?;
            Ok(article)
        })
        .await?;
    Ok(reply(StatusCode::OK, &article, &state.settings))
}

async fn transition(
    state: AppState,
    id: String,
    revision: i64,
    status: &'static str,
    action: &'static str,
    scheduled_at: Option<Ts>,
) -> ApiResult<Response> {
    let article = state
        .db
        .write(move |db| {
            let mut article = Article::load(db, &id)?;
            article.expect_revision(revision)?;
            article.status = status.into();
            article.scheduled_at = scheduled_at;
            if status == "published" && article.published_at.is_none() {
                article.published_at = Some(Ts::now());
            }
            let article = commit(db, article, None)?;
            article.keep_revision(db, action)?;
            let details = json!({ "revision": article.revision });
            audit(db, &format!("article.{action}"), "article", Some(&article.id), details)?;
            Ok(article)
        })
        .await?;
    Ok(reply(StatusCode::OK, &article, &state.settings))
}

pub async fn publish(
    _: AdminWrite,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(input): Body<Revision>,
) -> ApiResult<Response> {
    transition(state, id, input.revision, "published", "publish", None).await
}

pub async fn unpublish(
    _: AdminWrite,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(input): Body<Revision>,
) -> ApiResult<Response> {
    transition(state, id, input.revision, "draft", "unpublish", None).await
}

pub async fn archive(
    _: AdminWrite,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(input): Body<Revision>,
) -> ApiResult<Response> {
    transition(state, id, input.revision, "archived", "archive", None).await
}

pub async fn schedule(
    _: AdminWrite,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(input): Body<Schedule>,
) -> ApiResult<Response> {
    transition(state, id, input.revision, "scheduled", "schedule", Some(input.scheduled_at)).await
}

pub async fn revisions(_: Admin, State(state): State<AppState>, Path(id): Path<String>) -> ApiResult<Response> {
    let items = state
        .db
        .read(move |db| {
            Article::load(db, &id)?;
            let mut statement = db.prepare(
                "SELECT id, revision, reason, created_at, json_extract(snapshot_json, '$.title'),
                        json_extract(snapshot_json, '$.summary')
                 FROM article_revisions WHERE article_id = ?1 ORDER BY revision DESC LIMIT 100",
            )?;
            let items = statement
                .query_map([&id], |row| {
                    Ok(json!({
                        "id": row.get::<_, i64>(0)?.to_string(),
                        "revision": row.get::<_, i64>(1)?,
                        "reason": row.get::<_, String>(2)?,
                        "createdAt": row.get::<_, Ts>(3)?,
                        "title": row.get::<_, Option<String>>(4)?.unwrap_or_default(),
                        "summary": row.get::<_, Option<String>>(5)?.unwrap_or_default(),
                    }))
                })?
                .collect::<Result<Vec<Value>, _>>()?;
            Ok(items)
        })
        .await?;
    Ok(no_store(json!({ "items": items })))
}

pub async fn restore(
    _: AdminWrite,
    State(state): State<AppState>,
    Path((id, target)): Path<(String, i64)>,
    Body(input): Body<Revision>,
) -> ApiResult<Response> {
    let settings = state.settings.clone();
    let article = state
        .db
        .write(move |db| {
            let mut article = Article::load(db, &id)?;
            article.expect_revision(input.revision)?;
            let stored: Option<String> = db
                .query_row(
                    "SELECT snapshot_json FROM article_revisions WHERE article_id = ?1 AND revision = ?2",
                    params![id, target],
                    |row| row.get(0),
                )
                .optional()?;
            let stored = stored.ok_or_else(|| ApiError::not_found("revision not found"))?;
            let snapshot: Value = serde_json::from_str(&stored).map_err(ApiError::internal)?;
            let text = |key: &str| snapshot[key].as_str();

            article.move_to(db, text("slug").unwrap_or(&article.slug.clone()))?;
            article.title = text("title").unwrap_or_default().into();
            article.summary = text("summary").unwrap_or_default().into();
            // The image may have been deleted since.
            article.cover_media_id = db
                .query_row("SELECT id FROM media WHERE id = ?1", [text("coverMediaId")], |row| row.get(0))
                .optional()?;
            article.writing_mode = text("writingMode").unwrap_or("horizontal").into();
            // Old revisions do not say; vertical articles were always Traditional.
            let vertical = article.writing_mode == "vertical-rl";
            let language = text("contentLanguage").unwrap_or(if vertical { "zh-Hant" } else { "zh-CN" });
            article.content_language = language.into();
            article.set_body(services::render(&snapshot["contentJson"], &settings)?);
            let tags: Vec<String> = serde_json::from_value(snapshot["tags"].clone()).unwrap_or_default();

            let article = commit(db, article, Some(&tags))?;
            article.keep_revision(db, "restore")?;
            let details = json!({ "revision": article.revision, "restoredRevision": target });
            audit(db, "article.restore", "article", Some(&article.id), details)?;
            Ok(article)
        })
        .await?;
    Ok(reply(StatusCode::OK, &article, &state.settings))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Translate {
    title: String,
    #[serde(default)]
    summary: String,
    content_json: Value,
}

impl Validate for Translate {
    fn validate(&mut self) -> ApiResult<()> {
        validate::line("title", &mut self.title, 1, 200)?;
        validate::paragraph("summary", &mut self.summary, 0, 500)
    }
}

pub async fn translate(
    _: AdminWrite,
    State(state): State<AppState>,
    Body(input): Body<Translate>,
) -> ApiResult<Json<Value>> {
    let translated =
        translation::to_traditional(&state.http, &state.settings, &input.title, &input.summary, &input.content_json)
            .await?;
    Ok(Json(translated))
}
