//! What the owner did on GitHub lately, for the home page.

use axum::Json;
use axum::extract::State;
use serde_json::{Value, json};

use crate::AppState;
use crate::error::ApiResult;
use crate::routes::site;
use crate::time::Ts;

const SHOWN: i64 = 6;

pub async fn list(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let items = state
        .db
        .read(|db| {
            let login = site::load(db)?.content.github_login;
            let items: Vec<Value> = db
                .prepare_cached(
                    "SELECT kind, repo, page, happened_at FROM github_activity WHERE login = ?1
                     ORDER BY happened_at DESC, kind, page LIMIT ?2",
                )?
                .query_map((login, SHOWN), |row| {
                    Ok(json!({
                        "kind": row.get::<_, String>(0)?,
                        "repo": row.get::<_, String>(1)?,
                        "url": format!("https://github.com/{}", row.get::<_, String>(2)?),
                        "at": row.get::<_, Ts>(3)?,
                    }))
                })?
                .collect::<Result<_, _>>()?;
            Ok(items)
        })
        .await?;
    Ok(Json(json!({ "items": items })))
}
