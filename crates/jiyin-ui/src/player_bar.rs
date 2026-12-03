//! The player bar: what is playing, the controls, the progress through it and
//! the volume. The bar is scrubbed by pressing or dragging on it.

use crate::settings::Language;
use crate::{artwork, clock, i18n, AppView, PLAYER_BAR_HEIGHT};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::*;
use gpui_kit::*;
use jiyin_core::Track;
use jiyin_player::{Repeat, Snapshot};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

pub fn render(view: &AppView, cx: &mut Context<AppView>) -> Div {
    let theme = cx.theme().clone();
    let snapshot = view.player.snapshot();
    v_flex()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(px(PLAYER_BAR_HEIGHT))
        .flex_shrink_0()
        .border_t_1()
        .border_color(theme.border)
        .bg(theme.background)
        .px(px(20.))
        .child(
            h_flex()
                .h_full()
                .gap(px(20.))
                .items_center()
                .child(
                    div()
                        .id("open-now-playing")
                        .flex_1()
                        .min_w(px(150.))
                        .cursor_pointer()
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.now_playing = true;
                            cx.notify();
                        }))
                        .child(track_info(snapshot.track.as_ref(), &theme, view.lang)),
                )
                .child(
                    v_flex()
                        .w(px(440.))
                        .flex_shrink(1.0)
                        .min_w(px(300.))
                        .justify_center()
                        .gap_1()
                        .child(transport(&snapshot, view))
                        .child(progress(&snapshot, &theme, cx)),
                )
                .child(right_controls(&snapshot, &theme, cx)),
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

/// The row of controls, as MyGo orders them: shuffle, previous, play, next,
/// repeat.
fn transport(snapshot: &Snapshot, view: &AppView) -> AnyElement {
    let repeat_icon = match snapshot.repeat {
        Repeat::Off => IconName::RepeatOff,
        Repeat::All => IconName::Repeat,
        Repeat::One => IconName::Repeat1,
    };
    let toggle_player = view.player.clone();
    let shuffle_player = view.player.clone();
    let repeat_player = view.player.clone();
    h_flex()
        .justify_center()
        .items_center()
        .gap_1()
        .child(
            Button::new("shuffle")
                .ghost()
                .icon(IconName::Shuffle)
                .toggled(snapshot.shuffle)
                .on_click(move |_, _, _| shuffle_player.toggle_shuffle()),
        )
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
                .on_click(move |_, _, _| toggle_player.toggle_play()),
        )
        .child(control_button(
            "next",
            IconName::SkipForward,
            view.player.clone(),
            |player| player.next(),
        ))
        .child(
            Button::new("repeat")
                .ghost()
                .icon(repeat_icon)
                .toggled(snapshot.repeat != Repeat::Off)
                .on_click(move |_, _, _| repeat_player.cycle_repeat()),
        )
        .into_any_element()
}

fn track_info(track: Option<&Track>, theme: &Theme, language: Language) -> Div {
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
        None => (
            i18n::tr(language, "Nothing playing").to_string(),
            String::new(),
        ),
    };
    h_flex()
        .w_full()
        .gap_3()
        .items_center()
        .child(picture)
        .child(
            v_flex()
                .min_w_0()
                .flex_1()
                .gap(px(3.))
                .child(
                    div()
                        .truncate()
                        .text_size(px(13.5))
                        .font_semibold()
                        .text_color(theme.foreground)
                        .child(title),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(theme.muted_foreground)
                        .child(subtitle),
                ),
        )
}

pub(crate) fn progress(
    snapshot: &Snapshot,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> Div {
    progress_bars(
        "seek-track",
        snapshot,
        theme.muted,
        theme.primary,
        theme.muted_foreground,
        cx,
    )
}

/// A seek bar alone, as Now Playing draws it under the cover: no clock beside
/// it, the times in a row of their own.
pub(crate) fn scrubber_on_dark(
    snapshot: &Snapshot,
    height: f32,
    track_colour: Hsla,
    fill_colour: Hsla,
    cx: &mut Context<AppView>,
) -> Stateful<Div> {
    let total = snapshot.duration.as_millis() as i64;
    let position = (snapshot.position.as_millis() as i64).min(total);
    let ratio = if total > 0 {
        position as f32 / total as f32
    } else {
        0.0
    };
    let duration = snapshot.duration;
    let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
    let down_bounds = bounds.clone();
    let move_bounds = bounds.clone();
    let paint_bounds = bounds;
    div()
        .id("np-scrub")
        .relative()
        .w_full()
        .h(px(height))
        .flex()
        .items_center()
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, event: &MouseDownEvent, _, _| {
                if let Some(area) = down_bounds.get() {
                    seek(view, duration, ratio_at(event.position, area));
                }
            }),
        )
        .on_mouse_move(cx.listener(move |view, event: &MouseMoveEvent, _, _| {
            if event.dragging() {
                if let Some(area) = move_bounds.get() {
                    seek(view, duration, ratio_at(event.position, area));
                }
            }
        }))
        .child(
            div()
                .w_full()
                .h(px(4.))
                .rounded_full()
                .bg(track_colour)
                .child(
                    div()
                        .h_full()
                        .rounded_full()
                        .bg(fill_colour)
                        .w(relative(ratio)),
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
        )
}

fn progress_bars(
    id: &'static str,
    snapshot: &Snapshot,
    track_colour: Hsla,
    fill_colour: Hsla,
    text_colour: Hsla,
    cx: &mut Context<AppView>,
) -> Div {
    let total = snapshot.duration.as_millis() as i64;
    let position = (snapshot.position.as_millis() as i64).min(total);
    let ratio = if total > 0 {
        position as f32 / total as f32
    } else {
        0.0
    };
    let duration = snapshot.duration;
    let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
    let down_bounds = bounds.clone();
    let move_bounds = bounds.clone();
    let paint_bounds = bounds;
    h_flex()
        .w_full()
        .gap_2()
        .items_center()
        .child(
            div()
                .w(px(34.))
                .text_size(px(10.5))
                .text_color(text_colour)
                .text_right()
                .child(clock(position)),
        )
        .child(
            div()
                .id(id)
                .relative()
                .flex_1()
                .h(px(14.))
                .flex()
                .items_center()
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |view, event: &MouseDownEvent, _, _| {
                        if let Some(area) = down_bounds.get() {
                            seek(view, duration, ratio_at(event.position, area));
                        }
                    }),
                )
                .on_mouse_move(cx.listener(move |view, event: &MouseMoveEvent, _, _| {
                    if event.dragging() {
                        if let Some(area) = move_bounds.get() {
                            seek(view, duration, ratio_at(event.position, area));
                        }
                    }
                }))
                .child(
                    div()
                        .w_full()
                        .h(px(4.))
                        .rounded_full()
                        .bg(track_colour)
                        .child(
                            div()
                                .h_full()
                                .rounded_full()
                                .bg(fill_colour)
                                .w(relative(ratio)),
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
        .child(
            div()
                .w(px(34.))
                .text_size(px(10.5))
                .text_color(text_colour)
                .child(clock(total)),
        )
}

/// Where on a bar a pointer is, 0 to 1.
fn ratio_at(position: Point<Pixels>, area: Bounds<Pixels>) -> f32 {
    let width = f32::from(area.size.width);
    if width <= 0.0 {
        return 0.0;
    }
    ((f32::from(position.x) - f32::from(area.origin.x)) / width).clamp(0.0, 1.0)
}

/// Seeks to a place in the track, by the fraction of it.
fn seek(view: &AppView, duration: Duration, ratio: f32) {
    let millis = duration.as_millis() as f32 * ratio;
    view.player.seek(Duration::from_millis(millis as u64));
}

fn right_controls(
    snapshot: &Snapshot,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> Div {
    let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
    let down_bounds = bounds.clone();
    let move_bounds = bounds.clone();
    let paint_bounds = bounds;
    let muted = theme.muted_foreground;
    let hover = theme.muted;
    h_flex()
        .flex_1()
        .flex_shrink(0.0)
        .justify_end()
        .items_center()
        .gap(px(4.))
        .child(
            div()
                .id("bar-lyrics")
                .flex()
                .items_center()
                .justify_center()
                .size(px(28.))
                .rounded(theme.radius)
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(Icon::new(IconName::AudioLines).size(px(16.)).text_color(muted))
                .on_click(cx.listener(|view, _, _, cx| {
                    view.now_playing = true;
                    view.now_pane = crate::now_playing::NowPane::Lyrics;
                    cx.notify();
                })),
        )
        .child(
            div()
                .id("bar-queue")
                .flex()
                .items_center()
                .justify_center()
                .size(px(28.))
                .rounded(theme.radius)
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(Icon::new(IconName::ListMusic).size(px(16.)).text_color(muted))
                .on_click(cx.listener(|view, _, _, cx| {
                    view.now_playing = true;
                    view.now_pane = crate::now_playing::NowPane::Queue;
                    cx.notify();
                })),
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
                        .id("volume-track")
                        .relative()
                        .w(px(80.))
                        .h(px(16.))
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |view, event: &MouseDownEvent, _, _| {
                                if let Some(area) = down_bounds.get() {
                                    view.player.set_volume(ratio_at(event.position, area));
                                }
                            }),
                        )
                        .on_mouse_move(cx.listener(
                            move |view, event: &MouseMoveEvent, _, _| {
                                if event.dragging() {
                                    if let Some(area) = move_bounds.get() {
                                        view.player.set_volume(ratio_at(event.position, area));
                                    }
                                }
                            },
                        ))
                        .child(
                            div()
                                .w_full()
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
                ),
        )
}
