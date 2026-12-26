//! The picture gallery.

use axum::Json;
use axum::extract::{Multipart, Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use rusqlite::{Connection, Row, ToSql, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppState;
use crate::config::Settings;
use crate::error::{ApiError, ApiResult};
use crate::extract::{Admin, AdminWrite, Body, Params, Validate};
use crate::media::Media;
use crate::routes::media::UploadForm;
use crate::routes::projects::Reorder;
use crate::routes::{created, no_store};
use crate::services::{self, audit};
use crate::time::Ts;
use crate::validate::{self, present};

const MAX_ORDER: i64 = 1_000_000;

struct Image {
    id: String,
    media_id: String,
    title: String,
    caption: String,
    alt: String,
    order: i64,
    status: String,
    published_at: Option<Ts>,
    archived_at: Option<Ts>,
    created_at: Ts,
    updated_at: Ts,
    path: String,
    width: i64,
    height: i64,
}

impl Image {
    const SELECT: &str = "SELECT g.id, g.media_id, g.title, g.caption, g.alt_text, g.sort_order, g.status,
        g.published_at, g.archived_at, g.created_at, g.updated_at, m.path, m.width, m.height
        FROM gallery_images g JOIN media m ON m.id = g.media_id";

    fn from_row(row: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            media_id: row.get(1)?,
            title: row.get(2)?,
            caption: row.get(3)?,
            alt: row.get(4)?,
            order: row.get(5)?,
            status: row.get(6)?,
            published_at: row.get(7)?,
            archived_at: row.get(8)?,
            created_at: row.get(9)?,
            updated_at: row.get(10)?,
            path: row.get(11)?,
            width: row.get(12)?,
            height: row.get(13)?,
        })
    }

    fn query(db: &Connection, rest: &str, values: &[&dyn ToSql]) -> ApiResult<Vec<Self>> {
        let mut statement = db.prepare_cached(&format!("{} {rest}", Self::SELECT))?;
        Ok(statement.query_map(values, Self::from_row)?.collect::<Result<_, _>>()?)
    }

    fn load(db: &Connection, id: &str) -> ApiResult<Self> {
        Self::query(db, "WHERE g.id = ?1", &[&id])?.pop().ok_or_else(|| ApiError::not_found("gallery image not found"))
    }

    fn public_json(&self, settings: &Settings) -> Value {
        json!({
            "id": self.id,
            "url": settings.media_url(&self.path),
            "title": self.title,
            "caption": self.caption,
            "alt": self.alt,
            "order": self.order,
            "width": self.width,
            "height": self.height,
            "publishedAt": self.published_at,
        })
    }

    fn admin_json(&self, settings: &Settings) -> Value {
        let mut value = self.public_json(settings);
        value["mediaId"] = self.media_id.as_str().into();
        value["status"] = self.status.as_str().into();
        value["archivedAt"] = json!(self.archived_at);
        value["createdAt"] = json!(self.created_at);
        value["updatedAt"] = json!(self.updated_at);
        value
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
        if !matches!(self.status.as_deref(), None | Some("draft" | "published" | "archived")) {
            return Err(ApiError::field(&["query", "status"], "unknown status"));
        }
        validate::within("query", "limit", self.limit.unwrap_or(24), 1, 100)
    }
}

/// Both lists run in display order, with the newest first among equals.
/// `time` is the column that decides what "newest" means.
fn page(
    db: &Connection,
    query: &ListQuery,
    limit: i64,
    wanted: &str,
    first: &dyn ToSql,
    time: &str,
    time_of: fn(&Image) -> Option<Ts>,
) -> ApiResult<(Vec<Image>, Option<String>)> {
    let more = limit + 1;
    let position: Option<(i64, Ts, String)> = services::decode_cursor(query.cursor.as_deref())?;
    let mut values: Vec<&dyn ToSql> = vec![first, &more];
    let mut after = String::new();
    if let Some((order, at, id)) = &position {
        values.extend([order as &dyn ToSql, at, id]);
        after = format!("AND (g.sort_order > ?3 OR (g.sort_order = ?3 AND ({time}, g.id) < (?4, ?5)))");
    }
    let rest = format!("WHERE {wanted} {after} ORDER BY g.sort_order, {time} DESC, g.id DESC LIMIT ?2");
    let rows = Image::query(db, &rest, &values)?;
    Ok(services::page(rows, limit as usize, |last| services::encode_cursor(&(last.order, time_of(last), &last.id))))
}

pub async fn list(State(state): State<AppState>, Params(query): Params<ListQuery>) -> ApiResult<Json<Value>> {
    let settings = state.settings.clone();
    let value = state
        .db
        .read(move |db| {
            let public = "g.status = 'published' AND g.published_at IS NOT NULL AND g.published_at <= ?1";
            let limit = query.limit.unwrap_or(24);
            let (rows, next) =
                page(db, &query, limit, public, &Ts::now(), "g.published_at", |image| image.published_at)?;
            let items: Vec<Value> = rows.iter().map(|image| image.public_json(&settings)).collect();
            Ok(json!({ "items": items, "nextCursor": next }))
        })
        .await?;
    Ok(Json(value))
}

pub async fn admin_list(
    _: Admin,
    State(state): State<AppState>,
    Params(query): Params<ListQuery>,
) -> ApiResult<Response> {
    let settings = state.settings.clone();
    let value = state
        .db
        .read(move |db| {
            let wanted = "(?1 IS NULL OR g.status = ?1)";
            let limit = query.limit.unwrap_or(50);
            let (rows, next) =
                page(db, &query, limit, wanted, &query.status, "g.updated_at", |image| Some(image.updated_at))?;
            let items: Vec<Value> = rows.iter().map(|image| image.admin_json(&settings)).collect();
            Ok(json!({ "items": items, "nextCursor": next }))
        })
        .await?;
    Ok(no_store(value))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Create {
    media_id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    caption: String,
    alt: String,
    order: Option<i64>,
}

impl Validate for Create {
    fn validate(&mut self) -> ApiResult<()> {
        validate::line("title", &mut self.title, 0, 200)?;
        validate::paragraph("caption", &mut self.caption, 0, 2000)?;
        validate::line("alt", &mut self.alt, 1, 300)?;
        validate::within("body", "order", self.order.unwrap_or(0), 0, MAX_ORDER)
    }
}

fn media_free(db: &Connection, media_id: &str, image_id: Option<&str>) -> ApiResult<()> {
    if Media::load(db, media_id)?.is_none() {
        return Err(ApiError::invalid("gallery media does not exist"));
    }
    let used: bool = db.query_row(
        "SELECT EXISTS (SELECT 1 FROM gallery_images WHERE media_id = ?1 AND id IS NOT ?2)",
        params![media_id, image_id],
        |row| row.get(0),
    )?;
    if used { Err(ApiError::conflict("media is already in the gallery")) } else { Ok(()) }
}

fn insert(db: &Connection, input: &Create) -> ApiResult<Image> {
    media_free(db, &input.media_id, None)?;
    let id = services::new_id();
    db.execute(
        "INSERT INTO gallery_images (id, media_id, title, caption, alt_text, sort_order, status, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5,
            COALESCE(?6, (SELECT COALESCE(MAX(sort_order), 0) + 10 FROM gallery_images)), 'draft', ?7, ?7)",
        params![id, input.media_id, input.title, input.caption, input.alt, input.order, Ts::now()],
    )?;
    let image = Image::load(db, &id)?;
    let details = json!({ "mediaId": image.media_id, "order": image.order });
    audit(db, "gallery.create", "gallery_image", Some(&id), details)?;
    Ok(image)
}

pub async fn create(_: AdminWrite, State(state): State<AppState>, Body(input): Body<Create>) -> ApiResult<Response> {
    let image = state.db.write(move |db| insert(db, &input)).await?;
    Ok(created(json!({ "image": image.admin_json(&state.settings) })))
}

pub async fn upload(_: AdminWrite, State(state): State<AppState>, form: Multipart) -> ApiResult<Response> {
    let mut form = UploadForm::read(form).await?;
    let mut input = Create {
        media_id: String::new(),
        title: std::mem::take(&mut form.title),
        caption: std::mem::take(&mut form.caption),
        alt: std::mem::take(&mut form.alt),
        order: form.order,
    };
    input.validate()?;
    let image = form
        .store(&state, move |db, _, media| {
            input.media_id = media.id.clone();
            insert(db, &input)
        })
        .await?;
    Ok(created(json!({ "image": image.admin_json(&state.settings) })))
}

pub async fn admin_show(_: Admin, State(state): State<AppState>, Path(id): Path<String>) -> ApiResult<Response> {
    let image = state.db.read(move |db| Image::load(db, &id)).await?;
    Ok(no_store(json!({ "image": image.admin_json(&state.settings) })))
}

// `present` makes an explicit null an error instead of "no change".
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Patch {
    #[serde(default, deserialize_with = "present")]
    media_id: Option<String>,
    title: Option<String>,
    caption: Option<String>,
    #[serde(default, deserialize_with = "present")]
    alt: Option<String>,
    #[serde(default, deserialize_with = "present")]
    order: Option<i64>,
}

impl Validate for Patch {
    fn validate(&mut self) -> ApiResult<()> {
        if let Some(title) = &mut self.title {
            validate::line("title", title, 0, 200)?;
        }
        if let Some(caption) = &mut self.caption {
            validate::paragraph("caption", caption, 0, 2000)?;
        }
        if let Some(alt) = &mut self.alt {
            validate::line("alt", alt, 1, 300)?;
        }
        validate::within("body", "order", self.order.unwrap_or(0), 0, MAX_ORDER)
    }
}

pub async fn update(
    _: AdminWrite,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(patch): Body<Patch>,
) -> ApiResult<Response> {
    let image = state
        .db
        .write(move |db| {
            Image::load(db, &id)?;
            if let Some(media_id) = &patch.media_id {
                media_free(db, media_id, Some(&id))?;
            }
            db.execute(
                "UPDATE gallery_images SET media_id = COALESCE(?2, media_id), title = COALESCE(?3, title),
                    caption = COALESCE(?4, caption), alt_text = COALESCE(?5, alt_text),
                    sort_order = COALESCE(?6, sort_order), updated_at = ?7 WHERE id = ?1",
                params![id, patch.media_id, patch.title, patch.caption, patch.alt, patch.order, Ts::now()],
            )?;
            audit(db, "gallery.update", "gallery_image", Some(&id), json!({}))?;
            Image::load(db, &id)
        })
        .await?;
    Ok(no_store(json!({ "image": image.admin_json(&state.settings) })))
}

pub async fn publish(_: AdminWrite, State(state): State<AppState>, Path(id): Path<String>) -> ApiResult<Response> {
    set_status(state, id, "published", "published_at = ?2, archived_at = NULL").await
}

pub async fn archive(_: AdminWrite, State(state): State<AppState>, Path(id): Path<String>) -> ApiResult<Response> {
    set_status(state, id, "archived", "archived_at = ?2").await
}

async fn set_status(state: AppState, id: String, status: &'static str, times: &'static str) -> ApiResult<Response> {
    let image = state
        .db
        .write(move |db| {
            let sql = format!("UPDATE gallery_images SET status = '{status}', {times}, updated_at = ?2 WHERE id = ?1");
            db.execute(&sql, params![id, Ts::now()])?;
            let image = Image::load(db, &id)?;
            let details = json!({ "mediaId": image.media_id });
            audit(db, &format!("gallery.{status}"), "gallery_image", Some(&id), details)?;
            Ok(image)
        })
        .await?;
    Ok(no_store(json!({ "image": image.admin_json(&state.settings) })))
}

pub async fn reorder(_: AdminWrite, State(state): State<AppState>, Body(order): Body<Reorder>) -> ApiResult<Response> {
    let settings = state.settings.clone();
    let items = state
        .db
        .write(move |db| {
            let current = "ORDER BY g.sort_order, g.created_at, g.id";
            let ids = Image::query(db, current, &[])?.into_iter().map(|image| image.id).collect();
            for (index, id) in order.complete(ids, "gallery_images_not_found")?.iter().enumerate() {
                db.execute("UPDATE gallery_images SET sort_order = ?2 WHERE id = ?1", params![id, index as i64 * 10])?;
            }
            audit(db, "gallery.reorder", "gallery_image", None, json!({}))?;
            let images = Image::query(db, current, &[])?;
            Ok(images.iter().map(|image| image.admin_json(&settings)).collect::<Vec<Value>>())
        })
        .await?;
    Ok(no_store(json!({ "items": items })))
}

pub async fn remove(_: AdminWrite, State(state): State<AppState>, Path(id): Path<String>) -> ApiResult<StatusCode> {
    state
        .db
        .write(move |db| {
            let image = Image::load(db, &id)?;
            audit(db, "gallery.delete", "gallery_image", Some(&id), json!({ "mediaId": image.media_id }))?;
            db.execute("DELETE FROM gallery_images WHERE id = ?1", [&id])?;
            Ok(StatusCode::NO_CONTENT)
        })
        .await
}
