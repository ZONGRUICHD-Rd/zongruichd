//! Article bodies: validates the editor's (TipTap) JSON against an allowlist
//! and renders it to HTML.
//!
//! The HTML is built only from the fixed tags below, and every piece of text
//! or attribute value goes through `escape`, so nothing a document contains
//! can add markup of its own.

use std::fmt::Write as _;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value, json};

const MAX_NODES: usize = 20_000;
const MAX_DEPTH: usize = 50;
const MAX_BYTES: usize = 1_000_000;

#[derive(Debug)]
pub struct Rendered {
    pub document: Value,
    pub html: String,
    pub text: String,
    pub reading_minutes: i64,
}

type Checked<T> = Result<T, String>;

pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 16);
    for char in text.chars() {
        match char {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            _ => out.push(char),
        }
    }
    out
}

fn fail<T>(message: impl Into<String>) -> Checked<T> {
    Err(message.into())
}

fn has_control(value: &str) -> bool {
    value.chars().any(|char| (char as u32) < 32)
}

fn safe_link(value: &str) -> Checked<String> {
    let value = value.trim();
    let lower = value.to_ascii_lowercase();
    if has_control(value) || !["http://", "https://", "mailto:"].iter().any(|scheme| lower.starts_with(scheme)) {
        return fail("links must use http, https, or mailto");
    }
    Ok(value.to_owned())
}

fn safe_image(value: &str, media_base: &str) -> Checked<String> {
    let value = value.trim();
    let Some(path) = value.strip_prefix(media_base).and_then(|rest| rest.strip_prefix('/')) else {
        return fail("images must come from the configured media host");
    };
    if path.is_empty() || has_control(value) || path.contains('\\') || path.split('/').any(|part| part == "..") {
        return fail("invalid image path");
    }
    Ok(value.to_owned())
}

struct Validator<'a> {
    media_base: &'a str,
    seen: usize,
}

impl Validator<'_> {
    fn node(&mut self, node: &Value, depth: usize) -> Checked<Value> {
        self.seen += 1;
        if self.seen > MAX_NODES || depth > MAX_DEPTH {
            return fail("document is too large or deeply nested");
        }
        let Some(node) = node.as_object() else { return fail("every content node must be an object") };
        let kind = node.get("type").and_then(Value::as_str).unwrap_or_default();
        let empty = Map::new();
        let attrs = match node.get("attrs") {
            None | Some(Value::Null) => &empty,
            Some(Value::Object(attrs)) => attrs,
            Some(_) => return fail("node attrs must be an object"),
        };

        let mut clean = Map::new();
        clean.insert("type".into(), kind.into());
        match kind {
            "heading" => {
                let level = attrs.get("level").and_then(Value::as_i64);
                let Some(level @ (2 | 3)) = level else {
                    return fail("article body headings must be level 2 or 3");
                };
                clean.insert("attrs".into(), json!({ "level": level }));
            }
            "orderedList" => {
                let start = attrs.get("start").map_or(Some(1), Value::as_i64);
                let Some(start @ 1..=10_000) = start else { return fail("ordered list start is invalid") };
                clean.insert("attrs".into(), json!({ "start": start }));
            }
            "codeBlock" => match attrs.get("language") {
                None | Some(Value::Null) => {}
                Some(Value::String(language)) if is_language(language) => {
                    clean.insert("attrs".into(), json!({ "language": language }));
                }
                Some(_) => return fail("code language is invalid"),
            },
            "image" | "figureImage" => {
                clean.insert("attrs".into(), self.image(attrs)?);
            }
            "doc" | "paragraph" | "text" | "blockquote" | "bulletList" | "listItem" | "hardBreak"
            | "horizontalRule" => {
                if !attrs.is_empty() {
                    return fail(format!("attrs are not supported on {kind}"));
                }
            }
            _ => return fail(format!("unsupported content node: '{kind}'")),
        }

        if kind == "text" {
            let Some(text) = node.get("text").and_then(Value::as_str) else { return fail("text node is invalid") };
            if text.chars().count() > 100_000 {
                return fail("text node is invalid");
            }
            clean.insert("text".into(), text.into());
            let marks = marks(node.get("marks"))?;
            if !marks.is_empty() {
                clean.insert("marks".into(), marks.into());
            }
            return Ok(clean.into());
        }
        if node.contains_key("text") {
            return fail("only text nodes may contain text");
        }
        match node.get("content") {
            None | Some(Value::Null) => {}
            Some(Value::Array(children)) => {
                if !children.is_empty() {
                    let children: Checked<Vec<Value>> =
                        children.iter().map(|child| self.node(child, depth + 1)).collect();
                    clean.insert("content".into(), children?.into());
                }
            }
            Some(_) => return fail("node content must be an array"),
        }
        Ok(clean.into())
    }

    fn image(&self, attrs: &Map<String, Value>) -> Checked<Value> {
        let Some(src) = attrs.get("src").and_then(Value::as_str) else { return fail("image src is required") };
        let mut clean = Map::new();
        clean.insert("src".into(), safe_image(src, self.media_base)?.into());
        for key in ["alt", "title", "caption"] {
            match attrs.get(key) {
                None | Some(Value::Null) => {}
                Some(Value::String(value)) if value.chars().count() <= 500 => {
                    clean.insert(key.into(), value.as_str().into());
                }
                Some(_) => return fail(format!("image {key} is invalid")),
            }
        }
        let align = attrs.get("align").map_or(Some("center"), Value::as_str);
        let Some(align @ ("start" | "center" | "end")) = align else { return fail("image align is invalid") };
        let width = attrs.get("width").map_or(Some(100), Value::as_i64);
        let Some(width @ (33 | 50 | 75 | 100)) = width else { return fail("image width is invalid") };
        clean.insert("align".into(), align.into());
        clean.insert("width".into(), width.into());
        Ok(clean.into())
    }
}

fn is_language(value: &str) -> bool {
    (1..=32).contains(&value.len())
        && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_+.#-".contains(&byte))
}

fn marks(value: Option<&Value>) -> Checked<Vec<Value>> {
    let marks = match value {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(marks)) => marks,
        Some(_) => return fail("marks must be an array"),
    };
    marks
        .iter()
        .map(|mark| {
            let kind = mark.get("type").and_then(Value::as_str).unwrap_or_default();
            match kind {
                "link" => {
                    let attrs = mark.get("attrs");
                    let Some(href) = attrs.and_then(|attrs| attrs.get("href")).and_then(Value::as_str) else {
                        return fail("link href is required");
                    };
                    let title = attrs.and_then(|attrs| attrs.get("title")).and_then(Value::as_str).unwrap_or("");
                    let title: String = title.chars().take(200).collect();
                    Ok(json!({ "type": "link", "attrs": { "href": safe_link(href)?, "title": title } }))
                }
                "bold" | "italic" | "underline" | "strike" | "code" => {
                    let plain = match mark.get("attrs") {
                        None | Some(Value::Null) => true,
                        Some(attrs) => attrs.as_object().is_some_and(Map::is_empty),
                    };
                    if plain { Ok(json!({ "type": kind })) } else { fail("mark attrs are unsupported") }
                }
                _ => fail("unsupported text mark"),
            }
        })
        .collect()
}

fn str_attr<'a>(attrs: &'a Value, key: &str) -> &'a str {
    attrs.get(key).and_then(Value::as_str).unwrap_or("")
}

fn render_text(node: &Value, out: &mut String) {
    let mut result = escape(str_attr(node, "text"));
    for mark in node.get("marks").and_then(Value::as_array).into_iter().flatten() {
        let tag = match str_attr(mark, "type") {
            "bold" => "strong",
            "italic" => "em",
            "underline" => "u",
            "strike" => "s",
            "code" => "code",
            _ => {
                let attrs = &mark["attrs"];
                let title = escape(str_attr(attrs, "title"));
                let title = if title.is_empty() { title } else { format!(" title=\"{title}\"") };
                let href = escape(str_attr(attrs, "href"));
                result = format!("<a href=\"{href}\"{title} rel=\"noopener noreferrer\">{result}</a>");
                continue;
            }
        };
        result = format!("<{tag}>{result}</{tag}>");
    }
    out.push_str(&result);
}

fn render_node(node: &Value, out: &mut String) {
    let attrs = &node["attrs"];
    let (open, close) = match str_attr(node, "type") {
        "text" => return render_text(node, out),
        "paragraph" => ("<p>".to_owned(), "</p>".to_owned()),
        "heading" => {
            let level = attrs["level"].as_i64().unwrap_or(2);
            (format!("<h{level}>"), format!("</h{level}>"))
        }
        "blockquote" => ("<blockquote>".into(), "</blockquote>".into()),
        "bulletList" => ("<ul>".into(), "</ul>".into()),
        "orderedList" => {
            let start = attrs["start"].as_i64().unwrap_or(1);
            (if start == 1 { "<ol>".into() } else { format!("<ol start=\"{start}\">") }, "</ol>".into())
        }
        "listItem" => ("<li>".into(), "</li>".into()),
        "hardBreak" => ("<br>".into(), String::new()),
        "horizontalRule" => ("<hr>".into(), String::new()),
        "codeBlock" => match str_attr(attrs, "language") {
            "" => ("<pre><code>".into(), "</code></pre>".into()),
            language => (format!("<pre><code class=\"language-{}\">", escape(language)), "</code></pre>".into()),
        },
        "image" | "figureImage" => return render_image(attrs, out),
        _ => (String::new(), String::new()),
    };
    out.push_str(&open);
    for child in node.get("content").and_then(Value::as_array).into_iter().flatten() {
        render_node(child, out);
    }
    out.push_str(&close);
}

fn render_image(attrs: &Value, out: &mut String) {
    let title = escape(str_attr(attrs, "title"));
    let title = if title.is_empty() { title } else { format!(" title=\"{title}\"") };
    let _ = write!(
        out,
        "<figure data-align=\"{}\" data-width=\"{}\"><img src=\"{}\" alt=\"{}\"{title} loading=\"lazy\" decoding=\"async\">",
        escape(str_attr(attrs, "align")),
        attrs["width"].as_i64().unwrap_or(100),
        escape(str_attr(attrs, "src")),
        escape(str_attr(attrs, "alt")),
    );
    let caption = str_attr(attrs, "caption");
    if !caption.is_empty() {
        let _ = write!(out, "<figcaption>{}</figcaption>", escape(caption));
    }
    out.push_str("</figure>");
}

fn plain_text(node: &Value, out: &mut String) {
    let kind = str_attr(node, "type");
    if kind == "text" {
        out.push_str(str_attr(node, "text"));
        return;
    }
    for child in node.get("content").and_then(Value::as_array).into_iter().flatten() {
        plain_text(child, out);
    }
    if matches!(kind, "paragraph" | "heading" | "blockquote" | "listItem" | "codeBlock") {
        out.push('\n');
    }
}

fn count(text: &str) -> (usize, usize) {
    static LATIN: LazyLock<Regex> = LazyLock::new(|| Regex::new("[A-Za-z0-9_]+").expect("valid pattern"));
    let cjk = text.chars().filter(|char| ('\u{3400}'..='\u{9fff}').contains(char)).count();
    (LATIN.find_iter(text).count(), cjk)
}

/// Chinese characters plus Latin words.
pub fn word_count(text: &str) -> usize {
    let (latin, cjk) = count(text);
    latin + cjk
}

pub fn render(document: &Value, media_base: &str) -> Checked<Rendered> {
    static BLANK_LINES: LazyLock<Regex> = LazyLock::new(|| Regex::new("\n{3,}").expect("valid pattern"));
    if document.get("type").and_then(Value::as_str) != Some("doc") {
        return fail("contentJson must be a TipTap doc");
    }
    let clean = Validator { media_base, seen: 0 }.node(document, 0)?;
    if clean.to_string().len() > MAX_BYTES {
        return fail("document exceeds the 1 MB limit");
    }
    let (mut html, mut text) = (String::new(), String::new());
    render_node(&clean, &mut html);
    plain_text(&clean, &mut text);
    let text = BLANK_LINES.replace_all(&text, "\n\n").trim().to_owned();
    let (latin, cjk) = count(&text);
    let reading_minutes = (latin as f64 / 220.0 + cjk as f64 / 400.0).ceil().max(1.0) as i64;
    Ok(Rendered { document: clean, html, text, reading_minutes })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "https://media.example.test/media";

    fn html(nodes: Value) -> Checked<String> {
        render(&json!({ "type": "doc", "content": nodes }), BASE).map(|rendered| rendered.html)
    }

    fn text(value: &str) -> Value {
        json!({ "type": "text", "text": value })
    }

    #[test]
    fn escapes_everything_a_document_contains() {
        let attack = "\"'><script>alert(1)</script>&";
        let escaped = "&quot;&#x27;&gt;&lt;script&gt;alert(1)&lt;/script&gt;&amp;";
        let output = html(json!([
            { "type": "paragraph", "content": [
                { "type": "text", "text": attack, "marks": [
                    { "type": "bold" },
                    { "type": "link", "attrs": { "href": format!("https://a.test/{attack}"), "title": attack } }
                ] }
            ] },
            { "type": "figureImage", "attrs": {
                "src": format!("{BASE}/a.webp?{attack}"), "alt": attack, "title": attack, "caption": attack
            } }
        ]))
        .unwrap();
        assert_eq!(
            output,
            format!(
                "<p><a href=\"https://a.test/{escaped}\" title=\"{escaped}\" rel=\"noopener noreferrer\">\
                 <strong>{escaped}</strong></a></p>\
                 <figure data-align=\"center\" data-width=\"100\"><img src=\"{BASE}/a.webp?{escaped}\" \
                 alt=\"{escaped}\" title=\"{escaped}\" loading=\"lazy\" decoding=\"async\">\
                 <figcaption>{escaped}</figcaption></figure>"
            )
        );
    }

    #[test]
    fn rejects_unsafe_links_images_and_unknown_nodes() {
        for href in
            ["javascript:alert(1)", "java\nscript:alert(1)", "https://a.test/\n", "//a.test", "data:text/html,x"]
        {
            let node = json!([{ "type": "paragraph", "content": [
                { "type": "text", "text": "x", "marks": [{ "type": "link", "attrs": { "href": href } }] }
            ] }]);
            assert_eq!(html(node).is_err(), href != "https://a.test/\n", "{href:?}");
        }
        for src in [
            "https://evil.test/a.webp",
            "https://media.example.test/media",
            "https://media.example.test/mediax/a",
            "https://media.example.test/media/../a",
            "https://media.example.test.evil.test/media/a",
        ] {
            assert!(html(json!([{ "type": "image", "attrs": { "src": src } }])).is_err(), "{src}");
        }
        assert!(html(json!([{ "type": "iframe" }])).is_err());
        assert!(html(json!([{ "type": "heading", "attrs": { "level": 1 } }])).is_err());
        assert!(html(json!([{ "type": "paragraph", "attrs": { "onclick": "x" } }])).is_err());
        assert!(html(json!([{ "type": "paragraph", "text": "x" }])).is_err());
        assert!(html(json!([{ "type": "codeBlock", "attrs": { "language": "a\"b" } }])).is_err());
    }

    #[test]
    fn limits_depth() {
        let mut node = text("x");
        for _ in 0..60 {
            node = json!({ "type": "blockquote", "content": [node] });
        }
        assert!(html(json!([node])).is_err());
    }

    #[test]
    fn counts_reading_time_and_plain_text() {
        let long = "字".repeat(401);
        let rendered = render(
            &json!({ "type": "doc", "content": [
                { "type": "blockquote", "content": [{ "type": "paragraph", "content": [text("one two")] }] },
                { "type": "paragraph" },
                { "type": "paragraph", "content": [text(&long)] }
            ] }),
            BASE,
        )
        .unwrap();
        assert_eq!(rendered.reading_minutes, 2);
        assert_eq!(rendered.text, format!("one two\n\n{long}"));
        assert_eq!(word_count(&rendered.text), 403);
    }
}
