# jiyin

A native desktop music player in Rust, built on GPUI Kit. It is a faithful port of
[MyGo Music](https://github.com/egoist/mygo-music) (Go, MyGo UI): the same architecture, the
same plugin API and plugin community, and the same interface and interaction model, with room
reserved for features this port has not built yet.

## Why AGPL-3.0

MyGo Music is licensed AGPL-3.0. This project translates its architecture and code, so it is a
derivative work and is distributed under the same license.

## Workspace

| Crate | Purpose |
| --- | --- |
| `jiyin-core` | Music models and the `Source` trait, mirroring `internal/music/music.go` |
| `jiyin-plugin` | JavaScript and TypeScript plugin runtime, manifests, installs and the community index |
| `jiyin-player` | Queue, playback engine and audio cache |
| `jiyin-local` | The built-in local-file source |
| `jiyin-lyrics` | LRC parsing, timed lines and word timing |
| `jiyin-speech` | Podcast captions (interface reserved) |
| `jiyin-ui` | Shared views and theme tokens |
| `jiyin-platform` | Tray, media keys, notifications, single instance |
| `jiyin-app` | The application: state, routing and windows |

## Status

- M0: plugin compatibility (manifest, discovery, QuickJS runtime, host API, built-in
  TypeScript transpilation) — done.
- M1: core skeleton, lyrics, and the local source (scan, tags, covers, library) — done.
- M2: playback engine (rodio, queue, shuffle/repeat, radio feed, streaming cache, remote
  sources, ReplayGain) — done.
- M3: main interface on GPUI Kit — the window, sidebar with search, home, browse, album,
  artist, playlist and search pages, and a player bar scrubbed and turned up by dragging —
  done.
- M4: Now Playing — the view and its panes: lyrics, Up Next, the stage over the whole pane,
  and the cover wall — done.
- M5: platform integration — one copy at a time, the keyboard's media keys, the system's Now
  Playing, the tray with its icon and menu, closing to the tray, and keeping where playback was
  left — done.
- M6: extension points and theming — light, dark or the system's look, kept between runs, and
  the settings each source asks for, so a plugin can be set up in the app — done.
- M7: the window drawn as MyGo draws it — the desktop's title bar gone, the window's buttons
  along the page's top strip and the sidebar's head dragging the window, settings kept off the
  UI thread, and each source introduced once rather than every frame — done.
- M8: MyGo's palette and player — the sidebar, cards and headings at MyGo's measurements, the
  player bar floating over the page at 84, and Now Playing its own dark room — done.
- M9: Now Playing's window buttons over its dark ground, and the window drawn only when
  playback or the page moved — done.
- M10: a way in — with no music yet, Home asks the local source for folders through the
  desktop's own picker, then shows what it found once it has looked — done.
- M11: the app in its own colors and words — the icon in the executable, the window and the
  tray; Chinese or English from Settings, or whatever the system speaks; and the sidebar with
  its sources under the name, Settings at the foot, and a way back to the last search — done.
