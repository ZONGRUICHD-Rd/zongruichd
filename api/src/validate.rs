//! Field checks shared by the request types.

use serde::{Deserialize, Deserializer};

use crate::error::{ApiError, ApiResult};

/// For optional fields where "left out" and "null" mean different things (or
/// where null is not allowed): a value that is present becomes `Some`.
pub fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(deserializer: D) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

fn check_length(field: &str, value: &str, min: usize, max: usize) -> ApiResult<()> {
    let length = value.chars().count();
    if length < min {
        return Err(ApiError::field(&["body", field], if min == 1 { "不能为空" } else { "太短" }));
    }
    if length > max {
        return Err(ApiError::field(&["body", field], &format!("最多 {max} 个字符")));
    }
    Ok(())
}

fn check_control(field: &str, value: &str, allowed: &str) -> ApiResult<()> {
    if value.chars().any(|char| (char as u32) < 32 && !allowed.contains(char)) {
        return Err(ApiError::field(&["body", field], "contains unsupported control characters"));
    }
    Ok(())
}

/// Trims one line of text and checks its length in characters.
pub fn line(field: &str, value: &mut String, min: usize, max: usize) -> ApiResult<()> {
    *value = value.trim().to_owned();
    check_control(field, value, "")?;
    check_length(field, value, min, max)
}

/// Like `line`, for text that may contain line breaks.
pub fn paragraph(field: &str, value: &mut String, min: usize, max: usize) -> ApiResult<()> {
    *value = value.replace("\r\n", "\n").replace('\r', "\n").trim().to_owned();
    check_control(field, value, "\n\t")?;
    check_length(field, value, min, max)
}

/// Checks the length of a value that must be kept exactly as sent.
pub fn exact(field: &str, value: &str, min: usize, max: usize) -> ApiResult<()> {
    check_length(field, value, min, max)
}

pub fn at_most(field: &str, count: usize, max: usize) -> ApiResult<()> {
    if count > max {
        return Err(ApiError::field(&["body", field], &format!("最多 {max} 项")));
    }
    Ok(())
}

pub fn within(place: &str, field: &str, value: i64, min: i64, max: i64) -> ApiResult<()> {
    if (min..=max).contains(&value) {
        Ok(())
    } else {
        Err(ApiError::field(&[place, field], &format!("must be from {min} to {max}")))
    }
}

fn is_site_path(value: &str) -> bool {
    value.starts_with('/') && !value.starts_with("//") && !value.contains('\\')
}

/// Accepts an absolute link with a safe scheme, or a path on this site.
pub fn link(field: &str, value: &mut String, min: usize, max: usize) -> ApiResult<()> {
    line(field, value, min, max)?;
    let lower = value.to_ascii_lowercase();
    let known = ["https://", "http://", "mailto:", "weixin://", "tg://"].iter().any(|scheme| lower.starts_with(scheme));
    if value.is_empty() || is_site_path(value) || (known && !value.chars().any(|char| (char as u32) < 33)) {
        return Ok(());
    }
    Err(ApiError::field(&["body", field], "请填写 https://、mailto: 等完整链接，或以 / 开头的站内路径"))
}

/// Images must come from this site or its media host, so the page's
/// Content-Security-Policy can stay strict.
pub fn image(field: &str, value: &mut String, max: usize, media_base: &str) -> ApiResult<()> {
    line(field, value, 0, max)?;
    let uploaded = value.strip_prefix(media_base).is_some_and(|rest| rest.starts_with('/'));
    if value.is_empty() || ((is_site_path(value) || uploaded) && !value.contains("..")) {
        return Ok(());
    }
    Err(ApiError::field(&["body", field], "图片只能用本站路径或已上传的图片"))
}

/// Collapses spaces, checks lengths and drops repeats (ignoring case).
pub fn tags(field: &str, values: &mut Vec<String>, max_tags: usize, max_chars: usize) -> ApiResult<()> {
    at_most(field, values.len(), max_tags)?;
    let mut seen = std::collections::HashSet::new();
    let mut result = Vec::with_capacity(values.len());
    for value in values.iter() {
        let mut value = value.split_whitespace().collect::<Vec<_>>().join(" ");
        line(field, &mut value, 1, max_chars)?;
        if seen.insert(value.to_lowercase()) {
            result.push(value);
        }
    }
    *values = result;
    Ok(())
}

pub fn ordered_ids(ids: &[String]) -> ApiResult<()> {
    let distinct: std::collections::HashSet<&String> = ids.iter().collect();
    if ids.is_empty() || ids.len() > 500 || ids.iter().any(|id| id.is_empty() || id.len() > 36) {
        return Err(ApiError::field(&["body", "orderedIds"], "contains an invalid id"));
    }
    if distinct.len() != ids.len() {
        return Err(ApiError::field(&["body", "orderedIds"], "must not contain duplicates"));
    }
    Ok(())
}
