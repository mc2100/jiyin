//! The sidebar: the app's name, the source showing and its navigation, and
//! the sources to switch between. The measurements follow `ui_sidebar.go`.

use crate::{AppView, Route, SIDEBAR_WIDTH};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use jiyin_core::NavItem;

pub fn render(view: &AppView, cx: &mut Context<AppView>) -> Div {
    let theme = cx.theme().clone();
    let info = &view.infos[view.active];
    let mut navigation: Vec<AnyElement> = info
        .navigation
        .iter()
        .map(|nav| nav_row(view, nav, &theme, cx))
        .collect();
    // What was last searched for keeps its way back, as MyGo keeps it.
    if let Some(route) = &view.last_search {
        navigation.push(search_row(route.clone(), view, &theme, cx));
    }
    let sources: Vec<AnyElement> = view
        .infos
        .iter()
        .enumerate()
        .map(|(index, info)| {
            let name = info.name.clone();
            source_row(index, name, view.active == index, &theme, cx)
        })
        .collect();
    let navigation_list = v_flex()
        .flex_1()
        .min_h_0()
        .px(px(14.))
        .gap_1()
        .children(navigation)
        .overflow_y_scrollbar()
        .into_any_element();

    v_flex()
        .w(px(SIDEBAR_WIDTH))
        .h_full()
        .flex_shrink_0()
        .bg(theme.sidebar)
        .border_r_1()
        .border_color(theme.sidebar_border)
        .child(
            v_flex()
                .px(px(14.))
                .pt(px(14.))
                .pb_3()
                .gap_1()
                // There is no title bar above the sidebar: where the name
                // sits is where the window is moved by, as MyGo leaves it.
                .window_control_area(WindowControlArea::Drag)
                .child(
                    div()
                        .text_lg()
                        .font_bold()
                        .text_color(theme.foreground)
                        .child("jiyin"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .truncate()
                        .child(info.name.clone()),
                ),
        )
        // Another source is another library, and sits under the name, where
        // MyGo keeps its switcher, only once there is a choice to make.
        .when(sources.len() > 1, |column| {
            column.child(
                v_flex()
                    .px(px(14.))
                    .pb_2()
                    .gap_1()
                    .children(sources),
            )
        })
        .child(
            div()
                .px(px(14.))
                .pb_2()
                .child(Input::new(&view.search).w_full()),
        )
        .child(navigation_list)
        .child(
            v_flex()
                .px(px(14.))
                .pb(px(14.))
                .pt_2()
                .gap_1()
                .border_t_1()
                .border_color(theme.sidebar_border)
                .child(settings_row(view, &theme, cx)),
        )
}

/// The way back to what the last search found.
fn search_row(
    route: Route,
    view: &AppView,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let theme = theme.clone();
    let accent = theme.sidebar_accent;
    let selected = view.route == route;
    div()
        .id("search-results")
        .h_flex()
        .w_full()
        .h(px(34.))
        .px(px(10.))
        .gap(px(10.))
        .items_center()
        .rounded(theme.radius)
        .cursor_pointer()
        .when(selected, |row| row.bg(theme.sidebar_accent))
        .hover(move |row| row.bg(accent))
        .text_size(px(13.5))
        .font_medium()
        .text_color(if selected {
            theme.primary
        } else {
            theme.sidebar_foreground
        })
        .child(Icon::new(IconName::Search).size(px(17.)))
        .child(div().truncate().child(view.t("Search Results")))
        .on_click(cx.listener(move |view, _, _, cx| view.go(route.clone(), cx)))
        .into_any_element()
}

/// The way to the settings, under the sources.
fn settings_row(view: &AppView, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let selected = view.route == Route::Settings;
    let theme = theme.clone();
    let accent = theme.sidebar_accent;
    div()
        .id("settings")
        .h_flex()
        .w_full()
        .h(px(34.))
        .px(px(10.))
        .gap(px(10.))
        .items_center()
        .rounded(theme.radius)
        .cursor_pointer()
        .when(selected, |row| row.bg(theme.sidebar_accent))
        .hover(move |row| row.bg(accent))
        .text_size(px(13.5))
        .font_medium()
        .text_color(if selected {
            theme.primary
        } else {
            theme.sidebar_foreground
        })
        .child(Icon::new(IconName::Settings).size(px(17.)))
        .child(div().truncate().child(view.t("Settings")))
        .on_click(cx.listener(|view, _, _, cx| view.go(Route::Settings, cx)))
        .into_any_element()
}

fn nav_row(
    view: &AppView,
    nav: &NavItem,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let Some(route) = route_of(nav) else {
        return div().into_any_element();
    };
    let selected = view.route == route;
    let title = if nav.title.is_empty() {
        route_title(view, &route).to_string()
    } else {
        crate::i18n::source_text(view.lang, &nav.title)
    };
    let icon = nav_icon(nav);
    let theme = theme.clone();
    let accent = theme.sidebar_accent;
    let target = route.clone();
    div()
        .id(SharedString::from(format!("nav-{title}")))
        .h_flex()
        .w_full()
        .h(px(34.))
        .px(px(10.))
        .gap(px(10.))
        .items_center()
        .rounded(theme.radius)
        .cursor_pointer()
        .when(selected, |row| row.bg(theme.sidebar_accent))
        .hover(move |row| row.bg(accent))
        .text_size(px(13.5))
        .font_medium()
        .text_color(if selected {
            theme.primary
        } else {
            theme.sidebar_foreground
        })
        .child(Icon::new(icon).size(px(17.)))
        .child(div().truncate().child(title))
        .on_click(cx.listener(move |view, _, _, cx| view.go(target.clone(), cx)))
        .into_any_element()
}

fn source_row(
    index: usize,
    name: String,
    selected: bool,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let theme = theme.clone();
    let accent = theme.sidebar_accent;
    div()
        .id(("source", index))
        .h_flex()
        .w_full()
        .h(px(34.))
        .px(px(10.))
        .gap(px(10.))
        .items_center()
        .rounded(theme.radius)
        .cursor_pointer()
        .when(selected, |row| row.bg(theme.sidebar_accent))
        .hover(move |row| row.bg(accent))
        .text_size(px(13.5))
        .font_medium()
        .text_color(if selected {
            theme.primary
        } else {
            theme.sidebar_foreground
        })
        .child(Icon::new(IconName::Folder).size(px(17.)))
        .child(div().truncate().child(name))
        .on_click(cx.listener(move |view, _, _, cx| view.set_source(index, cx)))
        .into_any_element()
}

fn route_of(nav: &NavItem) -> Option<Route> {
    match nav.builtin.as_deref() {
        Some("home") => Some(Route::Home),
        Some("liked") => Some(Route::Liked),
        Some(_) => None,
        None => nav.page.clone().map(Route::Browse),
    }
}

fn route_title<'a>(view: &'a AppView, route: &'a Route) -> &'a str {
    match route {
        Route::Home => view.t("Home"),
        Route::Browse(page) => page.as_str(),
        Route::Liked => view.t("Liked Songs"),
        Route::Album(_) => view.t("Album"),
        Route::Artist(_) => view.t("Artist"),
        Route::Playlist(_) => view.t("Playlist"),
        Route::Search { .. } => view.t("Search Results"),
        Route::Settings => view.t("Settings"),
    }
}

fn nav_icon(nav: &NavItem) -> IconName {
    match nav.icon.as_deref() {
        Some("note") => IconName::Music,
        Some("album") => IconName::Disc,
        Some("artist") => IconName::User,
        Some("heart") => IconName::Heart,
        Some("radio") => IconName::Radio,
        Some("mic") => IconName::Mic,
        _ => match nav.builtin.as_deref() {
            Some("home") => IconName::House,
            Some("liked") => IconName::Heart,
            Some("stations") => IconName::Radio,
            Some("shows") => IconName::Mic,
            _ => IconName::ListMusic,
        },
    }
}
