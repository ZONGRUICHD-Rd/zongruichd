//! Names, introduction, headings, contacts and links: every word on the
//! public pages that is not an article, project or gallery image.

use axum::Json;
use axum::extract::State;
use axum::response::Response;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::AppState;
use crate::config::Settings;
use crate::error::{ApiError, ApiResult};
use crate::extract::{Admin, AdminWrite, Body, Params, Validate};
use crate::github;
use crate::language::{InLanguage, Language, Translations, prefer, take};
use crate::routes::no_store;
use crate::services;
use crate::time::Ts;
use crate::validate;

const DEFAULT_THEME_COLOR: &str = "#d98aa4";

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Heading {
    pub title: String,
    pub label: String,
    pub intro: String,
    #[serde(skip_serializing_if = "Translations::is_empty")]
    pub translations: Translations<HeadingText>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default, deny_unknown_fields)]
pub struct HeadingText {
    pub label: String,
    pub intro: String,
}

impl Heading {
    fn new(title: &str, label: &str) -> Self {
        Self { title: title.into(), label: label.into(), ..Self::default() }
    }
}

// Unknown keys are ignored here and in `Content`: stored content may still
// have headings of sections that no longer exist.
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Sections {
    pub news: Heading,
    pub works: Heading,
    pub gallery: Heading,
    pub articles: Heading,
    pub sites: Heading,
    pub contact: Heading,
}

impl Sections {
    fn all(&mut self) -> [&mut Heading; 6] {
        [&mut self.news, &mut self.works, &mut self.gallery, &mut self.articles, &mut self.sites, &mut self.contact]
    }
}

impl Default for Sections {
    fn default() -> Self {
        Self {
            news: Heading::new("News", "最近更新"),
            works: Heading::new("Works", "作品"),
            gallery: Heading::new("Gallery", "图片"),
            articles: Heading::new("Articles", "文章"),
            sites: Heading::new("Sites", "其他网站"),
            contact: Heading::new("Contact", "联系"),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Contact {
    pub label: String,
    pub value: String,
    pub href: String,
    #[serde(skip_serializing_if = "Translations::is_empty")]
    pub translations: Translations<ContactText>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default, deny_unknown_fields)]
pub struct ContactText {
    pub label: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct SiteLink {
    pub title: String,
    pub description: String,
    pub url: String,
    pub image_url: String,
    #[serde(skip_serializing_if = "Translations::is_empty")]
    pub translations: Translations<SiteLinkText>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default, deny_unknown_fields)]
pub struct SiteLinkText {
    pub title: String,
    pub description: String,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default, rename_all = "camelCase")]
pub struct Content {
    pub name: String,
    pub epitaph: String,
    pub avatar_url: String,
    pub hero_lines: Vec<String>,
    pub seo_title: String,
    pub seo_description: String,
    pub sections: Sections,
    pub contacts: Vec<Contact>,
    pub sites: Vec<SiteLink>,
    /// Whose activity on GitHub the home page shows; empty for none.
    pub github_login: String,
    pub footer_note: String,
    #[serde(skip_serializing_if = "Translations::is_empty")]
    pub translations: Translations<ContentText>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct ContentText {
    pub bio: String,
    pub epitaph: String,
    pub hero_lines: Vec<String>,
    pub seo_title: String,
    pub seo_description: String,
    pub footer_note: String,
}

fn hero_lines(lines: &mut Vec<String>) -> ApiResult<()> {
    validate::at_most("heroLines", lines.len(), 8)?;
    for line in lines.iter_mut() {
        validate::line("heroLines", line, 0, 80)?;
    }
    lines.retain(|line| !line.is_empty());
    Ok(())
}

impl ContentText {
    fn validate(&mut self) -> ApiResult<()> {
        validate::paragraph("bio", &mut self.bio, 0, 320)?;
        validate::line("epitaph", &mut self.epitaph, 0, 120)?;
        hero_lines(&mut self.hero_lines)?;
        validate::line("seoTitle", &mut self.seo_title, 0, 80)?;
        validate::line("seoDescription", &mut self.seo_description, 0, 300)?;
        validate::line("footerNote", &mut self.footer_note, 0, 200)
    }
}

impl Default for Content {
    fn default() -> Self {
        Self {
            name: "ZONGRUICHD".into(),
            epitaph: "Ciallo～(∠・ω< )⌒★".into(),
            avatar_url: "/avatar.jpg".into(),
            hero_lines: Vec::new(),
            seo_title: "ZONGRUICHD".into(),
            seo_description: String::new(),
            sections: Sections::default(),
            contacts: Vec::new(),
            sites: Vec::new(),
            github_login: String::new(),
            footer_note: String::new(),
            translations: Translations::new(),
        }
    }
}

impl Content {
    fn validate(&mut self, media_base: &str) -> ApiResult<()> {
        validate::line("name", &mut self.name, 1, 40)?;
        validate::line("epitaph", &mut self.epitaph, 0, 120)?;
        validate::line("seoTitle", &mut self.seo_title, 0, 80)?;
        validate::line("seoDescription", &mut self.seo_description, 0, 200)?;
        validate::line("footerNote", &mut self.footer_note, 0, 200)?;
        validate::image("avatarUrl", &mut self.avatar_url, 500, media_base)?;
        if self.avatar_url.is_empty() {
            self.avatar_url = "/avatar.jpg".into();
        }
        hero_lines(&mut self.hero_lines)?;
        for text in self.translations.values_mut() {
            text.validate()?;
        }
        for heading in self.sections.all() {
            validate::line("sections", &mut heading.title, 0, 40)?;
            validate::line("sections", &mut heading.label, 0, 40)?;
            validate::paragraph("sections", &mut heading.intro, 0, 300)?;
            for text in heading.translations.values_mut() {
                validate::line("sections", &mut text.label, 0, 40)?;
                validate::paragraph("sections", &mut text.intro, 0, 300)?;
            }
        }
        self.github_login = self.github_login.trim().to_owned();
        if !self.github_login.is_empty() && !github::is_login(&self.github_login) {
            return Err(ApiError::field(&["body", "content", "githubLogin"], "请填写 GitHub 用户名，不是网址"));
        }
        validate::at_most("contacts", self.contacts.len(), 12)?;
        for contact in &mut self.contacts {
            validate::line("contacts", &mut contact.label, 1, 40)?;
            validate::line("contacts", &mut contact.value, 0, 120)?;
            validate::link("contacts", &mut contact.href, 0, 300)?;
            for text in contact.translations.values_mut() {
                validate::line("contacts", &mut text.label, 0, 40)?;
            }
        }
        validate::at_most("sites", self.sites.len(), 12)?;
        for site in &mut self.sites {
            validate::line("sites", &mut site.title, 1, 80)?;
            validate::line("sites", &mut site.description, 0, 200)?;
            validate::link("sites", &mut site.url, 1, 300)?;
            validate::image("sites", &mut site.image_url, 500, media_base)?;
            for text in site.translations.values_mut() {
                validate::line("sites", &mut text.title, 0, 80)?;
                validate::line("sites", &mut text.description, 0, 300)?;
            }
        }
        Ok(())
    }
}

pub struct Site {
    pub bio: String,
    pub theme_color: String,
    pub content: Content,
    pub updated_at: Ts,
}

impl Site {
    /// The words a reader of one language sees.
    fn localise(&mut self, language: Language) {
        let content = &mut self.content;
        let text = take(&mut content.translations, language);
        prefer(&mut self.bio, text.bio);
        prefer(&mut content.epitaph, text.epitaph);
        prefer(&mut content.seo_title, text.seo_title);
        prefer(&mut content.seo_description, text.seo_description);
        prefer(&mut content.footer_note, text.footer_note);
        if !text.hero_lines.is_empty() {
            content.hero_lines = text.hero_lines;
        }
        for heading in content.sections.all() {
            let text = take(&mut heading.translations, language);
            prefer(&mut heading.label, text.label);
            prefer(&mut heading.intro, text.intro);
        }
        for contact in &mut content.contacts {
            let text = take(&mut contact.translations, language);
            prefer(&mut contact.label, text.label);
        }
        for site in &mut content.sites {
            let text = take(&mut site.translations, language);
            prefer(&mut site.title, text.title);
            prefer(&mut site.description, text.description);
        }
    }

    fn json(&self) -> Value {
        json!({
            "bio": self.bio,
            "themeColor": self.theme_color,
            "content": self.content,
            "updatedAt": self.updated_at,
        })
    }
}

pub fn load(db: &Connection) -> ApiResult<Site> {
    let stored = db
        .query_row("SELECT bio, theme_color, content_json, updated_at FROM site_profile WHERE id = 1", [], |row| {
            let content: String = row.get(2)?;
            Ok(Site {
                bio: row.get(0)?,
                theme_color: row.get(1)?,
                // One bad stored value must not take the site down.
                content: serde_json::from_str(&content).unwrap_or_else(|error| {
                    tracing::error!("stored site content is not readable: {error}");
                    Content::default()
                }),
                updated_at: row.get(3)?,
            })
        })
        .optional()?;
    Ok(stored.unwrap_or_else(|| Site {
        bio: String::new(),
        theme_color: DEFAULT_THEME_COLOR.into(),
        content: Content::default(),
        updated_at: Ts::now(),
    }))
}

fn turnstile_site_key(settings: &Settings) -> Option<&str> {
    Some(settings.turnstile_site_key.as_str()).filter(|key| !key.is_empty())
}

pub async fn show(State(state): State<AppState>, Params(query): Params<InLanguage>) -> ApiResult<Json<Value>> {
    let mut site = state.db.read(load).await?;
    site.localise(query.language);
    Ok(Json(json!({ "site": site.json(), "turnstileSiteKey": turnstile_site_key(&state.settings) })))
}

pub async fn admin_show(_: Admin, State(state): State<AppState>) -> ApiResult<Response> {
    let site = state.db.read(load).await?;
    Ok(no_store(json!({ "site": site.json() })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Update {
    bio: String,
    theme_color: String,
    content: Content,
}

impl Validate for Update {
    fn validate(&mut self) -> ApiResult<()> {
        validate::paragraph("bio", &mut self.bio, 0, 320)?;
        self.theme_color = self.theme_color.trim().to_lowercase();
        let digits = self.theme_color.strip_prefix('#').unwrap_or_default();
        if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(ApiError::field(&["body", "themeColor"], "must use #RRGGBB format"));
        }
        Ok(())
    }
}

pub async fn update(
    _: AdminWrite,
    State(state): State<AppState>,
    Body(mut update): Body<Update>,
) -> ApiResult<Response> {
    update.content.validate(&state.settings.media_public_base_url)?;
    let site = state
        .db
        .write(move |db| {
            let content = serde_json::to_string(&update.content).map_err(ApiError::internal)?;
            db.execute(
                "INSERT INTO site_profile (id, bio, theme_color, content_json, updated_at) VALUES (1, ?1, ?2, ?3, ?4)
                 ON CONFLICT (id) DO UPDATE SET bio = ?1, theme_color = ?2, content_json = ?3, updated_at = ?4",
                params![update.bio, update.theme_color, content, Ts::now()],
            )?;
            services::audit(db, "site.update", "site_profile", Some("1"), json!({}))?;
            load(db)
        })
        .await?;
    Ok(no_store(json!({ "site": site.json() })))
}
