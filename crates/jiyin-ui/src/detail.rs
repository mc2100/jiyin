//! The pages of an album, an artist and a playlist: a cover, what the source
//! says of it, and what it lists, as `ui_album.go`, `ui_artist.go` and
//! `ui_pages.go` draw them.

use crate::home::{album_card, clickable, notice, track_list};
use crate::AppView;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use jiyin_core::{AlbumPage, ArtistPage, Playlist, Track};
use jiyin_player::Player;

/// The width of a page's cover and of an artist's round photo.
const COVER: f32 = 212.0;

pub fn album(
    page: &AlbumPage,
    view: &AppView,
    theme: &Theme,
    _cx: &mut Context<AppView>,
) -> AnyElement {
    let album = &page.album;
    let artists = album
        .artists
        .iter()
        .map(|artist| artist.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let mut about: Vec<String> = Vec::new();
    if let Some(released) = album.released.as_deref().filter(|date| !date.is_empty()) {
        about.push(released.to_string());
    }
    about.push(song_count(page.tracks.len()));
    let about = about.join(" · ");
    let mut children: Vec<AnyElement> = Vec::new();
    children.push(detail_header(
        "Album",
        &album.name,
        album.image_url.as_deref(),
        false,
        Some(&artists),
        &about,
        None,
        &page.tracks,
        view,
        theme,
    ));
    if page.tracks.is_empty() {
        children.push(notice("No songs", theme));
    } else {
        children.push(track_list(&page.tracks, &view.player, theme));
    }
    v_flex().gap_8().children(children).into_any_element()
}

pub fn artist(
    page: &ArtistPage,
    view: &AppView,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let artist = &page.artist;
    let mut about: Vec<String> = Vec::new();
    if !page.tracks.is_empty() {
        about.push(song_count(page.tracks.len()));
    }
    if !page.albums.is_empty() {
        about.push(album_count(page.albums.len()));
    }
    let about = about.join(" · ");
    let tab = if page.tracks.is_empty() {
        1
    } else if page.albums.is_empty() {
        0
    } else {
        view.artist_tab.min(1)
    };
    let mut children: Vec<AnyElement> = Vec::new();
    children.push(detail_header(
        "Artist",
        &artist.name,
        artist.image_url.as_deref(),
        true,
        None,
        &about,
        None,
        &page.tracks,
        view,
        theme,
    ));
    // What the artist's page lists, and, when there is a choice, which of
    // the two: as MyGo heads the list rather than the header.
    let songs = Button::new("tab-songs")
        .ghost()
        .label("Songs")
        .toggled(tab == 0)
        .on_click(cx.listener(|view, _, _, cx| {
            view.artist_tab = 0;
            cx.notify();
        }));
    let albums = Button::new("tab-albums")
        .ghost()
        .label("Albums")
        .toggled(tab == 1)
        .on_click(cx.listener(|view, _, _, cx| {
            view.artist_tab = 1;
            cx.notify();
        }));
    let mut list_heading = h_flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .text_size(px(19.))
                .font_bold()
                .text_color(theme.foreground)
                .child(if tab == 1 { "Albums" } else { "Songs" }),
        );
    if !page.tracks.is_empty() && !page.albums.is_empty() {
        list_heading = list_heading
            .child(div().flex_1())
            .child(
                h_flex()
                    .gap_1()
                    .rounded(theme.radius)
                    .bg(theme.muted)
                    .p(px(2.))
                    .child(songs)
                    .child(albums),
            );
    }
    children.push(list_heading.into_any_element());
    if tab == 1 {
        if page.albums.is_empty() {
            children.push(notice("No albums", theme));
        } else {
            let cards: Vec<AnyElement> = page
                .albums
                .iter()
                .map(|album| {
                    clickable(
                        format!("album-{}", album.id),
                        crate::Route::Album(album.id.clone()),
                        album_card(album, theme),
                        cx,
                    )
                })
                .collect();
            children.push(h_flex().flex_wrap().gap_4().children(cards).into_any_element());
        }
    } else if page.tracks.is_empty() {
        children.push(notice("No songs", theme));
    } else {
        children.push(track_list(&page.tracks, &view.player, theme));
    }
    v_flex().gap_8().children(children).into_any_element()
}

pub fn playlist(
    page: &Playlist,
    view: &AppView,
    theme: &Theme,
    _cx: &mut Context<AppView>,
) -> AnyElement {
    let mut about: Vec<String> = Vec::new();
    if let Some(owner) = page.owner.as_deref().filter(|owner| !owner.is_empty()) {
        about.push(owner.to_string());
    }
    about.push(song_count(page.tracks.len()));
    let about = about.join(" · ");
    let mut children: Vec<AnyElement> = Vec::new();
    children.push(detail_header(
        "Playlist",
        &page.name,
        page.image_url.as_deref(),
        false,
        None,
        &about,
        page.description.as_deref(),
        &page.tracks,
        view,
        theme,
    ));
    if page.tracks.is_empty() {
        children.push(notice("Songs you like will show here", theme));
    } else {
        children.push(track_list(&page.tracks, &view.player, theme));
    }
    v_flex().gap_8().children(children).into_any_element()
}

fn detail_header(
    kind: &str,
    title: &str,
    image: Option<&str>,
    round: bool,
    credits: Option<&str>,
    about: &str,
    description: Option<&str>,
    tracks: &[Track],
    view: &AppView,
    theme: &Theme,
) -> AnyElement {
    let cover = match image {
        Some(url) if !url.is_empty() => img(crate::artwork(url))
            .size(px(COVER))
            .when(round, |picture| picture.rounded_full())
            .when(!round, |picture| picture.rounded(px(14.)))
            .into_any_element(),
        _ => div()
            .size(px(COVER))
            .when(round, |picture| picture.rounded_full())
            .when(!round, |picture| picture.rounded(px(14.)))
            .bg(theme.muted)
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(if round { IconName::User } else { IconName::Disc })
                    .size(px(56.))
                    .text_color(theme.muted_foreground),
            )
            .into_any_element(),
    };
    h_flex()
        .gap_7()
        .items_end()
        .child(cover)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(theme.primary)
                        .child(kind.to_string()),
                )
                .child(
                    div()
                        .text_3xl()
                        .font_bold()
                        .text_color(theme.foreground)
                        .child(title.to_string()),
                )
                .children(credits.filter(|credits| !credits.is_empty()).map(|credits| {
                    div()
                        .text_size(px(13.))
                        .text_color(theme.muted_foreground)
                        .child(credits.to_string())
                }))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme.muted_foreground)
                        .child(about.to_string()),
                )
                .children(description.filter(|text| !text.trim().is_empty()).map(|text| {
                    div()
                        .text_size(px(12.5))
                        .text_color(theme.muted_foreground)
                        .child(text.replace('\n', " "))
                }))
                .child(play_buttons(tracks, &view.player, theme)),
        )
        .into_any_element()
}

fn play_buttons(tracks: &[Track], player: &Player, theme: &Theme) -> AnyElement {
    let queue = tracks.to_vec();
    let start = crate::first_playable(tracks);
    let play = player.clone();
    let shuffle_queue = tracks.to_vec();
    let shuffle = player.clone();
    let _ = theme;
    h_flex()
        .mt(px(10.))
        .gap(px(10.))
        .child(
            Button::new("page-play")
                .primary()
                .icon(IconName::Play)
                .label("Play")
                .on_click(move |_, _, _| play.play_queue(queue.clone(), start)),
        )
        .child(
            Button::new("page-shuffle")
                .ghost()
                .icon(IconName::Shuffle)
                .label("Shuffle")
                .on_click(move |_, _, _| shuffle.play_shuffled(shuffle_queue.clone())),
        )
        .into_any_element()
}

fn song_count(count: usize) -> String {
    if count == 1 {
        "1 song".to_string()
    } else {
        format!("{count} songs")
    }
}

fn album_count(count: usize) -> String {
    if count == 1 {
        "1 album".to_string()
    } else {
        format!("{count} albums")
    }
}
