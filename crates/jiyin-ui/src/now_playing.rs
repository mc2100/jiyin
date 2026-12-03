//! Now Playing: the track large, its words or what plays next beside it, and
//! the controls under them. This is a growing cut of `ui_nowplaying.go`; the
//! stage and the cover wall follow in M4, and `LyricsLayout` will decide how
//! the words are laid out in M6.

use crate::{player_bar, AppView};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use jiyin_lyrics::Line;
use jiyin_player::{Player, Repeat, Snapshot};
use std::time::Duration;

/// Which pane Now Playing shows beside its cover.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum NowPane {
    #[default]
    Lyrics,
    Queue,
}

pub fn render(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let theme = cx.theme().clone();
    let snapshot = view.player.snapshot();
    let player = view.player.clone();
    let shuffle_player = view.player.clone();
    let repeat_player = view.player.clone();
    let repeat_icon = match snapshot.repeat {
        Repeat::Off => IconName::RepeatOff,
        Repeat::All => IconName::Repeat,
        Repeat::One => IconName::Repeat1,
    };
    let track = snapshot.track.clone();
    let title = track
        .as_ref()
        .map(|track| track.name.clone())
        .unwrap_or_else(|| "Nothing playing".into());
    let artists = track
        .as_ref()
        .map(|track| track.artist_names())
        .unwrap_or_default();
    let image = track
        .as_ref()
        .and_then(|track| track.album.image_url.clone())
        .filter(|url| !url.is_empty());

    let cover = match image {
        Some(url) => img(crate::artwork(&url))
            .size(px(300.))
            .rounded(px(18.))
            .into_any_element(),
        None => div()
            .size(px(300.))
            .rounded(px(18.))
            .bg(theme.muted)
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::Music)
                    .size(px(64.))
                    .text_color(theme.muted_foreground),
            )
            .into_any_element(),
    };

    let toggle = Button::new("np-toggle")
        .primary()
        .icon(if snapshot.playing {
            IconName::Pause
        } else {
            IconName::Play
        })
        .on_click(move |_, _, _| player.toggle_play());
    let controls = h_flex()
        .gap_2()
        .items_center()
        .child(
            Button::new("np-prev")
                .ghost()
                .icon(IconName::SkipBack)
                .on_click({
                    let player = view.player.clone();
                    move |_, _, _| player.prev()
                }),
        )
        .child(toggle)
        .child(
            Button::new("np-next")
                .ghost()
                .icon(IconName::SkipForward)
                .on_click({
                    let player = view.player.clone();
                    move |_, _, _| player.next()
                }),
        )
        .child(
            Button::new("np-shuffle")
                .ghost()
                .icon(IconName::Shuffle)
                .toggled(snapshot.shuffle)
                .on_click(move |_, _, _| shuffle_player.toggle_shuffle()),
        )
        .child(
            Button::new("np-repeat")
                .ghost()
                .icon(repeat_icon)
                .toggled(snapshot.repeat != Repeat::Off)
                .on_click(move |_, _, _| repeat_player.cycle_repeat()),
        );

    div()
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full()
        .bg(theme.background)
        .child(
            v_flex()
                .size_full()
                .px_8()
                .py_5()
                .gap_4()
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("np-close")
                                .ghost()
                                .icon(IconName::ChevronDown)
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.now_playing = false;
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .text_color(theme.muted_foreground)
                                .child("Now Playing"),
                        ),
                )
                .child(pane_tabs(view, cx))
                .child(
                    h_flex()
                        .flex_1()
                        .min_h_0()
                        .gap_10()
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .justify_center()
                                .gap_4()
                                .child(cover)
                                .child(
                                    div()
                                        .max_w(px(360.))
                                        .truncate()
                                        .text_2xl()
                                        .font_bold()
                                        .text_color(theme.foreground)
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .max_w(px(360.))
                                        .truncate()
                                        .text_sm()
                                        .text_color(theme.muted_foreground)
                                        .child(artists),
                                ),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .min_h_0()
                                .gap_3()
                                .when(view.now_pane == NowPane::Lyrics, |pane| {
                                    pane.justify_center()
                                })
                                .child(match view.now_pane {
                                    NowPane::Lyrics => words(&snapshot, &theme),
                                    NowPane::Queue => queue(&snapshot, &view.player, &theme),
                                }),
                        ),
                )
                .child(
                    v_flex()
                        .w_full()
                        .max_w(px(620.))
                        .self_center()
                        .gap_3()
                        .child(controls)
                        .child(player_bar::progress(&snapshot, &theme, cx)),
                ),
        )
        .into_any_element()
}

/// The tabs over the cover, choosing what shows beside it.
fn pane_tabs(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let tab = |id: &'static str, label: &str, pane: NowPane, cx: &mut Context<AppView>| {
        Button::new(id)
            .ghost()
            .label(label)
            .toggled(view.now_pane == pane)
            .on_click(cx.listener(move |view, _, _, cx| {
                view.now_pane = pane;
                cx.notify();
            }))
    };
    h_flex()
        .gap_1()
        .items_center()
        .child(tab("np-tab-lyrics", "Lyrics", NowPane::Lyrics, cx))
        .child(tab("np-tab-queue", "Up Next", NowPane::Queue, cx))
        .into_any_element()
}

/// The whole queue in play order, the track playing marked among the others:
/// a click plays one there, and the list stays as it is.
fn queue(snapshot: &Snapshot, player: &Player, theme: &Theme) -> AnyElement {
    if snapshot.order.is_empty() {
        return div()
            .w_full()
            .text_sm()
            .text_color(theme.muted_foreground)
            .child("Nothing queued yet.")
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

fn queue_row(snapshot: &Snapshot, row: usize, index: usize, player: &Player, theme: &Theme) -> AnyElement {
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
fn words(snapshot: &Snapshot, theme: &Theme) -> AnyElement {
    let message = |text: &str| {
        div()
            .text_sm()
            .text_color(theme.muted_foreground)
            .child(text.to_string())
            .into_any_element()
    };
    let Some(lines) = &snapshot.lyrics else {
        return message(if snapshot.lyrics_loaded {
            "No lyrics"
        } else {
            "Lyrics will show here."
        });
    };
    if lines.is_empty() {
        return message("No lyrics");
    }
    let at = current_line(lines, snapshot.position);
    let from = at.saturating_sub(2);
    let to = (at + 3).min(lines.len());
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
                        .text_size(if singing { px(22.) } else { px(16.) })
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
