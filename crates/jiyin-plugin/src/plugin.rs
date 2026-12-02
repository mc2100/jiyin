//! A plugin as a source: what it says of itself, what it exports, and the
//! settings and storage the listener and the plugin keep between runs.

use crate::headers::{headers_for, RequestHeaders};
use crate::install::Origin;
use crate::lang;
use crate::manifest::{Manifest, Permissions};
use crate::runtime::Worker;
use crate::version::NeedsNewerApp;
use jiyin_core::{Info, SignInPrompt, Source, SourceError};
use regex::Regex;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Duration;

const CALL_TIMEOUT: Duration = Duration::from_secs(30);
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// What a plugin calls `signInPrompt` with, kept until the app shows it.
pub type PromptFn = Arc<dyn Fn(SignInPrompt) + Send + Sync>;
pub type OpenUrlFn = Arc<dyn Fn(String) -> Result<(), String> + Send + Sync>;
pub type WebSignInFn = Arc<dyn Fn(WebSignIn) -> Result<String, String> + Send + Sync>;

pub(crate) static APP_VERSION: RwLock<String> = RwLock::new(String::new());
pub(crate) static OPEN_URL: RwLock<Option<OpenUrlFn>> = RwLock::new(None);
pub(crate) static WEB_SIGN_IN: RwLock<Option<WebSignInFn>> = RwLock::new(None);

pub(crate) fn app_version() -> String {
    APP_VERSION.read().unwrap().clone()
}

/// A sign-in on a page the app shows, in a window of its own, as
/// `host.webSignIn` asks for one.
#[derive(Debug, Clone, Default)]
pub struct WebSignIn {
    pub plugin: String,
    pub name: String,
    /// The page to sign in on.
    pub url: String,
    /// Where the cookies are for.
    pub cookies_of: String,
    /// The cookies that say the listener signed in.
    pub until: Vec<String>,
    pub user_agent: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum PluginError {
    #[error("{0}")]
    Message(String),
    #[error(transparent)]
    NeedsNewerApp(#[from] NeedsNewerApp),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// What a plugin and its host share: settings, storage and what the listener
/// allowed. The runtime thread and the app both reach it.
pub struct Shared {
    pub data_dir: PathBuf,
    pub permissions: Permissions,
    pub request_headers: Vec<RequestHeaders>,
    pub settings: BTreeMap<String, String>,
    pub storage: BTreeMap<String, Value>,
    pub granted: bool,
    pub locales: Arc<HashMap<String, HashMap<String, String>>>,
    pub prompt: Option<PromptFn>,
}

/// A music source written in JavaScript.
pub struct Plugin {
    manifest: Manifest,
    dir: PathBuf,
    data: PathBuf,
    exports: Arc<BTreeSet<String>>,
    locales: Arc<HashMap<String, HashMap<String, String>>>,
    shared: Arc<Mutex<Shared>>,
    worker: Mutex<Option<Worker>>,
}

impl std::fmt::Debug for Plugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Plugin")
            .field("id", &self.manifest.info.id)
            .field("dir", &self.dir)
            .field("exports", &self.exports)
            .finish()
    }
}

impl Plugin {
    /// Reads and compiles the plugin in `dir`, keeping its data in `data_dir`,
    /// without running it.
    pub fn load(dir: impl AsRef<Path>, data_dir: impl AsRef<Path>) -> Result<Self, PluginError> {
        let dir = dir.as_ref().to_path_buf();
        let text = std::fs::read(dir.join("plugin.json"))?;
        let mut manifest: Manifest = serde_json::from_slice(&text)
            .map_err(|e| PluginError::Message(format!("{}: {e}", dir.display())))?;
        if let Some(min) = manifest
            .min_app_version
            .clone()
            .filter(|v| !v.is_empty())
        {
            if crate::version::version_numbers(&min).is_none() {
                return Err(PluginError::Message(format!(
                    "{}: minAppVersion isn't a version such as 0.1.8: {min:?}",
                    dir.display()
                )));
            }
            let app = app_version();
            if crate::version::version_numbers(&app).is_some()
                && crate::version::is_newer(&min, &app)
            {
                return Err(PluginError::NeedsNewerApp(NeedsNewerApp {
                    plugin: manifest.info.name.clone(),
                    version: min,
                }));
            }
        }
        manifest
            .normalize(&dir, &app_version())
            .map_err(PluginError::Message)?;

        let main_path = dir.join(&manifest.main);
        let source = std::fs::read_to_string(&main_path)?;
        if manifest.main.to_ascii_lowercase().ends_with(".ts") {
            return Err(PluginError::Message(format!(
                "{}: TypeScript plugins aren't supported yet; ship its JavaScript",
                main_path.display()
            )));
        }
        compile_only(&source, main_path.to_string_lossy().as_ref())
            .map_err(|e| PluginError::Message(format!("{}: {e}", main_path.display())))?;
        let exports = Arc::new(exports_from_source(&source));
        let locales = Arc::new(read_locales(&dir)?);

        let data = data_dir.as_ref().join(&manifest.info.id);
        std::fs::create_dir_all(&data)?;
        let settings: BTreeMap<String, String> =
            read_json(&data.join("settings.json")).unwrap_or_default();
        let storage: BTreeMap<String, Value> =
            read_json(&data.join("storage.json")).unwrap_or_default();
        let granted: bool = read_json(&data.join("granted.json")).unwrap_or(false);

        let shared = Arc::new(Mutex::new(Shared {
            data_dir: data.clone(),
            permissions: manifest.permissions.clone(),
            request_headers: manifest.request_headers.clone(),
            settings,
            storage,
            granted,
            locales: locales.clone(),
            prompt: None,
        }));
        Ok(Self {
            manifest,
            dir,
            data,
            exports,
            locales,
            shared,
            worker: Mutex::new(None),
        })
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn data_dir(&self) -> &Path {
        &self.data
    }

    pub fn origin(&self) -> Option<Origin> {
        crate::install::read_origin(&self.dir)
    }

    pub fn exports(&self) -> &BTreeSet<String> {
        &self.exports
    }

    pub fn permissions(&self) -> Permissions {
        self.manifest.permissions.clone()
    }

    pub fn granted(&self) -> bool {
        self.shared.lock().unwrap().granted
    }

    /// Lets the plugin start programs, or stops it, keeping the choice. The
    /// plugin starts over for it: what it can reach depends on it.
    pub fn grant(&self, on: bool) -> Result<(), PluginError> {
        {
            let mut shared = self.shared.lock().unwrap();
            shared.granted = on;
        }
        self.close();
        write_json(&self.data, "granted.json", &on)?;
        Ok(())
    }

    /// Stops the plugin, and the programs it started.
    pub fn close(&self) {
        let worker = self.worker.lock().unwrap().take();
        drop(worker);
    }

    /// Says what to do with what the plugin wants shown as it signs in.
    pub fn on_sign_in_prompt(&self, show: impl Fn(SignInPrompt) + Send + Sync + 'static) {
        self.shared.lock().unwrap().prompt = Some(Arc::new(show));
    }

    /// The headers to fetch a URL with, of what the manifest's requestHeaders
    /// give for `kind`.
    pub fn headers_for(&self, url: &url::Url, kind: &str) -> Option<HashMap<String, String>> {
        let shared = self.shared.lock().unwrap();
        headers_for(
            &self.manifest.request_headers,
            &self.manifest.permissions,
            &shared.settings,
            &shared.storage,
            url,
            kind,
        )
    }

    fn ensure_worker(&self) -> Result<(), SourceError> {
        let mut worker = self.worker.lock().unwrap();
        if worker.is_some() {
            return Ok(());
        }
        let spawned = Worker::spawn(
            self.manifest.clone(),
            self.dir.clone(),
            self.data.clone(),
            self.shared.clone(),
            self.exports.clone(),
        )
        .map_err(SourceError::message)?;
        *worker = Some(spawned);
        Ok(())
    }

    /// Calls an export with JSON parameters and answers its JSON, for tools and
    /// tests, as the views see it.
    pub fn call_export(&self, method: &str, params: Option<Value>) -> Result<String, SourceError> {
        self.call_json(method, params)
    }

    fn call_json(&self, method: &str, params: Option<Value>) -> Result<String, SourceError> {        if !self.exports.contains(method) {
            return Err(SourceError::unsupported(method));
        }
        self.ensure_worker()?;
        let encoded = match params {
            Some(value) => Some(serde_json::to_string(&value).map_err(|e| {
                SourceError::message(format!("can't encode what {method} takes: {e}"))
            })?),
            None => None,
        };
        let worker = self.worker.lock().unwrap().clone();
        let Some(worker) = worker else {
            return Err(SourceError::message("the plugin stopped; try again"));
        };
        match worker.call(method, encoded, CALL_TIMEOUT) {
            Ok(json) => Ok(json),
            Err(err) => {
                if err.to_string().contains("in time") {
                    self.close();
                }
                Err(err)
            }
        }
    }

    fn call<T: DeserializeOwned>(&self, method: &str, params: Option<Value>) -> Result<T, SourceError> {
        let json = self.call_json(method, params)?;
        serde_json::from_str(&json)
            .map_err(|e| SourceError::message(format!("{method} answered what doesn't fit: {e}")))
    }

    fn call_none(&self, method: &str, params: Option<Value>) -> Result<(), SourceError> {
        self.call_json(method, params).map(|_| ())
    }

    fn call_sign_in(&self, method: &str, params: Option<Value>) -> Result<String, SourceError> {
        if !self.exports.contains(method) {
            return Err(SourceError::unsupported(method));
        }
        self.ensure_worker()?;
        let encoded = match params {
            Some(value) => Some(serde_json::to_string(&value).map_err(|e| {
                SourceError::message(format!("can't encode what {method} takes: {e}"))
            })?),
            None => None,
        };
        let worker = self.worker.lock().unwrap().clone();
        let Some(worker) = worker else {
            return Err(SourceError::message("the plugin stopped; try again"));
        };
        match worker.call(method, encoded, SIGN_IN_TIMEOUT) {
            Ok(json) => Ok(json),
            Err(err) => {
                self.close();
                Err(err)
            }
        }
    }
}

impl Plugin {
    fn stamp(&self, tracks: &mut [jiyin_core::Track]) {
        for track in tracks {
            track.source = Some(self.manifest.info.id.clone());
        }
    }

    fn stamp_browse(&self, browse: &mut jiyin_core::Browse) {
        for section in &mut browse.sections {
            self.stamp(&mut section.tracks);
            for playlist in &mut section.playlists {
                self.stamp(&mut playlist.tracks);
            }
        }
    }
}

impl Source for Plugin {
    fn info(&self) -> Info {
        let mut info = self.manifest.info.clone();
        if self.locales.get(&lang::language()).is_none() {
            return info;
        }
        info.name = self.t(&info.name);
        for setting in &mut info.settings {
            setting.label = self.t(&setting.label);
            if let Some(help) = &setting.help {
                setting.help = Some(self.t(help));
            }
            for option in &mut setting.options {
                option.label = self.t(&option.label);
            }
        }
        for item in &mut info.navigation {
            item.title = self.t(&item.title);
        }
        info
    }

    fn can(&self, what: &str) -> bool {
        self.exports.contains(what)
    }

    fn setting(&self, key: &str) -> String {
        self.shared
            .lock()
            .unwrap()
            .settings
            .get(key)
            .cloned()
            .unwrap_or_default()
    }

    fn set_setting(&self, key: &str, value: &str) -> Result<(), SourceError> {
        {
            let mut shared = self.shared.lock().unwrap();
            shared
                .settings
                .insert(key.to_string(), value.to_string());
            let snapshot = shared.settings.clone();
            let data = shared.data_dir.clone();
            drop(shared);
            write_json(&data, "settings.json", &snapshot)
                .map_err(|e| SourceError::message(e.to_string()))?;
        }
        if self.exports.contains("setSetting") && self.worker.lock().unwrap().is_some() {
            self.call_none(
                "setSetting",
                Some(serde_json::json!({"key": key, "value": value})),
            )?;
        }
        Ok(())
    }

    fn sign_in(&self) -> Result<jiyin_core::Account, SourceError> {
        let json = self.call_sign_in("signIn", None)?;
        serde_json::from_str(&json)
            .map_err(|e| SourceError::message(format!("signIn answered what doesn't fit: {e}")))
    }

    fn sign_out(&self) -> Result<(), SourceError> {
        self.call_none("signOut", None)
    }

    fn account(&self) -> Result<Option<jiyin_core::Account>, SourceError> {
        self.call("account", None)
    }

    fn search(
        &self,
        query: &str,
        kind: jiyin_core::SearchKind,
        offset: i64,
    ) -> Result<jiyin_core::SearchResult, SourceError> {
        let mut result: jiyin_core::SearchResult = self.call(
            "search",
            Some(serde_json::json!({"query": query, "kind": kind.as_str(), "offset": offset})),
        )?;
        self.stamp(&mut result.tracks);
        for playlist in &mut result.playlists {
            self.stamp(&mut playlist.tracks);
        }
        Ok(result)
    }

    fn suggest(&self, query: &str) -> Result<Vec<String>, SourceError> {
        self.call("suggest", Some(serde_json::json!({"query": query})))
    }

    fn playlists(&self) -> Result<Vec<jiyin_core::Playlist>, SourceError> {
        let mut playlists: Vec<jiyin_core::Playlist> = self.call("playlists", None)?;
        for playlist in &mut playlists {
            self.stamp(&mut playlist.tracks);
        }
        Ok(playlists)
    }

    fn playlist(&self, id: &str) -> Result<jiyin_core::Playlist, SourceError> {
        let mut playlist: jiyin_core::Playlist = self.call("playlist", Some(serde_json::json!({"id": id})))?;
        self.stamp(&mut playlist.tracks);
        Ok(playlist)
    }

    fn album(&self, id: &str) -> Result<jiyin_core::AlbumPage, SourceError> {
        let mut page: jiyin_core::AlbumPage = self.call("album", Some(serde_json::json!({"id": id})))?;
        self.stamp(&mut page.tracks);
        Ok(page)
    }

    fn artist(&self, id: &str) -> Result<jiyin_core::ArtistPage, SourceError> {
        let mut page: jiyin_core::ArtistPage = self.call("artist", Some(serde_json::json!({"id": id})))?;
        self.stamp(&mut page.tracks);
        Ok(page)
    }

    fn liked(&self, offset: i64) -> Result<jiyin_core::Page, SourceError> {
        let mut page: jiyin_core::Page = self.call("liked", Some(serde_json::json!({"offset": offset})))?;
        self.stamp(&mut page.tracks);
        Ok(page)
    }

    fn recent(&self) -> Result<Vec<jiyin_core::Track>, SourceError> {
        let mut tracks: Vec<jiyin_core::Track> = self.call("recent", None)?;
        self.stamp(&mut tracks);
        Ok(tracks)
    }

    fn home(&self) -> Result<jiyin_core::Browse, SourceError> {
        let mut browse: jiyin_core::Browse = self.call("home", None)?;
        self.stamp_browse(&mut browse);
        Ok(browse)
    }

    fn browse(&self, page: &str) -> Result<jiyin_core::Browse, SourceError> {
        let mut browse: jiyin_core::Browse = self.call("browse", Some(serde_json::json!({"page": page})))?;
        self.stamp_browse(&mut browse);
        Ok(browse)
    }

    fn is_liked(&self, ids: &[String]) -> Result<HashMap<String, bool>, SourceError> {
        self.call("isLiked", Some(serde_json::json!({"ids": ids})))
    }

    fn like(&self, id: &str, on: bool) -> Result<(), SourceError> {
        self.call_none("like", Some(serde_json::json!({"id": id, "on": on})))
    }

    fn like_episode(&self, id: &str, on: bool) -> Result<(), SourceError> {
        self.call_none("likeEpisode", Some(serde_json::json!({"id": id, "on": on})))
    }

    fn create_playlist(&self, name: &str) -> Result<jiyin_core::Playlist, SourceError> {
        self.call("createPlaylist", Some(serde_json::json!({"name": name})))
    }

    fn rename_playlist(&self, id: &str, name: &str) -> Result<(), SourceError> {
        self.call_none(
            "renamePlaylist",
            Some(serde_json::json!({"id": id, "name": name})),
        )
    }

    fn delete_playlist(&self, id: &str) -> Result<(), SourceError> {
        self.call_none("deletePlaylist", Some(serde_json::json!({"id": id})))
    }

    fn add_to_playlist(&self, id: &str, track_ids: &[String]) -> Result<(), SourceError> {
        self.call_none(
            "addToPlaylist",
            Some(serde_json::json!({"id": id, "trackIds": track_ids})),
        )
    }

    fn remove_from_playlist(&self, id: &str, track_ids: &[String]) -> Result<(), SourceError> {
        self.call_none(
            "removeFromPlaylist",
            Some(serde_json::json!({"id": id, "trackIds": track_ids})),
        )
    }

    fn move_playlist_track(&self, id: &str, from: i64, to: i64) -> Result<(), SourceError> {
        self.call_none(
            "movePlaylistTrack",
            Some(serde_json::json!({"id": id, "from": from, "to": to})),
        )
    }

    fn save_playlist(&self, id: &str, on: bool) -> Result<(), SourceError> {
        self.call_none("savePlaylist", Some(serde_json::json!({"id": id, "on": on})))
    }

    fn follow_artist(&self, id: &str, on: bool) -> Result<(), SourceError> {
        self.call_none("followArtist", Some(serde_json::json!({"id": id, "on": on})))
    }

    fn save_album(&self, id: &str, on: bool) -> Result<(), SourceError> {
        self.call_none("saveAlbum", Some(serde_json::json!({"id": id, "on": on})))
    }

    fn saved_albums(&self, offset: i64) -> Result<jiyin_core::AlbumList, SourceError> {
        self.call("savedAlbums", Some(serde_json::json!({"offset": offset})))
    }

    fn shows(&self) -> Result<Vec<jiyin_core::Show>, SourceError> {
        self.call("shows", None)
    }

    fn show(&self, id: &str, offset: i64) -> Result<jiyin_core::ShowPage, SourceError> {
        let mut page: jiyin_core::ShowPage =
            self.call("show", Some(serde_json::json!({"id": id, "offset": offset})))?;
        self.stamp(&mut page.episodes);
        Ok(page)
    }

    fn subscribe_show(&self, id: &str, on: bool) -> Result<(), SourceError> {
        self.call_none("subscribeShow", Some(serde_json::json!({"id": id, "on": on})))
    }

    fn stations(&self) -> Result<Vec<jiyin_core::Station>, SourceError> {
        self.call("stations", None)
    }

    fn station_next(&self, id: &str) -> Result<Vec<jiyin_core::Track>, SourceError> {
        let mut tracks: Vec<jiyin_core::Track> =
            self.call("stationNext", Some(serde_json::json!({"id": id})))?;
        self.stamp(&mut tracks);
        Ok(tracks)
    }

    fn comments(&self, track_id: &str, offset: i64) -> Result<jiyin_core::CommentPage, SourceError> {
        self.call(
            "comments",
            Some(serde_json::json!({"trackId": track_id, "offset": offset})),
        )
    }

    fn like_comment(
        &self,
        track_id: &str,
        comment_id: &str,
        on: bool,
    ) -> Result<(), SourceError> {
        self.call_none(
            "likeComment",
            Some(serde_json::json!({"trackId": track_id, "commentId": comment_id, "on": on})),
        )
    }

    fn post_comment(&self, track_id: &str, text: &str) -> Result<jiyin_core::Comment, SourceError> {
        self.call(
            "postComment",
            Some(serde_json::json!({"trackId": track_id, "text": text})),
        )
    }

    fn lyrics(&self, id: &str) -> Result<jiyin_core::Lyrics, SourceError> {
        self.call("lyrics", Some(serde_json::json!({"id": id})))
    }

    fn stream(&self, id: &str, quality: &str) -> Result<jiyin_core::Stream, SourceError> {
        let mut stream: jiyin_core::Stream = self.call(
            "stream",
            Some(serde_json::json!({"id": id, "quality": quality})),
        )?;
        if let Ok(url) = url::Url::parse(&stream.url) {
            for (name, value) in self.headers_for(&url, crate::headers::KIND_AUDIO).unwrap_or_default() {
                stream.headers.entry(name).or_insert(value);
            }
        }
        Ok(stream)
    }

    fn remote_play(&self, ids: &[String], start: i64, position: i64) -> Result<(), SourceError> {
        self.call_none(
            "remotePlay",
            Some(serde_json::json!({"ids": ids, "start": start, "position": position})),
        )
    }

    fn remote_pause(&self) -> Result<(), SourceError> {
        self.call_none("remotePause", None)
    }

    fn remote_resume(&self) -> Result<(), SourceError> {
        self.call_none("remoteResume", None)
    }

    fn remote_seek(&self, position: i64) -> Result<(), SourceError> {
        self.call_none("remoteSeek", Some(serde_json::json!({"position": position})))
    }

    fn remote_volume(&self, percent: i64) -> Result<(), SourceError> {
        self.call_none("remoteVolume", Some(serde_json::json!({"percent": percent})))
    }

    fn remote_state(&self) -> Result<jiyin_core::RemoteState, SourceError> {
        self.call("remoteState", None)
    }

    fn remote_devices(&self) -> Result<Vec<jiyin_core::Device>, SourceError> {
        self.call("remoteDevices", None)
    }

    fn remote_use(&self, device_id: &str) -> Result<(), SourceError> {
        self.call_none("remoteUse", Some(serde_json::json!({"deviceId": device_id})))
    }

    fn played(&self, track: jiyin_core::Track) {
        if self.exports.contains("played") {
            if let Err(err) = self.call_none("played", Some(serde_json::json!({"id": track.id}))) {
                eprintln!("plugin {}: played: {err}", self.manifest.info.id);
            }
        }
    }
}

impl jiyin_core::Recorder for Plugin {
    fn played(&self, track: jiyin_core::Track) {
        if self.exports.contains("played") {
            if let Err(err) = self.call_none("played", Some(serde_json::json!({"id": track.id}))) {
                eprintln!("plugin {}: played: {err}", self.manifest.info.id);
            }
        }
    }
}

impl jiyin_core::Prompter for Plugin {
    fn on_sign_in_prompt(&self, show: Box<dyn Fn(SignInPrompt) + Send + Sync>) {
        self.shared.lock().unwrap().prompt = Some(Arc::from(show));
    }
}

impl Plugin {
    fn t(&self, text: &str) -> String {
        self.locales
            .get(&lang::language())
            .and_then(|texts| texts.get(text))
            .filter(|tr| !tr.is_empty())
            .cloned()
            .unwrap_or_else(|| text.to_string())
    }
}

/// Loads every plugin in the folders of `dir`. One that doesn't load is logged
/// and left out: it shouldn't take the others with it.
pub fn discover(dir: impl AsRef<Path>, data_dir: impl AsRef<Path>) -> Vec<Plugin> {
    let dir = dir.as_ref();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut plugins = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        match Plugin::load(entry.path(), data_dir.as_ref()) {
            Ok(plugin) => plugins.push(plugin),
            Err(err) => eprintln!("plugin: {err}"),
        }
    }
    plugins
}

fn compile_only(source: &str, name: &str) -> Result<(), String> {
    let rt = rquickjs::Runtime::new().map_err(|e| e.to_string())?;
    rt.set_memory_limit(256 << 20);
    let ctx = rquickjs::Context::full(&rt).map_err(|e| e.to_string())?;
    ctx.with(|ctx| {
        rquickjs::Module::declare(ctx.clone(), name.to_string(), source.to_string())
            .map(|_| ())
            .map_err(|e| e.to_string())
    })
}

fn exports_from_source(source: &str) -> BTreeSet<String> {
    static DECLS: OnceLock<Regex> = OnceLock::new();
    static BRACES: OnceLock<Regex> = OnceLock::new();
    let decls = DECLS.get_or_init(|| {
        Regex::new(r"(?m)^\s*export\s+(?:async\s+)?(?:function\s*\*?|const|let|var|class)\s+([A-Za-z_$][A-Za-z0-9_$]*)")
            .expect("export regex")
    });
    let braces = BRACES.get_or_init(|| {
        Regex::new(r"(?m)^\s*export\s*\{([^}]*)\}").expect("export brace regex")
    });
    let mut out = BTreeSet::new();
    for cap in decls.captures_iter(source) {
        out.insert(cap[1].to_string());
    }
    for cap in braces.captures_iter(source) {
        for item in cap[1].split(',') {
            let item = item.trim();
            if item.is_empty() {
                continue;
            }
            let name = item
                .split_whitespace()
                .last()
                .unwrap_or(item)
                .to_string();
            if !name.is_empty() {
                out.insert(name);
            }
        }
    }
    if source.contains("export default") {
        out.insert("default".to_string());
    }
    out
}

fn read_locales(dir: &Path) -> Result<HashMap<String, HashMap<String, String>>, PluginError> {
    let mut locales = HashMap::new();
    for language in lang::LANGUAGES {
        if language == "en" {
            continue;
        }
        let path = dir.join("locales").join(format!("{language}.json"));
        let Ok(text) = std::fs::read(&path) else {
            continue;
        };
        let texts: HashMap<String, String> = serde_json::from_slice(&text)
            .map_err(|e| PluginError::Message(format!("{}: {e}", path.display())))?;
        locales.insert(language.to_string(), texts);
    }
    Ok(locales)
}

fn read_json<T: DeserializeOwned + Default>(path: &Path) -> Option<T> {
    let text = std::fs::read(path).ok()?;
    serde_json::from_slice(&text).ok()
}

fn write_json<T: serde::Serialize>(dir: &Path, name: &str, value: &T) -> Result<(), PluginError> {    std::fs::create_dir_all(dir)?;
    let text = serde_json::to_vec(value).map_err(|e| PluginError::Message(e.to_string()))?;
    let path = dir.join(name);
    let part = dir.join(format!("{name}.part"));
    std::fs::write(&part, text)?;
    std::fs::rename(&part, &path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_exports_a_plugin_has() {
        let source = r#"
            export async function search(p) {}
            export const home = async () => ({});
            async function hidden() {}
            export { hidden as suggested, other }
            export default function () {}
        "#;
        let exports = exports_from_source(source);
        assert!(exports.contains("search"));
        assert!(exports.contains("home"));
        assert!(exports.contains("suggested"));
        assert!(exports.contains("other"));
        assert!(exports.contains("default"));
        assert!(!exports.contains("hidden"));
    }
}
