//! What a scan found, sorted and grouped as the views ask for it: tracks by
//! name, albums by name, artists by name. Mirrors MyGo Music's `catalog.go`,
//! including the IDs, so likes and playlists survive a rescan.

use jiyin_core::{file_url, Album as CoreAlbum, Artist as CoreArtist, Track};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// What is known of a file, as `index.json` keeps it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Entry {
    pub path: String,
    #[serde(default)]
    pub size: u64,
    /// Nanoseconds since 1970.
    #[serde(rename = "mod", default)]
    pub modified: i64,
    #[serde(default)]
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub artist: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub album: String,
    #[serde(rename = "albumArtist", default, skip_serializing_if = "String::is_empty")]
    pub album_artist: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub year: i64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub track: i64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub disc: i64,
    /// Milliseconds.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub duration: i64,
    /// The picture inside the file, once kept.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cover: String,
    /// The picture beside it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sidecar: String,
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pub gain: f64,
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pub peak: f64,
}

impl Entry {
    pub fn image(&self) -> &str {
        if self.cover.is_empty() {
            &self.sidecar
        } else {
            &self.cover
        }
    }
}

/// A track, ready to answer with.
#[derive(Debug, Clone)]
pub struct Item {
    pub entry: Entry,
    pub id: String,
    pub artists: Vec<CoreArtist>,
    pub album: Option<usize>,
    pub image_url: String,
pub(crate) sort_name: String,
pub(crate) search: String,
}

/// An album, with its tracks in their order.
#[derive(Debug, Clone)]
pub struct AlbumGroup {
    pub album: CoreAlbum,
    /// The tracks are by different artists and none is credited.
    pub various: bool,
    pub items: Vec<usize>,
    sort_name: String,
}

/// An artist, with their tracks and albums.
#[derive(Debug, Clone)]
pub struct ArtistGroup {
    pub artist: CoreArtist,
    pub items: Vec<usize>,
    pub albums: Vec<usize>,
    sort_name: String,
}

/// Everything listed, sorted and ready to answer from.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub items: Vec<Item>,
    pub albums: Vec<AlbumGroup>,
    pub artists: Vec<ArtistGroup>,
    by_id: HashMap<String, usize>,
    by_path: HashMap<String, usize>,
    album_by_id: HashMap<String, usize>,
    artist_by_id: HashMap<String, usize>,
}

impl Catalog {
    pub fn item(&self, id: &str) -> Option<&Item> {
        self.by_id.get(id).and_then(|i| self.items.get(*i))
    }

    pub fn album(&self, id: &str) -> Option<&AlbumGroup> {
        self.album_by_id.get(id).and_then(|i| self.albums.get(*i))
    }

    pub fn artist(&self, id: &str) -> Option<&ArtistGroup> {
        self.artist_by_id.get(id).and_then(|i| self.artists.get(*i))
    }

    pub fn track(&self, id: &str) -> Option<Track> {
        self.item(id).map(|item| self.public_track(item))
    }

    pub fn public_track(&self, item: &Item) -> Track {
        let mut track = Track {
            id: item.id.clone(),
            source: Some(super::ID.to_string()),
            name: item.entry.title.clone(),
            artists: item.artists.clone(),
            duration: item.entry.duration,
            ..Track::default()
        };
        if let Some(album) = item.album {
            track.album = self.public_album(album);
        }
        if !item.image_url.is_empty() {
            track.album.image_url = Some(item.image_url.clone());
        }
        track
    }

    pub fn public_album(&self, index: usize) -> CoreAlbum {
        let Some(group) = self.albums.get(index) else {
            return CoreAlbum::default();
        };
        let mut album = group.album.clone();
        if group.various {
            album.artists = vec![CoreArtist {
                id: String::new(),
                name: "Various Artists".to_string(),
                ..CoreArtist::default()
            }];
        }
        album
    }

    pub fn public_tracks(&self, ids: &[usize]) -> Vec<Track> {
        ids.iter()
            .filter_map(|i| self.items.get(*i))
            .map(|item| self.public_track(item))
            .collect()
    }

    pub fn public_albums(&self, ids: &[usize]) -> Vec<CoreAlbum> {
        ids.iter().map(|i| self.public_album(*i)).collect()
    }

    /// Answers the tracks of `ids` still on disk, in order.
    pub fn resolve(&self, ids: &[String]) -> Vec<Track> {
        ids.iter()
            .filter_map(|id| self.track(id))
            .collect()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn item_by_path(&self, path: &str) -> Option<&Item> {
        self.by_path.get(path).and_then(|i| self.items.get(*i))
    }
}

/// The ID of a track, album or artist, the same across scans so likes and
/// playlists keep meaning the same music.
pub fn make_id(kind: &str, key: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(kind.as_bytes());
    hasher.update([0]);
    hasher.update(key.as_bytes());
    let sum = hasher.finalize();
    hex16(&sum[..8])
}

fn hex16(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Groups tracks into albums: by album artist if there is one, who can spread
/// an album over folders; or else by folder, or every "Greatest Hits" would be
/// one album.
fn album_key(entry: &Entry) -> String {
    let name = entry.album.to_lowercase();
    if !entry.album_artist.is_empty() {
        format!("{}\u{0}{}", name, entry.album_artist.to_lowercase())
    } else {
        let dir = Path::new(&entry.path)
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        format!("{}\u{0}{}", name, dir)
    }
}

/// What separates artists in a tag. Not commas: "Earth, Wind & Fire" is one.
fn split_artists(tag: &str) -> Vec<String> {
    static SPLIT: OnceLock<regex::Regex> = OnceLock::new();
    let split = SPLIT.get_or_init(|| {
        regex::Regex::new(r"(?i) / |;|、| feat\. | ft\. ").expect("artist split")
    });
    let mut names: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for name in split.split(tag) {
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        let key = name.to_lowercase();
        if seen.insert(key) {
            names.push(name.to_string());
        }
    }
    names
}

/// Builds what is listed from what a scan found.
pub fn build(mut entries: Vec<Entry>) -> Catalog {
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    let mut catalog = Catalog {
        by_id: HashMap::with_capacity(entries.len()),
        by_path: HashMap::with_capacity(entries.len()),
        album_by_id: HashMap::new(),
        artist_by_id: HashMap::new(),
        ..Catalog::default()
    };

    for entry in entries {
        let id = make_id("track", &entry.path);
        let mut item = Item {
            id: id.clone(),
            image_url: if entry.image().is_empty() {
                String::new()
            } else {
                file_url(&PathBuf::from(entry.image()))
            },
            sort_name: entry.title.to_lowercase(),
            search: String::new(),
            artists: Vec::new(),
            album: None,
            entry,
        };
        let mut names = Vec::new();
        for name in split_artists(&item.entry.artist) {
            let artist_id = make_id("artist", &name.to_lowercase());
            let index = match catalog.artist_by_id.get(&artist_id) {
                Some(index) => *index,
                None => {
                    let index = catalog.artists.len();
                    catalog.artists.push(ArtistGroup {
                        artist: CoreArtist {
                            id: artist_id.clone(),
                            name: name.clone(),
                            image_url: None,
                            following: false,
                        },
                        items: Vec::new(),
                        albums: Vec::new(),
                        sort_name: name.to_lowercase(),
                    });
                    catalog.artist_by_id.insert(artist_id.clone(), index);
                    index
                }
            };
            catalog.artists[index].items.push(catalog.items.len());
            item.artists.push(catalog.artists[index].artist.clone());
            names.push(name);
        }
        item.search = format!(
            "{}\n{}\n{}",
            item.entry.title.to_lowercase(),
            names.join("\n").to_lowercase(),
            item.entry.album.to_lowercase()
        );
        if !item.entry.album.is_empty() {
            let album_id = make_id("album", &album_key(&item.entry));
            let index = match catalog.album_by_id.get(&album_id) {
                Some(index) => *index,
                None => {
                    let index = catalog.albums.len();
                    catalog.albums.push(AlbumGroup {
                        album: CoreAlbum {
                            id: album_id.clone(),
                            name: item.entry.album.clone(),
                            ..CoreAlbum::default()
                        },
                        various: false,
                        items: Vec::new(),
                        sort_name: item.entry.album.to_lowercase(),
                    });
                    catalog.album_by_id.insert(album_id.clone(), index);
                    index
                }
            };
            catalog.albums[index].items.push(catalog.items.len());
            item.album = Some(index);
        }
        catalog.by_id.insert(id, catalog.items.len());
        catalog.by_path.insert(item.entry.path.clone(), catalog.items.len());
        catalog.items.push(item);
    }

    for index in 0..catalog.albums.len() {
        finish_album(&mut catalog, index);
    }

    let old_ids: Vec<String> = catalog.items.iter().map(|item| item.id.clone()).collect();
    catalog.items.sort_by(|a, b| {
        a.sort_name
            .cmp(&b.sort_name)
            .then_with(|| a.entry.path.cmp(&b.entry.path))
    });
    catalog.by_id.clear();
    catalog.by_path.clear();
    for (index, item) in catalog.items.iter().enumerate() {
        catalog.by_id.insert(item.id.clone(), index);
        catalog.by_path.insert(item.entry.path.clone(), index);
    }
    // Items were indexed in path order; sorting them moves them.
    for album in &mut catalog.albums {
        for index in &mut album.items {
            *index = catalog.by_id[&old_ids[*index]];
        }
    }
    for artist in &mut catalog.artists {
        for index in &mut artist.items {
            *index = catalog.by_id[&old_ids[*index]];
        }
    }

    catalog.albums.sort_by(|a, b| {
        a.sort_name
            .cmp(&b.sort_name)
            .then_with(|| a.album.id.cmp(&b.album.id))
    });
    // Re-index albums after sorting.
    let old_albums: Vec<AlbumGroup> = catalog.albums.clone();
    catalog.album_by_id.clear();
    for (index, album) in catalog.albums.iter().enumerate() {
        catalog.album_by_id.insert(album.album.id.clone(), index);
    }
    for item in &mut catalog.items {
        if let Some(old) = item.album {
            let id = &old_albums[old].album.id;
            item.album = catalog.album_by_id.get(id).copied();
        }
    }
    for artist in &mut catalog.artists {
        for album in &mut artist.albums {
            let id = &old_albums[*album].album.id;
            *album = catalog.album_by_id.get(id).copied().unwrap_or(*album);
        }
        artist.albums.sort_by(|a, b| {
            catalog.albums[*a]
                .sort_name
                .cmp(&catalog.albums[*b].sort_name)
                .then_with(|| catalog.albums[*a].album.id.cmp(&catalog.albums[*b].album.id))
        });
    }

    catalog.artists.sort_by(|a, b| {
        a.sort_name
            .cmp(&b.sort_name)
            .then_with(|| a.artist.id.cmp(&b.artist.id))
    });
    catalog.artist_by_id.clear();
    for (index, artist) in catalog.artists.iter().enumerate() {
        catalog.artist_by_id.insert(artist.artist.id.clone(), index);
    }

    catalog
}

fn finish_album(catalog: &mut Catalog, index: usize) {
    let mut items = std::mem::take(&mut catalog.albums[index].items);
    items.sort_by(|a, b| by_track(catalog, *a, *b));
    catalog.albums[index].items = items;
    let album_items = catalog.albums[index].items.clone();
    let Some(first_index) = album_items.first().copied() else {
        return;
    };
    let first = catalog.items[first_index].clone();
    let disagree = |item: &Item| {
        !item
            .artists
            .iter()
            .map(|a| a.id.clone())
            .eq(first.artists.iter().map(|a| a.id.clone()))
    };
    let various = first.album_artist_empty() && album_items.iter().any(|i| disagree(&catalog.items[*i]));
    let mut credits: Vec<(String, String)> = Vec::new();
    let mut album = CoreAlbum {
        id: catalog.albums[index].album.id.clone(),
        name: catalog.albums[index].album.name.clone(),
        ..CoreAlbum::default()
    };
    if !first.entry.album_artist.is_empty() {
        for name in split_artists(&first.entry.album_artist) {
            let id = make_id("artist", &name.to_lowercase());
            album.artists.push(CoreArtist {
                id: id.clone(),
                name,
                ..CoreArtist::default()
            });
            credits.push((id, String::new()));
        }
    } else if !various {
        album.artists = first.artists.clone();
    }
    let mut image_url = String::new();
    let mut released = String::new();
    for item_index in &album_items {
        let item = &catalog.items[*item_index];
        if image_url.is_empty() {
            image_url = item.image_url.clone();
        }
        if released.is_empty() && item.entry.year > 0 {
            released = item.entry.year.to_string();
        }
        for artist in &item.artists {
            credits.push((artist.id.clone(), artist.name.clone()));
        }
    }
    album.image_url = if image_url.is_empty() {
        None
    } else {
        Some(image_url)
    };
    album.released = if released.is_empty() { None } else { Some(released) };
    catalog.albums[index].album = album;
    catalog.albums[index].various = various;

    for (id, name) in credits {
        if name.is_empty() {
            if let Some(artist_index) = catalog.artist_by_id.get(&id).copied() {
                if !catalog.artists[artist_index].albums.contains(&index) {
                    catalog.artists[artist_index].albums.push(index);
                }
            }
            continue;
        }
        if let Some(artist_index) = catalog.artist_by_id.get(&id).copied() {
            if !catalog.artists[artist_index].albums.contains(&index) {
                catalog.artists[artist_index].albums.push(index);
            }
        }
    }
}

fn by_track(catalog: &Catalog, a: usize, b: usize) -> std::cmp::Ordering {
    let (a, b) = (&catalog.items[a], &catalog.items[b]);
    a.entry
        .disc
        .cmp(&b.entry.disc)
        .then_with(|| a.entry.track.cmp(&b.entry.track))
        .then_with(|| a.sort_name.cmp(&b.sort_name))
        .then_with(|| a.entry.path.cmp(&b.entry.path))
}

impl Item {
    fn album_artist_empty(&self) -> bool {
        self.entry.album_artist.is_empty()
    }
}

fn is_zero(value: &i64) -> bool {
    *value == 0
}

fn is_zero_f64(value: &f64) -> bool {
    *value == 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, title: &str, artist: &str, album: &str) -> Entry {
        Entry {
            path: path.to_string(),
            title: title.to_string(),
            artist: artist.to_string(),
            album: album.to_string(),
            duration: 1000,
            ..Entry::default()
        }
    }

    #[test]
    fn groups_albums_and_artists() {
        let catalog = build(vec![
            entry("/music/a/01.mp3", "One", "A", "First"),
            entry("/music/a/02.mp3", "Two", "A", "First"),
            entry("/music/b/01.mp3", "Three", "B", "Second"),
        ]);
        assert_eq!(catalog.items.len(), 3);
        assert_eq!(catalog.albums.len(), 2);
        assert_eq!(catalog.artists.len(), 2);
        let first = catalog.albums.iter().find(|a| a.album.name == "First").unwrap();
        assert_eq!(first.items.len(), 2);
        assert_eq!(first.album.artists[0].name, "A");
    }

    #[test]
    fn splits_artist_tags() {
        assert_eq!(split_artists("A / B; C、D feat. E"), vec!["A", "B", "C", "D", "E"]);
        assert_eq!(split_artists("Earth, Wind & Fire"), vec!["Earth, Wind & Fire"]);
    }

    #[test]
    fn ids_are_stable() {
        assert_eq!(make_id("track", "/a.mp3"), make_id("track", "/a.mp3"));
        assert_ne!(make_id("track", "/a.mp3"), make_id("track", "/b.mp3"));
    }
}
