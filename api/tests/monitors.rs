//! The status page and its checks.

mod common;

use std::time::Duration;

use axum::http::Method;
use common::Site;
use rusqlite::params;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use zongrui::monitor::{host_and_port, is_unit, run_once, status_codes};
use zongrui::time::Ts;

/// Greets everyone who connects, until it is dropped.
async fn service(greeting: &'static str) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let task = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            if greeting.starts_with("HTTP") {
                let _ = stream.read(&mut [0; 1024]).await;
            }
            let _ = stream.write_all(greeting.as_bytes()).await;
        }
    });
    (address, task)
}

fn monitor(name: &str, kind: &str, target: &str, expect: &str) -> Value {
    json!({
        "name": name, "group": "网站", "kind": kind, "target": target, "expect": expect, "isPublic": true,
        "translations": { "en": { "name": format!("{name} (en)"), "group": "Sites" } },
    })
}

async fn check(site: &Site) {
    run_once(&site.state.db, &site.state.http, Duration::ZERO).await.unwrap();
}

#[test]
fn addresses_and_codes() {
    assert_eq!(host_and_port("127.0.0.1:25"), Some(("127.0.0.1", 25)));
    assert_eq!(host_and_port("[::1]:25"), Some(("::1", 25)));
    for wrong in ["localhost", "::1:25", "host:0", "host:99999", ":25", "a/b:1", "[::1:25"] {
        assert_eq!(host_and_port(wrong), None, "{wrong}");
    }
    assert_eq!(status_codes("200, 401"), Some(vec![200, 401]));
    assert_eq!(status_codes("200,ok"), None);
    assert!(is_unit("nginx.service") && is_unit("postgresql@17-main.service"));
    for wrong in ["nginx", ".service", "--all.service", "a b.service", "../a.service"] {
        assert!(!is_unit(wrong), "{wrong}");
    }
}

#[tokio::test]
async fn services_go_down_and_come_back() {
    let site = Site::new();
    let admin = site.admin();
    let (mail, mail_task) = service("220 mail\r\n").await;
    let (web, _web_task) = service("HTTP/1.1 503 Busy\r\ncontent-length: 0\r\nconnection: close\r\n\r\n").await;
    let created = admin.post("/admin/monitors", monitor("邮件", "tcp", &mail, "220")).await.expect(201);
    assert_eq!(created["monitor"]["state"], "unknown");
    admin.post("/admin/monitors", monitor("网页", "http", &format!("http://{web}/"), "503")).await.expect(201);

    check(&site).await;
    let reply = site.visitor().get("/status").await;
    assert_eq!(reply.header("cache-control"), "public, max-age=15, s-maxage=30");
    let status = &reply.expect(200)["status"];
    assert_eq!(status["state"], "up");
    assert_eq!(status["groups"].as_array().unwrap().len(), 1);
    assert_eq!(status["groups"][0]["services"][0]["uptime"], 1.0);
    assert_eq!(status["outages"], json!([]));
    assert!(!reply.text().contains("127.0.0.1"), "addresses stay private");

    mail_task.abort();
    let _ = mail_task.await;
    check(&site).await;
    check(&site).await;
    let status = &site.visitor().get("/status?lang=en").await.expect(200)["status"];
    assert_eq!(status["state"], "partial");
    let mail_now = &status["groups"][0]["services"][0];
    assert_eq!((&mail_now["name"], &mail_now["state"]), (&json!("邮件 (en)"), &json!("down")));
    assert_eq!(status["groups"][0]["name"], "Sites");
    assert_eq!((&mail_now["days"][0]["checks"], &mail_now["days"][0]["failures"]), (&json!(3), &json!(2)));
    assert_eq!(status["outages"].as_array().unwrap().len(), 1, "one outage, however long");
    assert_eq!(status["outages"][0]["endedAt"], Value::Null);
    let listed = admin.get("/admin/monitors").await.expect(200);
    assert_eq!(listed["items"][0]["error"], "cannot connect");

    // Back, at another address.
    let (mail, _mail_task) = service("220 mail\r\n").await;
    let path = format!("/admin/monitors/{}", created["monitor"]["id"].as_str().unwrap());
    let moved = admin.json(Method::PUT, &path, monitor("邮件", "tcp", &mail, "220")).await.expect(200);
    assert_eq!(moved["monitor"]["state"], "unknown");
    check(&site).await;
    let status = &site.visitor().get("/status").await.expect(200)["status"];
    assert_eq!(status["state"], "up");
    assert_ne!(status["outages"][0]["endedAt"], Value::Null);

    // A wrong greeting is a failure too.
    admin.json(Method::PUT, &path, monitor("邮件", "tcp", &mail, "* OK")).await.expect(200);
    check(&site).await;
    assert_eq!(admin.get("/admin/monitors").await.expect(200)["items"][0]["error"], "unexpected greeting");

    admin.delete(&path).await.expect(204);
    admin.delete(&path).await.expect(404);
    let status = &site.visitor().get("/status").await.expect(200)["status"];
    assert_eq!(status["outages"], json!([]), "its history went with it");
}

#[tokio::test]
async fn old_results_do_not_count() {
    let site = Site::new();
    let admin = site.admin();
    assert_eq!(site.visitor().get("/status").await.expect(200)["status"]["state"], "unknown");
    let (address, _task) = service("").await;
    let id = admin.post("/admin/monitors", monitor("网页", "tcp", &address, "")).await.expect(201)["monitor"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    check(&site).await;
    site.state
        .db
        .write_blocking(|db| {
            let old = Ts::now().minus(chrono::Duration::minutes(6));
            db.execute("UPDATE monitors SET checked_at = ?1", [old])?;
            db.execute("INSERT INTO monitor_days VALUES (?1, '2020-01-01', 9, 9)", params![id])?;
            Ok(())
        })
        .unwrap();
    let status = &site.visitor().get("/status").await.expect(200)["status"];
    assert_eq!(status["state"], "unknown");
    assert_eq!(status["groups"][0]["services"][0]["uptime"], 1.0);
    check(&site).await;
    let kept: i64 =
        site.state.db.with(|db| Ok(db.query_row("SELECT COUNT(*) FROM monitor_days", [], |row| row.get(0))?)).unwrap();
    assert_eq!(kept, 1, "days past the window are dropped");
}

#[tokio::test]
async fn only_administrators_see_and_change_what_is_watched() {
    let site = Site::new();
    let admin = site.admin();
    let visitor = site.visitor();
    visitor.get("/admin/monitors").await.expect(401);
    visitor.post("/admin/monitors", monitor("a", "tcp", "127.0.0.1:1", "")).await.expect(401);

    let mut hidden = monitor("内部", "tcp", "127.0.0.1:1", "");
    hidden["isPublic"] = json!(false);
    let first = admin.post("/admin/monitors", hidden).await.expect(201)["monitor"]["id"].clone();
    check(&site).await;
    let reply = visitor.get("/status").await;
    assert_eq!(reply.expect(200)["status"]["groups"], json!([]));
    assert_eq!(reply.json()["status"]["outages"], json!([]));

    for (kind, target, expect) in [
        ("http", "ftp://example.com", ""),
        ("http", "example.com", ""),
        ("http", "https://example.com", "fine"),
        ("tcp", "example.com", ""),
        ("udp", "example.com:53", ""),
        ("unit", "--help", ""),
    ] {
        admin.post("/admin/monitors", monitor("a", kind, target, expect)).await.expect(422);
    }

    let second = admin.post("/admin/monitors", monitor("b", "tcp", "127.0.0.1:1", "")).await.expect(201);
    let order = json!({ "orderedIds": [second["monitor"]["id"], first] });
    let items = admin.post("/admin/monitors/reorder", order).await.expect(200);
    assert_eq!(common::list(&items, "name"), ["b", "内部"]);
}
