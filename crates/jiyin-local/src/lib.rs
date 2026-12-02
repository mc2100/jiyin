//! The local source, mirrored from MyGo Music's `internal/local`.
//!
//! M1 fills in scanning and tags. The source is registered here so the app can
//! name it from the start.

use jiyin_core::{Info, Playback, Source, SourceError, Track};
use std::path::{Path, PathBuf};

pub const ID: &str = "local";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    Unknown,
    Mp3,
    Flac,
    Ogg,
    Wav,
    M4a,
    Aac,
}

/// Reads a format from a file's name.
pub fn format_of(path: &Path) -> Format {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "mp3" => Format::Mp3,
        "flac" => Format::Flac,
        "ogg" | "oga" => Format::Ogg,
        "wav" => Format::Wav,
        "m4a" => Format::M4a,
        "aac" => Format::Aac,
        _ => Format::Unknown,
    }
}

/// The built-in source: the folders the listener added.
#[derive(Debug, Default)]
pub struct Local {
    folders: Vec<PathBuf>,
}

impl Local {
    pub fn new(folders: Vec<PathBuf>) -> Self {
        Self { folders }
    }

    pub fn folders(&self) -> &[PathBuf] {
        &self.folders
    }
}

impl Source for Local {
    fn info(&self) -> Info {
        Info {
            id: ID.to_string(),
            name: "Local Files".to_string(),
            version: Some(env!("CARGO_PKG_VERSION").to_string()),
            playback: Playback::Stream,
            settings: Vec::new(),
            navigation: Vec::new(),
        }
    }

    fn can(&self, what: &str) -> bool {
        matches!(what, "stream" | "lyrics" | "search")
    }

    fn search(
        &self,
        _query: &str,
        _kind: jiyin_core::SearchKind,
        _offset: i64,
    ) -> Result<jiyin_core::SearchResult, SourceError> {
        Err(SourceError::unsupported("search"))
    }

    fn stream(&self, _id: &str, _quality: &str) -> Result<jiyin_core::Stream, SourceError> {
        Err(SourceError::unsupported("stream"))
    }
}

/// A track read from a file, for the library's scan.
pub fn track_from_path(path: &Path) -> Track {
    Track {
        id: path.to_string_lossy().to_string(),
        name: path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default(),
        ..Track::default()
    }
}
