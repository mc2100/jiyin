//! What `library.json` keeps: the folders chosen and the listener's own likes,
//! playlists and plays. The IDs of tracks that are away for now stay, and mean
//! the same when their folder is back.

use crate::scan::write_atomic;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Library {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<String>,
    /// Newest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub likes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub playlists: Vec<PlaylistData>,
    /// Last played first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlaylistData {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracks: Vec<String>,
}

impl Library {
    pub fn playlist(&self, id: &str) -> Option<&PlaylistData> {
        self.playlists.iter().find(|p| p.id == id)
    }

    pub fn playlist_mut(&mut self, id: &str) -> Option<&mut PlaylistData> {
        self.playlists.iter_mut().find(|p| p.id == id)
    }
}

pub fn load(dir: &Path) -> Library {
    let Ok(text) = std::fs::read(dir.join("library.json")) else {
        return Library::default();
    };
    serde_json::from_slice(&text).unwrap_or_else(|err| {
        eprintln!("local: reading library: {err}");
        Library::default()
    })
}

pub fn save(dir: &Path, library: &Library) -> Result<(), String> {
    let text = serde_json::to_vec_pretty(library).map_err(|e| e.to_string())?;
    write_atomic(&dir.join("library.json"), &text).map_err(|e| e.to_string())
}
