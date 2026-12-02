//! The queue and playback, mirrored from MyGo Music's `internal/player`.
//!
//! M0 leaves the audio backend to M2; the queue and its rules are here so the
//! views can be written against them.

use jiyin_core::{Source, Track};
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
pub enum PlayerError {
    #[error("{0}")]
    Message(String),
}

/// The order tracks play in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Debug, Default)]
pub struct Queue {
    tracks: Vec<Track>,
    index: Option<usize>,
    shuffle: bool,
    repeat: Repeat,
}

impl Queue {
    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    pub fn index(&self) -> Option<usize> {
        self.index
    }

    pub fn current(&self) -> Option<&Track> {
        self.index.and_then(|i| self.tracks.get(i))
    }

    /// Replaces what plays with `tracks`, starting at `start`.
    pub fn set(&mut self, tracks: Vec<Track>, start: usize) {
        self.tracks = tracks;
        self.index = if self.tracks.is_empty() {
            None
        } else {
            Some(start.min(self.tracks.len() - 1))
        };
    }

    pub fn clear(&mut self) {
        self.tracks.clear();
        self.index = None;
    }

    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    pub fn set_shuffle(&mut self, on: bool) {
        self.shuffle = on;
    }

    pub fn repeat(&self) -> Repeat {
        self.repeat
    }

    pub fn cycle_repeat(&mut self) -> Repeat {
        self.repeat = match self.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
        self.repeat
    }
}

/// Plays tracks through a source. The audio backend of M2 fills this in.
pub struct Player {
    pub queue: Queue,
    pub source: Option<Arc<dyn Source>>,
    pub playing: bool,
    pub volume: f32,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            queue: Queue::default(),
            source: None,
            playing: false,
            volume: 0.8,
        }
    }
}

impl Player {
    pub fn play_tracks(&mut self, source: Arc<dyn Source>, tracks: Vec<Track>, start: usize) {
        self.source = Some(source);
        self.queue.set(tracks, start);
        self.playing = true;
    }

    pub fn pause(&mut self) {
        self.playing = false;
    }

    pub fn resume(&mut self) {
        if self.queue.current().is_some() {
            self.playing = true;
        }
    }
}
