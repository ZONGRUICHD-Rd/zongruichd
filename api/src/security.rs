//! Passwords, sessions, login throttling and visitor hashing.

use std::net::IpAddr;

use axum::http::HeaderMap;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::Duration;
use data_encoding::{HEXLOWER, HEXLOWER_PERMISSIVE};
use hmac::{Hmac, Mac};
use rand::Rng as _;
use rusqlite::{Connection, OptionalExtension, Row, params};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::config::Settings;
use crate::error::{ApiError, ApiResult};
use crate::time::Ts;

pub const SESSION_COOKIE: &str = "zr_session";
pub const CSRF_COOKIE: &str = "zr_csrf";

pub fn sha256_hex(data: impl AsRef<[u8]>) -> String {
    HEXLOWER.encode(&Sha256::digest(data))
}

pub fn same(left: &str, right: &str) -> bool {
    left.as_bytes().ct_eq(right.as_bytes()).into()
}

fn random_token(bytes: usize) -> String {
    let mut buffer = vec![0_u8; bytes];
    rand::rng().fill(&mut buffer[..]);
    URL_SAFE_NO_PAD.encode(buffer)
}

fn hmac_sha256(key: &[u8], message: &[u8]) -> Vec<u8> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts keys of any length");
    mac.update(message);
    mac.finalize().into_bytes().to_vec()
}

// --- Passwords ---------------------------------------------------------------
//
// scrypt with N=2^15, r=8, p=1: about 32 MiB and 50-100 ms per check. Stored as
// `scrypt$N$r$p$salt$digest`, the format the previous backend used.

const SCRYPT_LOG_N: u8 = 15;
const MIN_PASSWORD: usize = 12;
const MAX_PASSWORD: usize = 256;

fn scrypt_digest(password: &str, salt: &[u8], log_n: u8, r: u32, p: u32, length: usize) -> Option<Vec<u8>> {
    let parameters = scrypt::Params::new(log_n, r, p, length).ok()?;
    let mut digest = vec![0_u8; length];
    scrypt::scrypt(password.as_bytes(), salt, &parameters, &mut digest).ok()?;
    Some(digest)
}

pub fn hash_password(password: &str) -> String {
    let salt: [u8; 16] = rand::rng().random();
    let digest = scrypt_digest(password, &salt, SCRYPT_LOG_N, 8, 1, 32).expect("fixed scrypt parameters are valid");
    format!("scrypt${}$8$1${}${}", 1_u32 << SCRYPT_LOG_N, HEXLOWER.encode(&salt), HEXLOWER.encode(&digest))
}

pub fn verify_password(password: &str, encoded: Option<&str>) -> bool {
    let Some(encoded) = encoded else {
        // Spend the same time as a real check, so a missing account or an
        // unfinished setup cannot be told apart by timing.
        hash_password(password);
        return false;
    };
    let check = || {
        let parts: Vec<&str> = encoded.split('$').collect();
        let ["scrypt", n, r, p, salt, digest] = parts[..] else { return None };
        let (n, r, p): (u32, u32, u32) = (n.parse().ok()?, r.parse().ok()?, p.parse().ok()?);
        if !n.is_power_of_two() || n > 1 << 16 || r > 8 || p > 4 {
            return None;
        }
        let salt = HEXLOWER_PERMISSIVE.decode(salt.as_bytes()).ok()?;
        let expected = HEXLOWER_PERMISSIVE.decode(digest.as_bytes()).ok()?;
        let actual = scrypt_digest(password, &salt, n.trailing_zeros() as u8, r, p, expected.len())?;
        Some(bool::from(actual.ct_eq(&expected)))
    };
    check().unwrap_or(false)
}

pub fn password_problem(password: &str) -> Option<String> {
    let length = password.chars().count();
    let distinct: std::collections::HashSet<char> = password.chars().collect();
    if length < MIN_PASSWORD {
        Some(format!("密码至少要 {MIN_PASSWORD} 个字符"))
    } else if length > MAX_PASSWORD {
        Some("密码太长了".into())
    } else if distinct.len() < 5 {
        Some("密码里重复的字符太多".into())
    } else {
        None
    }
}

// --- Administrators -----------------------------------------------------------------

pub struct AdminUser {
    pub id: i64,
    pub username: String,
    pub password_hash: Option<String>,
    pub setup_expires_at: Option<Ts>,
}

impl AdminUser {
    const COLUMNS: &str = "id, username, password_hash, setup_expires_at";

    fn from_row(row: &Row) -> rusqlite::Result<Self> {
        Ok(Self { id: row.get(0)?, username: row.get(1)?, password_hash: row.get(2)?, setup_expires_at: row.get(3)? })
    }

    fn find(db: &Connection, condition: &str, value: &dyn rusqlite::ToSql) -> ApiResult<Option<Self>> {
        let sql = format!("SELECT {} FROM admin_users WHERE {condition} = ?1", Self::COLUMNS);
        Ok(db.prepare_cached(&sql)?.query_row([value], Self::from_row).optional()?)
    }

    pub fn by_id(db: &Connection, id: i64) -> ApiResult<Option<Self>> {
        Self::find(db, "id", &id)
    }

    pub fn by_name(db: &Connection, username: &str) -> ApiResult<Option<Self>> {
        Self::find(db, "username", &username)
    }

    pub fn by_setup_token(db: &Connection, token: &str) -> ApiResult<Option<Self>> {
        let user = Self::find(db, "setup_token_hash", &sha256_hex(token))?;
        Ok(user.filter(|user| user.setup_expires_at.is_some_and(|expires| expires > Ts::now())))
    }
}

/// Makes a one-time setup link for the user and returns its secret part.
pub fn issue_setup_token(db: &Connection, user_id: i64, settings: &Settings) -> ApiResult<String> {
    let token = random_token(32);
    let expires = Ts::now().plus(Duration::minutes(settings.setup_token_minutes));
    db.execute(
        "UPDATE admin_users SET setup_token_hash = ?2, setup_expires_at = ?3, updated_at = ?4 WHERE id = ?1",
        params![user_id, sha256_hex(&token), expires, Ts::now()],
    )?;
    Ok(token)
}

// --- Login throttling ----------------------------------------------------------------

pub fn login_blocked(db: &Connection, source: &str, settings: &Settings) -> ApiResult<bool> {
    let since = Ts::now().minus(Duration::minutes(settings.login_window_minutes));
    let (per_source, overall): (i64, i64) = db.query_row(
        "SELECT COUNT(*) FILTER (WHERE source_hash = ?2), COUNT(*)
         FROM login_attempts WHERE created_at >= ?1 AND succeeded = 0",
        params![since, source],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(per_source >= settings.login_max_failures_per_source || overall >= settings.login_max_failures_global)
}

pub fn record_login_attempt(db: &Connection, source: &str, succeeded: bool) -> ApiResult<()> {
    db.execute("DELETE FROM login_attempts WHERE created_at < ?1", [Ts::now().minus(Duration::days(2))])?;
    if succeeded {
        db.execute("DELETE FROM login_attempts WHERE source_hash = ?1 AND succeeded = 0", [source])?;
    }
    db.execute(
        "INSERT INTO login_attempts (source_hash, succeeded, created_at) VALUES (?1, ?2, ?3)",
        params![source, succeeded, Ts::now()],
    )?;
    Ok(())
}

// --- Sessions ---------------------------------------------------------------------------

pub struct Session {
    pub token_hash: String,
    pub csrf_hash: String,
    pub user_id: i64,
}

pub struct NewSession {
    pub token: String,
    pub csrf: String,
}

pub fn create_session(db: &Connection, user_id: i64, settings: &Settings) -> ApiResult<NewSession> {
    let now = Ts::now();
    db.execute("DELETE FROM admin_sessions WHERE expires_at < ?1", [now])?;
    let session = NewSession { token: random_token(48), csrf: random_token(32) };
    db.execute(
        "INSERT INTO admin_sessions (token_hash, csrf_hash, user_id, expires_at, created_at, last_seen_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        params![
            sha256_hex(&session.token),
            sha256_hex(&session.csrf),
            user_id,
            now.plus(Duration::days(settings.session_days)),
            now
        ],
    )?;
    Ok(session)
}

/// The session for a cookie value, if it is still valid. Expired sessions are
/// removed as they are found.
pub fn find_session(db: &Connection, token: &str) -> ApiResult<Option<Session>> {
    let hash = sha256_hex(token);
    let found: Option<(Session, Ts, Ts, bool)> = db
        .prepare_cached(
            "SELECT s.csrf_hash, s.user_id, s.expires_at, s.last_seen_at,
                    u.password_hash IS NOT NULL
             FROM admin_sessions s JOIN admin_users u ON u.id = s.user_id WHERE s.token_hash = ?1",
        )?
        .query_row([&hash], |row| {
            let session = Session { token_hash: hash.clone(), csrf_hash: row.get(0)?, user_id: row.get(1)? };
            Ok((session, row.get(2)?, row.get(3)?, row.get(4)?))
        })
        .optional()?;
    let Some((session, expires, last_seen, active)) = found else { return Ok(None) };
    let now = Ts::now();
    if expires <= now || !active {
        db.execute("DELETE FROM admin_sessions WHERE token_hash = ?1", [&hash])?;
        return Ok(None);
    }
    // Once a minute is enough for the "last active" list and saves a write on
    // every request.
    if last_seen < now.minus(Duration::minutes(1)) {
        db.execute("UPDATE admin_sessions SET last_seen_at = ?2 WHERE token_hash = ?1", params![hash, now])?;
    }
    Ok(Some(session))
}

pub fn rotate_csrf(db: &Connection, session: &Session) -> ApiResult<String> {
    let token = random_token(32);
    db.execute(
        "UPDATE admin_sessions SET csrf_hash = ?2 WHERE token_hash = ?1",
        params![session.token_hash, sha256_hex(&token)],
    )?;
    Ok(token)
}

// --- Visitors ------------------------------------------------------------------------------

pub fn header<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
    headers.get(name).and_then(|value| value.to_str().ok()).unwrap_or("").trim()
}

pub fn client_address(headers: &HeaderMap, peer: Option<IpAddr>, settings: &Settings) -> String {
    if settings.trust_proxy_headers {
        let value = header(headers, "x-zr-visitor-ip");
        if !value.is_empty() && value.len() <= 64 {
            return value.to_owned();
        }
    }
    peer.map_or_else(|| "unknown".into(), |address| address.to_string())
}

/// A digest of the address that changes every day, for rate limits.
pub fn daily_source_hash(address: &str, settings: &Settings) -> String {
    let key = hmac_sha256(settings.rate_limit_secret.as_bytes(), Ts::now().date().as_bytes());
    HEXLOWER.encode(&hmac_sha256(&key, address.as_bytes()))
}

/// Reduces an address before hashing; IPv6 visitors are grouped by /64.
fn normalised_address(address: &str) -> Option<String> {
    let candidate = address.trim().split('%').next()?;
    match candidate.parse::<IpAddr>().ok()? {
        IpAddr::V4(address) => Some(address.to_string()),
        IpAddr::V6(address) => Some(match address.to_ipv4_mapped() {
            Some(address) => address.to_string(),
            None => {
                let network = u128::from(address) & (u128::MAX << 64);
                format!("{}/64", std::net::Ipv6Addr::from(network))
            }
        }),
    }
}

/// A lasting digest of the visitor for one counter. The address itself is
/// never stored, and digests from different counters cannot be matched up.
pub fn visitor_hash(address: &str, settings: &Settings, context: &str) -> Option<String> {
    let mut message = context.as_bytes().to_vec();
    message.push(0);
    message.extend_from_slice(normalised_address(address)?.as_bytes());
    Some(HEXLOWER.encode(&hmac_sha256(settings.statistics_secret.as_bytes(), &message)))
}

const BOT_MARKERS: &[&str] = &[
    "bot",
    "crawler",
    "spider",
    "slurp",
    "archiver",
    "headlesschrome",
    "lighthouse",
    "facebookexternalhit",
    "whatsapp",
    "curl/",
    "wget/",
    "python-requests",
    "python-httpx",
    "go-http-client",
    "postmanruntime",
];

/// Whether a visit should count: not a crawler, prefetch, cross-site request
/// or a visitor who asked not to be tracked.
pub fn counts_as_visit(headers: &HeaderMap, settings: &Settings) -> bool {
    let agent = header(headers, "user-agent").to_lowercase();
    if agent.is_empty() || BOT_MARKERS.iter().any(|marker| agent.contains(marker)) {
        return false;
    }
    let purpose = ["purpose", "sec-purpose", "x-moz"].map(|name| header(headers, name)).join(" ").to_lowercase();
    if ["prefetch", "prerender", "preview"].iter().any(|marker| purpose.contains(marker)) {
        return false;
    }
    if header(headers, "dnt") == "1" || header(headers, "sec-gpc") == "1" {
        return false;
    }
    if header(headers, "sec-fetch-site").eq_ignore_ascii_case("cross-site") {
        return false;
    }
    let origin = header(headers, "origin").trim_end_matches('/');
    origin.is_empty() || origin == settings.public_base_url
}

// --- Turnstile ---------------------------------------------------------------------------------

pub fn check_turnstile_reply(reply: &serde_json::Value, settings: &Settings) -> ApiResult<()> {
    if reply["success"] != true {
        return Err(ApiError::bad_request("Turnstile verification failed"));
    }
    let expected = settings.public_host();
    if !matches!(expected.as_str(), "localhost" | "127.0.0.1") && reply["hostname"] != expected.as_str() {
        return Err(ApiError::bad_request("Turnstile hostname did not match"));
    }
    if reply["action"] != settings.turnstile_action.as_str() {
        return Err(ApiError::bad_request("Turnstile action did not match"));
    }
    Ok(())
}

pub async fn verify_turnstile(
    http: &reqwest::Client,
    token: &str,
    address: &str,
    settings: &Settings,
) -> ApiResult<()> {
    if settings.turnstile_bypass {
        return Ok(());
    }
    let unavailable = |error: reqwest::Error| {
        tracing::warn!("Turnstile: {}", error.without_url());
        ApiError::new(axum::http::StatusCode::SERVICE_UNAVAILABLE, "Turnstile verification is temporarily unavailable")
    };
    let response = http
        .post("https://challenges.cloudflare.com/turnstile/v0/siteverify")
        .timeout(std::time::Duration::from_secs(8))
        .json(&serde_json::json!({ "secret": settings.turnstile_secret, "response": token, "remoteip": address }))
        .send()
        .await
        .map_err(unavailable)?;
    let reply: serde_json::Value = response.json().await.map_err(unavailable)?;
    check_turnstile_reply(&reply, settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_round_trip_and_python_hashes() {
        let encoded = hash_password("a long enough password");
        assert!(verify_password("a long enough password", Some(&encoded)));
        assert!(!verify_password("a long enough passwore", Some(&encoded)));
        assert!(!verify_password("anything", None));
        assert!(!verify_password("anything", Some("garbage")));
        // Made by the previous backend's hash_password().
        let python = include_str!("../tests/data/python-password-hash.txt").trim();
        assert!(verify_password("correct horse battery staple", Some(python)));
    }

    #[test]
    fn addresses_are_reduced_like_before() {
        for (input, expected) in [
            ("203.0.113.9", Some("203.0.113.9")),
            ("::ffff:203.0.113.9", Some("203.0.113.9")),
            ("2001:DB8:abcd:12:ffff::99", Some("2001:db8:abcd:12::/64")),
            ("2001:db8:0:0:1::", Some("2001:db8::/64")),
            ("fe80::1%eth0", Some("fe80::/64")),
            ("::1", Some("::/64")),
            ("unknown", None),
        ] {
            assert_eq!(normalised_address(input).as_deref(), expected, "{input}");
        }
    }

    #[test]
    fn turnstile_hostname_and_action_are_required() {
        let settings = Settings::from_lookup(&|name| match name {
            "ZR_DATABASE_URL" => Some("sqlite:///x.db".into()),
            "ZR_PUBLIC_BASE_URL" => Some("https://site.test".into()),
            _ => None,
        })
        .unwrap();
        let reply =
            |host: &str, action: &str| serde_json::json!({ "success": true, "hostname": host, "action": action });
        assert!(check_turnstile_reply(&reply("site.test", "turnstile-spin-v1"), &settings).is_ok());
        assert!(check_turnstile_reply(&reply("site.test", "other"), &settings).is_err());
        assert!(check_turnstile_reply(&reply("evil.test", "turnstile-spin-v1"), &settings).is_err());
        assert!(check_turnstile_reply(&serde_json::json!({ "success": "true" }), &settings).is_err());
    }
}
