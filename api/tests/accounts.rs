mod common;

use common::{Client, PASSWORD, Reply, Site, USERNAME};
use serde_json::json;
use zongrui::cli;
use zongrui::security::{SESSION_COOKIE, verify_password};

async fn login(client: &Client, password: &str) -> Reply {
    client.post("/auth/login", json!({ "username": USERNAME, "password": password })).await
}

/// The browser after a reply that set cookies.
fn signed_in(client: &Client, reply: &Reply) -> Client {
    let value = |name: &str| {
        let cookies = reply.headers.get_all("set-cookie").iter().map(|cookie| cookie.to_str().unwrap());
        let mut found = cookies.filter_map(|cookie| cookie.split(';').next()?.strip_prefix(&format!("{name}=")));
        found.next().map(str::to_owned)
    };
    Client { session: value(SESSION_COOKIE), csrf: value("zr_csrf"), ..client.clone() }
}

async fn authenticated(client: &Client) -> bool {
    client.get("/auth/session").await.expect(200)["authenticated"] == true
}

#[tokio::test]
async fn login_needs_the_password() {
    let site = Site::new();
    site.create_admin();
    let browser = site.visitor();
    login(&browser, "wrong password!!").await.expect(401);
    let reply = login(&browser, PASSWORD).await;
    reply.expect(204);
    for cookie in reply.headers.get_all("set-cookie") {
        let cookie = cookie.to_str().unwrap();
        assert!(cookie.contains("SameSite=Strict") && cookie.contains("Path=/"), "{cookie}");
        assert_eq!(cookie.contains("HttpOnly"), cookie.starts_with(SESSION_COOKIE), "{cookie}");
    }
    let browser = signed_in(&browser, &reply);
    let session = browser.get("/auth/session").await;
    assert_eq!(session.expect(200)["user"]["username"], USERNAME);
    let browser = Client { csrf: signed_in(&browser, &session).csrf, ..browser };
    assert_eq!(browser.get("/auth/sessions").await.expect(200)["items"][0]["current"], true);

    let left = browser.post("/auth/logout", json!({})).await;
    left.expect(204);
    assert!(left.header("set-cookie").contains("Max-Age=0"));
    assert!(!authenticated(&browser).await);
}

#[tokio::test]
async fn login_is_throttled_per_source() {
    let site = Site::new();
    site.create_admin();
    let attacker = site.visitor().from("203.0.113.50");
    for _ in 0..5 {
        login(&attacker, "wrong password!!").await.expect(401);
    }
    login(&attacker, PASSWORD).await.expect(429);
    login(&attacker.from("203.0.113.51"), PASSWORD).await.expect(204);
}

#[tokio::test]
async fn an_unknown_user_gets_the_same_answer() {
    let site = Site::new();
    site.create_admin();
    let body = json!({ "username": "nobody", "password": PASSWORD });
    let unknown = site.visitor().post("/auth/login", body).await.expect(401);
    assert_eq!(unknown, login(&site.visitor(), "wrong password!!").await.expect(401));
}

#[tokio::test]
async fn setup_link_flow() {
    let site = Site::new();
    let browser = site.visitor();
    assert!(cli::create_admin(&site.state.db, &site.state.settings, "No Spaces").is_err());
    let link = cli::create_admin(&site.state.db, &site.state.settings, "owner").unwrap();
    assert!(cli::create_admin(&site.state.db, &site.state.settings, "owner").is_err());
    let token = link.strip_prefix("http://testserver/console/setup/#").unwrap();

    let info = browser.post("/auth/setup/start", json!({ "token": token })).await.expect(200);
    assert_eq!(info, json!({ "username": "owner" }));
    // Until the password is set, nobody can sign in.
    let body = json!({ "username": "owner", "password": PASSWORD });
    browser.post("/auth/login", body).await.expect(401);

    let finish = async |token: &str, password: &str| {
        browser.post("/auth/setup/finish", json!({ "token": token, "password": password })).await
    };
    let password = "a sufficiently long passphrase";
    finish(token, "short").await.expect(422);
    finish("not the token of any account", password).await.expect(404);
    let done = finish(token, password).await;
    done.expect(204);
    assert!(authenticated(&signed_in(&browser, &done)).await);
    // The link is single use.
    browser.post("/auth/setup/start", json!({ "token": token })).await.expect(404);
    finish(token, "yet another long passphrase").await.expect(404);

    let body = json!({ "username": "owner", "password": password });
    browser.post("/auth/login", body).await.expect(204);
}

#[tokio::test]
async fn an_expired_setup_link_is_rejected() {
    let site = Site::new();
    let link = cli::create_admin(&site.state.db, &site.state.settings, "late").unwrap();
    site.sql("UPDATE admin_users SET setup_expires_at = '2020-01-01 00:00:00.000000'");
    let token = link.split_once('#').unwrap().1;
    site.visitor().post("/auth/setup/start", json!({ "token": token })).await.expect(404);
}

#[tokio::test]
async fn resetting_an_admin_ends_their_sessions() {
    let site = Site::new();
    let admin = site.admin();
    admin.get("/admin/site").await.expect(200);
    cli::reset_admin(&site.state.db, &site.state.settings, USERNAME).unwrap();
    admin.get("/admin/site").await.expect(401);
    assert_eq!(site.one::<i64>("SELECT COUNT(*) FROM admin_sessions"), 0);
    assert!(cli::reset_admin(&site.state.db, &site.state.settings, "nobody").is_err());
}

#[tokio::test]
async fn a_new_password_ends_only_the_other_sessions() {
    let site = Site::new();
    let admin = site.admin();
    let other = site.visitor().from("198.51.100.20");
    let other = signed_in(&other, &login(&other, PASSWORD).await);
    assert!(authenticated(&other).await);

    let new = "another long passphrase";
    let change = async |current: &str| {
        let body = json!({ "currentPassword": current, "newPassword": new });
        admin.post("/auth/password", body).await
    };
    change("not the password").await.expect(400);
    change(PASSWORD).await.expect(204);
    assert!(authenticated(&admin).await);
    assert!(!authenticated(&other).await);
    assert!(verify_password(new, Some(&site.one::<String>("SELECT password_hash FROM admin_users"))));
}

#[tokio::test]
async fn ending_other_sessions_needs_the_csrf_token() {
    let site = Site::new();
    let admin = site.admin();
    let forged = Client { csrf: None, ..admin.clone() };
    forged.post("/auth/sessions/revoke-others", json!({})).await.expect(403);
    admin.post("/auth/sessions/revoke-others", json!({})).await.expect(204);
}
