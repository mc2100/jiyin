//! The player bar: what is playing, the controls, the progress through it and
//! the volume. Scrubbing by dragging comes with the Now Playing page in M4.

use crate::{artwork, clock, AppView, PLAYER_BAR_HEIGHT};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::*;
use gpui_kit::*;
use jiyin_core::Track;
use jiyin_player::{Repeat, Snapshot};

pub fn render(view: &AppView, cx: &mut Context<AppView>) -> Div {
    let theme = cx.theme().clone();
    let snapshot = view.player.snapshot();
    let player = view.player.clone();
    v_flex()
        .h(px(PLAYER_BAR_HEIGHT))
        .w_full()
        .flex_shrink_0()
        .border_t_1()
        .border_color(theme.border)
        .bg(theme.background)
        .child(
            h_flex()
                .h_full()
                .px_4()
                .gap_4()
                .items_center()
                .child(track_info(snapshot.track.as_ref(), &theme))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .max_w(px(560.))
                        .justify_center()
                        .gap_1()
                        .child(
                            h_flex()
                                .justify_center()
                                .items_center()
                                .gap_1()
                                .child(control_button(
                                    "prev",
                                    IconName::SkipBack,
                                    view.player.clone(),
                                    |player| player.prev(),
                                ))
                                .child(
                                    Button::new("toggle")
                                        .primary()
                                        .icon(if snapshot.playing {
                                            IconName::Pause
                                        } else {
                                            IconName::Play
                                        })
                                        .on_click(move |_, _, _| player.toggle_play()),
                                )
                                .child(control_button(
                                    "next",
                                    IconName::SkipForward,
                                    view.player.clone(),
                                    |player| player.next(),
                                )),
                        )
                        .child(progress(&snapshot, &theme)),
                )
                .child(right_controls(&snapshot, &view.player, &theme)),
        )
}

fn control_button(
    id: &'static str,
    icon: IconName,
    player: jiyin_player::Player,
    action: impl Fn(&jiyin_player::Player) + 'static,
) -> Button {
    Button::new(id)
        .ghost()
        .icon(icon)
        .on_click(move |_, _, _| action(&player))
}

fn track_info(track: Option<&Track>, theme: &Theme) -> Div {
    let picture = track
        .and_then(|track| track.album.image_url.as_deref())
        .filter(|url| !url.is_empty())
        .map(|url| {
            img(artwork(url))
                .size(px(48.))
                .rounded(theme.radius)
                .into_any_element()
        })
        .unwrap_or_else(|| {
            div()
                .size(px(48.))
                .rounded(theme.radius)
                .bg(theme.muted)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::new(IconName::Music)
                        .size(px(20.))
                        .text_color(theme.muted_foreground),
                )
                .into_any_element()
        });
    let (title, subtitle) = match track {
        Some(track) => (track.name.clone(), track.artist_names()),
        None => ("Nothing playing".into(), String::new()),
    };
    h_flex()
        .w(px(280.))
        .flex_shrink_0()
        .gap_3()
        .items_center()
        .child(picture)
        .child(
            v_flex()
                .min_w_0()
                .flex_1()
                .child(
                    div()
                        .truncate()
                        .text_sm()
                        .text_color(theme.foreground)
                        .child(title),
                )
                .child(
                    div()
                        .truncate()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(subtitle),
                ),
        )
}

fn progress(snapshot: &Snapshot, theme: &Theme) -> Div {
    let total = snapshot.duration.as_millis() as i64;
    let position = (snapshot.position.as_millis() as i64).min(total);
    let ratio = if total > 0 {
        position as f32 / total as f32
    } else {
        0.0
    };
    h_flex()
        .w_full()
        .gap_2()
        .items_center()
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(clock(position)),
        )
        .child(
            div()
                .flex_1()
                .h(px(4.))
                .rounded_full()
                .bg(theme.muted)
                .child(
                    div()
                        .h_full()
                        .rounded_full()
                        .bg(theme.primary)
                        .w(relative(ratio)),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(clock(total)),
        )
}

fn right_controls(snapshot: &Snapshot, player: &jiyin_player::Player, theme: &Theme) -> Div {
    let repeat_icon = match snapshot.repeat {
        Repeat::Off => IconName::RepeatOff,
        Repeat::All => IconName::Repeat,
        Repeat::One => IconName::Repeat1,
    };
    let shuffle_player = player.clone();
    let repeat_player = player.clone();
    h_flex()
        .w(px(220.))
        .flex_shrink_0()
        .justify_end()
        .items_center()
        .gap_1()
        .child(
            Button::new("shuffle")
                .ghost()
                .icon(IconName::Shuffle)
                .toggled(snapshot.shuffle)
                .on_click(move |_, _, _| shuffle_player.toggle_shuffle()),
        )
        .child(
            Button::new("repeat")
                .ghost()
                .icon(repeat_icon)
                .toggled(snapshot.repeat != Repeat::Off)
                .on_click(move |_, _, _| repeat_player.cycle_repeat()),
        )
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .child(
                    Icon::new(IconName::Volume2)
                        .size(px(16.))
                        .text_color(theme.muted_foreground),
                )
                .child(
                    div()
                        .w(px(80.))
                        .h(px(4.))
                        .rounded_full()
                        .bg(theme.muted)
                        .child(
                            div()
                                .h_full()
                                .rounded_full()
                                .bg(theme.foreground)
                                .w(relative(snapshot.volume)),
                        ),
                ),
        )
}
