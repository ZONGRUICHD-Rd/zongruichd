//! RSS and the sitemap.

use std::fmt::Write as _;

use axum::extract::State;
use axum::http::header;
use axum::response::{IntoResponse, Response};

use crate::AppState;
use crate::content::escape;
use crate::error::ApiResult;
use crate::routes::site;
use crate::services::{Article, PUBLISHED};
use crate::time::Ts;

/// XML 1.0 has no way to write most control characters, escaped or not.
fn xml(text: &str) -> String {
    escape(&printable(text)).replace("&#x27;", "&apos;")
}

fn printable(text: &str) -> String {
    text.chars()
        .filter(|char| !matches!(char, '\0'..='\x08' | '\x0b' | '\x0c' | '\x0e'..='\x1f' | '\u{fffe}' | '\u{ffff}'))
        .collect()
}

pub async fn rss(State(state): State<AppState>) -> ApiResult<Response> {
    let settings = state.settings.clone();
    let body = state
        .db
        .read(move |db| {
            let base = &settings.public_base_url;
            let site = site::load(db)?;
            let name = xml(&site.content.name);
            let mut out = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
                 <rss version=\"2.0\" xmlns:content=\"http://purl.org/rss/1.0/modules/content/\" \
                 xmlns:atom=\"http://www.w3.org/2005/Atom\"><channel>\
                 <title>{name}</title><link>{base}/</link><description>{name} 的文章</description>\
                 <atom:link href=\"{base}/rss.xml\" rel=\"self\" type=\"application/rss+xml\" />"
            );
            let articles = Article::query(
                db,
                &format!("WHERE {PUBLISHED} ORDER BY a.published_at DESC, a.id DESC LIMIT 50"),
                &[&Ts::now()],
            )?;
            for article in articles {
                let published = article.published_at.unwrap_or(article.created_at);
                // The guid keeps the address articles had before the site moved
                // to /posts/, so feed readers do not show them all again.
                let _ = write!(
                    out,
                    "<item><title>{}</title><link>{base}/posts/{slug}/</link>\
                     <guid isPermaLink=\"false\">{base}/articles/{slug}</guid><description>{}</description>\
                     <content:encoded><![CDATA[{}]]></content:encoded><pubDate>{}</pubDate></item>",
                    xml(&article.title),
                    xml(&article.summary),
                    printable(&article.content_html).replace("]]>", "]]]]><![CDATA[>"),
                    published.0.format("%a, %d %b %Y %H:%M:%S +0000"),
                    slug = article.slug,
                );
            }
            out.push_str("</channel></rss>");
            Ok(out)
        })
        .await?;
    Ok(([(header::CONTENT_TYPE, "application/rss+xml; charset=utf-8")], body).into_response())
}

pub async fn sitemap(State(state): State<AppState>) -> ApiResult<Response> {
    let settings = state.settings.clone();
    let body = state
        .db
        .read(move |db| {
            let base = &settings.public_base_url;
            let mut out = String::from(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
                 <urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">",
            );
            for path in ["/", "/archive/", "/projects/", "/gallery/", "/status/"] {
                let _ = write!(out, "<url><loc>{base}{path}</loc></url>");
            }
            let mut statement = db.prepare_cached(&format!(
                "SELECT '/posts/' || a.slug || '/', a.updated_at FROM articles a WHERE {PUBLISHED}
                 UNION ALL SELECT '/projects/' || slug || '/', updated_at FROM projects WHERE status = 'published'
                 ORDER BY 2 DESC"
            ))?;
            let rows = statement.query_map([Ts::now()], |row| Ok((row.get::<_, String>(0)?, row.get::<_, Ts>(1)?)))?;
            for row in rows {
                let (path, updated) = row?;
                let _ = write!(out, "<url><loc>{base}{path}</loc><lastmod>{}</lastmod></url>", updated.date());
            }
            out.push_str("</urlset>");
            Ok(out)
        })
        .await?;
    Ok(([(header::CONTENT_TYPE, "application/xml; charset=utf-8")], body).into_response())
}
