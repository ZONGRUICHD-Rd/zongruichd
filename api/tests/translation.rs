//! Runs the translation against a stand-in for DeepSeek.

mod common;

use std::sync::{Arc, Mutex};

use axum::extract::State;
use axum::http::HeaderMap;
use axum::routing::post;
use axum::{Json, Router};
use common::{Client, Site};
use serde_json::{Value, json};

type Seen = Arc<Mutex<Vec<(String, Value)>>>;

fn convert(text: &str) -> String {
    let (from, to) = ("简体这测试标题图说转换码变", "簡體這測試標題圖說轉換碼變");
    text.chars()
        .map(|char| from.chars().zip(to.chars()).find(|pair| pair.0 == char).map_or(char, |pair| pair.1))
        .collect()
}

async fn answer(State(seen): State<Seen>, headers: HeaderMap, Json(body): Json<Value>) -> Json<Value> {
    let mut mapping: Value = serde_json::from_str(body["messages"][1]["content"].as_str().unwrap()).unwrap();
    for segment in mapping["segments"].as_array_mut().unwrap() {
        segment["text"] = convert(segment["text"].as_str().unwrap()).into();
    }
    seen.lock().unwrap().push((headers["authorization"].to_str().unwrap().to_owned(), body));
    Json(json!({ "choices": [{ "finish_reason": "stop", "message": { "content": mapping.to_string() } }] }))
}

fn article() -> Value {
    let image = format!("https://media.example.test/media/2026/07/{}.webp", "a".repeat(64));
    json!({
        "title": "简体文章 Rust",
        "summary": "测试摘要。",
        "contentJson": { "type": "doc", "content": [
            { "type": "paragraph", "content": [
                { "type": "text", "text": " 这是简体中文，Rust 保持不变。", "marks": [{ "type": "bold" }] },
                { "type": "text", "text": "代码不转换", "marks": [{ "type": "code" }] },
            ]},
            { "type": "codeBlock", "attrs": { "language": "python" },
              "content": [{ "type": "text", "text": "print('简体代码')" }] },
            { "type": "figureImage", "attrs": {
                "src": image, "alt": "简体图片说明", "caption": "简体图片标题", "align": "end", "width": 50 } },
        ]},
    })
}

#[tokio::test]
async fn only_the_words_change() {
    let seen = Seen::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().route("/chat/completions", post(answer)).with_state(seen.clone());
    tokio::spawn(async move { axum::serve(listener, app).await });

    let site = Site::with(&[("DEEPSEEK_API_KEY", "test-only-key"), ("DEEPSEEK_API_BASE_URL", &address)]);
    let admin = site.admin();
    let result = admin.post("/admin/translate/traditional", article()).await.expect(200);
    let mut expected = article();
    expected["title"] = json!("簡體文章 Rust");
    expected["summary"] = json!("測試摘要。");
    let content = &mut expected["contentJson"]["content"];
    content[0]["content"][0]["text"] = json!(" 這是簡體中文，Rust 保持不變。");
    content[2]["attrs"]["alt"] = json!("簡體圖片說明");
    content[2]["attrs"]["caption"] = json!("簡體圖片標題");
    assert_eq!(result, expected);

    let seen = seen.lock().unwrap();
    let [(key, body)] = &seen[..] else { panic!("one request is enough") };
    assert_eq!(key, "Bearer test-only-key");
    assert_eq!(body["response_format"], json!({ "type": "json_object" }));
    assert_eq!(body["thinking"], json!({ "type": "disabled" }));
    assert!(!body["messages"][1]["content"].as_str().unwrap().contains("代码不转换"));
}

#[tokio::test]
async fn access_and_configuration() {
    let site = Site::new();
    let admin = site.admin();
    let path = "/admin/translate/traditional";
    site.visitor().post(path, article()).await.expect(401);
    Client { csrf: None, ..admin.clone() }.post(path, article()).await.expect(403);
    let missing = admin.post(path, article()).await.expect(503);
    assert_eq!(missing["detail"], "DeepSeek translation is not configured");
}
