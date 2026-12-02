//! What the player and its views know of music: tracks, albums and the like,
//! whichever source they came from, and what a source has to do.
//!
//! This is a translation of MyGo Music's `internal/music`, so the JSON names
//! are unchanged and plugins written for MyGo work here as they are.

mod error;
mod model;
mod source;

pub use error::{SourceError, SourceErrorKind};
pub use model::*;
pub use source::{Prompter, Recorder, Source, SourceResult};

/// File URLs of pictures and audio, as the app hands them to views.
pub fn file_url(path: &std::path::Path) -> String {
    let mut out = String::from("file://");
    let text = path.to_string_lossy().replace('\\', "/");
    if !text.starts_with('/') {
        out.push('/');
    }
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' | b':' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}
