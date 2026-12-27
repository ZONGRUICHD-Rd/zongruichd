//! Settings, read from `ZR_*` environment variables.

use std::path::PathBuf;

use url::Url;

use crate::time::Ts;

#[derive(Clone, Debug)]
pub struct Settings {
    pub host: String,
    pub port: u16,
    pub database_path: PathBuf,
    pub media_dir: PathBuf,
    /// Address visitors use for the site, without a trailing slash.
    pub public_base_url: String,
    /// Prefix of every uploaded image's address, without a trailing slash.
    pub media_public_base_url: String,

    pub turnstile_secret: String,
    pub turnstile_site_key: String,
    pub turnstile_action: String,
    pub turnstile_bypass: bool,
    pub rate_limit_secret: String,
    pub statistics_secret: String,
    pub statistics_started_at: Ts,

    pub cookie_secure: bool,
    /// Only nginx on the same host talks to the API. It overwrites
    /// `X-ZR-Visitor-IP` with the address it resolved from Cloudflare.
    pub trust_proxy_headers: bool,
    pub session_days: i64,
    pub login_window_minutes: i64,
    pub login_max_failures_per_source: i64,
    pub login_max_failures_global: i64,
    pub setup_token_minutes: i64,
    pub max_upload_bytes: usize,
    pub max_json_body_bytes: usize,
    pub max_comment_body_bytes: usize,
    pub max_image_pixels: u64,
    pub public_cache_seconds: u64,

    pub deepseek_api_key: String,
    pub deepseek_api_base_url: String,
    pub deepseek_model: String,
    pub deepseek_request_timeout_seconds: u64,
    pub deepseek_total_timeout_seconds: u64,
    pub deepseek_max_input_chars: usize,
    pub deepseek_batch_chars: usize,
    pub deepseek_max_segments: usize,
    pub deepseek_max_output_bytes: usize,
    pub deepseek_max_tokens: usize,
}

struct Reader<'a> {
    get: &'a dyn Fn(&str) -> Option<String>,
    errors: Vec<String>,
}

impl Reader<'_> {
    fn text(&self, name: &str, default: &str) -> String {
        (self.get)(name).unwrap_or_else(|| default.to_owned())
    }

    fn number(&mut self, name: &str, default: i64, min: i64, max: i64) -> i64 {
        let Some(raw) = (self.get)(name) else { return default };
        match raw.trim().parse::<i64>() {
            Ok(value) if (min..=max).contains(&value) => value,
            _ => {
                self.errors.push(format!("{name} must be a whole number from {min} to {max}"));
                default
            }
        }
    }

    fn flag(&mut self, name: &str, default: bool) -> bool {
        let Some(raw) = (self.get)(name) else { return default };
        match raw.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => true,
            "0" | "false" | "no" | "off" => false,
            _ => {
                self.errors.push(format!("{name} must be true or false"));
                default
            }
        }
    }

    fn base_url(&mut self, name: &str, default: &str) -> String {
        let value = self.text(name, default).trim().trim_end_matches('/').to_owned();
        let valid = Url::parse(&value).is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.has_host());
        if !valid {
            self.errors.push(format!("{name} must be an absolute HTTP(S) URL"));
        }
        value
    }

    fn secret(&mut self, name: &str) -> String {
        let value = self.text(name, "");
        if !value.is_empty() && value.len() < 32 {
            self.errors.push(format!("{name} must contain at least 32 bytes"));
        }
        value
    }
}

/// `sqlite:////var/lib/site.db` (absolute) or `sqlite:///C:/site.db`.
fn database_path(url: &str) -> Option<PathBuf> {
    url.strip_prefix("sqlite:///").filter(|path| !path.is_empty()).map(PathBuf::from)
}

fn unset(value: &str) -> bool {
    value.is_empty() || value.to_ascii_lowercase().starts_with("replace-")
}

impl Settings {
    pub fn from_env() -> Result<Self, String> {
        Self::from_lookup(&|name| std::env::var(name).ok())
    }

    pub fn from_lookup(get: &dyn Fn(&str) -> Option<String>) -> Result<Self, String> {
        let mut r = Reader { get, errors: Vec::new() };
        let either = |first: &str, second: &str| get(first).or_else(|| get(second));

        let database_url = r.text("ZR_DATABASE_URL", "sqlite:////var/lib/zongrui/db/site.db");
        let database_path = database_path(&database_url).unwrap_or_else(|| {
            r.errors.push("ZR_DATABASE_URL must look like sqlite:////path/to/site.db".into());
            PathBuf::new()
        });
        let started = r.text("ZR_STATISTICS_STARTED_AT", "2026-07-18T00:00:00Z");
        let statistics_started_at = Ts::parse_iso(&started).unwrap_or_else(|| {
            r.errors.push("ZR_STATISTICS_STARTED_AT must be an ISO 8601 time with a timezone".into());
            Ts::now()
        });
        let deepseek_api_base_url = either("ZR_DEEPSEEK_API_BASE_URL", "DEEPSEEK_API_BASE_URL")
            .unwrap_or_else(|| "https://api.deepseek.com".into())
            .trim()
            .trim_end_matches('/')
            .to_owned();
        let clean_api_url = Url::parse(&deepseek_api_base_url).is_ok_and(|url| {
            let local = matches!(url.host_str(), Some("127.0.0.1" | "localhost"));
            (url.scheme() == "https" || (local && url.scheme() == "http"))
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
        });
        if !clean_api_url {
            r.errors.push("DEEPSEEK_API_BASE_URL must be a plain HTTPS address".into());
        }

        let settings = Settings {
            host: r.text("ZR_HOST", "127.0.0.1"),
            port: r.number("ZR_PORT", 18_232, 1, 65_535) as u16,
            database_path,
            media_dir: PathBuf::from(r.text("ZR_MEDIA_DIR", "/var/lib/zongrui/media")),
            public_base_url: r.base_url("ZR_PUBLIC_BASE_URL", "https://zongruichd.cn"),
            media_public_base_url: r.base_url("ZR_MEDIA_PUBLIC_BASE_URL", "https://media.zongruichd.cn/media"),
            turnstile_secret: r.text("ZR_TURNSTILE_SECRET", ""),
            turnstile_site_key: r.text("ZR_TURNSTILE_SITE_KEY", ""),
            turnstile_action: r.text("ZR_TURNSTILE_ACTION", "turnstile-spin-v1"),
            turnstile_bypass: r.flag("ZR_TURNSTILE_BYPASS", false),
            rate_limit_secret: r.secret("ZR_RATE_LIMIT_SECRET"),
            statistics_secret: r.secret("ZR_STATISTICS_SECRET"),
            statistics_started_at,
            cookie_secure: r.flag("ZR_COOKIE_SECURE", true),
            trust_proxy_headers: r.flag("ZR_TRUST_PROXY_HEADERS", true),
            session_days: r.number("ZR_SESSION_DAYS", 7, 1, 30),
            login_window_minutes: r.number("ZR_LOGIN_WINDOW_MINUTES", 15, 1, 1440),
            login_max_failures_per_source: r.number("ZR_LOGIN_MAX_FAILURES_PER_SOURCE", 5, 1, 100),
            login_max_failures_global: r.number("ZR_LOGIN_MAX_FAILURES_GLOBAL", 30, 1, 1000),
            setup_token_minutes: r.number("ZR_SETUP_TOKEN_MINUTES", 30, 5, 1440),
            max_upload_bytes: r.number("ZR_MAX_UPLOAD_BYTES", 10 << 20, 1024, 20 << 20) as usize,
            max_json_body_bytes: r.number("ZR_MAX_JSON_BODY_BYTES", 2 << 20, 16 << 10, 10 << 20) as usize,
            max_comment_body_bytes: r.number("ZR_MAX_COMMENT_BODY_BYTES", 16 << 10, 4096, 128 << 10) as usize,
            max_image_pixels: r.number("ZR_MAX_IMAGE_PIXELS", 40_000_000, 1_000_000, 100_000_000) as u64,
            public_cache_seconds: r.number("ZR_PUBLIC_CACHE_SECONDS", 300, 0, 3600) as u64,
            deepseek_api_key: either("ZR_DEEPSEEK_API_KEY", "DEEPSEEK_API_KEY").unwrap_or_default(),
            deepseek_api_base_url,
            deepseek_model: either("ZR_DEEPSEEK_MODEL", "DEEPSEEK_MODEL")
                .unwrap_or_else(|| "deepseek-v4-flash".into())
                .trim()
                .to_owned(),
            deepseek_request_timeout_seconds: r.number("ZR_DEEPSEEK_REQUEST_TIMEOUT_SECONDS", 30, 5, 60) as u64,
            deepseek_total_timeout_seconds: r.number("ZR_DEEPSEEK_TOTAL_TIMEOUT_SECONDS", 90, 10, 180) as u64,
            deepseek_max_input_chars: r.number("ZR_DEEPSEEK_MAX_INPUT_CHARS", 100_000, 1_000, 250_000) as usize,
            deepseek_batch_chars: r.number("ZR_DEEPSEEK_BATCH_CHARS", 6_000, 1_000, 24_000) as usize,
            deepseek_max_segments: r.number("ZR_DEEPSEEK_MAX_SEGMENTS", 5_000, 10, 20_000) as usize,
            deepseek_max_output_bytes: r.number("ZR_DEEPSEEK_MAX_OUTPUT_BYTES", 512 << 10, 64 << 10, 2 << 20) as usize,
            deepseek_max_tokens: r.number("ZR_DEEPSEEK_MAX_TOKENS", 8_192, 512, 8_192) as usize,
        };
        if r.errors.is_empty() { Ok(settings) } else { Err(r.errors.join("\n")) }
    }

    /// The server refuses to start without these; the admin commands do not
    /// need them.
    pub fn require_secrets(&self) -> Result<(), String> {
        let mut missing = Vec::new();
        if unset(&self.rate_limit_secret) {
            missing.push("ZR_RATE_LIMIT_SECRET");
        }
        if unset(&self.statistics_secret) {
            missing.push("ZR_STATISTICS_SECRET");
        }
        if !self.turnstile_bypass && unset(&self.turnstile_secret) {
            missing.push("ZR_TURNSTILE_SECRET");
        }
        if missing.is_empty() { Ok(()) } else { Err(format!("missing required configuration: {}", missing.join(", "))) }
    }

    pub fn public_host(&self) -> String {
        host_of(&self.public_base_url)
    }

    pub fn media_host(&self) -> String {
        host_of(&self.media_public_base_url)
    }

    pub fn translation_configured(&self) -> bool {
        !unset(&self.deepseek_api_key)
    }

    pub fn media_url(&self, path: &str) -> String {
        format!("{}/{path}", self.media_public_base_url)
    }
}

fn host_of(url: &str) -> String {
    Url::parse(url).ok().and_then(|url| url.host_str().map(str::to_lowercase)).unwrap_or_default()
}
