//! Now Playing: the track large, its words around where it is, and the
//! controls under them. This is a first cut of `ui_nowplaying.go`; the stage,
//! the cover wall and the queue follow in M4, and `LyricsLayout` will decide
//! how the words are laid out in M6.

use crate::{player_bar, AppView};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::*;
use gpui_kit::*;
use jiyin_lyrics::Line;
use jiyin_player::{Repeat, Snapshot};
use std::time::Duration;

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
                                .justify_center()
                                .gap_3()
                                .child(words(&snapshot, &theme)),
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
