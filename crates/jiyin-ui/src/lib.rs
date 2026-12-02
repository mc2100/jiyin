//! What the views share: the palette and the measurements MyGo Music uses, so
//! the port looks like it. The GPUI views arrive with M3.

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
/// The player bar's height.
pub const PLAYER_BAR_HEIGHT: f32 = 76.0;
