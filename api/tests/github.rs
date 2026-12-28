//! What the home page shows of GitHub.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use axum::extract::Path;
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse as _, Response};
use axum::routing::get;
use axum::{Json, Router};
use common::Site;
use serde_json::{Value, json};
use zongrui::github::{Problem, is_login, pause, run_once};

#[derive(Clone, Default)]
struct Fake {
    broken: Arc<AtomicBool>,
    forks_asked: Arc<AtomicUsize>,
}

/// Stands in for GitHub.
async fn github(fake: Fake) -> String {
    let answer = |broken: &Arc<AtomicBool>, value: Value| -> Response {
        if broken.load(Ordering::SeqCst) {
            let used_up = [("x-ratelimit-remaining", "0"), ("x-ratelimit-reset", "1798467040")];
            (StatusCode::FORBIDDEN, used_up).into_response()
        } else {
            Json(value).into_response()
        }
    };
    let (stars, repos, forks) = (fake.clone(), fake.clone(), fake);
    let router = Router::new()
        .route(
            "/users/{login}/starred",
            get(move |Path(login): Path<String>, headers: HeaderMap| async move {
                assert_eq!(headers["accept"], "application/vnd.github.star+json");
                if login == "nobody" {
                    return StatusCode::NOT_FOUND.into_response();
                }
                answer(&stars.broken, json!([{ "starred_at": "2026-12-25T16:05:15Z", "repo": { "full_name": "a/star" } }]))
            }),
        )
        .route(
            "/users/{login}/repos",
            get(move |Path(login): Path<String>| async move {
                if login == "nobody" {
                    return StatusCode::NOT_FOUND.into_response();
                }
                let repo = |name: &str, fork: bool, created: &str, pushed: &str| {
                    json!({ "full_name": name, "fork": fork, "created_at": created, "pushed_at": pushed })
                };
                answer(
                    &repos.broken,
                    json!([
                        repo("me/site", false, "2026-12-01T00:00:00Z", "2026-12-28T00:00:00Z"),
                        repo("me/tool", false, "2026-12-26T00:00:00Z", "2026-12-26T00:05:00Z"),
                        // The code of a fork is older than the fork.
                        repo("me/copy", true, "2026-12-27T00:00:00Z", "2026-01-01T00:00:00Z"),
                    ]),
                )
            }),
        )
        .route(
            "/repos/{owner}/{name}",
            get(move |Path((owner, name)): Path<(String, String)>| async move {
                assert_eq!((owner.as_str(), name.as_str()), ("me", "copy"));
                forks.forks_asked.fetch_add(1, Ordering::SeqCst);
                Json(json!({ "parent": { "full_name": "you/original" } }))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    address
}

#[test]
fn names_of_accounts() {
    assert!(is_login("ZONGRUICHD-Rd"));
    for wrong in ["", "a/b", "a b", "../a", "a?b", &"a".repeat(40)] {
        assert!(!is_login(wrong), "{wrong}");
    }
}

#[test]
fn waits_for_new_answers() {
    let used_up = Err(Problem::UsedUp(10_000));
    assert_eq!(pause(&used_up, 8_872).as_secs(), 1_129);
    // Clocks that disagree neither hurry it nor stop it.
    assert_eq!(pause(&used_up, 20_000).as_secs(), 5);
    assert_eq!(pause(&used_up, 0).as_secs(), 3_700);
    assert_eq!(pause(&Ok(()), 0).as_secs(), 600);
    assert_eq!(pause(&Err(Problem::Other("no".into())), 0).as_secs(), 600);
}

#[tokio::test]
async fn activity_is_shown_and_kept() {
    let site = Site::new();
    let (visitor, admin) = (site.visitor(), site.admin());
    let fake = Fake::default();
    let api = github(fake.clone()).await;
    let ask = async || run_once(&site.state.db, &site.state.http, &api).await;
    let shown = async || visitor.get("/github").await.expect(200)["items"].clone();
    let follow = async |login: &str| {
        let mut input = admin.get("/admin/site").await.expect(200)["site"].clone();
        input.as_object_mut().unwrap().remove("updatedAt");
        input["content"]["githubLogin"] = json!(login);
        admin.json(Method::PUT, "/admin/site", input).await
    };

    // Nobody is followed until the console says so.
    ask().await.unwrap();
    assert_eq!(shown().await, json!([]));
    follow("https://github.com/me").await.expect(422);
    follow(" me ").await.expect(200);
    ask().await.unwrap();
    let first = shown().await;
    let rows: Vec<_> =
        first.as_array().unwrap().iter().map(|item| (&item["kind"], &item["repo"], &item["url"])).collect();
    assert_eq!(
        json!(rows),
        json!([
            ["push", "me/site", "https://github.com/me/site"],
            ["fork", "you/original", "https://github.com/me/copy"],
            ["create", "me/tool", "https://github.com/me/tool"],
            ["star", "a/star", "https://github.com/a/star"],
            ["create", "me/site", "https://github.com/me/site"],
        ])
    );
    assert_eq!(first[0]["at"], "2026-12-28T00:00:00Z");

    // The origin of a fork is asked for only once.
    ask().await.unwrap();
    assert_eq!(fake.forks_asked.load(Ordering::SeqCst), 1);

    // No answer changes nothing.
    fake.broken.store(true, Ordering::SeqCst);
    let used_up = ask().await;
    assert!(matches!(used_up, Err(Problem::UsedUp(1_798_467_040))), "{used_up:?}");
    assert_eq!(shown().await, first);

    // Another account never shows what the last one did.
    follow("nobody").await.expect(200);
    assert_eq!(shown().await, json!([]));
    ask().await.unwrap();
    assert_eq!(site.one::<i64>("SELECT COUNT(*) FROM github_activity"), 0);
}
