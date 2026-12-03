//! The built-in source of music files on disk: the folders the listener chose,
//! scanned for mp3, flac, ogg, wav, m4a and aac. A translation of MyGo Music's
//! `internal/local`, keeping the same IDs, `library.json` and `index.json`.

mod catalog;
mod library;
mod scan;

use catalog::{make_id, Catalog, Entry};
use jiyin_core::{
    AlbumPage, ArtistPage, Browse, Info, NavItem, Page, Playback, Playlist, Recorder, SearchKind,
    SearchResult, Section, Source, SourceError, SourceResult, Stream, Track,
};
use library::{Library, PlaylistData};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// The source's ID, on every track it answers.
pub const ID: &str = "local";

const PAGE_SIZE: usize = 200;
const KEEP_RECENT: usize = 200;
const SHOW_RECENT: usize = 100;
const HOME_ROWS: usize = 12;

/// What `Can` says yes to, by the name of the plugin function.
const CAN: &[&str] = &[
    "addMusic",
    "search",
    "playlists",
    "playlist",
    "album",
    "artist",
    "liked",
    "recent",
    "isLiked",
    "like",
    "createPlaylist",
    "renamePlaylist",
    "deletePlaylist",
    "addToPlaylist",
    "removeFromPlaylist",
    "movePlaylistTrack",
    "lyrics",
    "stream",
    "home",
    "browse",
];

/// The files in the listener's folders, safe to use from any thread.
pub struct Local {
    dir: PathBuf,
    catalog: RwLock<Arc<Catalog>>,
    lib: Mutex<Library>,
    scanning: AtomicBool,
    on_change: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    cover_dir: PathBuf,
}

impl Local {
    /// Lists what the last scan found; the folders are not scanned until
    /// [`Local::rescan`].
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        let dir = dir.into();
        let library = library::load(&dir);
        let entries = scan::load_index(&dir, &library.folders);
        let catalog = catalog::build(entries);
        Self {
            catalog: RwLock::new(Arc::new(catalog)),
            lib: Mutex::new(library),
            dir: dir.clone(),
            scanning: AtomicBool::new(false),
            on_change: Mutex::new(None),
            cover_dir: dir.join("covers"),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn folders(&self) -> Vec<String> {
        self.lib.lock().unwrap().folders.clone()
    }

    pub fn track_count(&self) -> usize {
        self.catalog.read().unwrap().len()
    }

    pub fn scanning(&self) -> bool {
        self.scanning.load(Ordering::Relaxed)
    }

    /// Sets what is called after what is listed changes.
    pub fn on_change(&self, callback: impl Fn() + Send + Sync + 'static) {
        *self.on_change.lock().unwrap() = Some(Arc::new(callback));
    }

    fn notify(&self) {
        let callback = self.on_change.lock().unwrap().clone();
        if let Some(callback) = callback {
            callback();
        }
    }

    /// Keeps the folders and scans them.
    pub fn add_folders(&self, paths: &[String]) {
        {
            let mut library = self.lib.lock().unwrap();
            for path in paths {
                if path.is_empty() {
                    continue;
                }
                let abs = clean_path(path);
                if !library.folders.contains(&abs) {
                    library.folders.push(abs);
                }
            }
            let _ = library::save(&self.dir, &library);
        }
        self.rescan();
        self.notify();
    }

    /// Keeps the folders and scans them off the caller's thread.
    pub fn add_folders_async(self: &Arc<Self>, paths: &[String]) {
        {
            let mut library = self.lib.lock().unwrap();
            for path in paths {
                if path.is_empty() {
                    continue;
                }
                let abs = clean_path(path);
                if !library.folders.contains(&abs) {
                    library.folders.push(abs);
                }
            }
            let _ = library::save(&self.dir, &library);
        }
        self.rescan_async();
        self.notify();
    }

    /// Lets a folder go and scans, which takes its tracks away.
    pub fn remove_folder(&self, path: &str) {
        let abs = clean_path(path);
        {
            let mut library = self.lib.lock().unwrap();
            library.folders.retain(|folder| folder != &abs);
            let _ = library::save(&self.dir, &library);
        }
        self.rescan();
        self.notify();
    }

    /// Scans the folders now.
    pub fn rescan(&self) {
        self.scanning.store(true, Ordering::Relaxed);
        self.scan_inner();
        self.scanning.store(false, Ordering::Relaxed);
    }

    /// Scans on a thread of its own, in place of one under way.
    pub fn rescan_async(self: &Arc<Self>) {
        if self.scanning.swap(true, Ordering::SeqCst) {
            return;
        }
        let local = self.clone();
        std::thread::Builder::new()
            .name("local-scan".into())
            .spawn(move || {
                local.scan_inner();
                local.scanning.store(false, Ordering::Release);
            })
            .ok();
    }

    fn scan_inner(&self) {
        let folders = self.folders();
        let previous = self.catalog.read().unwrap().clone();
        let files = scan::walk(&folders);
        let mut current: HashMap<String, Entry> = HashMap::with_capacity(files.len());
        for found in &files {
            let path = found.path.to_string_lossy().to_string();
            if let Some(item) = previous.item_by_path(&path) {
                let entry = &item.entry;
                let cover_kept = entry.cover.is_empty() || Path::new(&entry.cover).is_file();
                if entry.size == found.size && entry.modified == found.modified && cover_kept {
                    current.insert(path, entry.clone());
                    continue;
                }
            }
            current.insert(path, scan::read_entry(found, &self.cover_dir));
        }
        scan::save_index(&self.dir, &current);
        let catalog = catalog::build(current.into_values().collect());
        *self.catalog.write().unwrap() = Arc::new(catalog);
        self.notify();
    }

    fn catalog(&self) -> Arc<Catalog> {
        self.catalog.read().unwrap().clone()
    }

    fn change(
        &self,
        apply: impl FnOnce(&mut Library) -> SourceResult<()>,
        notify: bool,
    ) -> SourceResult<()> {
        let mut library = self.lib.lock().unwrap();
        apply(&mut library)?;
        let saved = library::save(&self.dir, &library).map_err(SourceError::message);
        drop(library);
        if notify {
            self.notify();
        }
        saved
    }

    fn change_playlist(
        &self,
        id: &str,
        apply: impl FnOnce(&mut PlaylistData) -> SourceResult<()>,
    ) -> SourceResult<()> {
        self.change(
            |library| {
                let playlist = library
                    .playlist_mut(id)
                    .ok_or_else(|| no_playlist(id))?;
                apply(playlist)
            },
            true,
        )
    }

    fn public_playlist(&self, playlist: &PlaylistData, catalog: &Catalog) -> Playlist {
        let mut out = Playlist {
            id: playlist.id.clone(),
            name: playlist.name.clone(),
            mine: true,
            ..Playlist::default()
        };
        for id in &playlist.tracks {
            let Some(item) = catalog.item(id) else {
                continue;
            };
            out.track_count += 1;
            if out.image_url.is_none() && !item.image_url.is_empty() {
                out.image_url = Some(item.image_url.clone());
            }
        }
        out
    }
}

fn clean_path(path: &str) -> String {
    std::path::absolute(path)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| path.to_string())
}

fn no_playlist(id: &str) -> SourceError {
    SourceError::message(format!("no playlist {id:?}"))
}

fn tokens(query: &str) -> Vec<String> {
    query
        .to_lowercase()
        .split_whitespace()
        .map(|s| s.to_string())
        .collect()
}

fn matches(text: &str, words: &[String]) -> bool {
    words.iter().all(|word| text.contains(word))
}

fn page_of<T: Clone>(all: &[T], offset: i64) -> (Vec<T>, bool) {
    let offset = offset.max(0) as usize;
    let offset = offset.min(all.len());
    let end = (offset + PAGE_SIZE).min(all.len());
    (all[offset..end].to_vec(), end < all.len())
}

impl Source for Local {
    fn info(&self) -> Info {
        Info {
            id: ID.to_string(),
            name: "Local Files".to_string(),
            playback: Playback::Stream,
            navigation: vec![
                NavItem {
                    builtin: Some("home".into()),
                    ..NavItem::default()
                },
                NavItem {
                    title: "Songs".into(),
                    page: Some("songs".into()),
                    icon: Some("note".into()),
                    ..NavItem::default()
                },
                NavItem {
                    title: "Albums".into(),
                    page: Some("albums".into()),
                    icon: Some("album".into()),
                    ..NavItem::default()
                },
                NavItem {
                    title: "Artists".into(),
                    page: Some("artists".into()),
                    icon: Some("artist".into()),
                    ..NavItem::default()
                },
                NavItem {
                    builtin: Some("liked".into()),
                    ..NavItem::default()
                },
            ],
            ..Info::default()
        }
    }

    fn can(&self, what: &str) -> bool {
        CAN.contains(&what)
    }

    fn setting(&self, _key: &str) -> String {
        String::new()
    }

    fn set_setting(&self, _key: &str, _value: &str) -> SourceResult<()> {
        Ok(())
    }

    fn add_music(self: Arc<Self>) -> SourceResult<bool> {
        let folders = jiyin_platform::pick_folders();
        if folders.is_empty() {
            return Ok(false);
        }
        self.add_folders_async(&folders);
        Ok(true)
    }

    fn scanning(&self) -> bool {
        Local::scanning(self)
    }

    fn search(&self, query: &str, kind: SearchKind, offset: i64) -> SourceResult<SearchResult> {
        let words = tokens(query);
        let catalog = self.catalog();
        let mut result = SearchResult::default();
        match kind {
            SearchKind::Tracks => {
                let found: Vec<usize> = catalog
                    .items
                    .iter()
                    .enumerate()
                    .filter(|(_, item)| matches(&item.search, &words))
                    .map(|(index, _)| index)
                    .collect();
                let (page, more) = page_of(&found, offset);
                result.tracks = catalog.public_tracks(&page);
                result.more = more;
            }
            SearchKind::Albums => {
                let found: Vec<usize> = catalog
                    .albums
                    .iter()
                    .enumerate()
                    .filter(|(_, album)| matches(&album.album.name.to_lowercase(), &words))
                    .map(|(index, _)| index)
                    .collect();
                let (page, more) = page_of(&found, offset);
                result.albums = catalog.public_albums(&page);
                result.more = more;
            }
            SearchKind::Artists => {
                let found: Vec<_> = catalog
                    .artists
                    .iter()
                    .filter(|artist| matches(&artist.artist.name.to_lowercase(), &words))
                    .map(|artist| artist.artist.clone())
                    .collect();
                let (page, more) = page_of(&found, offset);
                result.artists = page;
                result.more = more;
            }
            SearchKind::Playlists => {
                let found: Vec<Playlist> = self
                    .playlists()?
                    .into_iter()
                    .filter(|playlist| matches(&playlist.name.to_lowercase(), &words))
                    .collect();
                let (page, more) = page_of(&found, offset);
                result.playlists = page;
                result.more = more;
            }
            SearchKind::Shows => {}
        }
        Ok(result)
    }

    fn playlists(&self) -> SourceResult<Vec<Playlist>> {
        let catalog = self.catalog();
        let library = self.lib.lock().unwrap();
        Ok(library
            .playlists
            .iter()
            .map(|playlist| self.public_playlist(playlist, &catalog))
            .collect())
    }

    fn playlist(&self, id: &str) -> SourceResult<Playlist> {
        let catalog = self.catalog();
        let library = self.lib.lock().unwrap();
        let playlist = library.playlist(id).ok_or_else(|| no_playlist(id))?;
        let mut out = self.public_playlist(playlist, &catalog);
        out.tracks = catalog.resolve(&playlist.tracks);
        Ok(out)
    }

    fn album(&self, id: &str) -> SourceResult<AlbumPage> {
        let catalog = self.catalog();
        let album = catalog
            .album(id)
            .ok_or_else(|| SourceError::message(format!("no album {id:?}")))?;
        let index = catalog
            .albums
            .iter()
            .position(|a| a.album.id == id)
            .unwrap_or(0);
        Ok(AlbumPage {
            album: catalog.public_album(index),
            tracks: catalog.public_tracks(&album.items),
        })
    }

    fn artist(&self, id: &str) -> SourceResult<ArtistPage> {
        let catalog = self.catalog();
        let artist = catalog
            .artist(id)
            .ok_or_else(|| SourceError::message(format!("no artist {id:?}")))?;
        Ok(ArtistPage {
            artist: artist.artist.clone(),
            tracks: catalog.public_tracks(&artist.items),
            albums: catalog.public_albums(&artist.albums),
        })
    }

    fn liked(&self, offset: i64) -> SourceResult<Page> {
        let catalog = self.catalog();
        let likes = self.lib.lock().unwrap().likes.clone();
        let (tracks, more) = page_of(&catalog.resolve(&likes), offset);
        Ok(Page { tracks, more })
    }

    fn recent(&self) -> SourceResult<Vec<Track>> {
        let catalog = self.catalog();
        let ids = self.lib.lock().unwrap().recent.clone();
        let mut tracks = catalog.resolve(&ids);
        tracks.truncate(SHOW_RECENT);
        Ok(tracks)
    }

    fn home(&self) -> SourceResult<Browse> {
        let catalog = self.catalog();
        let playlists = self.playlists()?;
        if catalog.is_empty() && playlists.is_empty() {
            return Ok(Browse::default());
        }
        let mut recent = self.recent()?;
        recent.truncate(HOME_ROWS);
        let mut sections = Vec::new();
        if !recent.is_empty() {
            sections.push(Section {
                title: Some("Recently Played".into()),
                tracks: recent.clone(),
                ..Section::default()
            });
        }
        if !catalog.albums.is_empty() {
            let albums: Vec<usize> = (0..catalog.albums.len().min(HOME_ROWS)).collect();
            sections.push(Section {
                title: Some("Albums".into()),
                albums: catalog.public_albums(&albums),
                more_page: Some("albums".into()),
                ..Section::default()
            });
        }
        if !playlists.is_empty() {
            sections.push(Section {
                title: Some("Playlists".into()),
                playlists,
                ..Section::default()
            });
        }
        if recent.is_empty() && !catalog.is_empty() {
            let mut added: Vec<usize> = (0..catalog.items.len()).collect();
            added.sort_by(|a, b| catalog.items[*b].entry.modified.cmp(&catalog.items[*a].entry.modified));
            added.truncate(HOME_ROWS);
            sections.push(Section {
                title: Some("Songs".into()),
                tracks: catalog.public_tracks(&added),
                more_page: Some("songs".into()),
                ..Section::default()
            });
        }
        Ok(Browse {
            sections,
            ..Browse::default()
        })
    }

    fn browse(&self, page: &str) -> SourceResult<Browse> {
        let catalog = self.catalog();
        match page {
            "songs" => Ok(Browse {
                title: Some("Songs".into()),
                subtitle: Some(song_count(catalog.items.len())),
                sections: vec![Section {
                    tracks: catalog.public_tracks(&(0..catalog.items.len()).collect::<Vec<_>>()),
                    ..Section::default()
                }],
                ..Browse::default()
            }),
            "albums" => Ok(Browse {
                title: Some("Albums".into()),
                sections: vec![Section {
                    albums: catalog.public_albums(&(0..catalog.albums.len()).collect::<Vec<_>>()),
                    ..Section::default()
                }],
                ..Browse::default()
            }),
            "artists" => Ok(Browse {
                title: Some("Artists".into()),
                sections: vec![Section {
                    artists: catalog
                        .artists
                        .iter()
                        .map(|a| a.artist.clone())
                        .collect(),
                    ..Section::default()
                }],
                ..Browse::default()
            }),
            _ => Err(SourceError::message(format!("no page {page:?}"))),
        }
    }

    fn is_liked(&self, ids: &[String]) -> SourceResult<HashMap<String, bool>> {
        let likes: HashSet<String> = self.lib.lock().unwrap().likes.iter().cloned().collect();
        Ok(ids
            .iter()
            .map(|id| (id.clone(), likes.contains(id)))
            .collect())
    }

    fn like(&self, id: &str, on: bool) -> SourceResult<()> {
        self.change(
            |library| {
                let at = library.likes.iter().position(|like| like == id);
                match (on, at) {
                    (true, None) => library.likes.insert(0, id.to_string()),
                    (false, Some(at)) => {
                        library.likes.remove(at);
                    }
                    _ => {}
                }
                Ok(())
            },
            true,
        )
    }

    fn create_playlist(&self, name: &str) -> SourceResult<Playlist> {
        let id = new_id();
        self.change(
            |library| {
                library.playlists.push(PlaylistData {
                    id: id.clone(),
                    name: name.to_string(),
                    tracks: Vec::new(),
                });
                Ok(())
            },
            true,
        )?;
        Ok(Playlist {
            id,
            name: name.to_string(),
            mine: true,
            ..Playlist::default()
        })
    }

    fn rename_playlist(&self, id: &str, name: &str) -> SourceResult<()> {
        let name = name.to_string();
        self.change_playlist(id, move |playlist| {
            playlist.name = name;
            Ok(())
        })
    }

    fn delete_playlist(&self, id: &str) -> SourceResult<()> {
        self.change(
            |library| {
                let at = library
                    .playlists
                    .iter()
                    .position(|playlist| playlist.id == id)
                    .ok_or_else(|| no_playlist(id))?;
                library.playlists.remove(at);
                Ok(())
            },
            true,
        )
    }

    fn add_to_playlist(&self, id: &str, track_ids: &[String]) -> SourceResult<()> {
        let track_ids = track_ids.to_vec();
        self.change_playlist(id, move |playlist| {
            for track in track_ids {
                if !playlist.tracks.contains(&track) {
                    playlist.tracks.push(track);
                }
            }
            Ok(())
        })
    }

    fn remove_from_playlist(&self, id: &str, track_ids: &[String]) -> SourceResult<()> {
        let track_ids = track_ids.to_vec();
        self.change_playlist(id, move |playlist| {
            playlist.tracks.retain(|track| !track_ids.contains(track));
            Ok(())
        })
    }

    fn move_playlist_track(&self, id: &str, from: i64, to: i64) -> SourceResult<()> {
        let catalog = self.catalog();
        self.change_playlist(id, move |playlist| {
            let listed: Vec<usize> = playlist
                .tracks
                .iter()
                .enumerate()
                .filter(|(_, track)| catalog.item(track).is_some())
                .map(|(index, _)| index)
                .collect();
            let n = listed.len() as i64;
            if from < 0 || from >= n || to < 0 || to >= n {
                return Err(SourceError::message(format!(
                    "no track at {from} or {to} of {n}"
                )));
            }
            let from = listed[from as usize];
            let to = listed[to as usize];
            let track = playlist.tracks.remove(from);
            playlist.tracks.insert(to, track);
            Ok(())
        })
    }

    fn lyrics(&self, id: &str) -> SourceResult<jiyin_core::Lyrics> {
        let catalog = self.catalog();
        let item = catalog
            .item(id)
            .ok_or_else(|| SourceError::unavailable("not in the library any more"))?;
        let path = Path::new(&item.entry.path);
        let base = path.with_extension("");
        for ext in ["lrc", "LRC"] {
            let candidate = base.with_extension(ext);
            if let Ok(text) = std::fs::read(&candidate) {
                let text = String::from_utf8_lossy(&text);
                let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
                return Ok(jiyin_core::Lyrics {
                    lrc: Some(text.to_string()),
                    ..jiyin_core::Lyrics::default()
                });
            }
        }
        if let Some(tags) = scan::read_tags(path) {
            if lrc_time().is_match(&tags.lyrics) {
                return Ok(jiyin_core::Lyrics {
                    lrc: Some(tags.lyrics),
                    ..jiyin_core::Lyrics::default()
                });
            }
        }
        Ok(jiyin_core::Lyrics::default())
    }

    fn stream(&self, id: &str, _quality: &str) -> SourceResult<Stream> {
        let catalog = self.catalog();
        let item = catalog
            .item(id)
            .ok_or_else(|| SourceError::unavailable("not in the library any more"))?;
        let path = Path::new(&item.entry.path);
        let meta = std::fs::metadata(path)
            .map_err(|_| SourceError::unavailable("the file is gone"))?;
        if !meta.is_file() {
            return Err(SourceError::unavailable("the file is gone"));
        }
        let kind = scan::file_type(path);
        let quality = match kind {
            "flac" | "wav" => "lossless",
            _ => "high",
        };
        Ok(Stream {
            url: jiyin_core::file_url(path),
            kind: kind.to_string(),
            quality: Some(quality.to_string()),
            size: meta.len() as i64,
            gain: item.entry.gain,
            peak: item.entry.peak,
            ..Stream::default()
        })
    }
}

impl Local {
    fn record_played(&self, track: Track) {
        if track.id.is_empty() {
            return;
        }
        let _ = self.change(
            |library| {
                library.recent.retain(|id| id != &track.id);
                library.recent.insert(0, track.id.clone());
                library.recent.truncate(KEEP_RECENT);
                Ok(())
            },
            true,
        );
    }
}

impl Recorder for Local {
    fn played(&self, track: Track) {
        self.record_played(track);
    }
}

fn lrc_time() -> &'static Regex {
    static LRC: OnceLock<Regex> = OnceLock::new();
    LRC.get_or_init(|| Regex::new(r"\[\d+:\d{2}").expect("lrc time"))
}

fn song_count(count: usize) -> String {
    if count == 1 {
        "1 song".to_string()
    } else {
        format!("{count} songs")
    }
}

fn new_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    make_id(
        "playlist",
        &format!("{nanos}\u{0}{}", std::process::id()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_clamped() {
        let all: Vec<i32> = (0..250).collect();
        let (page, more) = page_of(&all, 0);
        assert_eq!(page.len(), 200);
        assert!(more);
        let (page, more) = page_of(&all, 200);
        assert_eq!(page.len(), 50);
        assert!(!more);
        let (page, _) = page_of(&all, 9999);
        assert!(page.is_empty());
    }

    #[test]
    fn playlists_live_in_the_library() {
        let dir = std::env::temp_dir().join(format!("jiyin-local-{}", std::process::id()));
        let local = Local::new(&dir);
        let playlist = local.create_playlist("Mix").unwrap();
        assert_eq!(local.playlists().unwrap().len(), 1);
        local.rename_playlist(&playlist.id, "Mix 2").unwrap();
        assert_eq!(local.playlist(&playlist.id).unwrap().name, "Mix 2");
        local.delete_playlist(&playlist.id).unwrap();
        assert!(local.playlists().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scans_folders_and_answers_files() {
        let root = std::env::temp_dir().join(format!("jiyin-local-scan-{}", std::process::id()));
        let music = root.join("music");
        let data = root.join("data");
        std::fs::create_dir_all(&music).unwrap();
        std::fs::write(music.join("Artist - Song.mp3"), vec![0u8; 64]).unwrap();
        std::fs::write(music.join("Other.flac"), vec![0u8; 64]).unwrap();
        std::fs::write(
            music.join("cover.jpg"),
            [0xff, 0xd8, 0xff, 0xe0, 0, 0, 0, 0, 0, 0, 0, 0],
        )
        .unwrap();
        std::fs::write(music.join("Artist - Song.lrc"), "[00:01.00]hello").unwrap();

        let local = Local::new(&data);
        local.add_folders(&[music.to_string_lossy().to_string()]);
        assert_eq!(local.track_count(), 2);

        let songs = local.browse("songs").unwrap();
        let tracks = &songs.sections[0].tracks;
        let song = tracks
            .iter()
            .find(|track| track.name == "Song")
            .expect("the named song");
        assert_eq!(song.artists[0].name, "Artist");
        assert!(song.album.image_url.as_deref().unwrap_or("").contains("cover.jpg"));

        let stream = local.stream(&song.id, "high").unwrap();
        assert!(stream.url.starts_with("file://"));
        assert_eq!(stream.kind, "mp3");
        assert_eq!(stream.size, 64);

        let lyrics = local.lyrics(&song.id).unwrap();
        assert_eq!(lyrics.lrc.as_deref(), Some("[00:01.00]hello"));

        local.like(&song.id, true).unwrap();
        assert_eq!(local.liked(0).unwrap().tracks.len(), 1);

        let _ = std::fs::remove_dir_all(&root);
    }
}
