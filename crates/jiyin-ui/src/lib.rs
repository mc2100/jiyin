//! The views: what MyGo Music's `internal/app` draws, on GPUI Kit.
//!
//! M3 brings the window itself: the sidebar of sources and their navigation,
//! the page it opens with, and the player bar under it. M5 added the tray and
//! the system's Now Playing. M6 adds the look the listener chooses, and the
//! settings a source asks for, which is how a plugin is set up.

mod app_view;
mod detail;
mod home;
mod i18n;
mod now_playing;
mod player_bar;
mod search;
mod settings;
mod settings_page;
mod settings_window;
mod sidebar;

pub use app_view::AppView;
pub use app_view::save_session;
pub(crate) use app_view::{first_playable, PageData};
pub use settings::{Appearance, Language, Settings};

use gpui_kit::*;
use jiyin_core::SearchKind;

/// A song's time, as `m:ss` or `h:mm:ss`.
pub(crate) fn clock(milliseconds: i64) -> String {
    let seconds = milliseconds.max(0) / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, (seconds / 60) % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// A picture's image source: a path for what is on this machine, a URL for
/// what a source serves.
pub(crate) fn artwork(url: &str) -> ImageSource {
    if let Ok(parsed) = url::Url::parse(url) {
        if parsed.scheme() == "file" {
            if let Ok(path) = parsed.to_file_path() {
                return ImageSource::from(path);
            }
        }
    }
    ImageSource::from(url.to_string())
}

/// Which page the content shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// The source's own front page.
    Home,
    /// One of the source's pages, by the name in a navigation item.
    Browse(String),
    /// The listener's liked songs.
    Liked,
    /// An album, by its ID at the source.
    Album(String),
    /// An artist, by their ID at the source.
    Artist(String),
    /// A playlist, by its ID at the source.
    Playlist(String),
    /// What a source found for a query, of one kind.
    Search { query: String, kind: SearchKind },
    /// The listener's choices: how the app looks.
    Settings,
}

/// The colors of the app, light and dark, from `ui_kit.go`.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub background: u32,
    pub sidebar: u32,
    pub card: u32,
    pub text: u32,
    pub muted: u32,
    pub faint: u32,
    pub accent: u32,
    pub line: u32,
}

pub const LIGHT: Palette = Palette {
    background: 0xffffff,
    sidebar: 0xf6f6f7,
    card: 0xf2f2f4,
    text: 0x1c1c1e,
    muted: 0x6b6b70,
    faint: 0xa0a0a6,
    accent: 0xe8483f,
    line: 0xe6e6e9,
};

pub const DARK: Palette = Palette {
    background: 0x111113,
    sidebar: 0x17171a,
    card: 0x1e1e22,
    text: 0xf3f3f5,
    muted: 0x9a9aa2,
    faint: 0x62626a,
    accent: 0xff6b61,
    line: 0x2a2a2f,
};

/// The sidebar's width, from `ui_main.go`.
pub const SIDEBAR_WIDTH: f32 = 232.0;
/// A page's padding, from `ui_pages.go`.
pub const PAGE_PAD: f32 = 40.0;
/// The player bar's height, from `ui_player.go`.
pub const PLAYER_BAR_HEIGHT: f32 = 84.0;
/// The strip along the top of a page: the window buttons' height, which the
/// page's content scrolls under, from `ui_main.go`.
pub const TOP_BAR_HEIGHT: f32 = 46.0;
