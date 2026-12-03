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
    let app = jiyin_app::App::load(data_dir.join("plugins"), data_dir.clone());
    let sources = app.sources.clone();
    let player = app.player.clone();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            // Where playback is goes with the app as it quits.
            let quit_player = player.clone();
            let quit_path = data_dir.join("session.json");
            std::mem::forget(cx.on_app_quit(move |_| {
                jiyin_ui::save_session(&quit_player, &quit_path);
                async {}
            }));
            // The window has no title bar of the desktop's: the page draws
            // the window's buttons along its top, within the interface, as
            // MyGo does.
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(
                    None,
                    size(px(1180.), px(780.)),
                    cx,
                )),
                window_min_size: Some(size(px(880.), px(580.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("jiyin".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                app_owns_titlebar_drag: true,
                ..WindowOptions::default()
            };
            gpui_kit::open_window(options, cx, {
                let sources = sources.clone();
                let player = player.clone();
                let data_dir = data_dir.clone();
                move |window, cx| {
                    let handle = window_handle(window);
                    // The window shows the app's own icon, which the
                    // executable carries.
                    if let Some(handle) = handle {
                        jiyin_platform::set_window_icon(handle);
                    }
                    // The system's Now Playing shows what plays, and its
                    // buttons drive the player. Where the desktop gives the
                    // app no card, the keyboard's own keys drive it instead.
                    let card = handle.and_then(|handle| {
                        jiyin_platform::NowPlaying::new(handle, {
                            let player = player.clone();
                            move |key| match key {
                                jiyin_platform::MediaKey::PlayPause => player.toggle_play(),
                                jiyin_platform::MediaKey::Next => player.next(),
                                jiyin_platform::MediaKey::Previous => player.prev(),
                            }
                        })
                    });
                    match card {
                        Some(mut card) => {
                            let player = player.clone();
                            // Follows what plays from off the UI thread, twice
                            // a second.
                            std::thread::Builder::new()
                                .name("jiyin-now-playing".into())
                                .spawn(move || loop {
                                    std::thread::sleep(std::time::Duration::from_millis(500));
                                    let snapshot = player.snapshot();
                                    let track = snapshot.track.as_ref();
                                    card.show(&jiyin_platform::NowPlayingInfo {
                                        active: track.is_some(),
                                        title: track.map(|t| t.name.clone()).unwrap_or_default(),
                                        artist: track
                                            .map(|t| t.artist_names())
                                            .unwrap_or_default(),
                                        album: track
                                            .map(|t| t.album.name.clone())
                                            .unwrap_or_default(),
                                        playing: snapshot.playing,
                                        position: snapshot.position,
                                        duration: snapshot.duration,
                                    });
                                })
                                .ok();
                        }
                        None => {
                            // Held for the app's life, which is the process's.
                            let player = player.clone();
                            std::mem::forget(jiyin_platform::media_keys(move |key| match key {
                                jiyin_platform::MediaKey::PlayPause => player.toggle_play(),
                                jiyin_platform::MediaKey::Next => player.next(),
                                jiyin_platform::MediaKey::Previous => player.prev(),
                            }));
                        }
                    }
                    // The tray keeps the app within reach: closing the window
                    // puts it away, and the icon brings it back.
                    if let Some(handle) = handle {
                        let (tray_tx, tray_rx) = std::sync::mpsc::channel();
                        if let Some(tray) = jiyin_platform::tray(move |event| {
                            let _ = tray_tx.send(event);
                        }) {
                            jiyin_platform::hide_on_close(handle);
                            let player = player.clone();
                            cx.spawn(async move |cx| {
                                // Held for the app's life, which is this task's.
                                let _tray = tray;
                                loop {
                                    cx.background_executor()
                                        .timer(std::time::Duration::from_millis(150))
                                        .await;
                                    while let Ok(event) = tray_rx.try_recv() {
                                        match event {
                                            jiyin_platform::TrayEvent::Open => {
                                                jiyin_platform::show_window(handle)
                                            }
                                            jiyin_platform::TrayEvent::PlayPause => {
                                                player.toggle_play()
                                            }
                                            jiyin_platform::TrayEvent::Next => player.next(),
                                            jiyin_platform::TrayEvent::Previous => player.prev(),
                                            jiyin_platform::TrayEvent::Quit => {
                                                cx.update(|app| app.quit());
                                                return;
                                            }
                                        }
                                    }
                                }
                            })
                            .detach();
                        }
                    }
                    cx.new(|cx| {
                        jiyin_ui::AppView::new(
                            sources.clone(),
                            player.clone(),
                            data_dir.clone(),
                            jiyin_platform::system_language(),
                            window,
                            cx,
                        )
                    })
                }
            })
            .expect("Failed to open the window");
        });
}

/// The window's handle as the desktop knows it, for the system's Now Playing.
#[cfg(windows)]
fn window_handle(window: &gpui_kit::Window) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    // `Window` has a handle of the app's own, so the desktop's is asked for
    // by its trait.
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

#[cfg(not(windows))]
fn window_handle(_window: &gpui_kit::Window) -> Option<isize> {
    None
}
