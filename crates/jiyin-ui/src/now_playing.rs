//! Now Playing: the track large, its words or what plays next beside it, and
//! the controls under them. This is a growing cut of `ui_nowplaying.go`: the
//! stage shows the words over the whole pane, the wall every cover in the
//! queue, and `LyricsLayout` will decide how the words are laid out in M6.

use crate::{player_bar, AppView, TOP_BAR_HEIGHT};
use crate::i18n;
use crate::settings::Language;
use gpui_kit::assets::IconName;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use jiyin_lyrics::Line;
use jiyin_player::{Player, Repeat, Snapshot};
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

/// Which pane Now Playing shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum NowPane {
    #[default]
    Lyrics,
    Stage,
    Queue,
    Wall,
}

pub fn render(view: &AppView, window: &mut Window, cx: &mut Context<AppView>) -> AnyElement {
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
    let track = snapshot.track.clone();
    let image = track
        .as_ref()
        .and_then(|track| track.album.image_url.clone())
        .filter(|url| !url.is_empty());

    let content = match view.now_pane {
        NowPane::Stage => stage(&snapshot, &dark, &view.player, view.lang, cx),
        NowPane::Wall => wall(&snapshot, &dark, &view.player, view.lang, cx),
        NowPane::Lyrics | NowPane::Queue => {
            let title = track
                .as_ref()
                .map(|track| track.name.clone())
                .unwrap_or_else(|| i18n::tr(view.lang, "Nothing playing").into());
            let artists = track
                .as_ref()
                .map(|track| track.artist_names())
                .unwrap_or_default();
            let cover = match image {
                Some(url) => img(crate::artwork(&url))
                    .size(px(320.))
                    .rounded(px(18.))
                    .into_any_element(),
                None => div()
                    .size(px(320.))
                    .rounded(px(18.))
                    .bg(dark.muted)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Icon::new(IconName::Music)
                            .size(px(64.))
                            .text_color(dark.muted_foreground),
                    )
                    .into_any_element(),
            };
            h_flex()
                .flex_1()
                .min_h_0()
                .gap(px(72.))
                .child(
                    v_flex()
                        .w(px(340.))
                        .flex_shrink(0.0)
                        .h_full()
                        .justify_end()
                        .gap(px(18.))
                        .child(cover)
                        .child(
                            v_flex()
                                .gap_1()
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
                        )
                        .child(player_bar::progress_on_dark(&snapshot, cx))
                        .child(controls(
                            &snapshot,
                            &view.player,
                            dark.primary,
                        )),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .when(view.now_pane == NowPane::Lyrics, |pane| {
                            pane.justify_center()
                        })
                        .child(match view.now_pane {
                            NowPane::Lyrics => words(&snapshot, &dark, view.lang, 2, 22., 16.),
                            _ => queue(&snapshot, &view.player, &dark, view.lang),
                        }),
                )
                .into_any_element()
        }
    };

    div()
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full()
        .bg(ink)
        .child(
            v_flex()
                .size_full()
                .px(px(32.))
                .py(px(20.))
                .gap_3()
                .child(
                    h_flex()
                        .h(px(TOP_BAR_HEIGHT))
                        .items_center()
                        .justify_center()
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
                        ),
                )
                .child(
                    h_flex()
                        .h(px(32.))
                        .items_center()
                        .justify_center()
                        .child(pane_tabs(view, cx)),
                )
                .child(content)
                .child(
                    h_flex()
                        .absolute()
                        .top_0()
                        .right_0()
                        .children(crate::app_view::window_controls(window, &dark, cx)),
                ),
        )
        .into_any_element()
}

/// The transport: what plays before and after, and how it repeats.
fn controls(snapshot: &Snapshot, player: &Player, accent: Hsla) -> AnyElement {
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
    let hover = white(0.10);
    h_flex()
        .gap_1()
        .items_center()
        .child(
            div()
                .id("np-shuffle")
                .flex()
                .items_center()
                .justify_center()
                .size(px(36.))
                .rounded_full()
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(
                    Icon::new(IconName::Shuffle)
                        .size(px(17.))
                        .text_color(if snapshot.shuffle { accent } else { white(0.5) }),
                )
                .on_click(move |_, _, _| shuffle_player.toggle_shuffle()),
        )
        .child(
            div()
                .id("np-prev")
                .flex()
                .items_center()
                .justify_center()
                .size(px(40.))
                .rounded_full()
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(
                    Icon::new(IconName::SkipBack)
                        .size(px(22.))
                        .text_color(white(0.9)),
                )
                .on_click(move |_, _, _| prev_player.prev()),
        )
        .child(
            div()
                .id("np-toggle")
                .flex()
                .items_center()
                .justify_center()
                .size(px(46.))
                .rounded_full()
                .bg(accent)
                .cursor_pointer()
                .hover(move |this| this.opacity(0.9))
                .child(
                    Icon::new(if snapshot.playing {
                        IconName::Pause
                    } else {
                        IconName::Play
                    })
                    .size(px(20.))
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
                .size(px(40.))
                .rounded_full()
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(
                    Icon::new(IconName::SkipForward)
                        .size(px(22.))
                        .text_color(white(0.9)),
                )
                .on_click(move |_, _, _| next_player.next()),
        )
        .child(
            div()
                .id("np-repeat")
                .flex()
                .items_center()
                .justify_center()
                .size(px(36.))
                .rounded_full()
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(
                    Icon::new(repeat_icon)
                        .size(px(17.))
                        .text_color(if snapshot.repeat != Repeat::Off {
                            accent
                        } else {
                            white(0.5)
                        }),
                )
                .on_click(move |_, _, _| repeat_player.cycle_repeat()),
        )
        .into_any_element()
}

/// The tabs over the panes, choosing what Now Playing shows.
fn pane_tabs(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let tabs = [
        (NowPane::Lyrics, view.t("Lyrics")),
        (NowPane::Queue, view.t("Up Next")),
        (NowPane::Stage, view.t("Stage")),
        (NowPane::Wall, view.t("Wall")),
    ];
    let hover = white(0.06);
    h_flex()
        .gap_1()
        .items_center()
        .children(tabs.into_iter().enumerate().map(|(index, (pane, label))| {
            let selected = view.now_pane == pane;
            div()
                .id(("np-tab", index))
                .h(px(30.))
                .px(px(13.))
                .flex()
                .items_center()
                .rounded_full()
                .cursor_pointer()
                .when(selected, |tab| tab.bg(white(0.12)))
                .hover(move |tab| tab.bg(hover))
                .text_size(px(13.))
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

/// The stage: the words large over the whole pane, the slim bar under them.
fn stage(
    snapshot: &Snapshot,
    theme: &Theme,
    player: &Player,
    language: Language,
    cx: &mut Context<AppView>,
) -> AnyElement {
    v_flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .gap_6()
        .child(
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .items_center()
                .justify_center()
                .child(words(snapshot, theme, language, 4, 34., 20.)),
        )
        .child(slim_bar(snapshot, theme, player, cx))
        .into_any_element()
}

/// The wall: every cover in the queue, the song playing over them.
fn wall(
    snapshot: &Snapshot,
    theme: &Theme,
    player: &Player,
    language: Language,
    cx: &mut Context<AppView>,
) -> AnyElement {
    v_flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .gap_4()
        .child(wall_heading(snapshot, theme, language))
        .child(
            v_flex()
                .id("np-wall")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scrollbar()
                .child(
                    h_flex().flex_wrap().w_full().gap(px(14.)).children(
                        (0..snapshot.queue.len())
                            .map(|index| wall_tile(snapshot, index, theme, player))
                            .collect::<Vec<_>>(),
                    ),
                ),
        )
        .child(slim_bar(snapshot, theme, player, cx))
        .into_any_element()
}

/// The song playing, over the wall: its name and the line sung.
fn wall_heading(snapshot: &Snapshot, theme: &Theme, language: Language) -> AnyElement {
    let track = snapshot.track.as_ref();
    let title = track
        .map(|track| track.name.clone())
        .unwrap_or_else(|| i18n::tr(language, "Nothing playing").into());
    let line = snapshot
        .lyrics
        .as_ref()
        .filter(|lines| !lines.is_empty())
        .map(|lines| lines[current_line(lines, snapshot.position)].text.clone())
        .or_else(|| track.map(|track| track.artist_names()))
        .unwrap_or_default();
    v_flex()
        .w_full()
        .gap_1()
        .child(
            div()
                .truncate()
                .text_lg()
                .font_bold()
                .text_color(theme.foreground)
                .child(title),
        )
        .child(
            div()
                .truncate()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(line),
        )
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

/// The slim bar along the foot of the stage and the wall: where the track
/// is, and the transport between how far it has gone and how long it runs.
fn slim_bar(
    snapshot: &Snapshot,
    theme: &Theme,
    player: &Player,
    cx: &mut Context<AppView>,
) -> AnyElement {
    v_flex()
        .w_full()
        .max_w(px(720.))
        .self_center()
        .flex_shrink_0()
        .gap_2()
        .child(player_bar::progress_on_dark(snapshot, cx))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap_4()
                .child(
                    h_flex().w(px(88.)).child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(crate::clock(snapshot.position.as_millis() as i64)),
                    ),
                )
                .child(
                    h_flex()
                        .flex_1()
                        .justify_center()
                        .child(controls(snapshot, player, theme.primary)),
                )
                .child(
                    h_flex().w(px(88.)).justify_end().child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(crate::clock(snapshot.duration.as_millis() as i64)),
                    ),
                ),
        )
        .into_any_element()
}

/// The whole queue in play order, the track playing marked among the others:
/// a click plays one there, and the list stays as it is.
fn queue(snapshot: &Snapshot, player: &Player, theme: &Theme, language: Language) -> AnyElement {
    if snapshot.order.is_empty() {
        return div()
            .w_full()
            .text_sm()
            .text_color(theme.muted_foreground)
            .child(i18n::tr(language, "Nothing queued yet."))
            .into_any_element();
    }
    let rows: Vec<AnyElement> = snapshot
        .order
        .iter()
        .enumerate()
        .map(|(row, &index)| queue_row(snapshot, row, index, player, theme))
        .collect();
    v_flex()
        .id("np-queue")
        .w_full()
        .flex_1()
        .min_h_0()
        .gap_1()
        .children(rows)
        .overflow_y_scrollbar()
        .into_any_element()
}

fn queue_row(
    snapshot: &Snapshot,
    row: usize,
    index: usize,
    player: &Player,
    theme: &Theme,
) -> AnyElement {
    let track = &snapshot.queue[index];
    let playing = snapshot.at >= 0 && row == snapshot.at as usize;
    let jump = !playing && !track.unavailable;
    let player = player.clone();
    let hover = theme.muted;
    let cover = match track
        .album
        .image_url
        .as_deref()
        .filter(|url| !url.is_empty())
    {
        Some(url) => img(crate::artwork(url))
            .size(px(40.))
            .rounded(px(7.))
            .into_any_element(),
        None => div()
            .size(px(40.))
            .rounded(px(7.))
            .bg(theme.muted)
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::Music)
                    .size(px(18.))
                    .text_color(theme.muted_foreground),
            )
            .into_any_element(),
    };
    h_flex()
        .id(("np-queue-row", row))
        .w_full()
        .h(px(56.))
        .flex_shrink_0()
        .px_2()
        .gap_3()
        .items_center()
        .rounded(theme.radius)
        .when(playing, |row| row.bg(theme.muted))
        .when(!playing, |row| {
            row.cursor_pointer().hover(move |row| row.bg(hover))
        })
        .when(track.unavailable, |row| row.opacity(0.42))
        .child(cover)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(
                    div()
                        .truncate()
                        .text_sm()
                        .text_color(if playing {
                            theme.primary
                        } else {
                            theme.foreground
                        })
                        .child(track.name.clone()),
                )
                .child(
                    div()
                        .truncate()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(track.artist_names()),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(crate::clock(track.duration)),
        )
        .on_click(move |_, _, _| {
            if jump {
                player.jump(index);
            }
        })
        .into_any_element()
}

/// The words around where the track is: the line singing, its neighbours,
/// and its translation.
fn words(
    snapshot: &Snapshot,
    theme: &Theme,
    language: Language,
    span: usize,
    singing_size: f32,
    rest_size: f32,
) -> AnyElement {
    let message = |text: &str| {
        div()
            .text_sm()
            .text_color(theme.muted_foreground)
            .child(text.to_string())
            .into_any_element()
    };
    let Some(lines) = &snapshot.lyrics else {
        return message(if snapshot.lyrics_loaded {
            i18n::tr(language, "No lyrics")
        } else {
            i18n::tr(language, "Lyrics will show here.")
        });
    };
    if lines.is_empty() {
        return message(i18n::tr(language, "No lyrics"));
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
                .gap_1()
                .child(
                    div()
                        .w_full()
                        .truncate()
                        .text_size(px(if singing { singing_size } else { rest_size }))
                        .font_bold()
                        .text_color(if singing {
                            theme.primary
                        } else {
                            theme.muted_foreground
                        })
                        .child(line.text.clone()),
                )
                .children((!line.translation.is_empty()).then(|| {
                    div()
                        .w_full()
                        .truncate()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(line.translation.clone())
                }))
                .into_any_element()
        })
        .collect();
    v_flex()
        .w_full()
        .gap_4()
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
