//! The desktop behind the app, mirrored from MyGo Music's platform glue.
//!
//! The interfaces are here from M0; Windows fills them in with M5.

use std::path::PathBuf;

/// What a platform has to do for the app.
pub trait Platform: Send + Sync {
    fn open_url(&self, url: &str) -> Result<(), String>;
    fn reveal(&self, path: &PathBuf) -> Result<(), String>;
    fn notify(&self, title: &str, body: &str);
    fn set_media(&self, state: MediaState);
}

/// What the system's Now Playing and media keys show.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MediaState {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    pub position_ms: i64,
    pub duration_ms: i64,
    pub cover: Option<PathBuf>,
}

/// What a media key asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Stop,
}

/// The app's data folder, such as `%APPDATA%\jiyin`.
pub fn data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("JIYIN_DATA_DIR") {
        return PathBuf::from(dir);
    }
    #[cfg(windows)]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("jiyin");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("jiyin");
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(data) = std::env::var("XDG_DATA_HOME") {
            return PathBuf::from(data).join("jiyin");
        }
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(".local").join("share").join("jiyin");
        }
    }
    PathBuf::from("jiyin-data")
}
