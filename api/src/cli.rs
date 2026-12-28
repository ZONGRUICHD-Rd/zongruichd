//! The `zongrui` program: the server and the commands run on its host.

use std::io::Write;
use std::net::SocketAddr;
use std::path::Path;

use rusqlite::params;
use serde_json::json;

use crate::config::Settings;
use crate::db::{self, Db};
use crate::error::{ApiError, ApiResult};
use crate::security::{AdminUser, issue_setup_token};
use crate::services::audit;
use crate::time::Ts;
use crate::{AppState, backup, github, monitor, routes, scheduler};

const USAGE: &str = "\
zongrui serve                       run the API server
zongrui migrate                     create the database or bring it up to date
zongrui create-admin NAME           add an administrator and print a setup link
zongrui reset-admin NAME            clear a password, print a new link
zongrui list-admins                 show administrators
zongrui publish-due                 publish scheduled articles now (the server
                                    does this by itself every 30 seconds)
zongrui snapshot FILE               write a checked copy of the live database
zongrui verify-backup DB MEDIA_DIR  check a restored backup

Settings come from ZR_* environment variables; see deploy/site.env.example.";

pub fn main(args: &[String]) -> u8 {
    let result = run(args, &mut std::io::stdout());
    if let Err(message) = result {
        eprintln!("{message}");
        return 1;
    }
    0
}

/// Runs one command, writing its result to `out`.
pub fn run(args: &[String], out: &mut dyn Write) -> Result<(), String> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let say = |out: &mut dyn Write, text: String| writeln!(out, "{text}").map_err(|error| error.to_string());
    match args[..] {
        ["serve"] => serve(Settings::from_env()?),
        ["verify-backup", database, media] => {
            let checked = backup::verify(Path::new(database), Path::new(media))?;
            say(out, format!("verified the database and {checked} media files"))
        }
        ["snapshot", target] => {
            let settings = Settings::from_env()?;
            db::snapshot(&settings.database_path, Path::new(target))
        }
        ["migrate"] => open(&Settings::from_env()?).map(drop),
        ["create-admin", name] => {
            let settings = Settings::from_env()?;
            let link = create_admin(&open(&settings)?, &settings, name)?;
            let minutes = settings.setup_token_minutes;
            say(out, format!("Open within {minutes} minutes to set the password:\n{link}"))
        }
        ["reset-admin", name] => {
            let settings = Settings::from_env()?;
            let link = reset_admin(&open(&settings)?, &settings, name)?;
            say(out, format!("The password and all sessions were cleared. Set a new password here:\n{link}"))
        }
        ["list-admins"] => {
            let names = open(&Settings::from_env()?)?.with(|db| {
                let mut statement =
                    db.prepare("SELECT username, password_hash IS NOT NULL FROM admin_users ORDER BY id")?;
                let rows = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?)))?;
                Ok(rows.collect::<Result<Vec<_>, _>>()?)
            });
            for (name, active) in names.map_err(message)? {
                say(out, format!("{name}\t{}", if active { "active" } else { "awaiting setup" }))?;
            }
            Ok(())
        }
        ["publish-due"] => {
            let count = open(&Settings::from_env()?)?.write_blocking(|db| scheduler::run_due(db)).map_err(message)?;
            say(out, format!("published {count} article(s)"))
        }
        ["help" | "--help" | "-h"] => say(out, USAGE.into()),
        _ => Err(USAGE.into()),
    }
}

fn message(error: ApiError) -> String {
    error.detail.as_str().map_or_else(|| error.detail.to_string(), str::to_owned)
}

fn open(settings: &Settings) -> Result<Db, String> {
    Db::open(&settings.database_path)
}

fn setup_link(settings: &Settings, token: &str) -> String {
    // After the `#`, so browsers do not send it and logs never see it.
    format!("{}/console/setup/#{token}", settings.public_base_url)
}

pub fn create_admin(db: &Db, settings: &Settings, username: &str) -> Result<String, String> {
    let allowed = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"_.-".contains(&byte);
    let first_ok = username.bytes().next().is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
    if !first_ok || !(2..=63).contains(&username.len()) || !username.bytes().all(allowed) {
        return Err("username: 2-63 characters, lowercase letters, digits, '.', '_' or '-'".into());
    }
    let created: ApiResult<String> = db.write_blocking(|db| {
        if AdminUser::by_name(db, username)?.is_some() {
            return Err(ApiError::conflict(format!("{username} already exists; use reset-admin")));
        }
        db.execute(
            "INSERT INTO admin_users (username, created_at, updated_at) VALUES (?1, ?2, ?2)",
            params![username, Ts::now()],
        )?;
        let id = db.last_insert_rowid();
        audit(db, "auth.admin_created", "admin_user", Some(&id.to_string()), json!({}))?;
        issue_setup_token(db, id, settings)
    });
    created.map(|token| setup_link(settings, &token)).map_err(message)
}

pub fn reset_admin(db: &Db, settings: &Settings, username: &str) -> Result<String, String> {
    let reset: ApiResult<String> = db.write_blocking(|db| {
        let user = AdminUser::by_name(db, username)?
            .ok_or_else(|| ApiError::not_found(&format!("no such admin: {username}")))?;
        db.execute(
            "UPDATE admin_users SET password_hash = NULL, totp_secret = NULL, totp_last_step = 0,
                recovery_codes_json = '[]' WHERE id = ?1",
            [user.id],
        )?;
        db.execute("DELETE FROM admin_sessions WHERE user_id = ?1", [user.id])?;
        audit(db, "auth.admin_reset", "admin_user", Some(&user.id.to_string()), json!({}))?;
        issue_setup_token(db, user.id, settings)
    });
    reset.map(|token| setup_link(settings, &token)).map_err(message)
}

fn serve(settings: Settings) -> Result<(), String> {
    settings.require_secrets()?;
    let filter = tracing_subscriber::EnvFilter::try_from_env("ZR_LOG").unwrap_or_else(|_| "info".into());
    tracing_subscriber::fmt().with_env_filter(filter).with_target(false).init();
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(16)
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?
        .block_on(async {
            let address = format!("{}:{}", settings.host, settings.port);
            let state = AppState::new(settings)?;
            let listener =
                tokio::net::TcpListener::bind(&address).await.map_err(|error| format!("{address}: {error}"))?;
            tracing::info!("listening on http://{address}");
            tokio::spawn(scheduler::run_forever(state.db.clone()));
            tokio::spawn(monitor::run_forever(state.clone()));
            tokio::spawn(github::run_forever(state.clone()));
            let service = routes::router(state).into_make_service_with_connect_info::<SocketAddr>();
            axum::serve(listener, service)
                .with_graceful_shutdown(stop_signal())
                .await
                .map_err(|error| error.to_string())
        })
}

async fn stop_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = terminate.recv() => {}
                _ = tokio::signal::ctrl_c() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}
