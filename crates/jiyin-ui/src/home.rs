//! The content pane: the page's heading and its sections, as a source
//! answered them. Sections of songs play; cards open their page in M4.

use crate::{artwork, clock, AppView, PAGE_PAD};
use gpui_kit::assets::IconName;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use jiyin_core::{Album, Section, Track};
use jiyin_player::Player;

pub fn render(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let theme = cx.theme().clone();
    let mut children: Vec<AnyElement> = Vec::new();
    if let Some(page) = &view.page {
        children.push(heading(page.title.clone(), page.subtitle.clone(), &theme));
        for section in &page.sections {
            children.push(section_view(section, &view.player, &theme));
        }
        if page.sections.is_empty() {
            children.push(notice("Nothing here yet.", &theme));
        }
    } else if view.loading {
        children.push(notice("Loading…", &theme));
    } else if !view.error.is_empty() {
        children.push(notice(&view.error, &theme));
    }
    v_flex()
        .flex_1()
        .min_w_0()
        .h_full()
        .px(px(PAGE_PAD))
        .py_6()
        .gap_8()
        .children(children)
        .overflow_y_scrollbar()
        .into_any_element()
}

fn heading(title: Option<String>, subtitle: Option<String>, theme: &Theme) -> AnyElement {
    v_flex()
        .gap_1()
        .child(
            div()
                .text_2xl()
                .font_bold()
                .text_color(theme.foreground)
                .child(title.unwrap_or_else(|| "Home".into())),
        )
        .children(subtitle.map(|subtitle| {
            div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(subtitle)
        }))
        .into_any_element()
}

fn section_view(section: &Section, player: &Player, theme: &Theme) -> AnyElement {
    let mut children: Vec<AnyElement> = Vec::new();
    if let Some(title) = &section.title {
        children.push(
            div()
                .text_lg()
                .font_semibold()
                .text_color(theme.foreground)
                .child(title.clone())
                .into_any_element(),
        );
    }
    if !section.tracks.is_empty() {
        children.push(track_list(&section.tracks, player, theme));
    }
    if !section.albums.is_empty() {
        children.push(card_row(
            section
                .albums
                .iter()
                .map(|album| album_card(album, theme))
                .collect(),
        ));
    }
    if !section.artists.is_empty() {
        children.push(card_row(
            section
                .artists
                .iter()
                .map(|artist| {
                    card(
                        artist.image_url.as_deref(),
                        &artist.name,
                        None,
                        px(112.),
                        true,
                        theme,
                    )
                })
                .collect(),
        ));
    }
    if !section.playlists.is_empty() {
        children.push(card_row(
            section
                .playlists
                .iter()
                .map(|playlist| {
                    card(
                        playlist.image_url.as_deref(),
                        &playlist.name,
                        playlist.owner.as_deref(),
                        px(160.),
                        false,
                        theme,
                    )
                })
                .collect(),
        ));
    }
    if children.is_empty() {
        if let Some(empty) = &section.empty {
            children.push(notice(empty, theme));
        }
    }
    v_flex().gap_3().children(children).into_any_element()
}

fn card_row(cards: Vec<AnyElement>) -> AnyElement {
    h_flex()
        .gap_4()
        .children(cards)
        .into_any_element()
}

fn album_card(album: &Album, theme: &Theme) -> AnyElement {
    let artists = album
        .artists
        .iter()
        .map(|artist| artist.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    card(
        album.image_url.as_deref(),
        &album.name,
        (!artists.is_empty()).then_some(artists.as_str()),
        px(160.),
        false,
        theme,
    )
}

fn card(
    image: Option<&str>,
    title: &str,
    subtitle: Option<&str>,
    size: Pixels,
    round: bool,
    theme: &Theme,
) -> AnyElement {
    let picture = match image {
        Some(url) if !url.is_empty() => img(artwork(url))
            .size(size)
            .when(round, |picture| picture.rounded_full())
            .when(!round, |picture| picture.rounded(theme.radius))
            .into_any_element(),
        _ => div()
            .size(size)
            .when(round, |picture| picture.rounded_full())
            .when(!round, |picture| picture.rounded(theme.radius))
            .bg(theme.muted)
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::Disc)
                    .size(px(28.))
                    .text_color(theme.muted_foreground),
            )
            .into_any_element(),
    };
    v_flex()
        .w(size)
        .flex_shrink_0()
        .gap_2()
        .child(picture)
        .child(
            div()
                .w_full()
                .truncate()
                .text_sm()
                .text_color(theme.foreground)
                .child(title.to_string()),
        )
        .children(subtitle.map(|subtitle| {
            div()
                .w_full()
                .truncate()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(subtitle.to_string())
        }))
        .into_any_element()
}

fn track_list(tracks: &[Track], player: &Player, theme: &Theme) -> AnyElement {
    let rows: Vec<AnyElement> = tracks
        .iter()
        .enumerate()
        .map(|(index, track)| track_row(tracks, index, track, player, theme))
        .collect();
    v_flex().gap_1().children(rows).into_any_element()
}

fn track_row(
    tracks: &[Track],
    index: usize,
    track: &Track,
    player: &Player,
    theme: &Theme,
) -> AnyElement {
    let queue = tracks.to_vec();
    let player = player.clone();
    let album = track.album.name.clone();
    let hover = theme.muted;
    h_flex()
        .id(("track", index))
        .w_full()
        .h(px(40.))
        .px_2()
        .gap_3()
        .items_center()
        .rounded(theme.radius)
        .cursor_pointer()
        .hover(move |row| row.bg(hover))
        .child(
            div()
                .w(px(24.))
                .text_xs()
                .text_color(theme.muted_foreground)
                .child((index + 1).to_string()),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .text_sm()
                        .text_color(theme.foreground)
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
                .w(px(200.))
                .truncate()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(album),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(clock(track.duration)),
        )
        .on_click(move |_, _, _| player.play_track(queue.clone(), index))
        .into_any_element()
}

fn notice(message: &str, theme: &Theme) -> AnyElement {
    div()
        .py_8()
        .text_sm()
        .text_color(theme.muted_foreground)
        .child(message.to_string())
        .into_any_element()
}
