//! Finding the files in the listener's folders, reading what their tags say,
//! and keeping their pictures. Mirrors MyGo Music's `scan.go`, with `lofty`
//! where MyGo reads the formats itself; the index and cover names are the
//! same, so a library carries over.

use crate::catalog::Entry;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Changes when what is kept of a file does, so all are read again.
pub const INDEX_VERSION: u32 = 2;

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct IndexFile {
    pub version: u32,
    #[serde(default)]
    pub tracks: Vec<Entry>,
}

/// A file a walk came across.
#[derive(Debug, Clone)]
pub struct Found {
    pub path: PathBuf,
    pub size: u64,
    pub modified: i64,
    pub sidecar: Option<PathBuf>,
}

/// Reads `index.json`, leaving out what is no longer in the folders.
pub fn load_index(data_dir: &Path, folders: &[String]) -> Vec<Entry> {
    let Ok(text) = fs::read(data_dir.join("index.json")) else {
        return Vec::new();
    };
    let Ok(index) = serde_json::from_slice::<IndexFile>(&text) else {
        return Vec::new();
    };
    if index.version != INDEX_VERSION {
        return Vec::new();
    }
    index
        .tracks
        .into_iter()
        .filter(|entry| folders.iter().any(|folder| within(&entry.path, folder)))
        .collect()
}

pub fn save_index(data_dir: &Path, entries: &HashMap<String, Entry>) {
    let mut tracks: Vec<&Entry> = entries.values().collect();
    tracks.sort_by(|a, b| a.path.cmp(&b.path));
    let index = IndexFile {
        version: INDEX_VERSION,
        tracks: tracks.into_iter().cloned().collect(),
    };
    if let Ok(text) = serde_json::to_vec(&index) {
        let _ = write_atomic(&data_dir.join("index.json"), &text);
    }
}

/// Whether `path` is `folder` or below it.
pub fn within(path: &str, folder: &str) -> bool {
    let path = Path::new(path);
    let folder = Path::new(folder);
    path.strip_prefix(folder).is_ok()
}

/// Finds the music in `folders`, and the picture beside it if any. Hidden
/// files and folders are left out; a folder chosen may be hidden or a link.
pub fn walk(folders: &[String]) -> Vec<Found> {
    let mut files: Vec<Found> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut sidecars: HashMap<PathBuf, (usize, PathBuf)> = HashMap::new();
    for folder in folders {
        let root = PathBuf::from(folder);
        let walker = walkdir::WalkDir::new(&root)
            .follow_links(true)
            .into_iter()
            .filter_entry(|entry| {
                if entry.depth() == 0 {
                    return true;
                }
                !entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with('.')
            });
        for entry in walker.flatten() {
            let path = entry.path().to_path_buf();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            if entry.file_type().is_dir() {
                continue;
            }
            if let Some(rank) = sidecar_rank(&name) {
                let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
                let better = sidecars
                    .get(&dir)
                    .map(|(have, _)| rank < *have)
                    .unwrap_or(true);
                if better {
                    sidecars.insert(dir, (rank, path));
                }
                continue;
            }
            if !is_audio(&name) {
                continue;
            }
            if !seen.insert(path.clone()) {
                continue;
            }
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            if !meta.is_file() || meta.len() == 0 {
                continue;
            }
            let modified = meta
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_nanos() as i64)
                .unwrap_or(0);
            files.push(Found {
                path,
                size: meta.len(),
                modified,
                sidecar: None,
            });
        }
    }
    for file in &mut files {
        if let Some(dir) = file.path.parent() {
            if let Some((_, sidecar)) = sidecars.get(dir) {
                file.sidecar = Some(sidecar.clone());
            }
        }
    }
    files
}

fn is_audio(name: &str) -> bool {
    matches!(
        Path::new(name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "mp3" | "flac" | "ogg" | "wav" | "m4a" | "aac"
    )
}

/// How much a file's name makes it a folder's cover, lowest first, or none.
fn sidecar_rank(name: &str) -> Option<usize> {
    let lower = name.to_ascii_lowercase();
    let ext = Path::new(&lower).extension()?.to_str()?;
    let ext_rank = match ext {
        "jpg" => 0,
        "jpeg" => 1,
        "png" => 2,
        _ => return None,
    };
    let stem = lower.trim_end_matches(&format!(".{ext}"));
    let name_rank = match stem {
        "cover" => 0,
        "folder" => 1,
        "front" => 2,
        "album" => 3,
        _ => return None,
    };
    Some(name_rank * 3 + ext_rank)
}

/// Reads what is known of a file, as far as there is any.
pub fn read_entry(found: &Found, cover_dir: &Path) -> Entry {
    let mut entry = Entry {
        path: found.path.to_string_lossy().to_string(),
        size: found.size,
        modified: found.modified,
        sidecar: found
            .sidecar
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default(),
        ..Entry::default()
    };
    if let Some(tags) = read_tags(&found.path) {
        entry.title = tags.title;
        entry.artist = tags.artist;
        entry.album = tags.album;
        entry.album_artist = tags.album_artist;
        entry.year = tags.year;
        entry.track = tags.track;
        entry.disc = tags.disc;
        entry.duration = tags.duration;
        entry.gain = tags.gain;
        entry.peak = tags.peak;
        if let Some(picture) = tags.picture {
            entry.cover = keep_cover(cover_dir, &picture);
        }
    }
    if entry.title.is_empty() {
        let (title, artist) = name_of_file(&found.path);
        entry.title = title;
        if entry.artist.is_empty() {
            entry.artist = artist;
        }
    }
    entry
}

/// What a file's tags say.
#[derive(Debug, Default)]
pub struct Tags {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub year: i64,
    pub track: i64,
    pub disc: i64,
    pub duration: i64,
    pub gain: f64,
    pub peak: f64,
    pub lyrics: String,
    pub picture: Option<Vec<u8>>,
}

/// Reads a file's tags, and nothing if it can't make them out.
pub fn read_tags(path: &Path) -> Option<Tags> {
    use lofty::prelude::{Accessor, AudioFile, TaggedFileExt};
    use lofty::tag::ItemKey;

    let tagged = lofty::read_from_path(path).ok()?;
    let mut tags = Tags {
        duration: tagged.properties().duration().as_millis() as i64,
        ..Tags::default()
    };
    let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) else {
        return Some(tags);
    };
    let text = |value: Option<std::borrow::Cow<'_, str>>| {
        value
            .map(|v| v.trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string())
            .unwrap_or_default()
    };
    tags.title = text(tag.title());
    tags.artist = text(tag.artist());
    tags.album = text(tag.album());
    tags.album_artist = tag
        .get_string(&ItemKey::AlbumArtist)
        .unwrap_or("")
        .trim()
        .to_string();
    tags.track = tag.track().unwrap_or(0) as i64;
    tags.disc = tag
        .get_string(&ItemKey::DiscNumber)
        .and_then(|s| s.split('/').next().and_then(|n| n.trim().parse().ok()))
        .unwrap_or(0);
    tags.year = tag
        .year()
        .map(|y| y as i64)
        .or_else(|| {
            tag.get_string(&ItemKey::RecordingDate)
                .filter(|s| s.len() >= 4)
                .and_then(|s| s[..4].parse().ok())
        })
        .unwrap_or(0);
    tags.gain = tag
        .get_string(&ItemKey::ReplayGainTrackGain)
        .and_then(parse_gain)
        .unwrap_or(0.0);
    tags.peak = tag
        .get_string(&ItemKey::ReplayGainTrackPeak)
        .and_then(parse_gain)
        .unwrap_or(0.0);
    tags.lyrics = tag
        .get_string(&ItemKey::Lyrics)
        .map(|s| s.to_string())
        .unwrap_or_default();
    tags.picture = tag.pictures().first().map(|pic| pic.data().to_vec());
    Some(tags)
}

/// Reads the number of "-6.5 dB".
fn parse_gain(text: &str) -> Option<f64> {
    let text = text
        .trim()
        .trim_end_matches(|c: char| c.is_alphabetic() || c.is_whitespace());
    let value: f64 = text.parse().ok()?;
    if value.is_nan() || value.is_infinite() {
        None
    } else {
        Some(value)
    }
}

/// Makes a title of a file's name, and an artist if it reads "Artist - Title".
/// "01 - Title" names no artist.
pub fn name_of_file(path: &Path) -> (String, String) {
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let Some((before, after)) = name.split_once(" - ") else {
        return (name, String::new());
    };
    let before = before.trim();
    let after = after.trim();
    if before.is_empty() || after.is_empty() {
        return (name, String::new());
    }
    if before
        .chars()
        .all(|c| c.is_numeric() || c == '.' || c == ' ')
    {
        return (name, String::new());
    }
    (after.to_string(), before.to_string())
}

/// Keeps a picture under what's in it, for a whole album's copies to be one
/// file. Answers its path, or nothing if it isn't a picture the app shows.
pub fn keep_cover(cover_dir: &Path, data: &[u8]) -> String {
    let Some(ext) = cover_ext(data) else {
        return String::new();
    };
    let mut hasher = Sha256::new();
    hasher.update(data);
    let sum = hasher.finalize();
    let name = format!("{}.{ext}", hex8(&sum[..8]));
    let path = cover_dir.join(name);
    if path.is_file() {
        return path.to_string_lossy().to_string();
    }
    if write_atomic(&path, data).is_err() {
        return String::new();
    }
    path.to_string_lossy().to_string()
}

fn hex8(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Goes by what the picture holds, since taggers often say wrong.
pub fn cover_ext(data: &[u8]) -> Option<&'static str> {
    if data.len() < 12 {
        return None;
    }
    if data.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some("jpg");
    }
    if data.starts_with(&[0x89, b'P', b'N', b'G']) {
        return Some("png");
    }
    if &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        return Some("webp");
    }
    None
}

/// Says whether a file is an mp3, flac, ogg, wav, m4a or aac: by what it holds
/// if that tells, and else by its name.
pub fn file_type(path: &Path) -> &'static str {
    let mut head = [0u8; 12];
    let read = fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut head).or_else(|e| {
            if e.kind() == std::io::ErrorKind::UnexpectedEof {
                Ok(())
            } else {
                Err(e)
            }
        }));
    if read.is_ok() {
        if &head[4..8] == b"ftyp" {
            return "m4a";
        }
        if (&head[..4] == b"RIFF" || &head[..4] == b"RF64") && &head[8..12] == b"WAVE" {
            return "wav";
        }
        if &head[..4] == b"fLaC" {
            return "flac";
        }
        if &head[..4] == b"OggS" {
            return "ogg";
        }
        if head[0] == 0xff && head[1] & 0xf6 == 0xf0 {
            return "aac";
        }
    }
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "flac" => "flac",
        "ogg" | "oga" => "ogg",
        "wav" => "wav",
        "m4a" => "m4a",
        "aac" => "aac",
        _ => "mp3",
    }
}

/// Writes a file whole or not at all: to another name beside it, then over it.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let part = path.with_extension(format!(
        "{}.{}.tmp",
        path.extension()
            .and_then(|e| e.to_str())
            .unwrap_or(""),
        std::process::id()
    ));
    {
        let mut file = fs::File::create(&part)?;
        file.write_all(data)?;
        file.sync_all()?;
    }
    fs::rename(&part, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_titles_and_artists_from_files() {
        assert_eq!(
            name_of_file(Path::new("/music/Artist - Song.mp3")),
            ("Song".into(), "Artist".into())
        );
        assert_eq!(
            name_of_file(Path::new("/music/01 - Song.mp3")),
            ("01 - Song".into(), String::new())
        );
        assert_eq!(
            name_of_file(Path::new("/music/Song.mp3")),
            ("Song".into(), String::new())
        );
    }

    #[test]
    fn ranks_folder_covers() {
        assert_eq!(sidecar_rank("cover.jpg"), Some(0));
        assert_eq!(sidecar_rank("folder.png"), Some(5));
        assert_eq!(sidecar_rank("other.jpg"), None);
    }
}
