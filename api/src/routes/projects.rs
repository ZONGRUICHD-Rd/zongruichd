//! Technical projects.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use rusqlite::{Connection, Row, ToSql, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::AppState;
use crate::config::Settings;
use crate::error::{ApiError, ApiResult};
use crate::extract::{Admin, AdminWrite, Body, Validate};
use crate::routes::{created, no_store};
use crate::services;
use crate::time::Ts;
use crate::validate;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fact {
    value: String,
    label: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StackItem {
    name: String,
    #[serde(default)]
    detail: String,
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
        }
        validate::at_most("stack", self.stack.len(), 12)?;
        for item in &mut self.stack {
            validate::line("stack", &mut item.name, 1, 60)?;
            validate::line("stack", &mut item.detail, 0, 300)?;
        }
        Ok(())
    }
}

const SELECT: &str = "SELECT id, slug, status, sort_order, title, kicker, summary, state_label, cover_url,
    repository_url, facts_json, stack_json, content_json, content_html, created_at, updated_at FROM projects";
const ORDER: &str = "ORDER BY sort_order, created_at";

fn json_column(row: &Row, index: usize) -> rusqlite::Result<Value> {
    let text: String = row.get(index)?;
    Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
}

fn public_json(row: &Row) -> rusqlite::Result<Value> {
    Ok(json!({
        "id": row.get::<_, String>(0)?,
        "slug": row.get::<_, String>(1)?,
        "title": row.get::<_, String>(4)?,
        "kicker": row.get::<_, String>(5)?,
        "summary": row.get::<_, String>(6)?,
        "stateLabel": row.get::<_, String>(7)?,
        "coverUrl": row.get::<_, String>(8)?,
        "repositoryUrl": row.get::<_, String>(9)?,
        "facts": json_column(row, 10)?,
        "stack": json_column(row, 11)?,
        "contentHtml": row.get::<_, String>(13)?,
        "updatedAt": row.get::<_, Ts>(15)?,
    }))
}

fn admin_json(row: &Row) -> rusqlite::Result<Value> {
    let mut value = public_json(row)?;
    value["status"] = row.get::<_, String>(2)?.into();
    value["sortOrder"] = row.get::<_, i64>(3)?.into();
    value["contentJson"] = json_column(row, 12)?;
    value["createdAt"] = json!(row.get::<_, Ts>(14)?);
    Ok(value)
}

fn fetch(
    db: &Connection,
    rest: &str,
    values: &[&dyn ToSql],
    shape: fn(&Row) -> rusqlite::Result<Value>,
) -> ApiResult<Vec<Value>> {
    let mut statement = db.prepare_cached(&format!("{SELECT} {rest}"))?;
    Ok(statement.query_map(values, shape)?.collect::<Result<_, _>>()?)
}

fn one(db: &Connection, id: &str) -> ApiResult<Value> {
    fetch(db, "WHERE id = ?1", &[&id], admin_json)?.pop().ok_or_else(|| ApiError::not_found("project not found"))
}

pub async fn list(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let rest = format!("WHERE status = 'published' {ORDER}");
    let items = state.db.read(move |db| fetch(db, &rest, &[], public_json)).await?;
    Ok(Json(json!({ "items": items })))
}

pub async fn show(State(state): State<AppState>, Path(slug): Path<String>) -> ApiResult<Json<Value>> {
    let found = state
        .db
        .read(move |db| fetch(db, "WHERE slug = ?1 AND status = 'published'", &[&slug], public_json))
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
            repository_url, facts_json, stack_json, content_json, content_html, created_at, updated_at)
         VALUES (?1, ?2, ?3, (SELECT COALESCE(MAX(sort_order), 0) + 10 FROM projects), ?4, ?5, ?6, ?7, ?8, ?9, ?10,
            ?11, ?12, ?13, ?14, ?14)
         ON CONFLICT (id) DO UPDATE SET slug = ?2, status = ?3, title = ?4, kicker = ?5, summary = ?6,
            state_label = ?7, cover_url = ?8, repository_url = ?9, facts_json = ?10, stack_json = ?11,
            content_json = ?12, content_html = ?13, updated_at = ?14",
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
            Ts::now()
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
