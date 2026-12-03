//! The content pane: the page the route names, as the source answered it.
//! Sections of songs play; cards open the page of what they show.

use crate::settings::Language;
use crate::{
    artwork, clock, detail, search, AppView, PageData, Route, PAGE_PAD, PLAYER_BAR_HEIGHT,
    TOP_BAR_HEIGHT,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use jiyin_core::{Album, Browse, Section, Track};
use jiyin_player::Player;

pub fn render(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let theme = cx.theme().clone();
    let mut children: Vec<AnyElement> = Vec::new();
    // The settings come from the app, not from a source.
    if view.route == Route::Settings {
        children.push(crate::settings_page::render(view, &theme, cx));
    }
    match &view.page {
        Some(PageData::Browse(page)) => browse_children(page, view, &theme, cx, &mut children),
        Some(PageData::Album(page)) => children.push(detail::album(page, view, &theme, cx)),
        Some(PageData::Artist(page)) => children.push(detail::artist(page, view, &theme, cx)),
        Some(PageData::Playlist(page)) => children.push(detail::playlist(page, view, &theme, cx)),
        Some(PageData::Search(result)) => children.push(search::render(result, view, &theme, cx)),
        None if view.loading => children.push(notice(view.t("Loading…"), &theme)),
        None if !view.error.is_empty() => children.push(notice(&view.error, &theme)),
        None => {}
    }
    scroll_page(children)
}

fn scroll_page(children: Vec<AnyElement>) -> AnyElement {
    v_flex()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .px(px(PAGE_PAD))
        // The strip and the player float over the page, which scrolls under
        // them: its content starts below the one and ends above the other.
        .pt(px(TOP_BAR_HEIGHT + 8.))
        .pb(px(PLAYER_BAR_HEIGHT + 16.))
        .gap_8()
        .children(children)
        .overflow_y_scrollbar()
        .into_any_element()
}

fn browse_children(
    page: &Browse,
    view: &AppView,
    theme: &Theme,
    cx: &mut Context<AppView>,
    children: &mut Vec<AnyElement>,
) {
    let title = if view.route == Route::Liked {
        Some(view.t("Liked Songs").to_string())
    } else {
        page.title
            .as_deref()
            .map(|title| crate::i18n::source_text(view.lang, title))
    };
    let subtitle = page
        .subtitle
        .as_deref()
        .map(|subtitle| crate::i18n::source_text(view.lang, subtitle));
    children.push(heading(title, subtitle, theme, view.lang));
    for section in &page.sections {
        children.push(section_view(section, view, theme, cx));
    }
    if page.sections.is_empty() {
        children.push(notice(view.t("Nothing here yet."), theme));
        // A source that takes in folders of its own asks for them here, so
        // the first run has a way in.
        if view.sources[view.active].can("addMusic") {
            children.push(if view.scanning_music {
                notice(view.t("Looking for music…"), theme)
            } else {
                Button::new("add-music")
                    .primary()
                    .icon(IconName::Folder)
                    .label(view.t("Add music folders"))
                    .on_click(cx.listener(|view, _, _, cx| view.add_music(cx)))
                    .into_any_element()
            });
        }
    }
}

pub(crate) fn heading(
    title: Option<String>,
    subtitle: Option<String>,
    theme: &Theme,
    language: Language,
) -> AnyElement {
    v_flex()
        .gap(px(6.))
        .children(subtitle.map(|subtitle| {
            div()
                .text_size(px(12.))
                .font_semibold()
                .text_color(theme.muted_foreground)
                .child(subtitle)
        }))
        .child(
            div()
                .text_size(px(30.))
                .font_bold()
                .text_color(theme.foreground)
                .child(
                    title.unwrap_or_else(|| crate::i18n::tr(language, "Home").to_string()),
                ),
        )
        .into_any_element()
}

fn section_view(
    section: &Section,
    view: &AppView,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let mut children: Vec<AnyElement> = Vec::new();
    if let Some(title) = &section.title {
        let more = section.more_page.clone();
        children.push(
            h_flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .text_size(px(19.))
                        .font_bold()
                        .text_color(theme.foreground)
                        .child(crate::i18n::source_text(view.lang, title)),
                )
                .children(more.map(|page| {
                    let route = Route::Browse(page);
                    Button::new(SharedString::from(format!("more-{title}")))
                        .text()
                        .label(view.t("See All"))
                        .on_click(cx.listener(move |view, _, _, cx| view.go(route.clone(), cx)))
                }))
                .into_any_element(),
        );
    }
    if !section.tracks.is_empty() {
        children.push(track_list(&section.tracks, &view.player, theme));
    }
    if !section.albums.is_empty() {
        children.push(card_row(
            section
                .albums
                .iter()
                .map(|album| {
                    let opened = clickable(
                        format!("album-{}", album.id),
                        Route::Album(album.id.clone()),
                        album_card(album, theme),
                        cx,
                    );
                    opened
                })
                .collect(),
        ));
    }
    if !section.artists.is_empty() {
        children.push(card_row(
            section
                .artists
                .iter()
                .map(|artist| {
                    clickable(
                        format!("artist-{}", artist.id),
                        Route::Artist(artist.id.clone()),
                        card(
                            artist.image_url.as_deref(),
                            &artist.name,
                            None,
                            px(112.),
                            true,
                            theme,
                        ),
                        cx,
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
                    clickable(
                        format!("playlist-{}", playlist.id),
                        Route::Playlist(playlist.id.clone()),
                        card(
                            playlist.image_url.as_deref(),
                            &playlist.name,
                            playlist.owner.as_deref(),
                            px(160.),
                            false,
                            theme,
                        ),
                        cx,
                    )
                })
                .collect(),
        ));
    }
    if !section.shows.is_empty() {
        children.push(card_row(
            section
                .shows
                .iter()
                .map(|show| {
                    card(
                        show.image_url.as_deref(),
                        &show.name,
                        show.publisher.as_deref(),
                        px(160.),
                        false,
                        theme,
                    )
                })
                .collect(),
        ));
    }
    if !section.links.is_empty() {
        children.push(card_row(
            section
                .links
                .iter()
                .map(|link| {
                    clickable(
                        format!("link-{}", link.page),
                        Route::Browse(link.page.clone()),
                        card(
                            link.image_url.as_deref(),
                            &link.title,
                            link.subtitle.as_deref(),
                            px(160.),
                            false,
                            theme,
                        ),
                        cx,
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
        .flex_wrap()
        .gap_4()
        .children(cards)
        .into_any_element()
}

pub(crate) fn clickable(
    id: String,
    route: Route,
    child: AnyElement,
    cx: &mut Context<AppView>,
) -> AnyElement {
    div()
        .id(SharedString::from(id))
        .cursor_pointer()
        .on_click(cx.listener(move |view, _, _, cx| view.go(route.clone(), cx)))
        .child(child)
        .into_any_element()
}

pub(crate) fn album_card(album: &Album, theme: &Theme) -> AnyElement {
    let artists = album
        .artists
        .iter()
        .map(|artist| artist.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let mut meta: Vec<&str> = Vec::new();
    if !artists.is_empty() {
        meta.push(&artists);
    }
    if let Some(released) = album.released.as_deref().filter(|year| year.len() >= 4) {
        meta.push(&released[..4]);
    }
    let meta = meta.join(" · ");
    card(
        album.image_url.as_deref(),
        &album.name,
        Some(&meta),
        px(160.),
        false,
        theme,
    )
}

pub(crate) fn card(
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
        .children(subtitle.filter(|subtitle| !subtitle.is_empty()).map(|subtitle| {
            div()
                .w_full()
                .truncate()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(subtitle.to_string())
        }))
        .into_any_element()
}

pub(crate) fn track_list(tracks: &[Track], player: &Player, theme: &Theme) -> AnyElement {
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
        .when(track.unavailable, |row| row.opacity(0.42))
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

pub(crate) fn notice(message: &str, theme: &Theme) -> AnyElement {
    div()
        .py_8()
        .text_sm()
        .text_color(theme.muted_foreground)
        .child(message.to_string())
        .into_any_element()
}
