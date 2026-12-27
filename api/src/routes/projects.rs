//! Technical projects.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use rusqlite::{Connection, Row, ToSql, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::AppState;
use crate::config::Settings;
use crate::error::{ApiError, ApiResult};
use crate::extract::{Admin, AdminWrite, Body, Params, Validate};
use crate::language::{InLanguage, Language, Translations, prefer, take};
use crate::routes::{created, no_store};
use crate::services;
use crate::time::Ts;
use crate::validate;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fact {
    value: String,
    label: String,
    #[serde(default, skip_serializing_if = "Translations::is_empty")]
    translations: Translations<FactText>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct FactText {
    value: String,
    label: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StackItem {
    name: String,
    #[serde(default)]
    detail: String,
    #[serde(default, skip_serializing_if = "Translations::is_empty")]
    translations: Translations<StackText>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct StackText {
    name: String,
    detail: String,
}

#[derive(Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct ProjectText {
    title: String,
    kicker: String,
    summary: String,
    state_label: String,
    content_json: Value,
    /// Always rendered from `content_json`; empty if there is no text.
    content_html: String,
}

impl Default for ProjectText {
    fn default() -> Self {
        Self {
            title: String::new(),
            kicker: String::new(),
            summary: String::new(),
            state_label: String::new(),
            content_json: empty_document(),
            content_html: String::new(),
        }
    }
}

#[derive(Deserialize, Serialize, Clone, Copy, Default)]
#[serde(rename_all = "lowercase")]
enum Status {
    #[default]
    Draft,
    Published,
}

impl Status {
    fn as_str(self) -> &'static str {
        match self {
            Status::Draft => "draft",
            Status::Published => "published",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Write {
    slug: String,
    #[serde(default)]
    status: Status,
    title: String,
    #[serde(default)]
    kicker: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    state_label: String,
    #[serde(default)]
    cover_url: String,
    #[serde(default)]
    repository_url: String,
    #[serde(default)]
    facts: Vec<Fact>,
    #[serde(default)]
    stack: Vec<StackItem>,
    #[serde(default = "empty_document")]
    content_json: Value,
    #[serde(default)]
    translations: Translations<ProjectText>,
}

fn empty_document() -> Value {
    json!({ "type": "doc", "content": [] })
}

impl Validate for Write {
    fn validate(&mut self) -> ApiResult<()> {
        self.slug = services::normalise_slug(&self.slug)?;
        validate::line("title", &mut self.title, 1, 200)?;
        validate::line("kicker", &mut self.kicker, 0, 120)?;
        validate::line("summary", &mut self.summary, 0, 500)?;
        validate::line("stateLabel", &mut self.state_label, 0, 120)?;
        validate::link("repositoryUrl", &mut self.repository_url, 0, 500)?;
        validate::at_most("facts", self.facts.len(), 6)?;
        for fact in &mut self.facts {
            validate::line("facts", &mut fact.value, 1, 40)?;
            validate::line("facts", &mut fact.label, 1, 60)?;
            for text in fact.translations.values_mut() {
                validate::line("facts", &mut text.value, 0, 40)?;
                validate::line("facts", &mut text.label, 0, 60)?;
            }
        }
        validate::at_most("stack", self.stack.len(), 12)?;
        for item in &mut self.stack {
            validate::line("stack", &mut item.name, 1, 60)?;
            validate::line("stack", &mut item.detail, 0, 300)?;
            for text in item.translations.values_mut() {
                validate::line("stack", &mut text.name, 0, 60)?;
                validate::line("stack", &mut text.detail, 0, 300)?;
            }
        }
        for text in self.translations.values_mut() {
            validate::line("title", &mut text.title, 0, 200)?;
            validate::line("kicker", &mut text.kicker, 0, 120)?;
            validate::line("summary", &mut text.summary, 0, 500)?;
            validate::line("stateLabel", &mut text.state_label, 0, 120)?;
        }
        Ok(())
    }
}

const SELECT: &str = "SELECT id, slug, status, sort_order, title, kicker, summary, state_label, cover_url,
    repository_url, facts_json, stack_json, content_json, content_html, created_at, updated_at, translations_json
    FROM projects";
const ORDER: &str = "ORDER BY sort_order, created_at";

fn json_column<T: DeserializeOwned + Default>(row: &Row, index: usize) -> rusqlite::Result<T> {
    let text: String = row.get(index)?;
    Ok(serde_json::from_str(&text).unwrap_or_default())
}

struct Shown {
    text: ProjectText,
    facts: Vec<Fact>,
    stack: Vec<StackItem>,
}

impl Shown {
    fn read(row: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            text: ProjectText {
                title: row.get(4)?,
                kicker: row.get(5)?,
                summary: row.get(6)?,
                state_label: row.get(7)?,
                content_json: json_column(row, 12)?,
                content_html: row.get(13)?,
            },
            facts: json_column(row, 10)?,
            stack: json_column(row, 11)?,
        })
    }

    fn localise(&mut self, language: Language, mut translations: Translations<ProjectText>) {
        let text = take(&mut translations, language);
        prefer(&mut self.text.title, text.title);
        prefer(&mut self.text.kicker, text.kicker);
        prefer(&mut self.text.summary, text.summary);
        prefer(&mut self.text.state_label, text.state_label);
        prefer(&mut self.text.content_html, text.content_html);
        for fact in &mut self.facts {
            let text = take(&mut fact.translations, language);
            prefer(&mut fact.value, text.value);
            prefer(&mut fact.label, text.label);
        }
        for item in &mut self.stack {
            let text = take(&mut item.translations, language);
            prefer(&mut item.name, text.name);
            prefer(&mut item.detail, text.detail);
        }
    }

    fn json(&self, row: &Row) -> rusqlite::Result<Value> {
        Ok(json!({
            "id": row.get::<_, String>(0)?,
            "slug": row.get::<_, String>(1)?,
            "title": self.text.title,
            "kicker": self.text.kicker,
            "summary": self.text.summary,
            "stateLabel": self.text.state_label,
            "coverUrl": row.get::<_, String>(8)?,
            "repositoryUrl": row.get::<_, String>(9)?,
            "facts": self.facts,
            "stack": self.stack,
            "contentHtml": self.text.content_html,
            "updatedAt": row.get::<_, Ts>(15)?,
        }))
    }
}

fn public_json(language: Language) -> impl Fn(&Row) -> rusqlite::Result<Value> {
    move |row| {
        let mut shown = Shown::read(row)?;
        shown.localise(language, json_column(row, 16)?);
        shown.json(row)
    }
}

fn admin_json(row: &Row) -> rusqlite::Result<Value> {
    let shown = Shown::read(row)?;
    let mut value = shown.json(row)?;
    value["contentJson"] = shown.text.content_json;
    value["translations"] = json!(json_column::<Translations<ProjectText>>(row, 16)?);
    value["status"] = row.get::<_, String>(2)?.into();
    value["sortOrder"] = row.get::<_, i64>(3)?.into();
    value["createdAt"] = json!(row.get::<_, Ts>(14)?);
    Ok(value)
}

fn fetch(
    db: &Connection,
    rest: &str,
    values: &[&dyn ToSql],
    shape: impl Fn(&Row) -> rusqlite::Result<Value>,
) -> ApiResult<Vec<Value>> {
    let mut statement = db.prepare_cached(&format!("{SELECT} {rest}"))?;
    Ok(statement.query_map(values, shape)?.collect::<Result<_, _>>()?)
}

fn one(db: &Connection, id: &str) -> ApiResult<Value> {
    fetch(db, "WHERE id = ?1", &[&id], admin_json)?.pop().ok_or_else(|| ApiError::not_found("project not found"))
}

pub async fn list(State(state): State<AppState>, Params(query): Params<InLanguage>) -> ApiResult<Json<Value>> {
    let rest = format!("WHERE status = 'published' {ORDER}");
    let items = state.db.read(move |db| fetch(db, &rest, &[], public_json(query.language))).await?;
    Ok(Json(json!({ "items": items })))
}

pub async fn show(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Params(query): Params<InLanguage>,
) -> ApiResult<Json<Value>> {
    let found = state
        .db
        .read(move |db| fetch(db, "WHERE slug = ?1 AND status = 'published'", &[&slug], public_json(query.language)))
        .await?
        .pop();
    let project = found.ok_or_else(|| ApiError::not_found("project not found"))?;
    Ok(Json(json!({ "project": project })))
}

pub async fn admin_list(_: Admin, State(state): State<AppState>) -> ApiResult<Response> {
    let items = state.db.read(|db| fetch(db, ORDER, &[], admin_json)).await?;
    Ok(no_store(json!({ "items": items })))
}

pub async fn admin_show(_: Admin, State(state): State<AppState>, Path(id): Path<String>) -> ApiResult<Response> {
    let project = state.db.read(move |db| one(db, &id)).await?;
    Ok(no_store(json!({ "project": project })))
}

fn save(db: &Connection, id: &str, mut input: Write, settings: &Settings) -> ApiResult<()> {
    validate::image("coverUrl", &mut input.cover_url, 500, &settings.media_public_base_url)?;
    let body = services::render(&input.content_json, settings)?;
    for text in input.translations.values_mut() {
        let body = services::render(&text.content_json, settings)?;
        let is_blank = body.text.trim().is_empty() && !body.html.contains("<img");
        text.content_json = body.document;
        text.content_html = if is_blank { String::new() } else { body.html };
    }
    let taken: bool = db.query_row(
        "SELECT EXISTS (SELECT 1 FROM projects WHERE slug = ?1 AND id <> ?2)",
        [&input.slug, id],
        |row| row.get(0),
    )?;
    if taken {
        return Err(ApiError::conflict("slug is already in use"));
    }
    db.execute(
        "INSERT INTO projects (id, slug, status, sort_order, title, kicker, summary, state_label, cover_url,
            repository_url, facts_json, stack_json, content_json, content_html, created_at, updated_at,
            translations_json)
         VALUES (?1, ?2, ?3, (SELECT COALESCE(MAX(sort_order), 0) + 10 FROM projects), ?4, ?5, ?6, ?7, ?8, ?9, ?10,
            ?11, ?12, ?13, ?14, ?14, ?15)
         ON CONFLICT (id) DO UPDATE SET slug = ?2, status = ?3, title = ?4, kicker = ?5, summary = ?6,
            state_label = ?7, cover_url = ?8, repository_url = ?9, facts_json = ?10, stack_json = ?11,
            content_json = ?12, content_html = ?13, updated_at = ?14, translations_json = ?15",
        params![
            id,
            input.slug,
            input.status.as_str(),
            input.title,
            input.kicker,
            input.summary,
            input.state_label,
            input.cover_url,
            input.repository_url,
            json!(input.facts).to_string(),
            json!(input.stack).to_string(),
            body.document.to_string(),
            body.html,
            Ts::now(),
            json!(input.translations).to_string()
        ],
    )?;
    Ok(())
}

pub async fn create(_: AdminWrite, State(state): State<AppState>, Body(input): Body<Write>) -> ApiResult<Response> {
    let settings = state.settings.clone();
    let project = state
        .db
        .write(move |db| {
            let id = services::new_id();
            let details = json!({ "slug": input.slug });
            save(db, &id, input, &settings)?;
            services::audit(db, "project.create", "project", Some(&id), details)?;
            one(db, &id)
        })
        .await?;
    Ok(created(json!({ "project": project })))
}

pub async fn update(
    _: AdminWrite,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(input): Body<Write>,
) -> ApiResult<Response> {
    let settings = state.settings.clone();
    let project = state
        .db
        .write(move |db| {
            one(db, &id)?;
            let details = json!({ "slug": input.slug, "status": input.status });
            save(db, &id, input, &settings)?;
            services::audit(db, "project.update", "project", Some(&id), details)?;
            one(db, &id)
        })
        .await?;
    Ok(no_store(json!({ "project": project })))
}

pub async fn remove(_: AdminWrite, State(state): State<AppState>, Path(id): Path<String>) -> ApiResult<StatusCode> {
    state
        .db
        .write(move |db| {
            let project = one(db, &id)?;
            services::audit(db, "project.delete", "project", Some(&id), json!({ "slug": project["slug"] }))?;
            db.execute("DELETE FROM projects WHERE id = ?1", [&id])?;
            Ok(StatusCode::NO_CONTENT)
        })
        .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Reorder {
    pub ordered_ids: Vec<String>,
}

impl Validate for Reorder {
    fn validate(&mut self) -> ApiResult<()> {
        validate::ordered_ids(&self.ordered_ids)
    }
}

impl Reorder {
    /// The full new order: the ids sent, then every other row in the order it
    /// already had.
    pub fn complete(&self, current: Vec<String>, missing_code: &str) -> ApiResult<Vec<String>> {
        let missing: Vec<&String> = self.ordered_ids.iter().filter(|id| !current.contains(id)).collect();
        if !missing.is_empty() {
            return Err(ApiError::new(StatusCode::NOT_FOUND, json!({ "code": missing_code, "ids": missing })));
        }
        let rest = current.into_iter().filter(|id| !self.ordered_ids.contains(id));
        Ok(self.ordered_ids.iter().cloned().chain(rest).collect())
    }
}

pub async fn reorder(_: AdminWrite, State(state): State<AppState>, Body(order): Body<Reorder>) -> ApiResult<Response> {
    let items = state
        .db
        .write(move |db| {
            let current: Vec<String> = db
                .prepare(&format!("SELECT id FROM projects {ORDER}"))?
                .query_map([], |row| row.get(0))?
                .collect::<Result<_, _>>()?;
            for (index, id) in order.complete(current, "projects_not_found")?.iter().enumerate() {
                db.execute("UPDATE projects SET sort_order = ?2 WHERE id = ?1", params![id, index as i64 * 10])?;
            }
            services::audit(db, "project.reorder", "project", None, json!({}))?;
            fetch(db, ORDER, &[], admin_json)
        })
        .await?;
    Ok(no_store(json!({ "items": items })))
}
