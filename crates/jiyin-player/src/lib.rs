//! Playback: the queue, the audio engine behind it, and what the views show.
//!
//! The audio device and the queue live on a thread of their own, and the views
//! read a [`Snapshot`] of them whenever they draw. This is a translation of
//! MyGo Music's `internal/player`, on rodio in place of its `audio` package.
//!
//! What MyGo's player does not yet have here, and where it will go:
//!
//! * crossfades and gapless playback — the `AudioEffect` extension point (M6);
//! * the spectrum of what plays — `Visualizer` (M6);
//! * the sound of the queue ahead — an optimization on top of this engine.

mod download;
mod engine;
mod queue;

pub use queue::Repeat;

use jiyin_core::{Source, Track};
use jiyin_lyrics::Line;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, RwLock};
use std::time::Duration;

/// What a source is looked up by, as the app has them.
pub type Sources = Arc<dyn Fn(&str) -> Option<Arc<dyn Source>> + Send + Sync>;

/// What a radio asks for more tracks: given a way to hand them back, on a
/// thread of its own.
pub type Feed = Arc<dyn Fn(Box<dyn Fn(Vec<Track>) + Send + Sync>) + Send + Sync>;

/// What the views read to draw the player: changed by the engine, cloned when
/// asked, never waited on.
#[derive(Clone, Default)]
pub struct Snapshot {
    /// The track playing or loading.
    pub track: Option<Track>,
    /// The queue, as the listener gave it.
    pub queue: Arc<Vec<Track>>,
    /// The queue's indices in play order.
    pub order: Arc<Vec<usize>>,
    /// Where in `order` the current track is, -1 for none.
    pub at: i32,
    /// What the listener wants: false while paused.
    pub playing: bool,
    /// The current track is on its way: loading, or waiting for a radio.
    pub loading: bool,
    /// The current track has loaded and can play.
    pub ready: bool,
    pub position: Duration,
    pub duration: Duration,
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// Why the current track did not play, or "".
    pub error: String,
    /// The current track's lyrics, once asked for.
    pub lyrics: Option<Arc<Vec<Line>>>,
    pub lyrics_loaded: bool,
    /// The name of the radio playing, or "".
    pub radio: String,
}

/// Where playback was left, to pick up again.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub queue: Vec<Track>,
    pub order: Vec<usize>,
    pub at: i32,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// Milliseconds.
    pub position: i64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub radio: String,
}

/// The app's one player: a handle the views keep, which talks to the engine.
#[derive(Clone)]
pub struct Player {
    tx: Sender<engine::Command>,
    shared: Arc<RwLock<Snapshot>>,
}

impl Player {
    /// Starts the engine on a thread of its own. The audio device is opened
    /// when something first plays, so this cannot fail at startup.
    pub fn new(sources: Sources, cache_dir: impl Into<PathBuf>) -> Self {
        let shared = Arc::new(RwLock::new(Snapshot {
            volume: 0.8,
            ..Snapshot::default()
        }));
        let (tx, rx) = std::sync::mpsc::channel();
        let engine = engine::Engine::new(shared.clone(), sources, cache_dir.into(), tx.clone());
        std::thread::Builder::new()
            .name("jiyin-player".into())
            .spawn(move || engine.run(rx))
            .ok();
        Self { tx, shared }
    }

    /// What to draw now.
    pub fn snapshot(&self) -> Snapshot {
        self.shared.read().unwrap().clone()
    }

    fn send(&self, command: engine::Command) {
        let _ = self.tx.send(command);
    }

    /// Replaces the queue with `tracks` and plays the one at `start`, or the
    /// first after it that can play.
    pub fn play_queue(&self, tracks: Vec<Track>, start: usize) {
        self.send(engine::Command::Play {
            tracks,
            start: Some(start as i32),
            dir: 1,
            shuffled: false,
        });
    }

    /// Replaces the queue with `tracks` and plays the one at `index`, the
    /// listener's pick: one that can't play stays, saying why.
    pub fn play_track(&self, tracks: Vec<Track>, index: usize) {
        self.send(engine::Command::Play {
            tracks,
            start: Some(index as i32),
            dir: 0,
            shuffled: false,
        });
    }

    /// Replaces the queue with `tracks` in a random order, any of them first,
    /// and plays it with shuffle on.
    pub fn play_shuffled(&self, tracks: Vec<Track>) {
        self.send(engine::Command::Play {
            tracks,
            start: None,
            dir: 1,
            shuffled: true,
        });
    }

    /// Plays `tracks` in order, then goes on with what `feed` gives as the
    /// queue nears its end, until something else is played.
    pub fn play_radio(&self, name: impl Into<String>, tracks: Vec<Track>, feed: Feed) {
        self.send(engine::Command::PlayRadio {
            name: name.into(),
            tracks,
            feed,
        });
    }

    /// Makes the queue the radio's, as after restoring a session that played it.
    pub fn attach_radio(&self, name: impl Into<String>, feed: Feed) {
        self.send(engine::Command::AttachRadio {
            name: name.into(),
            feed,
        });
    }

    /// Stops the radio playing: the song playing plays on, but what it queued
    /// after goes, and it adds no more.
    pub fn end_radio(&self) {
        self.send(engine::Command::EndRadio);
    }

    pub fn next(&self) {
        self.send(engine::Command::Next);
    }

    pub fn prev(&self) {
        self.send(engine::Command::Prev);
    }

    /// Plays the queue's track `index`, the listener's pick.
    pub fn jump(&self, index: usize) {
        self.send(engine::Command::Jump(index));
    }

    /// Pauses, or plays on.
    pub fn toggle_play(&self) {
        self.send(engine::Command::Toggle);
    }

    pub fn play(&self) {
        if !self.snapshot().playing {
            self.toggle_play();
        }
    }

    pub fn pause(&self) {
        if self.snapshot().playing {
            self.toggle_play();
        }
    }

    pub fn seek(&self, position: Duration) {
        self.send(engine::Command::Seek(position));
    }

    pub fn set_volume(&self, volume: f32) {
        self.send(engine::Command::SetVolume(volume));
    }

    pub fn toggle_shuffle(&self) {
        self.send(engine::Command::ToggleShuffle);
    }

    pub fn cycle_repeat(&self) {
        self.send(engine::Command::CycleRepeat);
    }

    /// The quality to ask sources for, such as `high`.
    pub fn set_quality(&self, quality: impl Into<String>) {
        self.send(engine::Command::SetQuality(quality.into()));
    }

    /// Whether to even out the loudness of tracks, by their ReplayGain.
    pub fn set_normalize(&self, on: bool) {
        self.send(engine::Command::SetNormalize(on));
    }

    /// Where playback is, or none with nothing queued.
    pub fn session(&self) -> Option<Session> {
        let snapshot = self.snapshot();
        if snapshot.track.is_none() || snapshot.at < 0 {
            return None;
        }
        Some(Session {
            queue: snapshot.queue.as_ref().clone(),
            order: snapshot.order.as_ref().clone(),
            at: snapshot.at,
            shuffle: snapshot.shuffle,
            repeat: snapshot.repeat,
            position: snapshot.position.as_millis() as i64,
            radio: snapshot.radio,
        })
    }

    /// Picks up a session where it was left, paused, loading its track to
    /// play at once when asked.
    pub fn restore(&self, session: Session) {
        self.send(engine::Command::Restore(session));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_starts_paused_and_empty() {
        let player = Player::new(Arc::new(|_| None), std::env::temp_dir().join("jiyin-player-test"));
        let snapshot = player.snapshot();
        assert!(snapshot.queue.is_empty());
        assert!(snapshot.track.is_none());
        assert!(!snapshot.playing);
        assert_eq!(snapshot.volume, 0.8);
        assert!(player.session().is_none());
    }
}
