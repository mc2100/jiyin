//! The window's state and its content pane: which source is showing, which
//! page, and what the source answered for it.

use crate::{home, player_bar, sidebar, Route};
use gpui_kit::component::*;
use gpui_kit::*;
use jiyin_core::{Browse, Section, Source};
use jiyin_player::Player;
use std::sync::Arc;
use std::time::Duration;

pub struct AppView {
    pub(crate) sources: Vec<Arc<dyn Source>>,
    pub(crate) player: Player,
    pub(crate) active: usize,
    pub(crate) route: Route,
    pub(crate) page: Option<Browse>,
    pub(crate) loading: bool,
    pub(crate) error: String,
    /// Which ask is the latest, for an older answer not to land.
    pub(crate) generation: u64,
    _ticker: Task<()>,
}

impl AppView {
    pub fn new(sources: Vec<Arc<dyn Source>>, player: Player, cx: &mut Context<Self>) -> Self {
        let ticker = cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        });
        let mut view = Self {
            sources,
            player,
            active: 0,
            route: Route::Home,
            page: None,
            loading: false,
            error: String::new(),
            generation: 0,
            _ticker: ticker,
        };
        view.load(cx);
        view
    }

    pub fn player(&self) -> &Player {
        &self.player
    }

    /// Shows another source, at its front page.
    pub fn set_source(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.sources.len() || index == self.active {
            return;
        }
        self.active = index;
        self.route = Route::Home;
        self.load(cx);
        cx.notify();
    }

    pub fn go(&mut self, route: Route, cx: &mut Context<Self>) {
        if self.route == route {
            return;
        }
        self.route = route;
        self.load(cx);
        cx.notify();
    }

    /// Asks the source for the page, off the UI thread.
    fn load(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        self.loading = true;
        self.page = None;
        self.error.clear();
        let source = self.sources[self.active].clone();
        let route = self.route.clone();
        cx.spawn(async move |this, cx| {
            // Sources answer from the network or the disk: on a background
            // executor thread, never the UI's.
            let result = cx
                .background_spawn(async move { load_page(source.as_ref(), &route) })
                .await;
            this.update(cx, |view, cx| {
                if view.generation != generation {
                    return;
                }
                view.loading = false;
                match result {
                    Ok(page) => view.page = Some(page),
                    Err(error) => view.error = error,
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

fn load_page(source: &dyn Source, route: &Route) -> Result<Browse, String> {
    let reason = |error: jiyin_core::SourceError| error.reason_text().to_string();
    match route {
        Route::Home => source.home().map_err(reason),
        Route::Browse(page) => source.browse(page).map_err(reason),
        Route::Liked => {
            let page = source.liked(0).map_err(reason)?;
            Ok(Browse {
                title: Some("Liked Songs".into()),
                sections: vec![Section {
                    tracks: page.tracks,
                    ..Section::default()
                }],
                ..Browse::default()
            })
        }
    }
}

impl Render for AppView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        v_flex()
            .size_full()
            .bg(theme.background)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .child(sidebar::render(self, cx))
                    .child(home::render(self, cx)),
            )
            .child(player_bar::render(self, cx))
    }
}
