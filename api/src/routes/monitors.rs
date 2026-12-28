//! The status page, and what it watches.

use std::collections::HashMap;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use chrono::Duration;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::Url;

use crate::AppState;
use crate::error::{ApiError, ApiResult};
use crate::extract::{Admin, AdminWrite, Body, Params, Validate};
use crate::language::{InLanguage, Language, Translations, prefer, take};
use crate::monitor::{DAYS, Kind, host_and_port, is_unit, status_codes};
use crate::routes::projects::Reorder;
use crate::routes::{created, no_store};
use crate::services;
use crate::time::Ts;
use crate::validate;

/// Older results say nothing about now.
const FRESH_MINUTES: i64 = 5;
const OUTAGE_DAYS: i64 = 30;
const MAX_OUTAGES: i64 = 30;

#[derive(Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct MonitorText {
    name: String,
    group: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Write {
    name: String,
    group: String,
    kind: Kind,
    target: String,
    #[serde(default)]
    expect: String,
    #[serde(default)]
    is_public: bool,
    #[serde(default)]
    translations: Translations<MonitorText>,
}

impl Validate for Write {
    fn validate(&mut self) -> ApiResult<()> {
        validate::line("name", &mut self.name, 1, 60)?;
        validate::line("group", &mut self.group, 1, 60)?;
        for text in self.translations.values_mut() {
            validate::line("name", &mut text.name, 0, 60)?;
            validate::line("group", &mut text.group, 0, 60)?;
        }
        validate::line("target", &mut self.target, 1, 300)?;
        validate::line("expect", &mut self.expect, 0, 60)?;
        let fine = match self.kind {
            Kind::Http => {
                Url::parse(&self.target).is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.has_host())
            }
            Kind::Tcp => host_and_port(&self.target).is_some(),
            Kind::Unit => is_unit(&self.target),
        };
        if !fine {
            let hint = match self.kind {
                Kind::Http => "请填写完整网址，以 https:// 或 http:// 开头",
                Kind::Tcp => "请填写 主机:端口，例如 127.0.0.1:25",
                Kind::Unit => "请填写 systemd 服务名，例如 nginx.service",
            };
            return Err(ApiError::field(&["body", "target"], hint));
        }
        if self.kind == Kind::Http && !self.expect.is_empty() && status_codes(&self.expect).is_none() {
            return Err(ApiError::field(&["body", "expect"], "请填写状态码，例如 200 或 200,401"));
        }
        Ok(())
    }
}

const ORDER: &str = "ORDER BY sort_order, created_at";

struct Monitor {
    id: String,
    text: MonitorText,
    translations: Translations<MonitorText>,
    is_up: Option<bool>,
    checked_at: Option<Ts>,
}

impl Monitor {
    const COLUMNS: &str = "id, name, group_name, translations_json, is_up, checked_at";

    fn read(row: &Row) -> rusqlite::Result<Self> {
        let translations: String = row.get(3)?;
        Ok(Self {
            id: row.get(0)?,
            text: MonitorText { name: row.get(1)?, group: row.get(2)? },
            translations: serde_json::from_str(&translations).unwrap_or_default(),
            is_up: row.get(4)?,
            checked_at: row.get(5)?,
        })
    }

    fn state(&self, now: Ts) -> &'static str {
        let fresh = self.checked_at.is_some_and(|time| time > now.minus(Duration::minutes(FRESH_MINUTES)));
        match self.is_up {
            Some(true) if fresh => "up",
            Some(false) if fresh => "down",
            _ => "unknown",
        }
    }

    fn localise(&mut self, language: Language) {
        let text = take(&mut self.translations, language);
        prefer(&mut self.text.name, text.name);
        prefer(&mut self.text.group, text.group);
    }
}

struct Day {
    date: String,
    checks: i64,
    failures: i64,
}

fn days(db: &Connection, now: Ts) -> ApiResult<HashMap<String, Vec<Day>>> {
    let mut statement = db.prepare_cached(
        "SELECT monitor_id, day, checks, failures FROM monitor_days WHERE day > ?1 ORDER BY monitor_id, day",
    )?;
    let oldest = now.minus(Duration::days(DAYS)).local_date();
    let mut rows = statement.query([oldest])?;
    let mut found: HashMap<String, Vec<Day>> = HashMap::new();
    while let Some(row) = rows.next()? {
        let day = Day { date: row.get(1)?, checks: row.get(2)?, failures: row.get(3)? };
        found.entry(row.get(0)?).or_default().push(day);
    }
    Ok(found)
}

/// Everything here is public, so it holds no addresses and no error texts.
fn overview(db: &Connection, now: Ts, language: Language) -> ApiResult<Value> {
    let mut monitors: Vec<Monitor> = db
        .prepare_cached(&format!("SELECT {} FROM monitors WHERE is_public {ORDER}", Monitor::COLUMNS))?
        .query_map([], Monitor::read)?
        .collect::<Result<_, _>>()?;
    let mut days = days(db, now)?;
    let mut groups: Vec<(String, Vec<Value>)> = Vec::new();
    let mut names = HashMap::new();
    for monitor in &mut monitors {
        monitor.localise(language);
        let days = days.remove(&monitor.id).unwrap_or_default();
        let checks: i64 = days.iter().map(|day| day.checks).sum();
        let failures: i64 = days.iter().map(|day| day.failures).sum();
        let service = json!({
                   "name": monitor.text.name,
                   "state": monitor.state(now),
                   "uptime": (checks > 0).then(|| (checks - failures) as f64 / checks as f64),
                   "days": days.iter().map(|day| {
        json!({ "date": day.date, "checks": day.checks, "failures": day.failures })
        }).collect::<Vec<_>>(),
               });
        names.insert(monitor.id.clone(), (monitor.text.name.clone(), monitor.text.group.clone()));
        match groups.iter_mut().find(|(name, _)| *name == monitor.text.group) {
            Some((_, services)) => services.push(service),
            None => groups.push((monitor.text.group.clone(), vec![service])),
        }
    }
    let outages: Vec<Value> = db
        .prepare_cached(
            "SELECT o.monitor_id, o.started_at, o.ended_at FROM monitor_outages o
             JOIN monitors m ON m.id = o.monitor_id AND m.is_public
             WHERE o.ended_at IS NULL OR o.ended_at > ?1 ORDER BY o.started_at DESC, o.id DESC LIMIT ?2",
        )?
        .query_map(params![now.minus(Duration::days(OUTAGE_DAYS)), MAX_OUTAGES], |row| {
            let (service, group) = names.get(&row.get::<_, String>(0)?).cloned().unwrap_or_default();
            Ok(json!({
                "service": service,
                "group": group,
                "startedAt": row.get::<_, Ts>(1)?,
                "endedAt": row.get::<_, Option<Ts>>(2)?,
            }))
        })?
        .collect::<Result<_, _>>()?;
    let count = |state: &str| monitors.iter().filter(|monitor| monitor.state(now) == state).count();
    let state = match (count("up"), count("down")) {
        (_, 0) if count("unknown") > 0 || monitors.is_empty() => "unknown",
        (_, 0) => "up",
        (0, _) => "down",
        _ => "partial",
    };
    Ok(json!({
        "state": state,
        "checkedAt": monitors.iter().filter_map(|monitor| monitor.checked_at).max(),
        "today": now.local_date(),
        "groups": groups.into_iter().map(|(name, services)| json!({ "name": name, "services": services }))
            .collect::<Vec<_>>(),
        "outages": outages,
    }))
}

pub async fn status(State(state): State<AppState>, Params(query): Params<InLanguage>) -> ApiResult<Response> {
    let status = state.db.read(move |db| overview(db, Ts::now(), query.language)).await?;
    // No `stale-if-error`: an old answer would claim that all is well.
    let cache = [(header::CACHE_CONTROL, "public, max-age=15, s-maxage=30")];
    Ok((cache, Json(json!({ "status": status }))).into_response())
}

fn admin_items(db: &Connection, rest: &str, values: &[&dyn rusqlite::ToSql]) -> ApiResult<Vec<Value>> {
    let now = Ts::now();
    let sql =
        format!("SELECT {}, kind, target, expect, is_public, latency_ms, error FROM monitors {rest}", Monitor::COLUMNS);
    let items = db
        .prepare_cached(&sql)?
        .query_map(values, |row| {
            let monitor = Monitor::read(row)?;
            Ok(json!({
                "id": monitor.id,
                "name": monitor.text.name,
                "group": monitor.text.group,
                "translations": monitor.translations,
                "state": monitor.state(now),
                "checkedAt": monitor.checked_at,
                "kind": row.get::<_, String>(6)?,
                "target": row.get::<_, String>(7)?,
                "expect": row.get::<_, String>(8)?,
                "isPublic": row.get::<_, bool>(9)?,
                "latencyMs": row.get::<_, Option<i64>>(10)?,
                "error": row.get::<_, String>(11)?,
            }))
        })?
        .collect::<Result<_, _>>()?;
    Ok(items)
}

pub async fn list(_: Admin, State(state): State<AppState>) -> ApiResult<Response> {
    let items = state.db.read(|db| admin_items(db, ORDER, &[])).await?;
    Ok(no_store(json!({ "items": items })))
}

fn save(db: &Connection, id: &str, input: &Write) -> ApiResult<Value> {
    // What was found at another address is not true of this one.
    db.execute(
        "UPDATE monitors SET is_up = NULL, latency_ms = NULL, error = '', checked_at = NULL
         WHERE id = ?1 AND (kind <> ?2 OR target <> ?3 OR expect <> ?4)",
        params![id, input.kind.as_str(), input.target, input.expect],
    )?;
    db.execute(
        "INSERT INTO monitors (id, sort_order, name, group_name, kind, target, expect, is_public, translations_json,
            created_at, updated_at)
         VALUES (?1, (SELECT COALESCE(MAX(sort_order), 0) + 10 FROM monitors), ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)
         ON CONFLICT (id) DO UPDATE SET name = ?2, group_name = ?3, kind = ?4, target = ?5, expect = ?6,
            is_public = ?7, translations_json = ?8, updated_at = ?9",
        params![
            id,
            input.name,
            input.group,
            input.kind.as_str(),
            input.target,
            input.expect,
            input.is_public,
            json!(input.translations).to_string(),
            Ts::now()
        ],
    )?;
    admin_items(db, "WHERE id = ?1", &[&id])?.pop().ok_or_else(|| ApiError::not_found("monitor not found"))
}

pub async fn create(_: AdminWrite, State(state): State<AppState>, Body(input): Body<Write>) -> ApiResult<Response> {
    let monitor = state
        .db
        .write(move |db| {
            let id = services::new_id();
            services::audit(db, "monitor.create", "monitor", Some(&id), json!({ "name": input.name }))?;
            save(db, &id, &input)
        })
        .await?;
    Ok(created(json!({ "monitor": monitor })))
}

fn name_of(db: &Connection, id: &str) -> ApiResult<String> {
    db.query_row("SELECT name FROM monitors WHERE id = ?1", [id], |row| row.get(0))
        .optional()?
        .ok_or_else(|| ApiError::not_found("monitor not found"))
}

pub async fn update(
    _: AdminWrite,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(input): Body<Write>,
) -> ApiResult<Response> {
    let monitor = state
        .db
        .write(move |db| {
            name_of(db, &id)?;
            services::audit(db, "monitor.update", "monitor", Some(&id), json!({ "name": input.name }))?;
            save(db, &id, &input)
        })
        .await?;
    Ok(no_store(json!({ "monitor": monitor })))
}

pub async fn remove(_: AdminWrite, State(state): State<AppState>, Path(id): Path<String>) -> ApiResult<StatusCode> {
    state
        .db
        .write(move |db| {
            let name = name_of(db, &id)?;
            services::audit(db, "monitor.delete", "monitor", Some(&id), json!({ "name": name }))?;
            db.execute("DELETE FROM monitors WHERE id = ?1", [&id])?;
            Ok(StatusCode::NO_CONTENT)
        })
        .await
}

pub async fn reorder(_: AdminWrite, State(state): State<AppState>, Body(order): Body<Reorder>) -> ApiResult<Response> {
    let items = state
        .db
        .write(move |db| {
            let current: Vec<String> = db
                .prepare(&format!("SELECT id FROM monitors {ORDER}"))?
                .query_map([], |row| row.get(0))?
                .collect::<Result<_, _>>()?;
            for (index, id) in order.complete(current, "monitors_not_found")?.iter().enumerate() {
                db.execute("UPDATE monitors SET sort_order = ?2 WHERE id = ?1", params![id, index as i64 * 10])?;
            }
            services::audit(db, "monitor.reorder", "monitor", None, json!({}))?;
            admin_items(db, ORDER, &[])
        })
        .await?;
    Ok(no_store(json!({ "items": items })))
}
