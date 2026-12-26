//! Signing in with a password and a second factor, and account security.

use axum::Json;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppState;
use crate::config::Settings;
use crate::db::blocking;
use crate::error::{ApiError, ApiResult};
use crate::extract::{Address, Admin, AdminWrite, Body, Validate, cookie};
use crate::routes::no_store;
use crate::security::{self, AdminUser, CSRF_COOKIE, NewSession, SESSION_COOKIE};
use crate::services::audit;
use crate::time::Ts;
use crate::validate;

const LOGIN_FAILED: &str = "用户名、密码或验证码不正确";
const TOO_MANY: &str = "尝试次数过多，请稍后再试";
const BAD_LINK: &str = "设置链接无效或已过期";
const TOTP_ISSUER: &str = "zongrui.org";

fn set_cookie(response: &mut Response, name: &str, value: &str, max_age: i64, http_only: bool, settings: &Settings) {
    let mut cookie = format!("{name}={value}; Max-Age={max_age}; Path=/; SameSite=Strict");
    if http_only {
        cookie.push_str("; HttpOnly");
    }
    if settings.cookie_secure {
        cookie.push_str("; Secure");
    }
    if let Ok(cookie) = HeaderValue::from_str(&cookie) {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
}

fn sign_in(mut response: Response, session: &NewSession, settings: &Settings) -> Response {
    let max_age = settings.session_days * 86_400;
    set_cookie(&mut response, SESSION_COOKIE, &session.token, max_age, true, settings);
    set_cookie(&mut response, CSRF_COOKIE, &session.csrf, max_age, false, settings);
    response
}

fn too_many() -> ApiError {
    ApiError::new(StatusCode::TOO_MANY_REQUESTS, TOO_MANY)
}

pub async fn session(State(state): State<AppState>, request: Request) -> ApiResult<Response> {
    let key = &state.settings.turnstile_site_key;
    let site_key = if key.is_empty() { Value::Null } else { key.as_str().into() };
    let (parts, _) = request.into_parts();
    let signed_in = match cookie(&parts, SESSION_COOKIE) {
        None => None,
        Some(token) => {
            state
                .db
                .write(move |db| {
                    let Some(session) = security::find_session(db, &token)? else { return Ok(None) };
                    let Some(user) = AdminUser::by_id(db, session.user_id)? else { return Ok(None) };
                    Ok(Some((security::rotate_csrf(db, &session)?, user)))
                })
                .await?
        }
    };
    let Some((csrf, user)) = signed_in else {
        return Ok(no_store(json!({ "authenticated": false, "user": null, "turnstileSiteKey": site_key })));
    };
    let mut response = no_store(json!({
        "authenticated": true,
        "user": { "username": user.username, "recoveryCodesLeft": user.recovery_hashes.len() },
        "turnstileSiteKey": site_key,
    }));
    set_cookie(&mut response, CSRF_COOKIE, &csrf, state.settings.session_days * 86_400, false, &state.settings);
    Ok(response)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Login {
    username: String,
    password: String,
    code: String,
}

impl Validate for Login {
    fn validate(&mut self) -> ApiResult<()> {
        validate::line("username", &mut self.username, 1, 64)?;
        validate::exact("password", &self.password, 1, 256)?;
        validate::exact("code", &self.code, 6, 16)
    }
}

pub async fn login(
    State(state): State<AppState>,
    Address(address): Address,
    Body(login): Body<Login>,
) -> ApiResult<Response> {
    let _one_at_a_time = state.login_gate.lock().await;
    let (db, settings) = (state.db.clone(), state.settings.clone());
    let session = blocking(move || {
        let source = security::daily_source_hash(&address, &settings);
        let user = db.with(|db| {
            if security::login_blocked(db, &source, &settings)? {
                return Err(too_many());
            }
            AdminUser::by_name(db, &login.username)
        })?;
        let password_ok =
            security::verify_password(&login.password, user.as_ref().and_then(|user| user.password_hash.as_deref()));
        db.write_blocking(|db| {
            // An unfinished account has no password hash, so it never gets here
            // with `password_ok`.
            if let Some(mut user) = user.filter(|user| password_ok && user.is_active())
                && user.use_second_factor(db, &login.code)?
            {
                security::record_login_attempt(db, &source, true)?;
                audit(db, "auth.login", "admin_user", Some(&user.id.to_string()), json!({}))?;
                return security::create_session(db, user.id, &settings).map(Some);
            }
            security::record_login_attempt(db, &source, false)?;
            Ok(None)
        })
    })
    .await?;
    match session {
        Some(session) => Ok(sign_in(StatusCode::NO_CONTENT.into_response(), &session, &state.settings)),
        None => Err(ApiError::new(StatusCode::UNAUTHORIZED, LOGIN_FAILED)),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupStart {
    token: String,
}

impl Validate for SetupStart {
    fn validate(&mut self) -> ApiResult<()> {
        validate::exact("token", &self.token, 16, 128)
    }
}

/// The token travels in the body, never in the address, so it stays out of
/// access logs.
pub async fn setup_start(State(state): State<AppState>, Body(input): Body<SetupStart>) -> ApiResult<Json<Value>> {
    let value = state
        .db
        .write(move |db| {
            let user = AdminUser::by_setup_token(db, &input.token)?.ok_or_else(|| ApiError::not_found(BAD_LINK))?;
            let secret = match user.totp_secret {
                Some(secret) => secret,
                None => {
                    let secret = security::new_totp_secret();
                    db.execute(
                        "UPDATE admin_users SET totp_secret = ?2, totp_last_step = 0, updated_at = ?3 WHERE id = ?1",
                        params![user.id, secret, Ts::now()],
                    )?;
                    secret
                }
            };
            Ok(json!({
                "username": user.username,
                "totpUri": security::totp_uri(&secret, &user.username, TOTP_ISSUER),
                "totpSecret": secret,
            }))
        })
        .await?;
    Ok(Json(value))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupFinish {
    token: String,
    password: String,
    code: String,
}

impl Validate for SetupFinish {
    fn validate(&mut self) -> ApiResult<()> {
        validate::exact("token", &self.token, 16, 128)?;
        validate::exact("password", &self.password, 1, 256)?;
        validate::exact("code", &self.code, 6, 16)
    }
}

fn new_codes(db: &Connection, user: &mut AdminUser) -> ApiResult<Vec<String>> {
    let codes = security::new_recovery_codes();
    user.recovery_hashes = codes.iter().map(|code| security::recovery_code_hash(code)).collect();
    user.save_recovery_hashes(db)?;
    Ok(codes)
}

fn set_password(db: &Connection, user: &AdminUser, hash: &str) -> ApiResult<()> {
    db.execute(
        "UPDATE admin_users SET password_hash = ?2, password_changed_at = ?3, setup_token_hash = NULL,
            setup_expires_at = NULL, updated_at = ?3 WHERE id = ?1",
        params![user.id, hash, Ts::now()],
    )?;
    Ok(())
}

pub async fn setup_finish(
    State(state): State<AppState>,
    Address(address): Address,
    Body(input): Body<SetupFinish>,
) -> ApiResult<Response> {
    if let Some(problem) = security::password_problem(&input.password) {
        return Err(ApiError::invalid(problem));
    }
    let _one_at_a_time = state.login_gate.lock().await;
    let (db, settings) = (state.db.clone(), state.settings.clone());
    let finished = blocking(move || {
        let source = security::daily_source_hash(&address, &settings);
        let hash = security::hash_password(&input.password);
        db.write_blocking(|db| {
            if security::login_blocked(db, &source, &settings)? {
                return Err(too_many());
            }
            let user = AdminUser::by_setup_token(db, &input.token)?;
            let Some(mut user) = user.filter(|user| user.totp_secret.is_some()) else {
                return Err(ApiError::not_found(BAD_LINK));
            };
            if !user.use_totp(db, &input.code)? {
                security::record_login_attempt(db, &source, false)?;
                return Ok(None);
            }
            set_password(db, &user, &hash)?;
            let codes = new_codes(db, &mut user)?;
            db.execute("DELETE FROM admin_sessions WHERE user_id = ?1", [user.id])?;
            audit(db, "auth.setup_completed", "admin_user", Some(&user.id.to_string()), json!({}))?;
            security::record_login_attempt(db, &source, true)?;
            Ok(Some((codes, security::create_session(db, user.id, &settings)?)))
        })
    })
    .await?;
    let (codes, session) = finished.ok_or_else(|| ApiError::bad_request("验证码不正确，请确认手机时间准确"))?;
    Ok(sign_in(no_store(json!({ "codes": codes })), &session, &state.settings))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PasswordChange {
    current_password: String,
    new_password: String,
    code: String,
}

impl Validate for PasswordChange {
    fn validate(&mut self) -> ApiResult<()> {
        validate::exact("currentPassword", &self.current_password, 1, 256)?;
        validate::exact("newPassword", &self.new_password, 1, 256)?;
        validate::exact("code", &self.code, 6, 16)
    }
}

fn current_user(db: &Connection, id: i64) -> ApiResult<AdminUser> {
    AdminUser::by_id(db, id)?.ok_or_else(|| ApiError::new(StatusCode::UNAUTHORIZED, "session expired"))
}

pub async fn change_password(
    AdminWrite(session): AdminWrite,
    State(state): State<AppState>,
    Body(input): Body<PasswordChange>,
) -> ApiResult<StatusCode> {
    if let Some(problem) = security::password_problem(&input.new_password) {
        return Err(ApiError::invalid(problem));
    }
    let _one_at_a_time = state.login_gate.lock().await;
    let db = state.db.clone();
    blocking(move || {
        let mut user = db.with(|db| current_user(db, session.user_id))?;
        let wrong = || ApiError::bad_request("当前密码或验证码不正确");
        if !security::verify_password(&input.current_password, user.password_hash.as_deref()) {
            return Err(wrong());
        }
        let hash = security::hash_password(&input.new_password);
        db.write_blocking(|db| {
            if !user.use_second_factor(db, &input.code)? {
                return Err(wrong());
            }
            set_password(db, &user, &hash)?;
            end_other_sessions(db, &session)?;
            audit(db, "auth.password_changed", "admin_user", Some(&user.id.to_string()), json!({}))?;
            Ok(StatusCode::NO_CONTENT)
        })
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecoveryCodes {
    password: String,
    code: String,
}

impl Validate for RecoveryCodes {
    fn validate(&mut self) -> ApiResult<()> {
        validate::exact("password", &self.password, 1, 256)?;
        validate::exact("code", &self.code, 6, 16)
    }
}

pub async fn new_recovery_codes(
    AdminWrite(session): AdminWrite,
    State(state): State<AppState>,
    Body(input): Body<RecoveryCodes>,
) -> ApiResult<Response> {
    let _one_at_a_time = state.login_gate.lock().await;
    let db = state.db.clone();
    let codes = blocking(move || {
        let mut user = db.with(|db| current_user(db, session.user_id))?;
        let password_ok = security::verify_password(&input.password, user.password_hash.as_deref());
        db.write_blocking(|db| {
            if !password_ok || !user.use_totp(db, &input.code)? {
                return Err(ApiError::bad_request("密码或验证码不正确"));
            }
            let codes = new_codes(db, &mut user)?;
            audit(db, "auth.recovery_codes_regenerated", "admin_user", Some(&user.id.to_string()), json!({}))?;
            Ok(codes)
        })
    })
    .await?;
    Ok(no_store(json!({ "codes": codes })))
}

pub async fn sessions(Admin(current): Admin, State(state): State<AppState>) -> ApiResult<Response> {
    let items = state
        .db
        .read(move |db| {
            let mut statement = db.prepare(
                "SELECT token_hash, created_at, last_seen_at, expires_at FROM admin_sessions
                 WHERE user_id = ?1 AND expires_at > ?2 ORDER BY last_seen_at DESC",
            )?;
            let items = statement
                .query_map(params![current.user_id, Ts::now()], |row| {
                    let hash: String = row.get(0)?;
                    Ok(json!({
                        "id": &hash[..12],
                        "current": hash == current.token_hash,
                        "createdAt": row.get::<_, Ts>(1)?,
                        "lastSeenAt": row.get::<_, Ts>(2)?,
                        "expiresAt": row.get::<_, Ts>(3)?,
                    }))
                })?
                .collect::<Result<Vec<Value>, _>>()?;
            Ok(items)
        })
        .await?;
    Ok(no_store(json!({ "items": items })))
}

fn end_other_sessions(db: &Connection, session: &security::Session) -> ApiResult<()> {
    db.execute(
        "DELETE FROM admin_sessions WHERE user_id = ?1 AND token_hash <> ?2",
        params![session.user_id, session.token_hash],
    )?;
    Ok(())
}

pub async fn revoke_others(AdminWrite(session): AdminWrite, State(state): State<AppState>) -> ApiResult<StatusCode> {
    state
        .db
        .write(move |db| {
            end_other_sessions(db, &session)?;
            audit(db, "auth.sessions_revoked", "admin_user", Some(&session.user_id.to_string()), json!({}))?;
            Ok(StatusCode::NO_CONTENT)
        })
        .await
}

pub async fn logout(AdminWrite(session): AdminWrite, State(state): State<AppState>) -> ApiResult<Response> {
    state
        .db
        .write(move |db| {
            db.execute("DELETE FROM admin_sessions WHERE token_hash = ?1", [&session.token_hash])?;
            Ok(())
        })
        .await?;
    let mut response = StatusCode::NO_CONTENT.into_response();
    set_cookie(&mut response, SESSION_COOKIE, "", 0, true, &state.settings);
    set_cookie(&mut response, CSRF_COOKIE, "", 0, false, &state.settings);
    Ok(response)
}
