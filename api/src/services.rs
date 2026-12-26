//! Pieces several routes share: slugs, tags, cursors, the audit log, and
//! loading articles.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::config::Settings;
use crate::content::{self, Rendered};
use crate::error::{ApiError, ApiResult};
use crate::security::sha256_hex;
use crate::time::Ts;

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub fn audit(db: &Connection, action: &str, entity: &str, id: Option<&str>, details: Value) -> ApiResult<()> {
    db.execute(
        "INSERT INTO audit_logs (action, entity_type, entity_id, details_json, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![action, entity, id, details.to_string(), Ts::now()],
    )?;
    Ok(())
}

pub fn render(document: &Value, settings: &Settings) -> ApiResult<Rendered> {
    content::render(document, &settings.media_public_base_url).map_err(ApiError::invalid)
}

// --- Cursors ---------------------------------------------------------------------

pub fn encode_cursor<T: Serialize>(position: &T) -> String {
    URL_SAFE_NO_PAD.encode(serde_json::to_vec(position).unwrap_or_default())
}

pub fn decode_cursor<T: DeserializeOwned>(cursor: Option<&str>) -> ApiResult<Option<T>> {
    let Some(cursor) = cursor.filter(|cursor| !cursor.is_empty()) else { return Ok(None) };
    let decoded = URL_SAFE_NO_PAD.decode(cursor.trim_end_matches('=')).ok();
    match decoded.and_then(|bytes| serde_json::from_slice(&bytes).ok()) {
        Some(position) => Ok(Some(position)),
        None => Err(ApiError::invalid("invalid cursor")),
    }
}

/// Splits off the extra row that shows there is another page.
pub fn page<T>(mut rows: Vec<T>, limit: usize, cursor: impl Fn(&T) -> String) -> (Vec<T>, Option<String>) {
    if rows.len() <= limit {
        return (rows, None);
    }
    rows.truncate(limit);
    let next = rows.last().map(cursor);
    (rows, next)
}

// --- Slugs and tags ----------------------------------------------------------------

pub fn normalise_slug(value: &str) -> ApiResult<String> {
    let lower = value.trim().to_lowercase();
    let parts: Vec<&str> = lower
        .split(|char: char| char.is_whitespace() || matches!(char, '-' | '_'))
        .filter(|part| !part.is_empty())
        .collect();
    let slug = parts.join("-");
    let valid = !slug.is_empty()
        && slug.len() <= 160
        && slug.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
    if valid {
        Ok(slug)
    } else {
        Err(ApiError::invalid("slug must contain lowercase ASCII letters, numbers, and single hyphens"))
    }
}

fn ascii_words(text: &str) -> String {
    let lower = text.to_lowercase();
    let words: Vec<&str> =
        lower.split(|char: char| !char.is_ascii_alphanumeric()).filter(|word| !word.is_empty()).collect();
    words.join("-")
}

pub fn generated_slug(title: &str) -> String {
    let mut slug = ascii_words(title);
    slug.truncate(140);
    let slug = slug.trim_matches('-');
    if slug.is_empty() { format!("article-{:08x}", rand::random::<u32>()) } else { slug.to_owned() }
}

fn tag_slug(name: &str) -> String {
    let mut slug = ascii_words(name);
    slug.truncate(52);
    if slug.is_empty() { format!("tag-{}", &sha256_hex(name.to_lowercase())[..12]) } else { slug }
}

/// Checks that no other article uses the slug, now or as an old address.
pub fn unique_slug(db: &Connection, value: &str, article_id: Option<&str>) -> ApiResult<String> {
    let slug = normalise_slug(value)?;
    let taken: bool = db.query_row(
        "SELECT EXISTS (SELECT 1 FROM articles WHERE slug = ?1 AND id IS NOT ?2)
             OR EXISTS (SELECT 1 FROM slug_redirects WHERE old_slug = ?1 AND article_id IS NOT ?2)",
        params![slug, article_id],
        |row| row.get(0),
    )?;
    if taken { Err(ApiError::conflict("slug is already in use")) } else { Ok(slug) }
}

/// Replaces an article's tags, creating the ones that do not exist yet.
pub fn set_tags(db: &Connection, article_id: &str, names: &[String]) -> ApiResult<()> {
    db.execute("DELETE FROM article_tags WHERE article_id = ?1", [article_id])?;
    for name in names {
        let existing: Option<i64> = db
            .query_row(
                "SELECT id FROM tags WHERE name = ?1 OR lower(name) = ?2 ORDER BY name = ?1 DESC LIMIT 1",
                params![name, name.to_lowercase()],
                |row| row.get(0),
            )
            .optional()?;
        let id = match existing {
            Some(id) => id,
            None => {
                let base = tag_slug(name);
                let mut slug = base.clone();
                let mut suffix = 2;
                while db.query_row("SELECT EXISTS (SELECT 1 FROM tags WHERE slug = ?1)", [&slug], |row| row.get(0))? {
                    slug = format!("{base}-{suffix}");
                    suffix += 1;
                }
                db.execute("INSERT INTO tags (name, slug) VALUES (?1, ?2)", [name, &slug])?;
                db.last_insert_rowid()
            }
        };
        db.execute("INSERT OR IGNORE INTO article_tags (article_id, tag_id) VALUES (?1, ?2)", params![article_id, id])?;
    }
    Ok(())
}

// --- Articles ------------------------------------------------------------------------

pub struct Article {
    pub id: String,
    pub slug: String,
    pub status: String,
    pub is_pinned: bool,
    pub title: String,
    pub summary: String,
    pub cover_media_id: Option<String>,
    pub cover_path: Option<String>,
    pub content_json: String,
    pub content_html: String,
    pub content_text: String,
    pub writing_mode: String,
    pub content_language: String,
    pub reading_minutes: i64,
    pub revision: i64,
    pub published_at: Option<Ts>,
    pub scheduled_at: Option<Ts>,
    pub created_at: Ts,
    pub updated_at: Ts,
    /// Sorted by name.
    pub tags: Vec<String>,
}

impl Article {
    const SELECT: &str = "SELECT a.id, a.slug, a.status, a.is_pinned, a.title, a.summary, a.cover_media_id,
        (SELECT path FROM media WHERE media.id = a.cover_media_id), a.content_json, a.content_html, a.content_text,
        a.writing_mode, a.content_language, a.reading_minutes, a.revision, a.published_at, a.scheduled_at,
        a.created_at, a.updated_at FROM articles a";

    fn from_row(row: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            slug: row.get(1)?,
            status: row.get(2)?,
            is_pinned: row.get(3)?,
            title: row.get(4)?,
            summary: row.get(5)?,
            cover_media_id: row.get(6)?,
            cover_path: row.get(7)?,
            content_json: row.get(8)?,
            content_html: row.get(9)?,
            content_text: row.get(10)?,
            writing_mode: row.get(11)?,
            content_language: row.get(12)?,
            reading_minutes: row.get(13)?,
            revision: row.get(14)?,
            published_at: row.get(15)?,
            scheduled_at: row.get(16)?,
            created_at: row.get(17)?,
            updated_at: row.get(18)?,
            tags: Vec::new(),
        })
    }

    /// `rest` is everything after `FROM articles a`.
    pub fn query(db: &Connection, rest: &str, values: &[&dyn rusqlite::ToSql]) -> ApiResult<Vec<Self>> {
        let mut statement = db.prepare_cached(&format!("{} {rest}", Self::SELECT))?;
        let mut articles: Vec<Self> = statement.query_map(values, Self::from_row)?.collect::<Result<_, _>>()?;
        let mut tags = db.prepare_cached(
            "SELECT t.name FROM tags t JOIN article_tags l ON l.tag_id = t.id WHERE l.article_id = ?1",
        )?;
        for article in &mut articles {
            article.tags = tags.query_map([&article.id], |row| row.get(0))?.collect::<Result<_, _>>()?;
            article.tags.sort_by_key(|name| name.to_lowercase());
        }
        Ok(articles)
    }

    pub fn load(db: &Connection, id: &str) -> ApiResult<Self> {
        Self::query(db, "WHERE a.id = ?1", &[&id])?.pop().ok_or_else(|| ApiError::not_found("article not found"))
    }

    pub fn published(db: &Connection, slug: &str) -> ApiResult<Self> {
        Self::query(db, &format!("WHERE a.slug = ?2 AND {PUBLISHED}"), &[&Ts::now(), &slug])?
            .pop()
            .ok_or_else(|| ApiError::not_found("article not found"))
    }

    pub fn expect_revision(&self, expected: i64) -> ApiResult<()> {
        if self.revision == expected {
            return Ok(());
        }
        Err(ApiError::conflict(json!({ "code": "revision_conflict", "currentRevision": self.revision })))
    }

    pub fn summary_json(&self, settings: &Settings) -> Value {
        json!({
            "id": self.id,
            "slug": self.slug,
            "isPinned": self.is_pinned,
            "title": self.title,
            "summary": self.summary,
            "coverUrl": self.cover_path.as_ref().map(|path| settings.media_url(path)),
            "tags": self.tags,
            "writingMode": self.writing_mode,
            "contentLanguage": self.content_language,
            "readingMinutes": self.reading_minutes,
            "wordCount": content::word_count(&self.content_text),
            "publishedAt": self.published_at,
            "updatedAt": self.updated_at,
        })
    }

    pub fn public_json(&self, settings: &Settings) -> Value {
        let mut value = self.summary_json(settings);
        value["contentHtml"] = self.content_html.as_str().into();
        value
    }

    pub fn admin_json(&self, settings: &Settings) -> Value {
        let mut value = self.public_json(settings);
        value["status"] = self.status.as_str().into();
        value["contentJson"] = serde_json::from_str(&self.content_json).unwrap_or(Value::Null);
        value["scheduledAt"] = json!(self.scheduled_at);
        value["createdAt"] = json!(self.created_at);
        value["revision"] = self.revision.into();
        value
    }

    /// Takes over a newly rendered body.
    pub fn set_body(&mut self, body: Rendered) {
        self.content_json = body.document.to_string();
        self.content_html = body.html;
        self.content_text = body.text;
        self.reading_minutes = body.reading_minutes;
    }

    /// Stores every column except the tags.
    pub fn save(&self, db: &Connection) -> ApiResult<()> {
        db.execute(
            "INSERT INTO articles (id, slug, status, is_pinned, title, summary, cover_media_id, content_json,
                content_html, content_text, writing_mode, content_language, reading_minutes, revision, published_at,
                scheduled_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)
             ON CONFLICT (id) DO UPDATE SET slug = ?2, status = ?3, is_pinned = ?4, title = ?5, summary = ?6,
                cover_media_id = ?7, content_json = ?8, content_html = ?9, content_text = ?10, writing_mode = ?11,
                content_language = ?12, reading_minutes = ?13, revision = ?14, published_at = ?15, scheduled_at = ?16,
                updated_at = ?18",
            params![
                self.id,
                self.slug,
                self.status,
                self.is_pinned,
                self.title,
                self.summary,
                self.cover_media_id,
                self.content_json,
                self.content_html,
                self.content_text,
                self.writing_mode,
                self.content_language,
                self.reading_minutes,
                self.revision,
                self.published_at,
                self.scheduled_at,
                self.created_at,
                self.updated_at
            ],
        )?;
        Ok(())
    }

    /// Keeps the current state as a revision that can be restored later.
    pub fn keep_revision(&self, db: &Connection, reason: &str) -> ApiResult<()> {
        let snapshot = json!({
            "slug": self.slug,
            "status": self.status,
            "title": self.title,
            "summary": self.summary,
            "coverMediaId": self.cover_media_id,
            "tags": self.tags,
            "contentJson": serde_json::from_str::<Value>(&self.content_json).unwrap_or(Value::Null),
            "contentHtml": self.content_html,
            "contentText": self.content_text,
            "writingMode": self.writing_mode,
            "contentLanguage": self.content_language,
            "readingMinutes": self.reading_minutes,
            "publishedAt": self.published_at,
            "scheduledAt": self.scheduled_at,
        });
        db.execute(
            "INSERT INTO article_revisions (article_id, revision, snapshot_json, reason, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![self.id, self.revision, snapshot.to_string(), reason, Ts::now()],
        )?;
        Ok(())
    }

    /// Changes the address. Once an article has been public, its old address
    /// keeps leading to it.
    pub fn move_to(&mut self, db: &Connection, slug: &str) -> ApiResult<()> {
        let slug = unique_slug(db, slug, Some(&self.id))?;
        if slug == self.slug {
            return Ok(());
        }
        db.execute("DELETE FROM slug_redirects WHERE old_slug = ?1", [&slug])?;
        let old = std::mem::replace(&mut self.slug, slug);
        if self.published_at.is_some() {
            db.execute(
                "INSERT INTO slug_redirects (old_slug, article_id, created_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT (old_slug) DO UPDATE SET article_id = ?2",
                params![old, self.id, Ts::now()],
            )?;
        }
        Ok(())
    }
}

/// SQL condition for articles the public may see; `?1` is the current time.
pub const PUBLISHED: &str = "a.status = 'published' AND a.published_at IS NOT NULL AND a.published_at <= ?1";
