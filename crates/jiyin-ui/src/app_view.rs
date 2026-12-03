//! The window's state and its content pane: which source is showing, which
//! page, and what the source answered for it.

use crate::settings::{Appearance, Language, Settings};
use crate::{home, i18n, now_playing, player_bar, sidebar, Route, TOP_BAR_HEIGHT};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use jiyin_core::{
    AlbumPage, ArtistPage, Browse, Info, Playlist, SearchKind, SearchResult, Section, Source, Track,
};
use jiyin_player::Player;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// A source's text setting, and the field the listener types it in.
pub(crate) struct SettingInput {
    pub source: usize,
    pub key: String,
    pub input: Entity<InputState>,
}

/// What a source answered for the page showing.
pub(crate) enum PageData {
    Browse(Browse),
    Album(AlbumPage),
    Artist(ArtistPage),
    Playlist(Playlist),
    Search(SearchResult),
}

pub struct AppView {
    pub(crate) sources: Vec<Arc<dyn Source>>,
    /// What each source introduced itself as, asked once rather than every
    /// frame: a plugin translates its name, its navigation and its settings,
    /// which is work the views should not do as they draw.
    pub(crate) infos: Vec<Info>,
    pub(crate) player: Player,
    pub(crate) active: usize,
    pub(crate) route: Route,
    pub(crate) page: Option<PageData>,
    pub(crate) loading: bool,
    /// A source is taking in folders the listener just chose.
    pub(crate) scanning_music: bool,
    pub(crate) error: String,
    /// The pages before this one, the last first.
    history: Vec<Route>,
    /// The pages back left.
    forward: Vec<Route>,
    /// Which of an artist's page lists: their songs, or their albums.
    pub(crate) artist_tab: usize,
    /// The Now Playing page covers the window.
    pub(crate) now_playing: bool,
    /// Which pane it shows beside its cover.
    pub(crate) now_pane: now_playing::NowPane,
    /// Where the words are scrolled, and the line they were brought to.
    pub(crate) now_scroll: ScrollHandle,
    /// The song the words belong to, so a new one starts over.
    pub(crate) now_lyric_track: String,
    /// The line last brought a third of the way down.
    pub(crate) now_lyric_at: Option<usize>,
    /// What is typed in the search field atop the sidebar.
    pub(crate) search: Entity<InputState>,
    _search_subscription: Subscription,
    /// Which ask is the latest, for an older answer not to land.
    pub(crate) generation: u64,
    _ticker: Task<()>,
    /// Where playback is kept, and the text last kept there.
    session_path: PathBuf,
    saved_session: String,
    _session_saver: Task<()>,
    /// The listener's choices, such as how the windows look.
    pub(crate) settings: Settings,
    /// The language the app speaks now: the listener's, or the system's.
    pub(crate) lang: Language,
    /// What the system speaks, as the desktop told the app when it started.
    system_language: &'static str,
    /// The search last made, which the sidebar keeps a way back to.
    pub(crate) last_search: Option<Route>,
    _appearance: Subscription,
    /// The text settings sources asked for.
    pub(crate) setting_inputs: Vec<SettingInput>,
    _setting_inputs: Vec<Subscription>,
    /// Why a setting would not be kept, if one would not.
    pub(crate) settings_error: String,
    /// The settings window, once it is opened, to bring it back rather than
    /// open another.
    settings_window: Option<AnyWindowHandle>,
}

impl AppView {
    pub fn new(
        sources: Vec<Arc<dyn Source>>,
        player: Player,
        data_dir: PathBuf,
        system_language: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // Where playback was left, paused until asked to play again.
        let session_path = data_dir.join("session.json");
        let saved_session = restore_session(&player, &session_path);
        let settings = Settings::load(&data_dir);
        let lang = settings.language.resolved(system_language);
        // Asked once: drawing a page must not reach into a plugin.
        let infos: Vec<Info> = sources.iter().map(|source| source.info()).collect();
        // As the system goes light or dark, so does the app, if it was told
        // to follow it.
        let appearance = cx.observe_window_appearance(window, |view, window, cx| {
            if view.settings.appearance == Appearance::System {
                view.apply_appearance(window, cx);
            }
        });
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n::tr(lang, "Search"))
        });
        let subscription = subscribe_search(&search, window, cx);
        // Every text setting a source asks for gets a field of its own,
        // filled in with what the source has.
        let mut setting_inputs = Vec::new();
        let mut setting_subscriptions = Vec::new();
        for (index, source) in sources.iter().enumerate() {
            for setting in &infos[index].settings {
                let kind = setting.kind.as_deref().unwrap_or("text");
                if kind != "text" && kind != "password" {
                    continue;
                }
                let masked = kind == "password";
                let value = source.setting(&setting.key);
                let placeholder = setting
                    .help
                    .clone()
                    .filter(|help| !help.is_empty())
                    .unwrap_or_else(|| setting.key.clone());
                let input = cx.new(|cx| {
                    let mut state = InputState::new(window, cx)
                        .default_value(value)
                        .placeholder(placeholder);
                    if masked {
                        state.set_masked(true, window, cx);
                    }
                    state
                });
                let key = setting.key.clone();
                setting_subscriptions.push(cx.subscribe_in(
                    &input,
                    window,
                    move |view, state, event, _, cx| {
                        if matches!(
                            event,
                            InputEvent::PressEnter { .. } | InputEvent::Blur
                        ) {
                            let value = state.read(cx).value().to_string();
                            view.save_setting(index, &key, &value, cx);
                        }
                    },
                ));
                setting_inputs.push(SettingInput {
                    source: index,
                    key: setting.key.clone(),
                    input,
                });
            }
        }
        let ticker = cx.spawn(async move |this, cx| {
            // What was drawn last, so a still player does not redraw the
            // window four times a second for nothing.
            let mut drawn: Option<(u64, bool, i32, bool, bool, String)> = None;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let alive = this.update(cx, |view, cx| {
                    let snapshot = view.player.snapshot();
                    let now = (
                        snapshot.position.as_millis() as u64,
                        snapshot.playing,
                        snapshot.at,
                        snapshot.loading,
                        snapshot.ready,
                        snapshot
                            .track
                            .as_ref()
                            .map(|track| track.id.clone())
                            .unwrap_or_default(),
                    );
                    if drawn.as_ref() != Some(&now) {
                        drawn = Some(now);
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        // As MyGo keeps it: a while after playback moved on, and again every
        // while as it plays, in case the app does not get to quit.
        let saver = cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_secs(30))
                .await;
            if this.update(cx, |view, _| view.keep_session()).is_err() {
                break;
            }
        });
        let mut view = Self {
            sources,
            infos,
            player,
            active: 0,
            route: Route::Home,
            page: None,
            loading: false,
            scanning_music: false,
            error: String::new(),
            history: Vec::new(),
            forward: Vec::new(),
            artist_tab: 0,
            now_playing: false,
            now_pane: now_playing::NowPane::default(),
            now_scroll: ScrollHandle::new(),
            now_lyric_track: String::new(),
            now_lyric_at: None,
            search,
            _search_subscription: subscription,
            generation: 0,
            _ticker: ticker,
            session_path,
            saved_session,
            _session_saver: saver,
            settings,
            lang,
            system_language,
            last_search: None,
            _appearance: appearance,
            setting_inputs,
            _setting_inputs: setting_subscriptions,
            settings_error: String::new(),
            settings_window: None,
        };
        view.apply_appearance(window, cx);
        view.load(cx);
        view
    }

    /// Puts the app in the light or the dark the listener chose, or the one
    /// the system is in.
    fn apply_appearance(&self, window: &mut Window, cx: &mut Context<Self>) {
        let system_is_dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let dark = self.settings.appearance.mode(system_is_dark) == ThemeMode::Dark;
        Theme::change(self.settings.appearance.mode(system_is_dark), Some(window), cx);
        // The colors are MyGo's `paletteFor`, not the kit's: the app and the
        // music it shows look like the app it is a copy of.
        Theme::update(cx, |theme| paint_mygo_theme(theme, dark));
    }

    /// The field of a source's text setting, if it has one.
    pub(crate) fn setting_input(&self, source: usize, key: &str) -> Option<&Entity<InputState>> {
        self.setting_inputs
            .iter()
            .find(|field| field.source == source && field.key == key)
            .map(|field| &field.input)
    }

    /// Keeps what the listener chose for a source's setting, and says if the
    /// source would not take it.
    ///
    /// A plugin may take its time to keep a setting, so it is told off the UI
    /// thread: the field the listener typed in stays responsive, and the
    /// answer comes back as it lands.
    pub(crate) fn save_setting(
        &mut self,
        source: usize,
        key: &str,
        value: &str,
        cx: &mut Context<Self>,
    ) {
        let source_arc = self.sources[source].clone();
        let key = key.to_string();
        let value = value.to_string();
        cx.spawn(async move |this, cx| {
            let result: Result<Option<Info>, jiyin_core::SourceError> = cx
                .background_spawn(async move {
                    // Unchanged: nothing to tell the source, or to read again.
                    if source_arc.setting(&key) == value {
                        return Ok(None);
                    }
                    source_arc.set_setting(&key, &value)?;
                    // A setting may change what the source offers.
                    Ok(Some(source_arc.info()))
                })
                .await;
            this.update(cx, |view, cx| {
                match result {
                    Ok(Some(info)) => {
                        view.infos[source] = info;
                        view.settings_error.clear();
                    }
                    Ok(None) => {}
                    Err(error) => view.settings_error = error.reason_text().to_string(),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A word of the app's own, in the language it speaks now.
    pub(crate) fn t(&self, key: &'static str) -> &'static str {
        i18n::tr(self.lang, key)
    }

    /// Takes the listener's choice of language, and keeps it for next run.
    pub fn set_language(
        &mut self,
        language: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings.language == language {
            return;
        }
        self.settings.language = language;
        self.settings.save();
        self.lang = language.resolved(self.system_language);
        // The field is written in the language too: it is made again, keeping
        // what was typed.
        let value = self.search.read(cx).value().to_string();
        let lang = self.lang;
        self.search = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(value)
                .placeholder(i18n::tr(lang, "Search"))
        });
        self._search_subscription = subscribe_search(&self.search, window, cx);
        cx.notify();
    }

    /// Takes the listener's choice of look, and keeps it for the next run.
    pub fn set_appearance(
        &mut self,
        appearance: Appearance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings.appearance == appearance {
            return;
        }
        self.settings.appearance = appearance;
        self.settings.save();
        self.apply_appearance(window, cx);
        cx.notify();
    }

    /// Shows the settings in a window of their own, as MyGo does, or brings
    /// that window back if it is already open.
    pub(crate) fn open_settings(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.settings_window {
            if handle
                .update(cx, |_, window, _| window.activate_window())
                .is_ok()
            {
                return;
            }
            self.settings_window = None;
        }
        let app = cx.entity();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(
                None,
                size(px(780.), px(640.)),
                cx,
            )),
            window_min_size: Some(size(px(640.), px(420.))),
            titlebar: Some(TitlebarOptions {
                title: Some(i18n::tr(self.lang, "Settings").into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            app_owns_titlebar_drag: true,
            ..WindowOptions::default()
        };
        // The window reads the app's own settings and writes them through it,
        // so both windows always show what was chosen.
        let opened = gpui_kit::open_window(options, cx, move |_window, cx| {
            cx.new(|cx| crate::settings_window::SettingsWindow::new(app.clone(), cx))
        });
        if let Ok((handle, _)) = opened {
            self.settings_window = Some(handle);
        }
    }

    /// Keeps where playback is, if it moved since last kept.
    fn keep_session(&mut self) {
        let Some(session) = self.player.session() else {
            return;
        };
        let Ok(json) = serde_json::to_string(&session) else {
            return;
        };
        if json == self.saved_session {
            return;
        }
        if write_session_file(&self.session_path, &json) {
            self.saved_session = json;
        }
    }

    pub fn player(&self) -> &Player {
        &self.player
    }

    /// Asks the source for folders of music, through the desktop's picker,
    /// and shows what it finds once it has looked.
    pub(crate) fn add_music(&mut self, cx: &mut Context<Self>) {
        if self.scanning_music {
            return;
        }
        let source = self.sources[self.active].clone();
        match source.clone().add_music() {
            Ok(true) => {
                self.scanning_music = true;
                self.error.clear();
                cx.notify();
                cx.spawn(async move |this, cx| {
                    for _ in 0..180 {
                        cx.background_executor()
                            .timer(Duration::from_millis(500))
                            .await;
                        let finished = this.update(cx, |view, cx| {
                            if source.scanning() {
                                return false;
                            }
                            view.scanning_music = false;
                            view.load(cx);
                            true
                        });
                        match finished {
                            Ok(true) | Err(_) => break,
                            Ok(false) => {}
                        }
                    }
                    let _ = this.update(cx, |view, cx| {
                        view.scanning_music = false;
                        view.load(cx);
                        cx.notify();
                    });
                })
                .detach();
            }
            Ok(false) => {}
            Err(error) => {
                self.error = error.reason_text().to_string();
                cx.notify();
            }
        }
    }

    /// Shows another source, at its front page.
    pub fn set_source(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.sources.len() || index == self.active {
            return;
        }
        self.active = index;
        self.route = Route::Home;
        self.history.clear();
        self.forward.clear();
        self.load(cx);
        cx.notify();
    }

    /// Opens a page, remembering the one before for the back button.
    pub fn go(&mut self, route: Route, cx: &mut Context<Self>) {
        if self.route == route {
            return;
        }
        self.history.push(std::mem::replace(&mut self.route, route));
        self.forward.clear();
        self.after_navigate(cx);
    }

    /// Shows a page in place, as a tab of one does: nothing to go back to.
    pub(crate) fn show(&mut self, route: Route, cx: &mut Context<Self>) {
        if self.route == route {
            return;
        }
        self.route = route;
        self.after_navigate(cx);
    }

    fn after_navigate(&mut self, cx: &mut Context<Self>) {
        self.artist_tab = 0;
        self.load(cx);
        cx.notify();
    }

    pub(crate) fn can_go_back(&self) -> bool {
        !self.history.is_empty()
    }

    pub(crate) fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// Goes to the page before, as a back button does.
    pub fn back(&mut self, cx: &mut Context<Self>) {
        let Some(previous) = self.history.pop() else {
            return;
        };
        self.forward.push(std::mem::replace(&mut self.route, previous));
        self.after_navigate(cx);
    }

    /// Searches for what was typed, of the kind last searched for.
    pub(crate) fn search(&mut self, query: String, cx: &mut Context<Self>) {
        let kind = match &self.route {
            Route::Search { kind, .. } => *kind,
            _ => SearchKind::Tracks,
        };
        let route = Route::Search { query, kind };
        // Kept for the sidebar's way back to what was found.
        self.last_search = Some(route.clone());
        if route == self.route {
            self.load(cx);
            cx.notify();
            return;
        }
        self.go(route, cx);
    }

    /// Goes to the page back left, as a forward button does.
    pub fn go_forward(&mut self, cx: &mut Context<Self>) {
        let Some(next) = self.forward.pop() else {
            return;
        };
        self.history.push(std::mem::replace(&mut self.route, next));
        self.after_navigate(cx);
    }

    /// Asks the source for the page, off the UI thread.
    fn load(&mut self, cx: &mut Context<Self>) {
        // The settings are the app's own, not a page a source answers.
        if self.route == Route::Settings {
            self.loading = false;
            self.page = None;
            self.error.clear();
            return;
        }
        self.generation += 1;
        let generation = self.generation;
        self.loading = true;
        self.page = None;
        self.error.clear();
        let source = self.sources[self.active].clone();
        let route = self.route.clone();
        cx.spawn(async move |this, cx| {
            // Sources answer from the network or the disk: on a background
            // executor thread, never the UI's.
            let result = cx
                .background_spawn(async move { load_page(source.as_ref(), &route) })
                .await;
            this.update(cx, |view, cx| {
                if view.generation != generation {
                    return;
                }
                view.loading = false;
                match result {
                    Ok(page) => view.page = Some(page),
                    Err(error) => view.error = error,
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

fn load_page(source: &dyn Source, route: &Route) -> Result<PageData, String> {
    let reason = |error: jiyin_core::SourceError| error.reason_text().to_string();
    match route {
        Route::Home => source.home().map(PageData::Browse).map_err(reason),
        Route::Browse(page) => source.browse(page).map(PageData::Browse).map_err(reason),
        Route::Liked => {
            let page = source.liked(0).map_err(reason)?;
            Ok(PageData::Browse(Browse {
                title: Some("Liked Songs".into()),
                sections: vec![Section {
                    tracks: page.tracks,
                    ..Section::default()
                }],
                ..Browse::default()
            }))
        }
        Route::Album(id) => source.album(id).map(PageData::Album).map_err(reason),
        Route::Artist(id) => source.artist(id).map(PageData::Artist).map_err(reason),
        Route::Playlist(id) => source.playlist(id).map(PageData::Playlist).map_err(reason),
        Route::Search { query, kind } => source
            .search(query, *kind, 0)
            .map(PageData::Search)
            .map_err(reason),
        // Never asked of a source: the settings have no page to fetch.
        Route::Settings => Err("the settings are not a page of the source".into()),
    }
}

/// The first track of a list that can play, or 0.
pub(crate) fn first_playable(tracks: &[Track]) -> usize {
    tracks
        .iter()
        .position(|track| !track.unavailable)
        .unwrap_or(0)
}

/// Picks up where playback was left, and answers what was read, so it is not
/// written back unchanged.
fn restore_session(player: &Player, path: &Path) -> String {
    let Ok(text) = std::fs::read_to_string(path) else {
        return String::new();
    };
    let Ok(session) = serde_json::from_str::<jiyin_player::Session>(&text) else {
        return String::new();
    };
    player.restore(session);
    text
}

/// Keeps where playback is as the app quits, for the next run to pick up.
pub fn save_session(player: &Player, path: &Path) {
    let Some(session) = player.session() else {
        return;
    };
    let Ok(json) = serde_json::to_string(&session) else {
        return;
    };
    write_session_file(path, &json);
}

/// Writes the session where it is kept, whole or not at all: a run cut short
/// while writing finds the one before rather than half of this one.
fn write_session_file(path: &Path, json: &str) -> bool {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let part = path.with_extension("json.part");
    std::fs::write(&part, json).is_ok() && std::fs::rename(&part, path).is_ok()
}

/// Pressing enter in the search field asks the source, and shows what it
/// found.
fn subscribe_search(
    search: &Entity<InputState>,
    window: &mut Window,
    cx: &mut Context<AppView>,
) -> Subscription {
    cx.subscribe_in(search, window, |view, state, event, _, cx| {
        if matches!(event, InputEvent::PressEnter { .. }) {
            let query = state.read(cx).value().trim().to_string();
            if !query.is_empty() {
                view.search(query, cx);
            }
        }
    })
}

/// The colors of the app, as `paletteFor` in `ui_kit.go` reads them: the
/// content and its sidebar, the text over them, and the accent red.
fn paint_mygo_theme(theme: &mut Theme, dark: bool) {
    let (background, sidebar, foreground, muted, _faint, hairline, hover, press, accent) = if dark {
        (
            colour(0x141416),
            colour(0x1c1c1f),
            colour(0xf5f5f7),
            translucent(0xeb, 0xeb, 0xf5, 0.56),
            translucent(0xeb, 0xeb, 0xf5, 0.30),
            translucent(0xff, 0xff, 0xff, 0.07),
            translucent(0xff, 0xff, 0xff, 0.06),
            translucent(0xff, 0xff, 0xff, 0.10),
            colour(0xff6b61),
        )
    } else {
        (
            colour(0xffffff),
            colour(0xf4f4f6),
            colour(0x1d1d1f),
            translucent(0x3c, 0x3c, 0x43, 0.62),
            translucent(0x3c, 0x3c, 0x43, 0.32),
            translucent(0x00, 0x00, 0x00, 0.07),
            translucent(0x00, 0x00, 0x00, 0.04),
            translucent(0x00, 0x00, 0x00, 0.08),
            colour(0xe8483f),
        )
    };
    let on_accent = colour(0xffffff);
    let accent_hover = if dark { shade(accent, 1.15) } else { shade(accent, 0.90) };
    let accent_active = if dark { shade(accent, 0.85) } else { shade(accent, 0.80) };

    theme.background = background;
    theme.foreground = foreground;
    theme.muted = hover;
    theme.muted_foreground = muted;
    theme.border = hairline;
    theme.ring = accent;
    theme.selection = Hsla { a: 0.3, ..accent };

    theme.secondary = hover;
    theme.secondary_hover = hover;
    theme.secondary_active = press;
    theme.secondary_foreground = foreground;
    theme.button = press;
    theme.button_hover = press;
    theme.button_active = press;

    theme.primary = accent;
    theme.primary_foreground = on_accent;
    theme.primary_hover = accent_hover;
    theme.primary_active = accent_active;
    theme.accent = accent;
    theme.accent_foreground = on_accent;
    theme.button_primary = accent;
    theme.button_primary_hover = accent_hover;
    theme.button_primary_active = accent_active;
    theme.button_primary_foreground = on_accent;

    theme.sidebar = sidebar;
    theme.sidebar_foreground = foreground;
    theme.sidebar_border = hairline;
    theme.sidebar_accent = press;
    theme.sidebar_accent_foreground = accent;
    theme.sidebar_primary = accent;

    theme.input = if dark { hover } else { colour(0xf2f2f4) };
    theme.radius = px(8.);
    theme.radius_lg = px(12.);
}

fn colour(hex: u32) -> Hsla {
    Hsla::from(Rgba {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a: 1.0,
    })
}

fn translucent(r: u32, g: u32, b: u32, a: f32) -> Hsla {
    Hsla::from(Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    })
}

/// The same color, darker below 1 and lighter above it.
fn shade(color: Hsla, factor: f32) -> Hsla {
    let rgb = color.to_rgb();
    Hsla::from(Rgba {
        r: (rgb.r * factor).clamp(0.0, 1.0),
        g: (rgb.g * factor).clamp(0.0, 1.0),
        b: (rgb.b * factor).clamp(0.0, 1.0),
        a: rgb.a,
    })
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        v_flex()
            .relative()
            .size_full()
            .bg(theme.background)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .child(sidebar::render(self, cx))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(home::render(self, cx))
                            // The strip over the page, and the player under
                            // it, float over what scrolls: the content goes
                            // under both, as MyGo draws them.
                            .child(page_top(self, window, cx))
                            .child(player_bar::render(self, cx)),
                    ),
            )
            .when(self.now_playing, |root| {
                root.child(now_playing::render(self, window, cx))
            })
    }
}

/// The strip over a page: back and forward once there is anywhere to go, the
/// window's buttons at the end, and the room between them to move the window
/// by. It is the title bar, drawn as part of the page.
fn page_top(view: &AppView, window: &mut Window, cx: &mut Context<AppView>) -> AnyElement {
    let theme = cx.theme().clone();
    let back = view.can_go_back();
    let forward = view.can_go_forward();
    h_flex()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(TOP_BAR_HEIGHT))
        .items_center()
        .gap_1()
        .px_3()
        .bg(theme.background)
        .when(back, |row| {
            row.child(
                Button::new("back")
                    .ghost()
                    .icon(IconName::ArrowLeft)
                    .on_click(cx.listener(|view, _, _, cx| view.back(cx))),
            )
        })
        .when(forward, |row| {
            row.child(
                Button::new("forward")
                    .ghost()
                    .icon(IconName::ArrowRight)
                    .on_click(cx.listener(|view, _, _, cx| view.go_forward(cx))),
            )
        })
        .child(
            div()
                .flex_1()
                .h_full()
                .window_control_area(WindowControlArea::Drag),
        )
        .children(window_controls(window, &theme, cx))
        .into_any_element()
}

/// The window's buttons, at the end of the strip: where the desktop puts
/// them, they are the desktop's own controls, hit-tested before the strip
/// under them, so a press closes, minimizes or maximizes as it would on a
/// title bar. Closing still hides the window to the tray.
pub(crate) fn window_controls(
    window: &mut Window,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> Vec<AnyElement> {    let maximized = window.is_maximized();
    [
        (WindowControlArea::Min, IconName::WindowMinimize, "window-min"),
        (
            WindowControlArea::Max,
            if maximized {
                IconName::WindowRestore
            } else {
                IconName::WindowMaximize
            },
            "window-max",
        ),
        (WindowControlArea::Close, IconName::WindowClose, "window-close"),
    ]
    .into_iter()
    .map(|(area, icon, id)| {
        let hover = theme.muted;
        let foreground = theme.muted_foreground;
        div()
            .id(id)
            .h_full()
            .w(px(46.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |this| this.bg(hover))
            .window_control_area(area)
            // Off Windows the platform has no window controls of its own to
            // hit-test, so the buttons act themselves.
            .when(!cfg!(windows), |this| {
                this.on_click(cx.listener(move |_, _, window, _| match area {
                    WindowControlArea::Min => window.minimize_window(),
                    WindowControlArea::Max => window.zoom_window(),
                    WindowControlArea::Close => window.remove_window(),
                    WindowControlArea::Drag => {}
                }))
            })
            .child(Icon::new(icon).size(px(12.)).text_color(foreground))
            .into_any_element()
    })
    .collect()
}
