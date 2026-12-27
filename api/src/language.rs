//! The languages of the public pages. Text is written in Simplified Chinese;
//! translations of it are optional, and the original stands in for a missing
//! one.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::ApiResult;
use crate::extract::Validate;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Language {
    #[default]
    #[serde(rename = "zh-CN")]
    Simplified,
    #[serde(rename = "zh-Hant")]
    Traditional,
    #[serde(rename = "en")]
    English,
}

pub type Translations<T> = BTreeMap<Language, T>;

/// Takes the translation into one language, and drops the others.
pub fn take<T: Default>(translations: &mut Translations<T>, language: Language) -> T {
    std::mem::take(translations).remove(&language).unwrap_or_default()
}

/// Replaces a text by its translation if there is one.
pub fn prefer(original: &mut String, translated: String) {
    if !translated.is_empty() {
        *original = translated;
    }
}

/// `?lang=en`
#[derive(Deserialize)]
pub struct InLanguage {
    #[serde(default, rename = "lang")]
    pub language: Language,
}

impl Validate for InLanguage {
    fn validate(&mut self) -> ApiResult<()> {
        Ok(())
    }
}
