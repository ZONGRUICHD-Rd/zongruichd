mod common;

use axum::http::Method;
use common::{Client, SINCE, Site, list};
use serde_json::{Value, json};
use zongrui::scheduler;

const BROWSER: (&str, &str) =
    ("user-agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/140.0 Safari/537.36");

fn settings(content: Value) -> Value {
    let mut all = json!({
        "name": "ZONGRUICHD",
        "heroLines": ["第一行", "  ", "第二行"],
        "contacts": [{ "label": "Telegram", "value": "@example", "href": "https://t.me/example" }],
        "sites": [{ "title": "example", "url": "https://example.test", "imageUrl": "/assets/example.webp" }],
    });
    common::merge(&mut all, content);
    json!({ "bio": "写 Rust。", "themeColor": "#3A4A8C", "content": all })
}

#[tokio::test]
async fn site_settings() {
    let site = Site::with(&[("ZR_TURNSTILE_SITE_KEY", "public-key")]);
    let admin = site.admin();
    let initial = admin.get("/site").await.expect(200);
    assert_eq!(initial["turnstileSiteKey"], "public-key");
    assert_eq!(initial["site"]["content"]["epitaph"], "Ciallo～(∠・ω< )⌒★");
    assert_eq!(initial["site"]["content"]["sections"]["works"]["label"], "作品");

    let put = async |body: Value| admin.json(Method::PUT, "/admin/site", body).await;
    let saved = put(settings(json!({}))).await.expect(200)["site"].clone();
    assert_eq!(saved["themeColor"], "#3a4a8c");
    assert_eq!(saved["content"]["heroLines"], json!(["第一行", "第二行"]));
    assert_eq!(admin.get("/site").await.expect(200)["site"]["bio"], "写 Rust。");

    put(settings(json!({ "contacts": [{ "label": "x", "href": "javascript:alert(1)" }] }))).await.expect(422);
    put(settings(json!({ "avatarUrl": "https://evil.example/a.png" }))).await.expect(422);
    put(settings(json!({ "avatarUrl": "https://media.example.test/media/2026/07/a.webp" }))).await.expect(200);
    site.visitor().json(Method::PUT, "/admin/site", settings(json!({}))).await.expect(401);

    // Settings saved by an older version still load; broken ones fall back.
    site.sql(r#"UPDATE site_profile SET content_json = '{"name":"旧","sections":{"galgame":{"title":"G"}}}'"#);
    assert_eq!(admin.get("/site").await.expect(200)["site"]["content"]["name"], "旧");
    site.sql("UPDATE site_profile SET content_json = 'broken'");
    assert_eq!(admin.get("/site").await.expect(200)["site"]["content"]["name"], "ZONGRUICHD");
}

fn project(slug: &str, status: &str) -> Value {
    json!({
        "slug": slug, "status": status, "title": format!("Project {slug}"), "summary": "一句话说明。",
        "facts": [{ "value": "1 kHz", "label": "控制循环" }],
        "stack": [{ "name": "Rust", "detail": "no_std" }],
        "contentJson": { "type": "doc", "content": [
            { "type": "paragraph", "content": [{ "type": "text", "text": "正文" }] },
        ]},
    })
}

#[tokio::test]
async fn projects() {
    let site = Site::new();
    let admin = site.admin();
    let create = async |slug: &str, status: &str| {
        admin.post("/admin/projects", project(slug, status)).await.expect(201)["project"].clone()
    };
    let first = create("first", "published").await;
    let second = create("second", "published").await;
    let draft = create("hidden", "draft").await;
    assert_eq!(first["contentHtml"], "<p>正文</p>");
    assert_eq!(first["facts"][0]["value"], "1 kHz");
    assert_eq!(list(&admin.get("/projects").await.expect(200), "slug"), ["first", "second"]);
    admin.get("/projects/hidden").await.expect(404);
    admin.post("/admin/projects", project("first", "draft")).await.expect(409);

    let order = json!({ "orderedIds": [second["id"], first["id"]] });
    let reordered = admin.post("/admin/projects/reorder", order).await.expect(200);
    assert_eq!(list(&reordered, "slug"), ["second", "first", "hidden"]);

    let path = |item: &Value| format!("/admin/projects/{}", item["id"].as_str().unwrap());
    let updated = admin.json(Method::PUT, &path(&draft), project("hidden", "published")).await.expect(200);
    assert_eq!(updated["project"]["status"], "published");
    admin.delete(&path(&first)).await.expect(204);
    assert_eq!(list(&admin.get("/projects").await.expect(200), "slug"), ["second", "hidden"]);

    let mut bad = project("bad", "draft");
    bad["repositoryUrl"] = json!("javascript:alert(1)");
    admin.post("/admin/projects", bad).await.expect(422);
}

async fn comment(client: &Client, ip: &str, body: &str, parent: Option<&Value>) -> common::Reply {
    let mut message = json!({ "nickname": "读者", "body": body, "turnstileToken": "test" });
    if let Some(parent) = parent {
        message["parentId"] = parent.clone();
    }
    client.from(ip).post("/articles/first-post/comments", message).await
}

#[tokio::test]
async fn comments_and_moderation() {
    let site = Site::new();
    let admin = site.admin();
    admin.publish(&admin.article("first-post", json!({})).await).await;
    let visitor = site.visitor();
    let root = comment(&visitor, "203.0.113.10", "第一条评论", None).await.expect(201)["comment"]["id"].clone();
    let reply = comment(&visitor, "203.0.113.11", "一级回复", Some(&root)).await.expect(201)["comment"]["id"].clone();
    comment(&visitor, "203.0.113.12", "不允许", Some(&reply)).await.expect(422);

    let listed = async || visitor.get("/articles/first-post/comments").await;
    assert_eq!(listed().await.header("cache-control"), "no-store");
    assert_eq!(listed().await.expect(200)["items"][0]["replies"][0]["body"], "一级回复");

    let moderate = async |id: &Value, action: &str| {
        admin.post(&format!("/admin/comments/{}/{action}", id.as_str().unwrap()), json!({})).await
    };
    let hidden = moderate(&root, "hide").await.expect(200);
    assert_eq!(hidden["comment"]["article"]["slug"], "first-post");
    assert_eq!(listed().await.expect(200)["items"], json!([]));
    comment(&visitor, "203.0.113.12", "回复隐藏评论", Some(&root)).await.expect(422);

    // A deleted comment stays only as long as it holds visible replies.
    moderate(&root, "delete").await.expect(200);
    let placeholder = listed().await.expect(200)["items"][0].clone();
    assert_eq!((&placeholder["nickname"], &placeholder["body"]), (&json!("已删除"), &json!("这条评论已删除。")));
    moderate(&reply, "hide").await.expect(200);
    assert_eq!(listed().await.expect(200)["items"], json!([]));
    assert_eq!(admin.get("/admin/comments?status=deleted").await.expect(200)["items"][0]["body"], "第一条评论");
    moderate(&root, "explode").await.expect(404);
    visitor.get("/admin/comments").await.expect(401);
}

#[tokio::test]
async fn comment_limits() {
    let site = Site::new();
    let admin = site.admin();
    admin.publish(&admin.article("first-post", json!({})).await).await;
    let visitor = site.visitor();
    for _ in 0..5 {
        comment(&visitor, "203.0.113.20", "hello", None).await.expect(201);
    }
    let blocked = comment(&visitor, "203.0.113.20", "too many", None).await;
    blocked.expect(429);
    assert_eq!(blocked.header("retry-after"), "600");
    comment(&visitor, "203.0.113.21", &"长".repeat(8000), None).await.expect(413);
    comment(&visitor, "203.0.113.21", "   ", None).await.expect(422);
    comment(&visitor, "", "no address", None).await.expect(201);

    // Where a comment came from is forgotten after two days.
    site.sql("UPDATE comments SET created_at = '2020-01-01 00:00:00.000000'");
    site.state.db.write_blocking(|db| scheduler::run_due(db)).unwrap();
    assert_eq!(site.one::<i64>("SELECT COUNT(*) FROM comments WHERE source_hash IS NOT NULL"), 0);
}

async fn visit(client: &Client, method: Method, page: &str, extra: &[(&str, &str)]) -> Value {
    let mut headers = vec![BROWSER];
    headers.extend(extra);
    let reply = client.send(method, &format!("/api/v1/stats/{page}"), &headers, Vec::new()).await;
    assert_eq!(reply.header("cache-control"), "no-store");
    reply.expect(200)
}

fn counts(visitors: i64, counted: bool) -> Value {
    json!({ "uniqueVisitors": visitors, "counted": counted, "since": SINCE })
}

#[tokio::test]
async fn visitors_are_counted_once() {
    let site = Site::new();
    let visitor = site.visitor();
    assert_eq!(visit(&visitor, Method::GET, "site", &[]).await, counts(0, false));
    assert_eq!(visit(&visitor, Method::POST, "site", &[]).await, counts(1, true));
    assert_eq!(visit(&visitor, Method::POST, "site", &[]).await, counts(1, false));
    assert_eq!(visit(&visitor, Method::GET, "site", &[]).await, counts(1, true));
    assert_eq!(visit(&visitor.from("203.0.113.11"), Method::POST, "site", &[]).await, counts(2, true));
}

#[tokio::test]
async fn readers_are_counted_per_article_and_network() {
    let site = Site::new();
    let admin = site.admin();
    for slug in ["first", "second"] {
        admin.publish(&admin.article(slug, json!({})).await).await;
    }
    let visitor = site.visitor().from("2001:db8:abcd:12::1");
    let same_network = visitor.from("2001:db8:abcd:12:ffff::99");
    assert_eq!(visit(&visitor, Method::GET, "articles/first", &[]).await, counts(0, false));
    assert_eq!(visit(&visitor, Method::POST, "articles/first", &[]).await, counts(1, true));
    assert_eq!(visit(&same_network, Method::POST, "articles/first", &[]).await, counts(1, false));
    assert_eq!(visit(&visitor, Method::POST, "articles/second", &[]).await, counts(1, true));
    assert_eq!(visit(&visitor.from("2001:db8:abcd:13::1"), Method::POST, "articles/first", &[]).await, counts(2, true));
    assert_eq!(visit(&visitor, Method::GET, "site", &[]).await, counts(2, true));
    // The two digests of one reader cannot be matched up.
    assert_eq!(site.one::<i64>("SELECT COUNT(DISTINCT visitor_hash) FROM article_readers"), 3);

    let concurrent = visitor.from("198.51.100.77");
    let visits = (0..16).map(|_| {
        let client = concurrent.clone();
        tokio::spawn(async move { visit(&client, Method::POST, "articles/first", &[]).await })
    });
    let mut added = 0;
    for task in visits.collect::<Vec<_>>() {
        let reply = task.await.unwrap();
        assert_eq!(reply["uniqueVisitors"], 3);
        added += i32::from(reply["counted"] == true);
    }
    assert_eq!(added, 1);
}

#[tokio::test]
async fn some_visits_do_not_count() {
    let site = Site::new();
    let admin = site.admin();
    admin.article("still-draft", json!({})).await;
    let visitor = site.visitor();
    for signal in [
        ("purpose", "prefetch"),
        ("dnt", "1"),
        ("sec-gpc", "1"),
        ("sec-fetch-site", "cross-site"),
        ("origin", "https://attacker.example"),
    ] {
        assert_eq!(visit(&visitor, Method::POST, "site", &[signal]).await, counts(0, false), "{signal:?}");
    }
    let bot = visitor.send(Method::POST, "/api/v1/stats/site", &[("user-agent", "Googlebot/2.1")], Vec::new()).await;
    assert_eq!(bot.expect(200), counts(0, false));
    assert_eq!(visit(&visitor.from(""), Method::POST, "site", &[]).await, counts(0, false));
    for slug in ["missing", "still-draft"] {
        let path = format!("/api/v1/stats/articles/{slug}");
        visitor.send(Method::POST, &path, &[BROWSER], Vec::new()).await.expect(404);
        visitor.send(Method::GET, &path, &[BROWSER], Vec::new()).await.expect(404);
    }
    assert_eq!(visit(&visitor, Method::GET, "site", &[]).await, counts(0, false));
    let own = [("origin", "http://testserver/"), ("sec-fetch-site", "same-origin")];
    assert_eq!(visit(&visitor, Method::POST, "site", &own).await, counts(1, true));
}

#[tokio::test]
async fn hosts_methods_and_headers() {
    let site = Site::new();
    let visitor = site.visitor();
    let media_host = ("host", "media.example.test");
    for path in ["/health", "/api/v1/articles"] {
        let reply = visitor.send(Method::GET, path, &[media_host], Vec::new()).await;
        reply.expect(404);
        assert_eq!(reply.header("strict-transport-security"), "max-age=31536000");
    }
    let posted = visitor.send(Method::POST, "/media/2026/01/missing.webp", &[media_host], Vec::new()).await;
    posted.expect(405);
    assert_eq!(posted.header("allow"), "GET, HEAD");

    let health = visitor.get("/health").await;
    assert_eq!(health.expect(200)["ok"], true);
    assert_eq!(health.header("x-content-type-options"), "nosniff");
    assert_eq!(health.header("x-frame-options"), "DENY");
    visitor.get("/nothing-here").await.expect(404);
    visitor.post("/articles", json!({})).await.expect(405);
    // The Galgame section is gone.
    visitor.get("/galgames").await.expect(404);
}

#[tokio::test]
async fn translations() {
    let site = Site::new();
    let admin = site.admin();
    let content = json!({
        "heroLines": ["你好"], "footerNote": "备注",
        "translations": { "en": { "bio": "I write Rust.", "heroLines": ["Hello", " "] }, "zh-Hant": { "bio": "寫 Rust。" } },
        "sections": { "works": { "label": "作品", "translations": { "en": { "label": "Work" } } } },
        "contacts": [{ "label": "邮箱", "href": "https://example.test", "translations": { "en": { "label": "Mail" } } }],
        "sites": [{ "title": "站", "url": "https://example.test", "translations": { "en": { "description": "A site." } } }],
    });
    let saved = admin.json(Method::PUT, "/admin/site", settings(content.clone())).await.expect(200);
    assert_eq!(saved["site"]["content"]["translations"]["en"]["heroLines"], json!(["Hello"]));

    let visitor = site.visitor();
    let shown = async |language: &str| visitor.get(&format!("/site{language}")).await.expect(200)["site"].clone();
    let english = shown("?lang=en").await;
    assert_eq!(english["bio"], "I write Rust.");
    assert_eq!(english["content"]["heroLines"], json!(["Hello"]));
    assert_eq!(english["content"]["sections"]["works"]["label"], "Work");
    assert_eq!(english["content"]["contacts"][0]["label"], "Mail");
    assert_eq!(english["content"]["sites"][0]["description"], "A site.");
    // What has no translation stays as it was written.
    assert_eq!(english["content"]["sites"][0]["title"], "站");
    assert_eq!(english["content"]["footerNote"], "备注");
    let traditional = shown("?lang=zh-Hant").await;
    assert_eq!(traditional["bio"], "寫 Rust。");
    assert_eq!(traditional["content"]["heroLines"], json!(["你好"]));
    assert_eq!(shown("").await, shown("?lang=zh-CN").await);
    assert_eq!(shown("").await["bio"], "写 Rust。");
    assert!(!shown("?lang=en").await.to_string().contains("translations"));
    visitor.get("/site?lang=fr").await.expect(422);
    let unknown = json!({ "translations": { "fr": { "bio": "x" } } });
    admin.json(Method::PUT, "/admin/site", settings(unknown)).await.expect(422);

    let mut input = project("one", "published");
    let text = |text: &str| json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": text }] }] });
    input["facts"][0]["translations"] = json!({ "en": { "label": "Control loop" } });
    input["stack"][0]["translations"] = json!({ "en": { "detail": "No standard library" } });
    input["translations"] = json!({
        "en": { "title": "One", "contentJson": text("<Body>"), "contentHtml": "<script>" },
        "zh-Hant": { "summary": "一句話說明。", "contentJson": { "type": "doc", "content": [{ "type": "paragraph" }] } },
    });
    let created = admin.post("/admin/projects", input.clone()).await.expect(201)["project"].clone();
    assert_eq!(created["translations"]["en"]["title"], "One");
    let one = async |language: &str| {
        visitor.get(&format!("/projects/one?lang={language}")).await.expect(200)["project"].clone()
    };
    let english = one("en").await;
    assert_eq!(english["title"], "One");
    assert_eq!(english["contentHtml"], "<p>&lt;Body&gt;</p>");
    assert_eq!(english["summary"], "一句话说明。");
    assert_eq!(english["facts"][0], json!({ "value": "1 kHz", "label": "Control loop" }));
    assert_eq!(english["stack"][0], json!({ "name": "Rust", "detail": "No standard library" }));
    let traditional = one("zh-Hant").await;
    assert_eq!(traditional["summary"], "一句話說明。");
    assert_eq!(traditional["contentHtml"], "<p>正文</p>");
    assert_eq!(visitor.get("/projects?lang=en").await.expect(200)["items"][0]["title"], "One");
    assert_eq!(one("zh-CN").await["title"], "Project one");

    // What the console reads, it can send back.
    for key in ["id", "contentHtml", "createdAt", "updatedAt", "sortOrder"] {
        input.as_object_mut().unwrap().remove(key);
    }
    input["translations"] = created["translations"].clone();
    let path = format!("/admin/projects/{}", created["id"].as_str().unwrap());
    let again = admin.json(Method::PUT, &path, input).await.expect(200);
    assert_eq!(again["project"]["translations"], created["translations"]);
}
