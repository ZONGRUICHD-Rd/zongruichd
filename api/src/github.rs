//! What the owner of the site did on GitHub lately: stars, forks, new
//! repositories and new code.
//!
//! GitHub also has a list of events, but it runs hours late and leaves some
//! out, so this reads the stars and the repositories themselves. It asks
//! without a token, and so never hears of anything private.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::time::Duration;

use reqwest::{Client, StatusCode, header};
use rusqlite::{Connection, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, de::Error as _};
use tokio::time::sleep;

use crate::AppState;
use crate::db::Db;
use crate::error::{ApiError, ApiResult};
use crate::routes::site;
use crate::time::Ts;

pub const API: &str = "https://api.github.com";
/// GitHub answers 60 requests an hour from one address, which other programs
/// on the server may share. A round takes two, and one more for a new fork.
/// When the others have used them up, the next round starts as soon as there
/// are new ones.
const EVERY: Duration = Duration::from_secs(600);
const FIRST: Duration = Duration::from_secs(10);
/// No quota of GitHub lasts longer than an hour.
const LONGEST: Duration = Duration::from_secs(3700);
const TIMEOUT: Duration = Duration::from_secs(15);
const KEPT: usize = 20;

fn time<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Ts, D::Error> {
    let text = String::deserialize(deserializer)?;
    Ts::parse_iso(&text).ok_or_else(|| D::Error::custom("not a time"))
}

#[derive(Deserialize)]
struct Named {
    full_name: String,
}

#[derive(Deserialize)]
struct Star {
    #[serde(deserialize_with = "time")]
    starred_at: Ts,
    repo: Named,
}

#[derive(Deserialize)]
struct Repo {
    full_name: String,
    fork: bool,
    #[serde(deserialize_with = "time")]
    created_at: Ts,
    #[serde(deserialize_with = "time")]
    pushed_at: Ts,
}

#[derive(Deserialize)]
struct Fork {
    parent: Named,
}

struct Activity {
    kind: &'static str,
    repo: String,
    page: String,
    at: Ts,
}

/// Whether GitHub could have an account of this name.
pub fn is_login(name: &str) -> bool {
    (1..=39).contains(&name.len()) && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

#[derive(Debug)]
pub enum Problem {
    /// No more answers before this time, in Unix seconds.
    UsedUp(i64),
    Other(String),
}

impl From<ApiError> for Problem {
    fn from(error: ApiError) -> Self {
        Problem::Other(error.detail.to_string())
    }
}

impl From<reqwest::Error> for Problem {
    fn from(error: reqwest::Error) -> Self {
        Problem::Other(error.to_string())
    }
}

/// `None` if there is no such thing on GitHub.
async fn get<T: DeserializeOwned>(http: &Client, url: String) -> Result<Option<T>, Problem> {
    let response = http
        .get(url)
        // Without this the stars have no dates.
        .header(header::ACCEPT, "application/vnd.github.star+json")
        .timeout(TIMEOUT)
        .send()
        .await?;
    let number = |name: &str| response.headers().get(name)?.to_str().ok()?.parse::<i64>().ok();
    match response.status() {
        StatusCode::OK => Ok(Some(response.json().await?)),
        StatusCode::NOT_FOUND => Ok(None),
        status => match (number("x-ratelimit-remaining"), number("x-ratelimit-reset")) {
            (Some(0), Some(reset)) => Err(Problem::UsedUp(reset)),
            _ => Err(Problem::Other(format!("it answered {status}"))),
        },
    }
}

fn activities(stars: Vec<Star>, repos: Vec<Repo>) -> Vec<Activity> {
    let mut found: Vec<Activity> = stars
        .into_iter()
        .map(|star| Activity {
            kind: "star",
            page: star.repo.full_name.clone(),
            repo: star.repo.full_name,
            at: star.starred_at,
        })
        .collect();
    for repo in repos {
        let mut add = |kind, at| {
            found.push(Activity { kind, repo: repo.full_name.clone(), page: repo.full_name.clone(), at });
        };
        add(if repo.fork { "fork" } else { "create" }, repo.created_at);
        // The first code of a new repository is no news of its own.
        if repo.pushed_at > repo.created_at.plus(chrono::Duration::days(1)) {
            add("push", repo.pushed_at);
        }
    }
    found.sort_by_key(|activity| Reverse(activity.at));
    found.truncate(KEPT);
    found
}

/// What is known already about where the forks come from.
fn origins(db: &Connection) -> ApiResult<HashMap<String, String>> {
    let mut statement = db.prepare_cached("SELECT page, repo FROM github_activity WHERE kind = 'fork'")?;
    let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Asks GitHub once. If it does not answer, what is known stays.
pub async fn run_once(db: &Db, http: &Client, api: &str) -> Result<(), Problem> {
    let login = db.read(site::load).await?.content.github_login;
    if login.is_empty() {
        return Ok(());
    }
    let user = format!("{api}/users/{login}");
    let (stars, repos) = tokio::try_join!(
        get::<Vec<Star>>(http, format!("{user}/starred?per_page={KEPT}")),
        get::<Vec<Repo>>(http, format!("{user}/repos?sort=pushed&per_page=100")),
    )?;
    let mut found = activities(stars.unwrap_or_default(), repos.unwrap_or_default());
    let known = db.read(origins).await?;
    for fork in found.iter_mut().filter(|activity| activity.kind == "fork") {
        fork.repo = match known.get(&fork.page) {
            Some(origin) => origin.clone(),
            None => match get::<Fork>(http, format!("{api}/repos/{}", fork.page)).await? {
                Some(answer) => answer.parent.full_name,
                None => continue,
            },
        };
    }
    db.write(move |db| {
        db.execute("DELETE FROM github_activity", [])?;
        for Activity { kind, repo, page, at } in &found {
            db.execute(
                "INSERT INTO github_activity (login, kind, repo, page, happened_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![login, kind, repo, page, at],
            )?;
        }
        Ok(())
    })
    .await?;
    Ok(())
}

/// How long to wait after `outcome`, at `now` in Unix seconds.
pub fn pause(outcome: &Result<(), Problem>, now: i64) -> Duration {
    match outcome {
        // A second more, in case the clocks differ.
        Err(Problem::UsedUp(reset)) => {
            Duration::from_secs((reset - now).max(0) as u64 + 1).clamp(Duration::from_secs(5), LONGEST)
        }
        _ => EVERY,
    }
}

pub async fn run_forever(state: AppState) {
    sleep(FIRST).await;
    loop {
        let outcome = run_once(&state.db, &state.http, API).await;
        let wait = pause(&outcome, Ts::now().0.timestamp());
        match outcome {
            Ok(()) => {}
            Err(Problem::UsedUp(_)) => {
                tracing::info!("GitHub answers no more for now; asking again in {} s", wait.as_secs());
            }
            Err(Problem::Other(problem)) => tracing::warn!("asking GitHub failed: {problem}"),
        }
        sleep(wait).await;
    }
}
