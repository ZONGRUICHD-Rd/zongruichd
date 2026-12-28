//! The HTTP interface.

mod admin_articles;
mod auth;
mod comments;
mod feeds;
mod gallery;
mod github;
mod media;
mod monitors;
mod projects;
mod public;
pub(crate) mod site;
mod stats;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{HeaderName, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde_json::{Value, json};

use crate::AppState;
use crate::error::ApiError;
use crate::security::header as header_text;

const API_PREFIX: &str = "/api/v1";
/// The first address of the API. Kept because feed readers still use its
/// `rss.xml`.
const LEGACY_API_PREFIX: &str = "/api/articles/v1";
const HSTS: &str = "max-age=31536000";

pub fn router(state: AppState) -> Router {
    let api = api(&state);
    Router::new()
        .route("/health", get(health))
        .route("/media/{*path}", get(media::serve))
        .route("/articles/rss.xml", get(feeds::rss))
        .route("/rss.xml", get(feeds::rss))
        .route("/sitemap.xml", get(feeds::sitemap))
        .nest(API_PREFIX, api.clone())
        .nest(LEGACY_API_PREFIX, api)
        .fallback(async || ApiError::not_found("not found"))
        .method_not_allowed_fallback(async || ApiError::new(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"))
        .layer(middleware::from_fn_with_state(state.clone(), response_policy))
        .with_state(state)
}

fn api(state: &AppState) -> Router<AppState> {
    let uploads = Router::new()
        .route("/admin/media", post(media::upload))
        .route("/admin/gallery/upload", post(gallery::upload))
        .layer(DefaultBodyLimit::max(state.settings.max_upload_bytes + (1 << 20)));
    Router::new()
        // Public
        .route("/site", get(site::show))
        .route("/articles", get(public::list))
        .route("/articles/{slug}", get(public::show))
        .route("/articles/{slug}/comments", get(comments::list).post(comments::create))
        .route("/archive", get(public::archive))
        .route("/tags", get(public::tags))
        .route("/projects", get(projects::list))
        .route("/projects/{slug}", get(projects::show))
        .route("/gallery", get(gallery::list))
        .route("/stats/site", get(stats::site).post(stats::record_site))
        .route("/stats/articles/{slug}", get(stats::article).post(stats::record_article))
        .route("/status", get(monitors::status))
        .route("/github", get(github::list))
        .route("/rss.xml", get(feeds::rss))
        .route("/sitemap.xml", get(feeds::sitemap))
        // Signing in
        .route("/auth/session", get(auth::session))
        .route("/auth/login", post(auth::login))
        .route("/auth/logout", post(auth::logout))
        .route("/auth/setup/start", post(auth::setup_start))
        .route("/auth/setup/finish", post(auth::setup_finish))
        .route("/auth/password", post(auth::change_password))
        .route("/auth/sessions", get(auth::sessions))
        .route("/auth/sessions/revoke-others", post(auth::revoke_others))
        // Console
        .route("/admin/site", get(site::admin_show).put(site::update))
        .route("/admin/articles", get(admin_articles::list).post(admin_articles::create))
        .route("/admin/articles/{id}", get(admin_articles::show).patch(admin_articles::update))
        .route("/admin/articles/{id}/publish", post(admin_articles::publish))
        .route("/admin/articles/{id}/unpublish", post(admin_articles::unpublish))
        .route("/admin/articles/{id}/archive", post(admin_articles::archive))
        .route("/admin/articles/{id}/schedule", post(admin_articles::schedule))
        .route("/admin/articles/{id}/revisions", get(admin_articles::revisions))
        .route("/admin/articles/{id}/revisions/{revision}/restore", post(admin_articles::restore))
        .route("/admin/translate/traditional", post(admin_articles::translate))
        .route("/admin/projects", get(projects::admin_list).post(projects::create))
        .route("/admin/projects/reorder", post(projects::reorder))
        .route("/admin/projects/{id}", get(projects::admin_show).put(projects::update).delete(projects::remove))
        .route("/admin/monitors", get(monitors::list).post(monitors::create))
        .route("/admin/monitors/reorder", post(monitors::reorder))
        .route("/admin/monitors/{id}", put(monitors::update).delete(monitors::remove))
        .route("/admin/media", get(media::list))
        .route("/admin/media/{id}", delete(media::remove))
        .route("/admin/gallery", get(gallery::admin_list).post(gallery::create))
        .route("/admin/gallery/reorder", post(gallery::reorder))
        .route("/admin/gallery/{id}", get(gallery::admin_show).patch(gallery::update).delete(gallery::remove))
        .route("/admin/gallery/{id}/publish", post(gallery::publish))
        .route("/admin/gallery/{id}/archive", post(gallery::archive))
        .route("/admin/comments", get(comments::admin_list))
        .route("/admin/comments/{id}/{action}", post(comments::moderate))
        .merge(uploads)
}

async fn health() -> Json<Value> {
    Json(json!({ "ok": true, "service": "zongrui", "version": env!("CARGO_PKG_VERSION") }))
}

fn came_over_http(request: &Request) -> bool {
    let forwarded = header_text(request.headers(), "x-forwarded-proto");
    if forwarded.split(',').next().unwrap_or_default().trim().eq_ignore_ascii_case("http") {
        return true;
    }
    serde_json::from_str::<Value>(header_text(request.headers(), "cf-visitor"))
        .is_ok_and(|visitor| visitor["scheme"].as_str().is_some_and(|scheme| scheme.eq_ignore_ascii_case("http")))
}

fn is_api(path: &str) -> bool {
    [API_PREFIX, LEGACY_API_PREFIX]
        .iter()
        .any(|prefix| path.strip_prefix(prefix).is_some_and(|rest| rest.starts_with('/')))
}

fn body_limit(state: &AppState, path: &str) -> usize {
    if path.ends_with("/comments") {
        state.settings.max_comment_body_bytes
    } else if path.ends_with("/admin/media") || path.ends_with("/admin/gallery/upload") {
        state.settings.max_upload_bytes + (1 << 20)
    } else {
        state.settings.max_json_body_bytes
    }
}

/// What the media host answers by itself. It serves uploaded images and
/// nothing else, so an image can never share an origin with the site.
fn media_host_reply(request: &Request, host: &str) -> Option<Response> {
    let path = request.uri().path();
    if came_over_http(request) {
        let query = request.uri().query().map(|query| format!("?{query}")).unwrap_or_default();
        let location = HeaderValue::from_str(&format!("https://{host}{path}{query}")).ok()?;
        return Some((StatusCode::PERMANENT_REDIRECT, [(header::LOCATION, location)]).into_response());
    }
    if !path.starts_with("/media/") {
        return Some(ApiError::not_found("not found").into_response());
    }
    if !matches!(*request.method(), Method::GET | Method::HEAD) {
        let refusal = ApiError::new(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
        return Some(([(header::ALLOW, "GET, HEAD")], refusal).into_response());
    }
    None
}

async fn response_policy(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let settings = &state.settings;
    let host = header_text(request.headers(), "host").split(':').next().unwrap_or_default().to_lowercase();
    let path = request.uri().path().to_owned();
    let is_get = matches!(*request.method(), Method::GET | Method::HEAD);

    let early = if host == settings.media_host() && host != settings.public_host() {
        media_host_reply(&request, &host)
    } else {
        None
    };
    let mut response = match early {
        Some(response) => response,
        None if declared_length(&request) > body_limit(&state, &path) => ApiError::too_large().into_response(),
        None => next.run(request).await,
    };

    let headers = response.headers_mut();
    let mut default = |name: HeaderName, value: &str| {
        if let Ok(value) = HeaderValue::from_str(value) {
            headers.entry(name).or_insert(value);
        }
    };
    default(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    default(header::STRICT_TRANSPORT_SECURITY, HSTS);
    default(header::REFERRER_POLICY, "strict-origin-when-cross-origin");
    default(header::X_FRAME_OPTIONS, "DENY");
    default(HeaderName::from_static("permissions-policy"), "camera=(), microphone=(), geolocation=()");
    if is_api(&path) || path.ends_with(".xml") {
        let private = !is_get
            || ["/admin/", "/auth/", "/stats/"].iter().any(|part| path.contains(part))
            || path.ends_with("/comments");
        if private {
            default(header::CACHE_CONTROL, "no-store");
        } else {
            let seconds = settings.public_cache_seconds;
            let browser = seconds.min(30);
            default(
                header::CACHE_CONTROL,
                &format!("public, max-age={browser}, s-maxage={seconds}, stale-if-error=604800"),
            );
        }
    }
    response
}

fn declared_length(request: &Request<Body>) -> usize {
    header_text(request.headers(), "content-length").parse().unwrap_or(0)
}

/// Marks a response as never to be cached.
fn no_store(value: Value) -> Response {
    ([(header::CACHE_CONTROL, "no-store")], Json(value)).into_response()
}

fn created(value: Value) -> Response {
    (StatusCode::CREATED, no_store(value)).into_response()
}
