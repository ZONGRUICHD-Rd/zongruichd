mod common;

use axum::http::Method;
use common::{Client, Site, image, list, path_of, sideways_jpeg};
use image::ImageFormat::{Jpeg, Png};
use serde_json::{Value, json};
use zongrui::backup;

const SVG: &[u8] = b"<svg xmlns='http://www.w3.org/2000/svg'/>";
const MEDIA_HOST: (&str, &str) = ("host", "media.example.test");

async fn upload(admin: &Client, color: [u8; 3]) -> Value {
    admin.upload("/admin/media", &[], &image(Jpeg, color, 64, 48)).await.expect(201)["media"].clone()
}

#[tokio::test]
async fn uploads_are_encoded_again_and_served() {
    let site = Site::new();
    let admin = site.admin();
    let source = image(Png, [30, 120, 200], 2400, 1200);
    let media = admin.upload("/admin/media", &[], &source).await.expect(201)["media"].clone();
    assert_eq!(media["mimeType"], "image/webp");
    assert_eq!((&media["width"], &media["height"]), (&json!(2400), &json!(1200)));
    // The same picture again is the same media.
    assert_eq!(admin.upload("/admin/media", &[], &source).await.expect(201)["media"]["id"], media["id"]);

    let path = path_of(&media["url"]);
    let served = admin.get(path).await;
    served.expect(200);
    assert_eq!(served.header("cache-control"), "public, max-age=31536000, immutable");
    assert_eq!(served.body.len() as i64, media["size"].as_i64().unwrap());
    let head = admin.send(Method::HEAD, path, &[MEDIA_HOST], Vec::new()).await;
    head.expect(200);
    assert!(head.body.is_empty());
    for insecure in [("x-forwarded-proto", "http"), ("cf-visitor", r#"{"scheme":"http"}"#)] {
        let redirect = admin.send(Method::GET, path, &[MEDIA_HOST, insecure], Vec::new()).await;
        redirect.expect(308);
        assert_eq!(redirect.header("location"), format!("https://media.example.test{path}"));
    }

    let small = admin.upload("/admin/media", &[("preserveOriginalDimensions", "false")], &source).await.expect(201);
    assert_eq!((&small["media"]["width"], &small["media"]["height"]), (&json!(2000), &json!(1000)));
    assert_eq!(admin.get("/admin/media").await.expect(200)["items"].as_array().unwrap().len(), 2);

    admin.upload("/admin/media", &[], SVG).await.expect(422);
    admin.upload("/admin/media", &[], b"").await.expect(422);
    admin.upload("/admin/media", &[], b"GIF89a\x01\0\x01\0\0\0\0;").await.expect(415);
    admin.upload("/admin/media", &[], &vec![0; 12 << 20]).await.expect(413);
    admin.get("/media/../test.db").await.expect(404);
}

#[tokio::test]
async fn rotation_is_applied_and_metadata_dropped() {
    let site = Site::new();
    let admin = site.admin();
    let media = admin.upload("/admin/media", &[], &sideways_jpeg(300, 100)).await.expect(201)["media"].clone();
    assert_eq!((&media["width"], &media["height"]), (&json!(100), &json!(300)));
    let served = admin.get(path_of(&media["url"])).await;
    assert_eq!(&served.body[8..12], b"WEBP");
    let holds = |needle: &[u8]| served.body.windows(needle.len()).any(|part| part == needle);
    assert!(!holds(b"private author") && !holds(b"EXIF"));
}

#[tokio::test]
async fn figures_in_articles() {
    let site = Site::new();
    let admin = site.admin();
    let media = upload(&admin, [30, 120, 200]).await;
    let figure = |attrs: Value| {
        let mut all = json!({ "src": media["url"] });
        common::merge(&mut all, attrs);
        json!({ "type": "doc", "content": [{ "type": "figureImage", "attrs": all }] })
    };
    let placed = json!({ "alt": "蓝色图片", "caption": "图片说明", "align": "end", "width": 50 });
    let article = admin.article("image-post", json!({ "coverUrl": media["url"], "contentJson": figure(placed) })).await;
    assert_eq!(article["coverUrl"], media["url"]);
    let html = article["contentHtml"].as_str().unwrap();
    assert!(html.contains(r#"<figure data-align="end" data-width="50">"#), "{html}");
    assert!(html.contains("<figcaption>图片说明</figcaption>"), "{html}");

    // Figures saved before alignment existed get the defaults.
    let old = admin.article("old-image", json!({ "contentJson": figure(json!({ "alt": "旧格式图片" })) })).await;
    let attrs = &old["contentJson"]["content"][0]["attrs"];
    assert_eq!((&attrs["align"], &attrs["width"]), (&json!("center"), &json!(100)));
    for bad in [json!({ "align": "sideways", "width": 50 }), json!({ "align": "center", "width": 42 })] {
        admin.patch(&old, json!({ "contentJson": figure(bad) })).await.expect(422);
    }

    let path = format!("/admin/media/{}", media["id"].as_str().unwrap());
    assert_eq!(admin.delete(&path).await.expect(409)["detail"], "media is used as an article cover");
    admin.patch(&article, json!({ "clearCover": true })).await.expect(200);
    assert_eq!(admin.delete(&path).await.expect(409)["detail"], "media is used in article content");
}

#[tokio::test]
async fn gallery_life_cycle() {
    let site = Site::new();
    let (admin, visitor) = (site.admin(), site.visitor());
    visitor.get("/admin/gallery").await.expect(401);
    let media = upload(&admin, [20, 40, 60]).await;
    let body = json!({
        "mediaId": media["id"], "title": "  Workshop  ", "caption": "  A workbench photo.  ",
        "alt": "  A blue robot  ", "order": 30,
    });
    let created = admin.post("/admin/gallery", body).await;
    assert_eq!(created.header("cache-control"), "no-store");
    let image = created.expect(201)["image"].clone();
    assert_eq!(image["status"], "draft");
    assert_eq!(image["title"], "Workshop");
    assert_eq!(image["alt"], "A blue robot");
    assert_eq!(image["publishedAt"], Value::Null);
    admin.post("/admin/gallery", json!({ "mediaId": media["id"], "alt": "Duplicate" })).await.expect(409);
    let forged = Client { csrf: None, ..admin.clone() };
    forged.post("/admin/gallery", json!({ "mediaId": media["id"], "alt": "x" })).await.expect(403);

    let empty = visitor.get("/gallery").await;
    assert_eq!(empty.expect(200)["items"], json!([]));
    assert!(empty.header("cache-control").contains("s-maxage="));

    let path = format!("/admin/gallery/{}", image["id"].as_str().unwrap());
    let changes = json!({ "title": "Robot night", "caption": "", "alt": "Robot LEDs at night", "order": 5 });
    let patched = admin.json(Method::PATCH, &path, changes).await.expect(200);
    assert_eq!((&patched["image"]["order"], &patched["image"]["caption"]), (&json!(5), &json!("")));
    admin.json(Method::PATCH, &path, json!({ "alt": null })).await.expect(422);

    let published = admin.post(&format!("{path}/publish"), json!({})).await.expect(200);
    assert!(published["image"]["publishedAt"].is_string());
    let public = visitor.get("/gallery").await.expect(200)["items"][0].clone();
    assert_eq!(public["title"], "Robot night");
    assert!(public.get("status").is_none() && public.get("mediaId").is_none());

    let media_path = format!("/admin/media/{}", media["id"].as_str().unwrap());
    assert_eq!(admin.delete(&media_path).await.expect(409)["detail"], "media is used in the public gallery");
    let archived = admin.post(&format!("{path}/archive"), json!({})).await.expect(200);
    assert_eq!(archived["image"]["status"], "archived");
    assert_eq!(visitor.get("/gallery").await.expect(200)["items"], json!([]));
    admin.delete(&path).await.expect(204);
    admin.get(&path).await.expect(404);
    admin.delete(&media_path).await.expect(204);
    admin.get(path_of(&media["url"])).await.expect(404);
}

#[tokio::test]
async fn gallery_order_and_pages() {
    let site = Site::new();
    let admin = site.admin();
    let mut ids = Vec::new();
    for (color, alt) in [([255, 0, 0], "Red"), ([0, 255, 0], "Green"), ([0, 0, 255], "Blue")] {
        let media = upload(&admin, color).await;
        let image = admin.post("/admin/gallery", json!({ "mediaId": media["id"], "alt": alt })).await.expect(201);
        let id = image["image"]["id"].as_str().unwrap().to_owned();
        admin.post(&format!("/admin/gallery/{id}/publish"), json!({})).await.expect(200);
        ids.push(id);
    }
    let [first, second, third] = &ids[..] else { panic!() };
    let reordered = admin.post("/admin/gallery/reorder", json!({ "orderedIds": [third, first] })).await.expect(200);
    assert_eq!(list(&reordered, "id"), [third, first, second]);
    let orders: Vec<_> = reordered["items"].as_array().unwrap().iter().map(|item| item["order"].clone()).collect();
    assert_eq!(orders, [0, 10, 20]);

    let one = admin.get("/gallery?limit=2").await.expect(200);
    assert_eq!(list(&one, "id"), [third, first]);
    let cursor = one["nextCursor"].as_str().unwrap();
    let two = admin.get(&format!("/gallery?limit=2&cursor={cursor}")).await.expect(200);
    assert_eq!((list(&two, "id"), &two["nextCursor"]), (vec![second.as_str()], &Value::Null));

    admin.get("/gallery?cursor=not-a-cursor").await.expect(422);
    admin.post("/admin/gallery/reorder", json!({ "orderedIds": [first, first] })).await.expect(422);
    let unknown = json!({ "orderedIds": ["00000000-0000-0000-0000-000000000000"] });
    admin.post("/admin/gallery/reorder", unknown).await.expect(404);
}

#[tokio::test]
async fn uploading_straight_into_the_gallery() {
    let site = Site::new();
    let admin = site.admin();
    let big = image(Jpeg, [90, 100, 110], 3000, 1500);
    let fields = [("title", "Large"), ("alt", "A wide image"), ("preserveOriginalDimensions", "false")];
    let image = admin.upload("/admin/gallery/upload", &fields, &big).await.expect(201)["image"].clone();
    assert_eq!((&image["status"], &image["width"], &image["height"]), (&json!("draft"), &json!(2000), &json!(1000)));
    admin.upload("/admin/gallery/upload", &[("alt", "   ")], &big).await.expect(422);
    admin.upload("/admin/gallery/upload", &[("alt", "Unsafe")], SVG).await.expect(422);
    // Refused because it is already there, which must also undo the upload.
    admin.upload("/admin/gallery/upload", &fields, &big).await.expect(409);
    assert_eq!(site.one::<i64>("SELECT COUNT(*) FROM media"), 1);
}

#[tokio::test]
async fn backups_are_checked_against_their_files() {
    let site = Site::new();
    let admin = site.admin();
    let media = upload(&admin, [1, 2, 3]).await;
    let settings = &site.state.settings;
    let copy = settings.media_dir.join("copy.db");
    zongrui::db::snapshot(&settings.database_path, &copy).unwrap();
    assert_eq!(backup::verify(&copy, &settings.media_dir), Ok(1));
    let file = settings.media_dir.join(path_of(&media["url"]).strip_prefix("/media/").unwrap());
    std::fs::write(file, "damaged").unwrap();
    assert!(backup::verify(&copy, &settings.media_dir).unwrap_err().contains("checksum"));
}

#[tokio::test]
async fn the_backup_finds_its_lock_before_the_first_upload() {
    let site = Site::new();
    assert!(site.state.settings.media_dir.with_file_name(".media-backup.lock").is_file());
}
