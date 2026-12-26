//! Uploaded images: re-encoded to WebP without their metadata, then stored
//! under a name made from their contents.

use std::fs::{self, File};
use std::io::{self, Cursor, Write as _};
use std::path::{Path, PathBuf};

use axum::http::StatusCode;
use image::{DynamicImage, ImageDecoder as _, ImageFormat, ImageReader, imageops::FilterType};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde_json::{Value, json};

use crate::config::Settings;
use crate::error::{ApiError, ApiResult};
use crate::security::sha256_hex;
use crate::services;
use crate::time::Ts;

const RESIZED_EDGE: u32 = 2000;
/// The longest side a WebP image can have.
const WEBP_EDGE: u32 = 16_383;

pub struct Media {
    pub id: String,
    pub path: String,
    pub mime_type: String,
    pub width: i64,
    pub height: i64,
    pub size: i64,
    pub sha256: String,
    pub created_at: Ts,
}

impl Media {
    pub const COLUMNS: &str = "id, path, mime_type, width, height, size_bytes, sha256, created_at";

    pub fn from_row(row: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            path: row.get(1)?,
            mime_type: row.get(2)?,
            width: row.get(3)?,
            height: row.get(4)?,
            size: row.get(5)?,
            sha256: row.get(6)?,
            created_at: row.get(7)?,
        })
    }

    pub fn load(db: &Connection, id: &str) -> ApiResult<Option<Self>> {
        let sql = format!("SELECT {} FROM media WHERE id = ?1", Self::COLUMNS);
        Ok(db.query_row(&sql, [id], Self::from_row).optional()?)
    }

    pub fn json(&self, settings: &Settings) -> Value {
        json!({
            "id": self.id,
            "url": settings.media_url(&self.path),
            "mimeType": self.mime_type,
            "width": self.width,
            "height": self.height,
            "size": self.size,
            "sha256": self.sha256,
            "createdAt": self.created_at,
        })
    }
}

/// Held while files and rows change together, so the nightly backup never
/// sees one without the other. The backup script takes the same lock.
pub struct BackupLock(#[expect(dead_code, reason = "dropping the file releases the lock")] File);

pub fn backup_lock(settings: &Settings) -> ApiResult<BackupLock> {
    let file = backup_lock_file(settings)?;
    file.lock()?;
    Ok(BackupLock(file))
}

/// Opens the lock file, creating it if needed. The backup cannot create it:
/// it may only read this folder.
pub fn backup_lock_file(settings: &Settings) -> io::Result<File> {
    fs::create_dir_all(&settings.media_dir)?;
    let path = settings.media_dir.parent().unwrap_or(&settings.media_dir).join(".media-backup.lock");
    File::options().create(true).truncate(false).read(true).write(true).open(path)
}

pub struct Encoded {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Decodes an upload and encodes it again. Nothing of the original file
/// survives except its pixels.
pub fn encode(raw: &[u8], keep_dimensions: bool, settings: &Settings) -> ApiResult<Encoded> {
    if raw.is_empty() {
        return Err(ApiError::invalid("image is empty"));
    }
    if raw.len() > settings.max_upload_bytes {
        let limit = settings.max_upload_bytes >> 20;
        return Err(ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, format!("image exceeds the {limit} MiB limit")));
    }
    let invalid = |_| ApiError::invalid("file is not a valid supported image");
    let reader = ImageReader::new(Cursor::new(raw)).with_guessed_format().map_err(ApiError::from)?;
    match reader.format() {
        Some(ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP) => {}
        Some(_) => {
            return Err(ApiError::new(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "only JPEG, PNG, and WebP images are accepted",
            ));
        }
        None => return Err(ApiError::invalid("file is not a valid supported image")),
    }
    let mut decoder = reader.into_decoder().map_err(invalid)?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > settings.max_image_pixels {
        return Err(ApiError::invalid("image dimensions are too large"));
    }
    let orientation = decoder.orientation().map_err(invalid)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(invalid)?;
    image.apply_orientation(orientation);
    let longest = image.width().max(image.height());
    if !keep_dimensions && longest > RESIZED_EDGE {
        image = image.resize(RESIZED_EDGE, RESIZED_EDGE, FilterType::Lanczos3);
    } else if longest > WEBP_EDGE {
        return Err(ApiError::invalid("image is too long to keep its dimensions; let the server resize it"));
    }

    let (width, height) = (image.width(), image.height());
    let mut options = webp::WebPConfig::new().map_err(|()| ApiError::internal("WebP is not available"))?;
    options.quality = 88.0;
    options.method = 5;
    let bytes = if image.color().has_alpha() {
        let pixels = image.into_rgba8();
        webp::Encoder::from_rgba(&pixels, width, height)
            .encode_advanced(&options)
            .map_err(|error| ApiError::internal(format!("WebP encoding failed: {error:?}")))?
            .to_vec()
    } else {
        let pixels = image.into_rgb8();
        webp::Encoder::from_rgb(&pixels, width, height)
            .encode_advanced(&options)
            .map_err(|error| ApiError::internal(format!("WebP encoding failed: {error:?}")))?
            .to_vec()
    };
    Ok(Encoded { bytes, width, height })
}

#[cfg(unix)]
fn restrict(file: &File) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    file.set_permissions(fs::Permissions::from_mode(0o640))
}

#[cfg(not(unix))]
fn restrict(_file: &File) -> std::io::Result<()> {
    Ok(())
}

/// Writes next to the target first, so a crash never leaves half an image
/// under its final name.
fn write_file(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let folder = target.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(folder)?;
    let temporary = folder.join(format!(".upload-{}", services::new_id()));
    let written = (|| {
        let mut file = File::create_new(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        restrict(&file)?;
        drop(file);
        fs::rename(&temporary, target)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

/// Stores an encoded image, or returns the existing one with equal contents.
pub fn store(db: &Connection, image: &Encoded, settings: &Settings) -> ApiResult<Media> {
    let sha256 = sha256_hex(&image.bytes);
    let existing: Option<String> =
        db.query_row("SELECT id FROM media WHERE sha256 = ?1", [&sha256], |row| row.get(0)).optional()?;
    if let Some(media) = existing.map(|id| Media::load(db, &id)).transpose()?.flatten() {
        return Ok(media);
    }
    let now = Ts::now();
    let media = Media {
        id: services::new_id(),
        path: format!("{}/{sha256}.webp", now.0.format("%Y/%m")),
        mime_type: "image/webp".into(),
        width: image.width.into(),
        height: image.height.into(),
        size: image.bytes.len() as i64,
        sha256,
        created_at: now,
    };
    write_file(&settings.media_dir.join(&media.path), &image.bytes)?;
    db.execute(
        "INSERT INTO media (id, path, mime_type, width, height, size_bytes, sha256, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            media.id,
            media.path,
            media.mime_type,
            media.width,
            media.height,
            media.size,
            media.sha256,
            media.created_at
        ],
    )?;
    Ok(media)
}

/// Where a media path lives on disk, or `None` for anything that is not a
/// plain `folder/name.webp` path.
pub fn file_path(relative: &str, settings: &Settings) -> Option<PathBuf> {
    let plain = |part: &str| {
        !part.is_empty()
            && !part.starts_with('.')
            && part.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
    };
    (relative.ends_with(".webp") && relative.split('/').all(plain)).then(|| settings.media_dir.join(relative))
}
