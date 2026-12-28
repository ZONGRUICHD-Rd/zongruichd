//! Checks every minute whether the services on the status page answer.
//!
//! What to check is set in the console and kept in the database, because
//! addresses inside the server do not belong in a public repository.

use std::process::Stdio;
use std::time::Duration;

use reqwest::Client;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use tokio::io::AsyncReadExt as _;
use tokio::net::TcpStream;
use tokio::process::Command;
use tokio::task::JoinSet;
use tokio::time::{Instant, MissedTickBehavior, interval_at, sleep, timeout};
use url::Url;

use crate::AppState;
use crate::db::Db;
use crate::error::ApiResult;
use crate::time::Ts;

/// How far back the status page goes.
pub const DAYS: i64 = 90;
const EVERY: Duration = Duration::from_secs(60);
/// After a restart the site's own pages need a moment.
const FIRST: Duration = Duration::from_secs(20);
const TIMEOUT: Duration = Duration::from_secs(10);
/// One lost packet is not an outage: a service is down if it fails twice.
const RETRY_AFTER: Duration = Duration::from_secs(5);

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Http,
    Tcp,
    /// A systemd service, for programs that listen to nothing.
    Unit,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Http => "http",
            Kind::Tcp => "tcp",
            Kind::Unit => "unit",
        }
    }

    fn named(name: &str) -> Self {
        match name {
            "tcp" => Kind::Tcp,
            "unit" => Kind::Unit,
            _ => Kind::Http,
        }
    }
}

#[derive(Clone)]
struct Target {
    id: String,
    kind: Kind,
    address: String,
    /// Status codes for HTTP, the start of the greeting for TCP. Without it,
    /// any status below 400, or any connection, will do.
    expect: String,
}

struct Outcome {
    target: Target,
    /// Milliseconds, or what went wrong.
    result: Result<i64, String>,
}

/// Splits `host:port`; an IPv6 host stands in brackets.
pub fn host_and_port(address: &str) -> Option<(&str, u16)> {
    let (host, port) = address.rsplit_once(':')?;
    let host = match host.strip_prefix('[') {
        Some(rest) => rest.strip_suffix(']')?,
        None if host.contains(':') => return None,
        None => host,
    };
    let port = port.parse().ok().filter(|port| *port > 0)?;
    (!host.is_empty() && !host.contains(|char: char| char.is_whitespace() || char == '/')).then_some((host, port))
}

/// Whether this can only be the name of a systemd service.
pub fn is_unit(name: &str) -> bool {
    let allowed = |char: char| char.is_ascii_alphanumeric() || "@._-".contains(char);
    name.starts_with(|char: char| char.is_ascii_alphanumeric())
        && name.strip_suffix(".service").is_some_and(|name| !name.is_empty())
        && name.chars().all(allowed)
}

/// The status codes in `200, 401`; `None` if something else is written there.
pub fn status_codes(text: &str) -> Option<Vec<u16>> {
    text.split(',').map(|part| part.trim().parse().ok().filter(|code| (100..600).contains(code))).collect()
}

async fn ask(http: &Client, target: &Target) -> Result<(), String> {
    match target.kind {
        Kind::Http => {
            let url = Url::parse(&target.address).map_err(|error| error.to_string())?;
            let status = match http.get(url).send().await {
                Ok(response) => response.status().as_u16(),
                Err(error) if error.is_connect() => return Err("cannot connect".into()),
                Err(_) => return Err("no answer".into()),
            };
            let fine = match status_codes(&target.expect) {
                Some(codes) => codes.contains(&status),
                None => status < 400,
            };
            if fine { Ok(()) } else { Err(format!("status {status}")) }
        }
        Kind::Tcp => {
            let address = host_and_port(&target.address).ok_or("not host:port")?;
            let mut stream = TcpStream::connect(address).await.map_err(|_| "cannot connect")?;
            if target.expect.is_empty() {
                return Ok(());
            }
            let mut greeting = vec![0; target.expect.len()];
            stream.read_exact(&mut greeting).await.map_err(|_| "no greeting")?;
            if greeting == target.expect.as_bytes() { Ok(()) } else { Err("unexpected greeting".into()) }
        }
        Kind::Unit => {
            let mut command = Command::new("systemctl");
            command.args(["is-active", "--", &target.address]).stdin(Stdio::null()).kill_on_drop(true);
            let output = command.output().await.map_err(|_| "cannot ask systemd")?;
            let state = String::from_utf8_lossy(&output.stdout).trim().chars().take(20).collect::<String>();
            if state == "active" { Ok(()) } else { Err(state) }
        }
    }
}

async fn check(http: &Client, target: &Target) -> Result<i64, String> {
    let start = Instant::now();
    timeout(TIMEOUT, ask(http, target)).await.unwrap_or_else(|_| Err("timed out".into()))?;
    Ok(start.elapsed().as_millis() as i64)
}

fn targets(db: &Connection) -> ApiResult<Vec<Target>> {
    let mut statement = db.prepare_cached("SELECT id, kind, target, expect FROM monitors")?;
    let rows = statement.query_map([], |row| {
        let kind = Kind::named(&row.get::<_, String>(1)?);
        Ok(Target { id: row.get(0)?, kind, address: row.get(2)?, expect: row.get(3)? })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Writes down one round of checks made at `now`.
fn record(db: &Connection, now: Ts, outcomes: &[Outcome]) -> ApiResult<()> {
    for Outcome { target, result } in outcomes {
        let is_up = result.is_ok();
        let error = result.as_ref().err().map(String::as_str).unwrap_or_default();
        // It may have been deleted or pointed elsewhere in the meantime.
        let known = db.execute(
            "UPDATE monitors SET is_up = ?1, latency_ms = ?2, error = ?3, checked_at = ?4
             WHERE id = ?5 AND kind = ?6 AND target = ?7 AND expect = ?8",
            params![
                is_up,
                result.as_ref().ok(),
                error,
                now,
                target.id,
                target.kind.as_str(),
                target.address,
                target.expect
            ],
        )?;
        if known == 0 {
            continue;
        }
        db.execute(
            "INSERT INTO monitor_days (monitor_id, day, checks, failures) VALUES (?1, ?2, 1, ?3)
             ON CONFLICT (monitor_id, day) DO UPDATE SET checks = checks + 1, failures = failures + ?3",
            params![target.id, now.local_date(), !is_up],
        )?;
        let open: Option<i64> = db
            .query_row(
                "SELECT id FROM monitor_outages WHERE monitor_id = ?1 AND ended_at IS NULL",
                [&target.id],
                |row| row.get(0),
            )
            .optional()?;
        match open {
            Some(outage) if is_up => {
                db.execute("UPDATE monitor_outages SET ended_at = ?2 WHERE id = ?1", params![outage, now])?;
            }
            None if !is_up => {
                db.execute(
                    "INSERT INTO monitor_outages (monitor_id, started_at) VALUES (?1, ?2)",
                    params![target.id, now],
                )?;
            }
            _ => {}
        }
    }
    let oldest = now.minus(chrono::Duration::days(DAYS));
    db.execute("DELETE FROM monitor_days WHERE day < ?1", [oldest.local_date()])?;
    db.execute("DELETE FROM monitor_outages WHERE ended_at < ?1", [oldest])?;
    Ok(())
}

/// Checks every service once, all at the same time.
pub async fn run_once(db: &Db, http: &Client, retry_after: Duration) -> ApiResult<()> {
    let mut checks = JoinSet::new();
    for target in db.read(targets).await? {
        let http = http.clone();
        checks.spawn(async move {
            let mut result = check(&http, &target).await;
            if result.is_err() {
                sleep(retry_after).await;
                result = check(&http, &target).await;
            }
            Outcome { target, result }
        });
    }
    let outcomes = checks.join_all().await;
    if outcomes.is_empty() {
        return Ok(());
    }
    db.write(move |db| record(db, Ts::now(), &outcomes)).await
}

pub async fn run_forever(state: AppState) {
    let mut timer = interval_at(Instant::now() + FIRST, EVERY);
    timer.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        timer.tick().await;
        if let Err(error) = run_once(&state.db, &state.http, RETRY_AFTER).await {
            tracing::error!("checking the services failed: {}", error.detail);
        }
    }
}
