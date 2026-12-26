//! A site with an empty database, driven through its router.

#![allow(dead_code, reason = "each test file uses its own part of this")]

use std::io::Cursor;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, Method, Request, StatusCode};
use serde_json::{Value, json};
use tower::ServiceExt as _;
use zongrui::config::Settings;
use zongrui::security::{self, AdminUser};
use zongrui::time::Ts;
use zongrui::{AppState, routes};

pub const USERNAME: &str = "zongrui";
pub const PASSWORD: &str = "correct horse battery staple";
pub const SINCE: &str = "2026-07-18T00:00:00Z";

pub struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Bytes,
}

impl Reply {
    #[track_caller]
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|_| panic!("not JSON: {}", self.text()))
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn header(&self, name: &str) -> &str {
        security::header(&self.headers, name)
    }

    /// Checks the status and returns the body.
    #[track_caller]
    pub fn expect(&self, status: u16) -> Value {
        assert_eq!(self.status.as_u16(), status, "{}", self.text());
        if self.body.is_empty() { Value::Null } else { serde_json::from_slice(&self.body).unwrap_or_default() }
    }
}

pub struct Site {
    pub state: AppState,
    app: Router,
    _folder: tempfile::TempDir,
}

/// One browser: it keeps its own cookies.
#[derive(Clone)]
pub struct Client {
    pub app: Router,
    pub session: Option<String>,
    pub csrf: Option<String>,
    pub ip: String,
}

impl Site {
    pub fn new() -> Self {
        Self::with(&[])
    }

    pub fn with(extra: &[(&str, &str)]) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().to_str().unwrap().replace('\\', "/");
        let settings = Settings::from_lookup(&|name| {
            if let Some((_, value)) = extra.iter().find(|(key, _)| *key == name) {
                return Some((*value).to_owned());
            }
            Some(match name {
                "ZR_DATABASE_URL" => format!("sqlite:///{root}/test.db"),
                "ZR_MEDIA_DIR" => format!("{root}/media"),
                "ZR_PUBLIC_BASE_URL" => "http://testserver".into(),
                "ZR_MEDIA_PUBLIC_BASE_URL" => "https://media.example.test/media".into(),
                "ZR_TURNSTILE_BYPASS" => "true".into(),
                "ZR_RATE_LIMIT_SECRET" => "test-rate-limit-secret-with-at-least-32-bytes".into(),
                "ZR_STATISTICS_SECRET" => "test-statistics-secret-with-at-least-32-bytes".into(),
                "ZR_STATISTICS_STARTED_AT" => SINCE.into(),
                "ZR_COOKIE_SECURE" => "false".into(),
                _ => return None,
            })
        })
        .unwrap();
        let state = AppState::new(settings).unwrap();
        Self { app: routes::router(state.clone()), state, _folder: folder }
    }

    pub fn visitor(&self) -> Client {
        Client { app: self.app.clone(), session: None, csrf: None, ip: "198.51.100.7".into() }
    }

    /// Creates the administrator and returns the TOTP secret.
    pub fn create_admin(&self) -> String {
        let secret = security::new_totp_secret();
        self.state
            .db
            .write_blocking(|db| {
                db.execute(
                    "INSERT INTO admin_users (username, password_hash, totp_secret, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?4)",
                    rusqlite::params![USERNAME, security::hash_password(PASSWORD), secret, Ts::now()],
                )?;
                Ok(())
            })
            .unwrap();
        secret
    }

    /// A browser that is already signed in.
    pub fn admin(&self) -> Client {
        self.create_admin();
        let session = self
            .state
            .db
            .write_blocking(|db| {
                let user = AdminUser::by_name(db, USERNAME)?.unwrap();
                security::create_session(db, user.id, &self.state.settings)
            })
            .unwrap();
        Client { session: Some(session.token), csrf: Some(session.csrf), ..self.visitor() }
    }

    pub fn sql(&self, sql: &str) -> usize {
        self.state.db.write_blocking(|db| Ok(db.execute(sql, [])?)).unwrap()
    }

    pub fn one<T: rusqlite::types::FromSql>(&self, sql: &str) -> T {
        self.state.db.with(|db| Ok(db.query_row(sql, [], |row| row.get(0))?)).unwrap()
    }
}

impl Client {
    pub fn from(&self, ip: &str) -> Self {
        Self { ip: ip.into(), ..self.clone() }
    }

    pub async fn send(&self, method: Method, path: &str, headers: &[(&str, &str)], body: Vec<u8>) -> Reply {
        let mut request = Request::builder().method(method).uri(path).header("content-length", body.len());
        if !headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("host")) {
            request = request.header("host", "testserver");
        }
        if !self.ip.is_empty() {
            request = request.header("x-zr-visitor-ip", &self.ip);
        }
        if let Some(session) = &self.session {
            request = request.header("cookie", format!("other=1; {}={session}", security::SESSION_COOKIE));
        }
        if let Some(csrf) = &self.csrf {
            request = request.header("x-csrf-token", csrf);
        }
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let response = self.app.clone().oneshot(request.body(Body::from(body)).unwrap()).await.unwrap();
        let (parts, body) = response.into_parts();
        let body = axum::body::to_bytes(body, usize::MAX).await.unwrap();
        Reply { status: parts.status, headers: parts.headers, body }
    }

    pub async fn get(&self, path: &str) -> Reply {
        self.send(Method::GET, &api(path), &[], Vec::new()).await
    }

    pub async fn delete(&self, path: &str) -> Reply {
        self.send(Method::DELETE, &api(path), &[], Vec::new()).await
    }

    pub async fn json(&self, method: Method, path: &str, body: Value) -> Reply {
        let headers = [("content-type", "application/json")];
        self.send(method, &api(path), &headers, body.to_string().into_bytes()).await
    }

    pub async fn post(&self, path: &str, body: Value) -> Reply {
        self.json(Method::POST, path, body).await
    }

    pub async fn upload(&self, path: &str, fields: &[(&str, &str)], file: &[u8]) -> Reply {
        let mut body = Vec::new();
        for (name, value) in fields {
            body.extend(format!("--XX\r\ncontent-disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").bytes());
        }
        body.extend(b"--XX\r\ncontent-disposition: form-data; name=\"file\"; filename=\"photo.jpg\"\r\n\r\n");
        body.extend(file);
        body.extend(b"\r\n--XX--\r\n");
        self.send(Method::POST, &api(path), &[("content-type", "multipart/form-data; boundary=XX")], body).await
    }

    /// Creates an article and returns it.
    pub async fn article(&self, slug: &str, extra: Value) -> Value {
        let mut body = json!({
            "title": "第一篇文章", "slug": slug, "summary": "一段摘要", "tags": ["Rust", "机器人"],
            "contentJson": document(),
        });
        merge(&mut body, extra);
        self.post("/admin/articles", body).await.expect(201)["article"].clone()
    }

    pub async fn publish(&self, article: &Value) -> Value {
        let path = format!("/admin/articles/{}/publish", article["id"].as_str().unwrap());
        self.post(&path, json!({ "revision": article["revision"] })).await.expect(200)["article"].clone()
    }

    pub async fn patch(&self, article: &Value, changes: Value) -> Reply {
        let mut body = json!({ "revision": article["revision"] });
        merge(&mut body, changes);
        self.json(Method::PATCH, &format!("/admin/articles/{}", article["id"].as_str().unwrap()), body).await
    }
}

fn api(path: &str) -> String {
    if path.starts_with("/media/") || path.starts_with("/api/") || path == "/health" {
        path.to_owned()
    } else {
        format!("/api/v1{path}")
    }
}

pub fn merge(target: &mut Value, changes: Value) {
    let (Some(target), Value::Object(changes)) = (target.as_object_mut(), changes) else { panic!("not objects") };
    target.extend(changes);
}

pub fn document() -> Value {
    json!({ "type": "doc", "content": [
        { "type": "heading", "attrs": { "level": 2 }, "content": [{ "type": "text", "text": "测试标题" }] },
        { "type": "paragraph", "content": [
            { "type": "text", "text": "Rust 与 RoboMaster", "marks": [{ "type": "bold" }] },
        ]},
    ]})
}

pub fn list<'a>(reply: &'a Value, key: &str) -> Vec<&'a str> {
    reply["items"].as_array().unwrap().iter().map(|item| item[key].as_str().unwrap()).collect()
}

/// The path part of an image address.
pub fn path_of(url: &Value) -> &str {
    url.as_str().unwrap().strip_prefix("https://media.example.test").unwrap()
}

pub fn image(format: image::ImageFormat, color: [u8; 3], width: u32, height: u32) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    image::RgbImage::from_pixel(width, height, image::Rgb(color)).write_to(&mut out, format).unwrap();
    out.into_inner()
}

/// A JPEG whose EXIF says it is lying on its side and names an author.
pub fn sideways_jpeg(width: u32, height: u32) -> Vec<u8> {
    let mut tiff: Vec<u8> = b"II*\0\x08\0\0\0\x02\0".to_vec();
    tiff.extend(b"\x12\x01\x03\0\x01\0\0\0\x06\0\0\0"); // Orientation = 6
    tiff.extend(b"\x3b\x01\x02\0\x0f\0\0\0\x26\0\0\0"); // Artist
    tiff.extend(b"\0\0\0\0private author\0");
    let mut segment = b"Exif\0\0".to_vec();
    segment.extend(tiff);
    let jpeg = image(image::ImageFormat::Jpeg, [90, 100, 110], width, height);
    let mut out = jpeg[..2].to_vec();
    out.extend([0xff, 0xe1]);
    out.extend((segment.len() as u16 + 2).to_be_bytes());
    out.extend(segment);
    out.extend(&jpeg[2..]);
    out
}
