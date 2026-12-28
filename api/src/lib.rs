//! Backend of zongruichd.cn: a JSON API over SQLite, plus the admin commands.

use std::sync::Arc;

pub mod backup;
pub mod cli;
pub mod config;
pub mod content;
pub mod db;
pub mod error;
pub mod extract;
pub mod github;
pub mod language;
pub mod media;
pub mod monitor;
pub mod routes;
pub mod scheduler;
pub mod security;
pub mod services;
pub mod time;
pub mod translation;
pub mod validate;

#[derive(Clone)]
pub struct AppState {
    pub db: db::Db,
    pub settings: Arc<config::Settings>,
    pub http: reqwest::Client,
    /// Lets one password check run at a time. Each needs 32 MB and about 0.1 s
    /// of CPU, so without this a burst of logins could starve the server.
    pub login_gate: Arc<tokio::sync::Mutex<()>>,
    /// The same for image encoding, which is heavier still.
    pub upload_gate: Arc<tokio::sync::Mutex<()>>,
}

impl AppState {
    pub fn new(settings: config::Settings) -> Result<Self, String> {
        media::backup_lock_file(&settings).map_err(|error| format!("cannot prepare the media folder: {error}"))?;
        let db = db::Db::open(&settings.database_path)?;
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .user_agent("zongrui/3")
            .build()
            .map_err(|error| error.to_string())?;
        Ok(Self { db, settings: Arc::new(settings), http, login_gate: Arc::default(), upload_gate: Arc::default() })
    }
}
