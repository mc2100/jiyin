//! The app's window: MyGo Music's main view on GPUI Kit.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use gpui_kit::*;

fn main() {
    // A plugin asks to open a page in the listener's browser through the same
    // shell the app itself would.
    jiyin_plugin::set_open_url(|url| jiyin_platform::open_url(&url));
    let data_dir = jiyin_platform::data_dir();
    // Another copy already runs: this one leaves before touching anything.
    let Some(_instance) = jiyin_platform::single_instance() else {
        return;
    };
    let app = jiyin_app::App::load(data_dir.join("plugins"), data_dir);
    let sources = app.sources.clone();
    let player = app.player.clone();
    // The keyboard's play keys drive the same player the window does, held
    // until the app quits.
    let _media_keys = {
        let player = player.clone();
        jiyin_platform::media_keys(move |key| match key {
            jiyin_platform::MediaKey::PlayPause => player.toggle_play(),
            jiyin_platform::MediaKey::Next => player.next(),
            jiyin_platform::MediaKey::Previous => player.prev(),
        })
    };
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(WindowOptions::default(), cx, {
                let sources = sources.clone();
                let player = player.clone();
                move |window, cx| {
                    cx.new(|cx| jiyin_ui::AppView::new(sources.clone(), player.clone(), window, cx))
                }
            })
            .expect("Failed to open the window");
        });
}
