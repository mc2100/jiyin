//! The listener's language, as the app speaks it: `en` or `zh-CN`.

use std::sync::RwLock;

/// The languages the app speaks.
pub const LANGUAGES: [&str; 2] = ["en", "zh-CN"];

static LANGUAGE: RwLock<String> = RwLock::new(String::new());

/// Answers the listener's language.
pub fn language() -> String {
    let current = LANGUAGE.read().unwrap();
    if current.is_empty() {
        "en".to_string()
    } else {
        current.clone()
    }
}

/// Sets the listener's language; anything unknown falls back to `en`.
pub fn set_language(code: &str) {
    let code = if LANGUAGES.contains(&code) { code } else { "en" };
    *LANGUAGE.write().unwrap() = code.to_string();
}
