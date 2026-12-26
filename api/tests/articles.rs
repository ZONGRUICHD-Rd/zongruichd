mod common;

use axum::http::Method;
use common::{Site, list};
use serde_json::{Value, json};
use zongrui::scheduler;

#[tokio::test]
async fn draft_publish_search_and_etag() {
    let site = Site::new();
    let admin = site.admin();
    let article = admin.article("first-post", json!({})).await;
    assert_eq!(article["status"], "draft");
    assert_eq!(article["isPinned"], false);
    assert_eq!(article["revision"], 1);
    assert_eq!(article["tags"], json!(["Rust", "机器人"]));
    assert_eq!(admin.get("/articles").await.expect(200), json!({ "items": [], "nextCursor": null, "total": 0 }));
    admin.get("/articles/first-post").await.expect(404);

    let path = format!("/admin/articles/{}/publish", article["id"].as_str().unwrap());
    let published = admin.post(&path, json!({ "revision": 1 })).await;
    assert_eq!(published.expect(200)["article"]["status"], "published");
    assert_eq!(published.header("etag"), "\"revision-2\"");
    assert_eq!(published.header("cache-control"), "no-store");

    let found = admin.get("/articles?q=RoboMaster").await;
    assert_eq!(list(&found.expect(200), "slug"), ["first-post"]);
    assert!(found.header("cache-control").contains("s-maxage=300"));
    assert!(found.json()["items"][0].get("contentHtml").is_none());
    assert_eq!(list(&admin.get("/articles?q=100%25").await.expect(200), "slug"), [""; 0]);
    let tags = admin.get("/tags").await.expect(200);
    assert_eq!(list(&tags, "name"), ["Rust", "机器人"]);
    let by_tag = format!("/articles?tag={}", tags["items"][0]["slug"].as_str().unwrap());
    assert_eq!(list(&admin.get(&by_tag).await.expect(200), "slug"), ["first-post"]);
    assert_eq!(list(&admin.get("/articles?tag=other").await.expect(200), "slug"), [""; 0]);

    let detail = admin.get("/articles/first-post").await.expect(200);
    let html = detail["article"]["contentHtml"].as_str().unwrap();
    assert!(html.contains("<strong>Rust 与 RoboMaster</strong>"), "{html}");
}

#[tokio::test]
async fn pages_archive_and_neighbours() {
    let site = Site::new();
    let admin = site.admin();
    for slug in ["one", "two", "three"] {
        let article = admin.article(slug, json!({ "title": slug })).await;
        admin.publish(&article).await;
    }
    let page = admin.get("/articles?limit=2&page=2").await.expect(200);
    assert_eq!((list(&page, "slug"), &page["total"]), (vec!["one"], &json!(3)));
    admin.get("/articles?page=0").await.expect(422);

    let archive = admin.get("/archive").await.expect(200);
    assert_eq!(list(&archive, "slug"), ["three", "two", "one"]);
    assert_eq!(archive["items"][0]["tags"].as_array().unwrap().len(), 2);

    let middle = admin.get("/articles/two").await.expect(200);
    assert_eq!(middle["newer"], json!({ "slug": "three", "title": "three" }));
    assert_eq!(middle["older"], json!({ "slug": "one", "title": "one" }));
    assert_eq!(admin.get("/articles/three").await.expect(200)["newer"], Value::Null);
}

#[tokio::test]
async fn rss_has_the_full_content_and_old_guids() {
    let site = Site::new();
    let admin = site.admin();
    let article = admin.article("rss-post", json!({ "title": "a < b & ]]>" })).await;
    admin.publish(&article).await;
    // The editor refuses control characters, but old rows may hold them.
    site.sql("UPDATE articles SET title = title || char(1)");
    let html = admin.get("/articles/rss-post").await.json()["article"]["contentHtml"].as_str().unwrap().to_owned();
    for path in ["/api/v1/rss.xml", "/api/articles/v1/rss.xml", "/articles/rss.xml", "/rss.xml"] {
        let rss = admin.send(Method::GET, path, &[], Vec::new()).await;
        rss.expect(200);
        assert!(rss.header("content-type").starts_with("application/rss+xml"));
        let text = rss.text();
        assert!(text.contains(&format!("<content:encoded><![CDATA[{html}]]></content:encoded>")), "{text}");
        assert!(text.contains("<title>a &lt; b &amp; ]]&gt;</title>"), "{text}");
        assert!(text.contains("<link>http://testserver/posts/rss-post/</link>"));
        assert!(text.contains("<guid isPermaLink=\"false\">http://testserver/articles/rss-post</guid>"));
    }
    let sitemap = admin.send(Method::GET, "/sitemap.xml", &[], Vec::new()).await;
    sitemap.expect(200);
    assert!(sitemap.text().contains("<loc>http://testserver/posts/rss-post/</loc><lastmod>"));
}

#[tokio::test]
async fn autosave_checkpoints_and_conflicts() {
    let site = Site::new();
    let admin = site.admin();
    let mut article = admin.article("post", json!({})).await;
    let revisions = async || {
        let path = format!("/admin/articles/{}/revisions", article["id"].as_str().unwrap());
        let items = admin.get(&path).await.expect(200)["items"].clone();
        assert_eq!(items[0]["title"], "第一篇文章");
        items.as_array().unwrap().iter().map(|item| item["revision"].as_i64().unwrap()).collect::<Vec<_>>()
    };
    let expected: [(bool, &[i64]); 3] = [(false, &[1]), (true, &[3, 1]), (true, &[3, 1])];
    let mut current = article.clone();
    for (checkpoint, kept) in expected {
        let changes = json!({ "summary": "自动保存", "reason": "autosave", "checkpoint": checkpoint });
        current = admin.patch(&current, changes).await.expect(200)["article"].clone();
        assert_eq!(revisions().await, kept);
    }
    let conflict = admin.patch(&article, json!({ "summary": "覆盖别人的修改" })).await.expect(409);
    assert_eq!(conflict["detail"]["code"], "revision_conflict");
    article["revision"] = json!(0);
    admin.patch(&article, json!({})).await.expect(422);
}

#[tokio::test]
async fn a_renamed_article_leaves_a_redirect() {
    let site = Site::new();
    let admin = site.admin();
    let article = admin.publish(&admin.article("old-slug", json!({})).await).await;
    let renamed = admin.patch(&article, json!({ "slug": "new-slug" })).await.expect(200)["article"].clone();
    let redirect = admin.get("/articles/old-slug").await;
    redirect.expect(308);
    assert_eq!(redirect.header("location"), "/api/v1/articles/new-slug");
    // Nobody else may take the old address, but the article may return to it.
    let taken =
        admin.post("/admin/articles", json!({ "title": "x", "slug": "old-slug", "contentJson": common::document() }));
    taken.await.expect(409);
    admin.patch(&renamed, json!({ "slug": "old-slug" })).await.expect(200);
    admin.get("/articles/old-slug").await.expect(200);
}

#[tokio::test]
async fn writing_mode_is_versioned_and_public() {
    let site = Site::new();
    let admin = site.admin();
    let article = admin.article("writing-mode", json!({})).await;
    assert_eq!((&article["writingMode"], &article["contentLanguage"]), (&json!("horizontal"), &json!("zh-CN")));
    let traditional = json!({ "writingMode": "vertical-rl", "contentLanguage": "zh-Hant" });
    let vertical = admin.patch(&article, traditional).await.expect(200)["article"].clone();
    let plain = admin.patch(&vertical, json!({ "writingMode": "horizontal" })).await.expect(200)["article"].clone();
    assert_eq!(plain["writingMode"], "horizontal");
    let restore = format!("/admin/articles/{}/revisions/2/restore", article["id"].as_str().unwrap());
    let restored = admin.post(&restore, json!({ "revision": plain["revision"] })).await.expect(200)["article"].clone();
    admin.publish(&restored).await;
    let detail = admin.get("/articles/writing-mode").await.expect(200);
    assert_eq!(detail["article"]["writingMode"], "vertical-rl");
    assert_eq!(detail["article"]["contentLanguage"], "zh-Hant");

    admin.patch(&restored, json!({ "writingMode": "sideways" })).await.expect(422);
    admin.patch(&restored, json!({ "contentLanguage": "zh-HK-script" })).await.expect(422);
}

#[tokio::test]
async fn pinned_articles_come_first_on_every_page() {
    let site = Site::new();
    let admin = site.admin();
    for (slug, pinned) in [("older-pinned", true), ("latest-unpinned", false), ("newer-pinned", true)] {
        let article = admin.article(slug, json!({ "isPinned": pinned })).await;
        admin.publish(&article).await;
    }
    let mut slugs = Vec::new();
    let mut path = "/articles?limit=1".to_owned();
    loop {
        let page = admin.get(&path).await.expect(200);
        slugs.extend(list(&page, "slug").into_iter().map(str::to_owned));
        let Some(cursor) = page["nextCursor"].as_str() else { break };
        path = format!("/articles?limit=1&cursor={cursor}");
    }
    assert_eq!(slugs, ["newer-pinned", "older-pinned", "latest-unpinned"]);

    let listed = admin.get("/admin/articles?status=published").await.expect(200);
    let article = &listed["items"][0];
    admin.patch(article, json!({ "isPinned": null })).await.expect(422);
    assert_eq!(admin.patch(article, json!({ "isPinned": false })).await.expect(200)["article"]["isPinned"], false);
    admin.get("/articles?cursor=nonsense").await.expect(422);
}

#[tokio::test]
async fn unsafe_documents_and_strangers_are_rejected() {
    let site = Site::new();
    let admin = site.admin();
    for bad in [
        json!({ "type": "heading", "attrs": { "level": 1 }, "content": [{ "type": "text", "text": "no" }] }),
        json!({ "type": "image", "attrs": { "src": "https://evil.example/a.png" } }),
        json!({ "type": "script" }),
    ] {
        let body = json!({ "title": "bad", "slug": "bad", "contentJson": { "type": "doc", "content": [bad] } });
        admin.post("/admin/articles", body).await.expect(422);
    }
    let good = json!({ "title": "x", "contentJson": common::document() });
    let blank = admin.post("/admin/articles", json!({ "title": "  ", "contentJson": common::document() })).await;
    assert_eq!(blank.expect(422)["detail"][0]["loc"], json!(["body", "title"]));
    site.visitor().post("/admin/articles", good.clone()).await.expect(401);
    let mut forged = admin.clone();
    forged.csrf = None;
    forged.post("/admin/articles", good.clone()).await.expect(403);
    forged.csrf = Some("wrong".into());
    forged.post("/admin/articles", good).await.expect(403);
}

#[tokio::test]
async fn scheduled_articles_are_published_when_due() {
    let site = Site::new();
    let admin = site.admin();
    let article = admin.article("later", json!({})).await;
    let path = format!("/admin/articles/{}/schedule", article["id"].as_str().unwrap());
    admin.post(&path, json!({ "revision": 1, "scheduledAt": "2020-01-01T00:00:00Z" })).await.expect(422);
    let planned = admin.post(&path, json!({ "revision": 1, "scheduledAt": "2099-01-01T08:00:00+08:00" })).await;
    assert_eq!(planned.expect(200)["article"]["scheduledAt"], "2099-01-01T00:00:00Z");

    let run = || site.state.db.write_blocking(|db| scheduler::run_due(db)).unwrap();
    assert_eq!(run(), 0);
    site.sql("UPDATE articles SET scheduled_at = '2020-01-01 00:00:00.000000'");
    assert_eq!(run(), 1);
    assert_eq!(run(), 0);
    let article = admin.get("/articles/later").await.expect(200)["article"].clone();
    assert!(!article["publishedAt"].as_str().unwrap().starts_with("2020"));
    assert_eq!(
        site.one::<String>("SELECT reason FROM article_revisions ORDER BY id DESC LIMIT 1"),
        "scheduled-publish"
    );
    // The tags must survive in the revision the scheduler keeps.
    let snapshot: String = site.one("SELECT snapshot_json FROM article_revisions ORDER BY id DESC LIMIT 1");
    assert_eq!(serde_json::from_str::<Value>(&snapshot).unwrap()["tags"], json!(["Rust", "机器人"]));
}
