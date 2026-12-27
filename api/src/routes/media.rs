//! The media library and the images themselves.

use axum::extract::multipart::MultipartError;
use axum::extract::{Multipart, Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use rusqlite::ToSql;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppState;
use crate::db::blocking;
use crate::error::{ApiError, ApiResult};
use crate::extract::{Admin, AdminWrite, Params, Validate};
use crate::media::{self, Media};
use crate::routes::{created, no_store};
use crate::services;
use crate::time::Ts;
use crate::validate;

/// In production nginx serves these files itself.
pub async fn serve(State(state): State<AppState>, Path(path): Path<String>) -> ApiResult<Response> {
    let missing = || ApiError::not_found("media not found");
    let file = media::file_path(&path, &state.settings).ok_or_else(missing)?;
    let bytes = tokio::fs::read(file).await.map_err(|_| missing())?;
    let headers = [
        (header::CONTENT_TYPE, "image/webp"),
        (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
        (header::CONTENT_SECURITY_POLICY, "default-src 'none'; sandbox"),
    ];
    Ok((headers, bytes).into_response())
}

#[derive(Deserialize)]
pub struct ListQuery {
    cursor: Option<String>,
    limit: Option<i64>,
}

impl Validate for ListQuery {
    fn validate(&mut self) -> ApiResult<()> {
        validate::within("query", "limit", self.limit.unwrap_or(30), 1, 100)
    }
}

pub async fn list(_: Admin, State(state): State<AppState>, Params(query): Params<ListQuery>) -> ApiResult<Response> {
    let settings = state.settings.clone();
    let value = state
        .db
        .read(move |db| {
            let limit = query.limit.unwrap_or(30);
            let more = limit + 1;
            let position: Option<(Ts, String)> = services::decode_cursor(query.cursor.as_deref())?;
            let mut values: Vec<&dyn ToSql> = vec![&more];
            let mut before = "";
            if let Some((created, id)) = &position {
                values.extend([created as &dyn ToSql, id]);
                before = "WHERE (created_at, id) < (?2, ?3)";
            }
            let sql =
                format!("SELECT {} FROM media {before} ORDER BY created_at DESC, id DESC LIMIT ?1", Media::COLUMNS);
            let rows: Vec<Media> =
                db.prepare_cached(&sql)?.query_map(&values[..], Media::from_row)?.collect::<Result<_, _>>()?;
            let (rows, next) =
                services::page(rows, limit as usize, |last| services::encode_cursor(&(last.created_at, &last.id)));
            let items: Vec<Value> = rows.iter().map(|media| media.json(&settings)).collect();
            Ok(json!({ "items": items, "nextCursor": next }))
        })
        .await?;
    Ok(no_store(value))
}

/// The fields of an upload form.
#[derive(Default)]
pub struct UploadForm {
    pub file: Option<Vec<u8>>,
    pub resize: bool,
    pub title: String,
    pub caption: String,
    pub alt: String,
    pub order: Option<i64>,
}

fn unreadable(error: MultipartError) -> ApiError {
    if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
        ApiError::too_large()
    } else {
        ApiError::invalid("the upload form is not readable")
    }
}

impl UploadForm {
    pub async fn read(mut form: Multipart) -> ApiResult<Self> {
        let mut result = Self::default();
        while let Some(field) = form.next_field().await.map_err(unreadable)? {
            let name = field.name().unwrap_or_default().to_owned();
            if name == "file" {
                result.file = Some(field.bytes().await.map_err(unreadable)?.to_vec());
                continue;
            }
            let text = field.text().await.map_err(unreadable)?;
            match name.as_str() {
                "title" => result.title = text,
                "caption" => result.caption = text,
                "alt" => result.alt = text,
                "preserveOriginalDimensions" => {
                    result.resize = match text.trim() {
                        "true" | "1" => false,
                        "false" | "0" => true,
                        _ => return Err(ApiError::field(&["body", &name], "must be true or false")),
                    }
                }
                "order" => match text.trim().parse() {
                    Ok(order) => result.order = Some(order),
                    Err(_) => return Err(ApiError::field(&["body", "order"], "must be a whole number")),
                },
                _ => {}
            }
        }
        Ok(result)
    }

    /// Encodes the image and stores it, together with whatever `then` writes.
    pub async fn store<T: Send + 'static>(
        self,
        state: &AppState,
        then: impl FnOnce(&rusqlite::Connection, &Self, &Media) -> ApiResult<T> + Send + 'static,
    ) -> ApiResult<T> {
        let _one_at_a_time = state.upload_gate.lock().await;
        let (db, settings) = (state.db.clone(), state.settings.clone());
        blocking(move || {
            let Some(raw) = self.file.as_deref() else {
                return Err(ApiError::field(&["body", "file"], "请选择图片"));
            };
            let image = media::encode(raw, !self.resize, &settings)?;
            let _lock = media::backup_lock(&settings)?;
            db.write_blocking(|db| {
                let stored = media::store(db, &image, &settings)?;
                let details = json!({ "sha256": stored.sha256, "size": stored.size });
                services::audit(db, "media.upload", "media", Some(&stored.id), details)?;
                then(db, &self, &stored)
            })
        })
        .await
    }
}

pub async fn upload(_: AdminWrite, State(state): State<AppState>, form: Multipart) -> ApiResult<Response> {
    let settings = state.settings.clone();
    let form = UploadForm::read(form).await?;
    let media = form.store(&state, move |_, _, media| Ok(media.json(&settings))).await?;
    Ok(created(json!({ "media": media })))
}

pub async fn remove(_: AdminWrite, State(state): State<AppState>, Path(id): Path<String>) -> ApiResult<StatusCode> {
    let (db, settings) = (state.db.clone(), state.settings.clone());
    blocking(move || {
        let _lock = media::backup_lock(&settings)?;
        let path = db.write_blocking(|db| {
            let media = Media::load(db, &id)?.ok_or_else(|| ApiError::not_found("media not found"))?;
            let used = |sql: &str, value: &str| -> ApiResult<bool> {
                Ok(db.query_row(&format!("SELECT EXISTS ({sql})"), [value], |row| row.get(0))?)
            };
            if used("SELECT 1 FROM articles WHERE cover_media_id = ?1", &media.id)? {
                return Err(ApiError::conflict("media is used as an article cover"));
            }
            // The path holds the image's checksum, so finding it anywhere in the
            // text can only mean this image.
            if used("SELECT 1 FROM articles WHERE instr(content_html, ?1)", &media.path)? {
                return Err(ApiError::conflict("media is used in article content"));
            }
            if used(
                "SELECT 1 FROM projects
                 WHERE instr(content_html, ?1) OR instr(cover_url, ?1) OR instr(translations_json, ?1)",
                &media.path,
            )? {
                return Err(ApiError::conflict("media is used in a project"));
            }
            if used("SELECT 1 FROM gallery_images WHERE media_id = ?1", &media.id)? {
                return Err(ApiError::conflict("media is used in the public gallery"));
            }
            if used("SELECT 1 FROM site_profile WHERE instr(content_json, ?1)", &media.path)? {
                return Err(ApiError::conflict("media is used in the site settings"));
            }
            services::audit(db, "media.delete", "media", Some(&media.id), json!({ "sha256": media.sha256 }))?;
            db.execute("DELETE FROM media WHERE id = ?1", [&media.id])?;
            Ok(media.path)
        })?;
        // The database decides what exists. A file left behind does no harm.
        if let Some(Err(error)) = media::file_path(&path, &settings).map(std::fs::remove_file) {
            tracing::warn!("could not delete {path}: {error}");
        }
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}
