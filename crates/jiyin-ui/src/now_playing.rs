//! Now Playing: the track large, its words or what plays next beside it, and
//! the controls under them, as `ui_nowplaying.go` draws it: the cover sails out
//! of the bar into a column on the left, the lyrics or the queue keep the room
//! beside it, and the tabs sit over both.

use crate::i18n;
use crate::player_bar;
use crate::settings::Language;
use crate::{AppView, TOP_BAR_HEIGHT};
use gpui_kit::assets::IconName;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use jiyin_lyrics::Line;
use jiyin_player::{Player, Repeat, Snapshot};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// A white that shows as much as it should over Now Playing's dark ground.
fn white(alpha: f32) -> Hsla {
    Hsla::from(Rgba {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: alpha,
    })
}

/// The app's color, brought towards white as MyGo draws the accent it takes
/// from a cover.
fn lighten(color: Hsla, amount: f32) -> Hsla {
    let rgb = color.to_rgb();
    Hsla::from(Rgba {
        r: rgb.r + (1.0 - rgb.r) * amount,
        g: rgb.g + (1.0 - rgb.g) * amount,
        b: rgb.b + (1.0 - rgb.b) * amount,
        a: 1.0,
    })
}

/// The room the cover and the pane beside it keep together in, at most.
const NP_MAX_WIDTH: f32 = 1280.;
/// How tall the row of tabs is.
const NP_TABS_HEIGHT: f32 = 28.;
/// How far under the strip along the top the cover starts, at the least, and
/// the pane beside it: clear of the tabs over them.
const NP_COVER_TOP: f32 = NP_TABS_HEIGHT + 22.;
/// How much room the cover gives the controls under it: the cover is the
/// window's height less this, and the column the cover and the pane.
const NP_COVER_ROOM: f32 = 436.;
/// The room between the cover's column and the pane beside it.
const NP_GAP: f32 = 72.;

/// Which pane Now Playing shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum NowPane {
    #[default]
    Lyrics,
    Stage,
    Queue,
    Wall,
}

pub fn render(view: &mut AppView, window: &mut Window, cx: &mut Context<AppView>) -> AnyElement {
    let theme = cx.theme().clone();
    // Now Playing is its own room, dark whatever the pages are, as MyGo
    // draws it over the window.
    let mut dark = theme.clone();
    let ink = Hsla::from(Rgba {
        r: 0x0b as f32 / 255.0,
        g: 0x0b as f32 / 255.0,
        b: 0x0d as f32 / 255.0,
        a: 1.0,
    });
    dark.background = ink;
    dark.foreground = white(1.0);
    dark.muted = white(0.10);
    dark.muted_foreground = white(0.6);
    dark.border = white(0.08);
    let snapshot = view.player.snapshot();
    let player = view.player.clone();
    let lang = view.lang;
    let size = window.viewport_size();
    let width = f32::from(size.width);
    let height = f32::from(size.height);
    // The cover and the pane keep together in the middle of a wide window.
    let pad_x = ((width - NP_MAX_WIDTH) / 2.).max(72.);
    let side = (width * 0.36).min(440.);
    let cover = side.min(height - NP_COVER_ROOM).max(120.);
    // The column is as wide as the cover, but wide enough for the controls.
    let side = cover.max(280.);
    let image = snapshot
        .track
        .as_ref()
        .and_then(|track| track.album.image_url.clone())
        .filter(|url| !url.is_empty());

    let body = match view.now_pane {
        NowPane::Stage => stage(&snapshot, &player, &dark, lang, cx),
        NowPane::Wall => wall(&snapshot, &player, &dark, lang, cx),
        NowPane::Lyrics | NowPane::Queue => body(
            view,
            &snapshot,
            &player,
            &dark,
            lang,
            image,
            cover,
            side,
            pad_x,
            height,
            cx,
        ),
    };

    let tabs = h_flex()
        .absolute()
        .top(px(TOP_BAR_HEIGHT))
        .left(px(pad_x))
        .h(px(NP_TABS_HEIGHT))
        .gap(px(6.))
        .items_center()
        .child(pane_tabs(view, cx));

    div()
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full()
        .bg(ink)
        .child(
            v_flex()
                .size_full()
                .child(
                    // The top strip drags the window; the chevron closes the
                    // view, centered over it as MyGo draws it.
                    h_flex()
                        .h(px(TOP_BAR_HEIGHT))
                        .flex_shrink_0()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .h_full()
                                .window_control_area(WindowControlArea::Drag),
                        )
                        .child(
                            div()
                                .id("np-close")
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(32.))
                                .rounded_full()
                                .cursor_pointer()
                                .hover(move |this| this.bg(white(0.12)))
                                .child(
                                    Icon::new(IconName::ChevronDown)
                                        .size(px(22.))
                                        .text_color(white(0.7)),
                                )
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.now_playing = false;
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .flex_1()
                                .h_full()
                                .window_control_area(WindowControlArea::Drag),
                        ),
                )
                .child(body),
        )
        .child(tabs)
        .child(
            h_flex()
                .absolute()
                .top(px(0.))
                .right(px(0.))
                .h(px(TOP_BAR_HEIGHT))
                .items_center()
                .children(crate::app_view::window_controls(window, &dark, cx)),
        )
        .into_any_element()
}

/// The page proper: the cover and what plays under it on the left, the words
/// or the queue beside it.
#[allow(clippy::too_many_arguments)]
fn body(
    view: &mut AppView,
    snapshot: &Snapshot,
    player: &Player,
    theme: &Theme,
    lang: Language,
    image: Option<String>,
    cover_size: f32,
    side: f32,
    pad_x: f32,
    height: f32,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let track = snapshot.track.as_ref();
    let title = track
        .map(|track| track.name.clone())
        .unwrap_or_else(|| i18n::tr(lang, "Nothing playing").into());
    let artists = track.map(|track| track.artist_names()).unwrap_or_default();
    let position = snapshot.position;
    let remaining = snapshot.duration.saturating_sub(position);
    let accent = lighten(theme.primary, 0.35);
    let status = if snapshot.loading {
        i18n::tr(lang, "Buffering…").to_string()
    } else {
        format!("-{}", crate::clock(remaining.as_millis() as i64))
    };

    let column = v_flex()
        .w(px(side))
        .h_full()
        .flex_shrink_0()
        .justify_center()
        .child(cover_box(image, cover_size, theme))
        .child(
            h_flex()
                .w_full()
                .mt(px(36.))
                .mb(px(18.))
                .gap(px(8.))
                .items_center()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(4.))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(22.))
                                .font_bold()
                                .text_color(white(1.0))
                                .child(title),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(15.))
                                .text_color(white(0.6))
                                .child(artists),
                        ),
                ),
        )
        .child(scrubber(snapshot, 16., accent, cx))
        .child(
            h_flex()
                .w_full()
                .h(px(16.))
                .items_center()
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(white(0.5))
                        .child(crate::clock(position.as_millis() as i64)),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(white(0.5))
                        .child(status),
                ),
        )
        .child(
            div()
                .w_full()
                .mt(px(14.))
                .mb(px(18.))
                .child(controls(snapshot, player, accent, 28.)),
        )
        .child(volume_row(snapshot, player, cx));

    let pane = v_flex()
        .flex_1()
        .min_w_0()
        .min_h_0()
        // The pane starts where the cover does as tall as its room, below the
        // tabs, which come and go over it.
        .child(div().h(px(NP_COVER_TOP)).flex_shrink_0())
        .child(match view.now_pane {
            NowPane::Lyrics => lyrics_pane(view, snapshot, lang, height),
            _ => queue(snapshot, player, lang),
        });

    h_flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .px(px(pad_x))
        .pb(px(44.))
        .gap(px(NP_GAP))
        .items_stretch()
        .child(column)
        .child(pane)
        .into_any_element()
}

/// The cover, or the same room dark while it loads.
fn cover_box(image: Option<String>, size: f32, theme: &Theme) -> AnyElement {
    match image {
        Some(url) => img(crate::artwork(&url))
            .size(px(size))
            .rounded(px(16.))
            .into_any_element(),
        None => div()
            .size(px(size))
            .flex_shrink_0()
            .rounded(px(16.))
            .bg(white(0.08))
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::Music)
                    .size(px(size * 0.2))
                    .text_color(theme.muted_foreground),
            )
            .into_any_element(),
    }
}

/// The seek bar alone, as MyGo draws it on Now Playing: no clock beside it,
/// the times under it.
fn scrubber(
    snapshot: &Snapshot,
    height: f32,
    accent: Hsla,
    cx: &mut Context<AppView>,
) -> AnyElement {
    // The played part brightens towards the playhead's color.
    let fill = Hsla {
        a: 0.9,
        ..accent
    };
    player_bar::scrubber_on_dark(snapshot, height, white(0.18), fill, cx).into_any_element()
}

/// The transport: what plays before and after, and how it repeats.
fn controls(snapshot: &Snapshot, player: &Player, accent: Hsla, size: f32) -> AnyElement {
    let repeat_icon = match snapshot.repeat {
        Repeat::Off => IconName::RepeatOff,
        Repeat::All => IconName::Repeat,
        Repeat::One => IconName::Repeat1,
    };
    let shuffle_player = player.clone();
    let repeat_player = player.clone();
    let play_player = player.clone();
    let prev_player = player.clone();
    let next_player = player.clone();
    let gap = size * 0.5;
    let small = size * 0.62;
    let big = size * 0.85;
    let play_icon = size * 1.25;
    let hover = Hsla::from(Rgba {
        r: 0.5,
        g: 0.5,
        b: 0.5,
        a: 0.14,
    });
    h_flex()
        .w_full()
        .justify_center()
        .gap(px(gap))
        .items_center()
        .child(
            div()
                .id("np-shuffle")
                .flex()
                .items_center()
                .justify_center()
                .size(px(small + 16.))
                .rounded_full()
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(
                    Icon::new(IconName::Shuffle)
                        .size(px(small))
                        .text_color(if snapshot.shuffle { accent } else { white(0.45) }),
                )
                .on_click(move |_, _, _| shuffle_player.toggle_shuffle()),
        )
        .child(
            div()
                .id("np-prev")
                .flex()
                .items_center()
                .justify_center()
                .size(px(big + 16.))
                .rounded_full()
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(
                    Icon::new(IconName::SkipBack)
                        .size(px(big))
                        .text_color(white(1.0)),
                )
                .on_click(move |_, _, _| prev_player.prev()),
        )
        .child(
            div()
                .id("np-toggle")
                .flex()
                .items_center()
                .justify_center()
                .size(px(play_icon + 16.))
                .rounded_full()
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(
                    Icon::new(if snapshot.playing {
                        IconName::Pause
                    } else {
                        IconName::Play
                    })
                    .size(px(play_icon))
                    .text_color(white(1.0)),
                )
                .on_click(move |_, _, _| play_player.toggle_play()),
        )
        .child(
            div()
                .id("np-next")
                .flex()
                .items_center()
                .justify_center()
                .size(px(big + 16.))
                .rounded_full()
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(
                    Icon::new(IconName::SkipForward)
                        .size(px(big))
                        .text_color(white(1.0)),
                )
                .on_click(move |_, _, _| next_player.next()),
        )
        .child(
            div()
                .id("np-repeat")
                .flex()
                .items_center()
                .justify_center()
                .size(px(small + 16.))
                .rounded_full()
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(
                    Icon::new(repeat_icon)
                        .size(px(small))
                        .text_color(if snapshot.repeat != Repeat::Off {
                            accent
                        } else {
                            white(0.45)
                        }),
                )
                .on_click(move |_, _, _| repeat_player.cycle_repeat()),
        )
        .into_any_element()
}

/// The volume, centered under the transport: the speaker, which mutes, and a
/// slim slider.
fn volume_row(snapshot: &Snapshot, player: &Player, cx: &mut Context<AppView>) -> AnyElement {
    let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
    let down_bounds = bounds.clone();
    let move_bounds = bounds.clone();
    let paint_bounds = bounds;
    let down_player = player.clone();
    let move_player = player.clone();
    let mute_player = player.clone();
    let level = snapshot.volume;
    h_flex()
        .w_full()
        .justify_center()
        .gap(px(4.))
        .items_center()
        .child(
            div()
                .id("np-mute")
                .flex()
                .items_center()
                .justify_center()
                .size(px(16.))
                .cursor_pointer()
                .child(
                    Icon::new(IconName::Volume2)
                        .size(px(16.))
                        .text_color(white(0.7)),
                )
                .on_click(move |_, _, _| {
                    mute_player.set_volume(if level > 0. { 0. } else { 0.5 });
                }),
        )
        .child(
            div()
                .id("np-volume")
                .relative()
                .w(px(180.))
                .h(px(16.))
                .flex()
                .items_center()
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_, event: &MouseDownEvent, _, _| {
                        if let Some(area) = down_bounds.get() {
                            down_player.set_volume(ratio_at(event.position, area));
                        }
                    }),
                )
                .on_mouse_move(cx.listener(move |_, event: &MouseMoveEvent, _, _| {
                    if event.dragging() {
                        if let Some(area) = move_bounds.get() {
                            move_player.set_volume(ratio_at(event.position, area));
                        }
                    }
                }))
                .child(
                    div()
                        .w_full()
                        .h(px(4.))
                        .rounded_full()
                        .bg(white(0.18))
                        .child(
                            div()
                                .h_full()
                                .rounded_full()
                                .bg(white(0.7))
                                .w(relative(level)),
                        ),
                )
                .child(
                    canvas(
                        move |area, _, _| paint_bounds.set(Some(area)),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .size_full(),
                ),
        )
        .into_any_element()
}

/// Where on a bar a pointer is, 0 to 1.
fn ratio_at(position: Point<Pixels>, area: Bounds<Pixels>) -> f32 {
    let width = f32::from(area.size.width);
    if width <= 0.0 {
        return 0.0;
    }
    ((f32::from(position.x) - f32::from(area.origin.x)) / width).clamp(0.0, 1.0)
}

/// The tabs over the panes, in MyGo's order: the words, the stage, what plays
/// next, and the wall.
fn pane_tabs(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let tabs = [
        (NowPane::Lyrics, view.t("Lyrics")),
        (NowPane::Stage, view.t("Stage")),
        (NowPane::Queue, view.t("Up Next")),
        (NowPane::Wall, view.t("Wall")),
    ];
    let hover = white(0.06);
    h_flex()
        .gap(px(6.))
        .items_center()
        .children(tabs.into_iter().enumerate().map(|(index, (pane, label))| {
            let selected = view.now_pane == pane;
            div()
                .id(("np-tab", index))
                .h(px(NP_TABS_HEIGHT))
                .px(px(14.))
                .flex()
                .items_center()
                .rounded_full()
                .cursor_pointer()
                .when(selected, |tab| tab.bg(white(0.14)))
                .when(!selected, |tab| tab.hover(move |tab| tab.bg(hover)))
                .text_size(px(13.))
                .font_medium()
                .text_color(if selected { white(1.0) } else { white(0.55) })
                .child(label)
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.now_pane = pane;
                    cx.notify();
                }))
                .into_any_element()
        }))
        .into_any_element()
}

/// The words, all of them, scrolling under the tabs: the line sung lit, the
/// rest dim, a click on one seeking to it.
fn lyrics_pane(
    view: &mut AppView,
    snapshot: &Snapshot,
    lang: Language,
    height: f32,
) -> AnyElement {
    let Some(lines) = snapshot.lyrics.clone() else {
        return message(i18n::tr(lang, "Lyrics will show here."));
    };
    if lines.is_empty() {
        return message(i18n::tr(lang, "No lyrics. Enjoy the music."));
    }
    let at = current_line(&lines, snapshot.position);
    // A new song starts its words over.
    let key = snapshot
        .track
        .as_ref()
        .map(|track| format!("{}\0{}", track.source.clone().unwrap_or_default(), track.id))
        .unwrap_or_default();
    if view.now_lyric_track != key {
        view.now_lyric_track = key;
        view.now_lyric_at = None;
        view.now_scroll
            .set_offset(Point {
                x: px(0.),
                y: px(0.),
            });
    }
    let player = view.player.clone();
    let rows: Vec<AnyElement> = lines
        .iter()
        .enumerate()
        .map(|(index, line)| lyric_line(line, index, index == at, &player))
        .collect();
    let scroll = div()
        .id("np-lyrics")
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scroll()
        .track_scroll(&view.now_scroll)
        .pr(px(8.))
        .pb(px(height * 0.5))
        .child(
            v_flex()
                .w_full()
                .gap(px(6.))
                .children(rows),
        );
    // Bring the line sung a third of the way down, once it changed.
    if view.now_lyric_at != Some(at) {
        let bounds = view.now_scroll.bounds();
        if let Some(item) = view.now_scroll.bounds_for_item(at) {
            if bounds.size.height > px(0.) {
                let base = view.now_scroll.offset();
                let max = view.now_scroll.max_offset().y;
                let target =
                    item.origin.y - bounds.origin.y + base.y - bounds.size.height * 0.3;
                let y = target.max(px(0.)).min(max.max(px(0.)));
                view.now_scroll.set_offset(Point { x: px(0.), y });
                view.now_lyric_at = Some(at);
            }
        }
    }
    scroll.into_any_element()
}

/// One line of the words: sung lit and large, the rest dim, with its
/// translation under it.
fn lyric_line(line: &Line, index: usize, singing: bool, player: &Player) -> AnyElement {
    let seek_player = player.clone();
    let at = line.at;
    v_flex()
        .id(("np-lyric", index))
        .w_full()
        .px(px(12.))
        .py(px(10.))
        .gap(px(6.))
        .rounded(px(12.))
        .cursor_pointer()
        .hover(move |line| line.bg(white(0.06)))
        .child(
            div()
                .w_full()
                .text_size(px(30.))
                .font_bold()
                .text_color(if singing { white(1.0) } else { white(0.28) })
                .child(line.text.clone()),
        )
        .children((!line.translation.is_empty()).then(|| {
            div()
                .w_full()
                .text_size(px(17.))
                .font_medium()
                .text_color(white(0.7))
                .child(line.translation.clone())
        }))
        .on_click(move |_, _, _| seek_player.seek(at))
        .into_any_element()
}

/// What Now Playing says with no words to show.
fn message(text: &'static str) -> AnyElement {
    v_flex()
        .flex_1()
        .w_full()
        .items_center()
        .justify_center()
        .child(
            div()
                .text_size(px(24.))
                .font_bold()
                .text_color(white(0.4))
                .child(text.to_string()),
        )
        .into_any_element()
}

/// The stage: the words large over the whole pane, the slim bar under them.
fn stage(
    snapshot: &Snapshot,
    player: &Player,
    theme: &Theme,
    lang: Language,
    cx: &mut Context<AppView>,
) -> AnyElement {
    v_flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .items_center()
                .justify_center()
                .px(px(48.))
                .child(words(snapshot, theme, lang, 4, 34., 20.)),
        )
        .child(stage_bar(snapshot, player, theme, cx))
        .into_any_element()
}

/// The slim bar along the foot of the stage: what plays, where it is, and the
/// controls.
fn stage_bar(
    snapshot: &Snapshot,
    player: &Player,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let track = snapshot.track.as_ref();
    let title = track
        .map(|track| track.name.clone())
        .unwrap_or_else(|| "".to_string());
    let artists = track.map(|track| track.artist_names()).unwrap_or_default();
    let image = track
        .and_then(|track| track.album.image_url.clone())
        .filter(|url| !url.is_empty());
    let picture = match image {
        Some(url) => img(crate::artwork(&url))
            .size(px(44.))
            .rounded(px(8.))
            .into_any_element(),
        None => div()
            .size(px(44.))
            .flex_shrink_0()
            .rounded(px(8.))
            .bg(white(0.08))
            .into_any_element(),
    };
    let time = format!(
        "{} / {}",
        crate::clock(snapshot.position.as_millis() as i64),
        crate::clock(snapshot.duration.as_millis() as i64)
    );
    v_flex()
        .w_full()
        .flex_shrink_0()
        .px(px(48.))
        .pb(px(28.))
        .gap(px(10.))
        .child(scrubber(snapshot, 14., lighten(theme.primary, 0.35), cx))
        .child(
            h_flex()
                .w_full()
                .gap(px(14.))
                .items_center()
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(12.))
                        .items_center()
                        .child(picture)
                        .child(
                            v_flex()
                                .min_w_0()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(14.))
                                        .font_bold()
                                        .text_color(white(1.0))
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(12.))
                                        .text_color(white(0.55))
                                        .child(artists),
                                ),
                        ),
                )
                .child(div().flex_shrink_0().child(controls(snapshot, player, white(1.0), 22.)))
                .child(
                    h_flex()
                        .flex_1()
                        .justify_end()
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(white(0.5))
                                .child(time),
                        ),
                ),
        )
        .into_any_element()
}

/// The wall: every cover in the queue, the song playing over them.
fn wall(
    snapshot: &Snapshot,
    player: &Player,
    theme: &Theme,
    lang: Language,
    cx: &mut Context<AppView>,
) -> AnyElement {
    v_flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .pt(px(NP_TABS_HEIGHT))
        .child(
            v_flex()
                .w_full()
                .px(px(72.))
                .child(wall_heading(snapshot, theme, lang)),
        )
        .child(
            v_flex()
                .id("np-wall")
                .flex_1()
                .min_h_0()
                .w_full()
                .px(px(72.))
                .pt(px(18.))
                .overflow_y_scrollbar()
                .child(
                    h_flex().flex_wrap().w_full().gap(px(14.)).children(
                        (0..snapshot.queue.len())
                            .map(|index| wall_tile(snapshot, index, theme, player))
                            .collect::<Vec<_>>(),
                    ),
                ),
        )
        .child(stage_bar(snapshot, player, theme, cx))
        .into_any_element()
}

/// The song playing, over the wall: its name, and the line sung.
fn wall_heading(snapshot: &Snapshot, theme: &Theme, lang: Language) -> AnyElement {
    let track = snapshot.track.as_ref();
    let title = track
        .map(|track| track.name.clone())
        .unwrap_or_else(|| i18n::tr(lang, "Nothing playing").into());
    let artists = track.map(|track| track.artist_names()).unwrap_or_default();
    let line = snapshot
        .lyrics
        .as_ref()
        .filter(|lines| !lines.is_empty())
        .map(|lines| lines[current_line(lines, snapshot.position)].text.clone())
        .unwrap_or_default();
    v_flex()
        .w_full()
        .gap(px(4.))
        .child(
            div()
                .truncate()
                .text_size(px(26.))
                .font_bold()
                .text_color(theme.foreground)
                .child(title),
        )
        .child(
            div()
                .truncate()
                .text_size(px(14.))
                .text_color(theme.muted_foreground)
                .child(artists),
        )
        .children((!line.is_empty()).then(|| {
            div()
                .truncate()
                .mt(px(14.))
                .text_size(px(17.))
                .font_bold()
                .text_color(white(0.85))
                .child(line)
        }))
        .into_any_element()
}

/// One cover on the wall: a click plays it, and the one playing is ringed.
fn wall_tile(snapshot: &Snapshot, index: usize, theme: &Theme, player: &Player) -> AnyElement {
    let track = &snapshot.queue[index];
    let playing = snapshot.at >= 0
        && snapshot
            .order
            .get(snapshot.at as usize)
            .is_some_and(|&at| at == index);
    let jump = !playing && !track.unavailable;
    let player = player.clone();
    let picture = match track
        .album
        .image_url
        .as_deref()
        .filter(|url| !url.is_empty())
    {
        Some(url) => img(crate::artwork(url))
            .size(px(112.))
            .rounded(px(12.))
            .into_any_element(),
        None => div()
            .size(px(112.))
            .rounded(px(12.))
            .bg(theme.muted)
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::Music)
                    .size(px(28.))
                    .text_color(theme.muted_foreground),
            )
            .into_any_element(),
    };
    div()
        .id(("np-wall-tile", index))
        .flex_shrink_0()
        .rounded(px(12.))
        .when(playing, |tile| tile.border_2().border_color(theme.primary))
        .when(!playing, |tile| {
            tile.cursor_pointer().hover(|tile| tile.opacity(0.82))
        })
        .when(track.unavailable, |tile| tile.opacity(0.42))
        .child(picture)
        .on_click(move |_, _, _| {
            if jump {
                player.jump(index);
            }
        })
        .into_any_element()
}

/// The whole queue in play order, the track playing marked among the others:
/// a click plays one there, and the list stays as it is.
fn queue(snapshot: &Snapshot, player: &Player, lang: Language) -> AnyElement {
    if snapshot.order.is_empty() {
        return message(i18n::tr(lang, "Nothing queued yet."));
    }
    let rows: Vec<AnyElement> = snapshot
        .order
        .iter()
        .enumerate()
        .map(|(row, &index)| queue_row(snapshot, row, index, player))
        .collect();
    v_flex()
        .id("np-queue")
        .w_full()
        .flex_1()
        .min_h_0()
        .gap(px(2.))
        .py(px(8.))
        .pb(px(40.))
        .children(rows)
        .overflow_y_scrollbar()
        .into_any_element()
}

fn queue_row(
    snapshot: &Snapshot,
    row: usize,
    index: usize,
    player: &Player,
) -> AnyElement {
    let track = &snapshot.queue[index];
    let playing = snapshot.at >= 0 && row == snapshot.at as usize;
    let jump = !playing && !track.unavailable;
    let player = player.clone();
    let hover = white(0.08);
    let cover = match track
        .album
        .image_url
        .as_deref()
        .filter(|url| !url.is_empty())
    {
        Some(url) => img(crate::artwork(url))
            .size(px(42.))
            .rounded(px(7.))
            .into_any_element(),
        None => div()
            .size(px(42.))
            .flex_shrink_0()
            .rounded(px(7.))
            .bg(white(0.08))
            .into_any_element(),
    };
    h_flex()
        .id(("np-queue-row", row))
        .w_full()
        .h(px(58.))
        .flex_shrink_0()
        .px(px(10.))
        .gap(px(14.))
        .items_center()
        .rounded(px(12.))
        .when(playing, |row| row.bg(white(0.12)))
        .when(!playing, |row| {
            row.cursor_pointer().hover(move |row| row.bg(hover))
        })
        .when(track.unavailable, |row| row.opacity(0.4))
        .child(cover)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(3.))
                .child(
                    div()
                        .truncate()
                        .text_size(px(14.))
                        .font_medium()
                        .text_color(white(1.0))
                        .child(track.name.clone()),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(12.5))
                        .text_color(white(0.55))
                        .child(track.artist_names()),
                ),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(white(0.4))
                .child(crate::clock(track.duration)),
        )
        .on_click(move |_, _, _| {
            if jump {
                player.jump(index);
            }
        })
        .into_any_element()
}

/// The words around where the track is, for the stage: the line singing, its
/// neighbours, and its translation.
fn words(
    snapshot: &Snapshot,
    theme: &Theme,
    language: Language,
    span: usize,
    singing_size: f32,
    rest_size: f32,
) -> AnyElement {
    let text_message = |text: &str| {
        div()
            .text_size(px(18.))
            .text_color(theme.muted_foreground)
            .child(text.to_string())
            .into_any_element()
    };
    let Some(lines) = &snapshot.lyrics else {
        return text_message(if snapshot.lyrics_loaded {
            i18n::tr(language, "No lyrics")
        } else {
            i18n::tr(language, "Lyrics will show here.")
        });
    };
    if lines.is_empty() {
        return text_message(i18n::tr(language, "No lyrics"));
    }
    let at = current_line(lines, snapshot.position);
    let from = at.saturating_sub(span);
    let to = (at + span + 1).min(lines.len());
    let rows: Vec<AnyElement> = (from..to)
        .map(|index| {
            let line = &lines[index];
            let singing = index == at;
            v_flex()
                .w_full()
                .gap(px(6.))
                .child(
                    div()
                        .w_full()
                        .truncate()
                        .text_size(px(if singing { singing_size } else { rest_size }))
                        .font_bold()
                        .text_color(if singing {
                            white(1.0)
                        } else {
                            white(0.28)
                        })
                        .child(line.text.clone()),
                )
                .children((!line.translation.is_empty()).then(|| {
                    div()
                        .w_full()
                        .truncate()
                        .text_size(px(16.))
                        .text_color(white(0.7))
                        .child(line.translation.clone())
                }))
                .into_any_element()
        })
        .collect();
    v_flex()
        .w_full()
        .gap(px(16.))
        .items_center()
        .children(rows)
        .into_any_element()
}

/// Which line is sung at `position`, or the first with nothing sung yet.
fn current_line(lines: &[Line], position: Duration) -> usize {
    let mut at = 0;
    for (index, line) in lines.iter().enumerate() {
        if line.at <= position {
            at = index;
        } else {
            break;
        }
    }
    at
}
