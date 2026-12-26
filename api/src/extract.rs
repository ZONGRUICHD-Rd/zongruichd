//! Request extractors that answer bad input with the API's own error shape.

use std::net::{IpAddr, SocketAddr};

use axum::RequestPartsExt as _;
use axum::extract::{ConnectInfo, FromRequest, FromRequestParts, Query, Request};
use axum::http::StatusCode;
use axum::http::request::Parts;
use serde::de::DeserializeOwned;

use crate::AppState;
use crate::error::{ApiError, ApiResult};
use crate::security::{self, Session};

/// Trims and checks a decoded request body or query.
pub trait Validate {
    fn validate(&mut self) -> ApiResult<()>;
}

fn describe(error: serde_path_to_error::Error<serde_json::Error>) -> ApiError {
    let path = error.path().to_string();
    let message = error.inner().to_string();
    // serde_json appends " at line 1 column 42", which means nothing to a person.
    let message = message.split(" at line ").next().unwrap_or_default();
    if path == "." { ApiError::field(&["body"], message) } else { ApiError::field(&["body", &path], message) }
}

/// Reads a JSON body of at most the size allowed for its route.
pub struct Body<T>(pub T);

impl<T: DeserializeOwned + Validate> FromRequest<AppState> for Body<T> {
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &AppState) -> ApiResult<Self> {
        let is_json =
            security::header(request.headers(), "content-type").to_ascii_lowercase().starts_with("application/json");
        let limit = if request.uri().path().ends_with("/comments") {
            state.settings.max_comment_body_bytes
        } else {
            state.settings.max_json_body_bytes
        };
        let bytes = axum::body::to_bytes(request.into_body(), limit).await.map_err(|_| ApiError::too_large())?;
        if !is_json {
            return Err(ApiError::new(StatusCode::UNSUPPORTED_MEDIA_TYPE, "send the request body as application/json"));
        }
        let mut deserializer = serde_json::Deserializer::from_slice(&bytes);
        let mut value: T = serde_path_to_error::deserialize(&mut deserializer).map_err(describe)?;
        deserializer.end().map_err(|_| ApiError::field(&["body"], "unexpected text after the JSON value"))?;
        value.validate()?;
        Ok(Body(value))
    }
}

pub struct Params<T>(pub T);

impl<T: DeserializeOwned + Validate + Send + 'static> FromRequestParts<AppState> for Params<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _state: &AppState) -> ApiResult<Self> {
        let Query(mut value) =
            parts.extract::<Query<T>>().await.map_err(|error| ApiError::field(&["query"], &error.body_text()))?;
        value.validate()?;
        Ok(Params(value))
    }
}

/// The visitor's address, as far as it is known.
pub struct Address(pub String);

impl FromRequestParts<AppState> for Address {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let peer: Option<IpAddr> = parts.extensions.get::<ConnectInfo<SocketAddr>>().map(|info| info.0.ip());
        Ok(Address(security::client_address(&parts.headers, peer, &state.settings)))
    }
}

pub fn cookie(parts: &Parts, name: &str) -> Option<String> {
    parts
        .headers
        .get_all("cookie")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, value)| *key == name && !value.is_empty())
        .map(|(_, value)| value.to_owned())
}

/// A signed-in administrator. Enough for reading.
pub struct Admin(pub Session);

impl FromRequestParts<AppState> for Admin {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        let unauthorised = |detail: &str| ApiError::new(StatusCode::UNAUTHORIZED, detail);
        let Some(token) = cookie(parts, security::SESSION_COOKIE) else {
            return Err(unauthorised("administrator login required"));
        };
        let session = state.db.read(move |db| security::find_session(db, &token)).await?;
        session.map(Admin).ok_or_else(|| unauthorised("session expired"))
    }
}

/// A signed-in administrator whose request also carries the CSRF token.
/// Required for every change.
pub struct AdminWrite(pub Session);

impl FromRequestParts<AppState> for AdminWrite {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        let Admin(session) = Admin::from_request_parts(parts, state).await?;
        let token = security::header(&parts.headers, "x-csrf-token");
        if token.is_empty() || !security::same(&security::sha256_hex(token), &session.csrf_hash) {
            return Err(ApiError::new(StatusCode::FORBIDDEN, "invalid CSRF token"));
        }
        Ok(AdminWrite(session))
    }
}
