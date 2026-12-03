//! The page of a search: what was looked for, the kinds it can look for, and
//! what it found, as `ui_search.go` shows it.

use crate::home::{album_card, card, clickable, notice, track_list};
use crate::{i18n, AppView, Route};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::*;
use gpui_kit::*;
use jiyin_core::{SearchKind, SearchResult};

pub fn render(
    result: &SearchResult,
    view: &AppView,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let Route::Search { query, kind } = &view.route else {
        return notice(view.t("Nothing found"), theme);
    };
    let kind = *kind;
    let source = &view.sources[view.active];
    let mut kinds: Vec<(SearchKind, &'static str)> = vec![(SearchKind::Tracks, view.t("Songs"))];
    if source.can("artist") {
        kinds.push((SearchKind::Artists, view.t("Artists")));
    }
    if source.can("album") {
        kinds.push((SearchKind::Albums, view.t("Albums")));
    }
    if source.can("playlist") {
        kinds.push((SearchKind::Playlists, view.t("Playlists")));
    }
    if source.can("show") {
        kinds.push((SearchKind::Shows, view.t("Podcasts")));
    }

    let mut children: Vec<AnyElement> = Vec::new();
    children.push(crate::home::heading(
        Some(format!("“{query}”")),
        Some(if kind == SearchKind::Tracks && !result.tracks.is_empty() {
            format!(
                "{} · {}",
                view.t("Search"),
                i18n::song_count(view.lang, result.tracks.len())
            )
        } else {
            view.t("Search").to_string()
        }),
        theme,
        view.lang,
    ));
    if kinds.len() > 1 {
        let tabs: Vec<Button> = kinds
            .iter()
            .map(|(candidate, label)| {
                let route = Route::Search {
                    query: query.clone(),
                    kind: *candidate,
                };
                Button::new(SharedString::from(format!("kind-{}", candidate.as_str())))
                    .ghost()
                    .label(*label)
                    .toggled(*candidate == kind)
                    .on_click(cx.listener(move |view, _, _, cx| view.show(route.clone(), cx)))
            })
            .collect();
        children.push(h_flex().gap_1().children(tabs).into_any_element());
    }

    let found: AnyElement = match kind {
        SearchKind::Tracks => {
            if result.tracks.is_empty() {
                notice(view.t("Nothing found"), theme)
            } else {
                track_list(&result.tracks, &view.player, theme)
            }
        }
        SearchKind::Artists => {
            if result.artists.is_empty() {
                notice(view.t("Nothing found"), theme)
            } else {
                let cards: Vec<AnyElement> = result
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
                    .collect();
                h_flex()
                    .flex_wrap()
                    .gap_4()
                    .children(cards)
                    .into_any_element()
            }
        }
        SearchKind::Albums => {
            if result.albums.is_empty() {
                notice(view.t("Nothing found"), theme)
            } else {
                let cards: Vec<AnyElement> = result
                    .albums
                    .iter()
                    .map(|album| {
                        clickable(
                            format!("album-{}", album.id),
                            Route::Album(album.id.clone()),
                            album_card(album, theme),
                            cx,
                        )
                    })
                    .collect();
                h_flex()
                    .flex_wrap()
                    .gap_4()
                    .children(cards)
                    .into_any_element()
            }
        }
        SearchKind::Playlists => {
            if result.playlists.is_empty() {
                notice(view.t("Nothing found"), theme)
            } else {
                let cards: Vec<AnyElement> = result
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
                    .collect();
                h_flex()
                    .flex_wrap()
                    .gap_4()
                    .children(cards)
                    .into_any_element()
            }
        }
        SearchKind::Shows => {
            if result.shows.is_empty() {
                notice(view.t("Nothing found"), theme)
            } else {
                let cards: Vec<AnyElement> = result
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
                    .collect();
                h_flex()
                    .flex_wrap()
                    .gap_4()
                    .children(cards)
                    .into_any_element()
            }
        }
    };
    children.push(found);
    v_flex().gap_6().children(children).into_any_element()
}

