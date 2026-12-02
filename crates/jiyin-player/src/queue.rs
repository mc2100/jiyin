//! The queue and the order it plays in, translated from MyGo Music's
//! `internal/player/player.go`: the tracks as the listener gave them, the
//! play order with shuffling, where the current track is, and the repeat mode.

use jiyin_core::Track;
use std::time::{SystemTime, UNIX_EPOCH};

/// What happens once the queue plays out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

impl Repeat {
    pub fn cycle(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

/// The tracks, their play order and where among them the current one is.
#[derive(Debug, Default)]
pub struct Queue {
    tracks: Vec<Track>,
    /// The queue's indices in play order: shuffled or not.
    order: Vec<usize>,
    /// Where in `order` the current track is, -1 for none.
    at: i32,
    shuffle: bool,
    repeat: Repeat,
}

impl Queue {
    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    pub fn order(&self) -> &[usize] {
        &self.order
    }

    pub fn at(&self) -> i32 {
        self.at
    }

    pub fn set_at(&mut self, at: i32) {
        self.at = at;
    }

    /// The track playing or loading, if any.
    pub fn current(&self) -> Option<&Track> {
        let at = self.at.max(0) as usize;
        self.order.get(at).and_then(|i| self.tracks.get(*i))
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    /// Replaces the queue, starting at `start`; with shuffle on, `start` is
    /// moved to the head and `None` lets any track come first.
    pub fn replace(&mut self, tracks: Vec<Track>, start: Option<i32>) -> bool {
        if tracks.is_empty() {
            return false;
        }
        self.tracks = tracks;
        self.order = (0..self.tracks.len()).collect();
        let first = start.map(|at| (at.max(0) as usize).min(self.tracks.len() - 1));
        if self.shuffle {
            self.shuffle_order(first);
            self.at = 0;
        } else {
            self.at = first.unwrap_or(0) as i32;
        }
        true
    }

    /// Picks up a queue where a session left it, if it still makes sense.
    pub fn restore(&mut self, session: &crate::Session) -> bool {
        let len = session.queue.len();
        if len == 0 || session.order.len() != len || session.at < 0 || session.at as usize >= len {
            return false;
        }
        let mut seen = vec![false; len];
        for &index in &session.order {
            if index >= len || seen[index] {
                return false;
            }
            seen[index] = true;
        }
        self.tracks = session.queue.clone();
        self.order = session.order.clone();
        self.at = session.at;
        self.shuffle = session.shuffle;
        self.repeat = session.repeat;
        true
    }

    /// Where to go after the current track, or none at the end.
    pub fn next_position(&self) -> Option<usize> {
        let next = self.at + 1;
        (next >= 0 && (next as usize) < self.order.len()).then_some(next as usize)
    }

    /// Where to go before the current track, wrapping to the last.
    pub fn prev_position(&self) -> Option<usize> {
        if self.order.is_empty() {
            return None;
        }
        let prev = self.at - 1;
        Some(if prev < 0 { self.order.len() - 1 } else { prev as usize })
    }

    /// Where the queue's track `index` is in the play order.
    pub fn position_of(&self, index: usize) -> Option<usize> {
        self.order.iter().position(|&i| i == index)
    }

    /// Adds tracks to the end, but those already queued.
    pub fn append_unique(&mut self, tracks: Vec<Track>) {
        let mut seen: Vec<(String, String)> = self
            .tracks
            .iter()
            .map(|t| (t.source.clone().unwrap_or_default(), t.id.clone()))
            .collect();
        for track in tracks {
            let key = (track.source.clone().unwrap_or_default(), track.id.clone());
            if seen.contains(&key) {
                continue;
            }
            seen.push(key);
            self.order.push(self.tracks.len());
            self.tracks.push(track);
        }
    }

    /// Keeps what has played up to the current track, dropping what a radio
    /// queued after it.
    pub fn truncate_after_current(&mut self) {
        if self.at < 0 || (self.at as usize) + 1 >= self.order.len() {
            return;
        }
        let kept: Vec<Track> = self.order[..=self.at as usize]
            .iter()
            .filter_map(|&i| self.tracks.get(i).cloned())
            .collect();
        self.tracks = kept;
        self.order = (0..self.tracks.len()).collect();
        self.at = self.at.min(self.tracks.len() as i32 - 1);
    }

    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    /// Turns shuffling on or off, keeping the current track current.
    pub fn set_shuffle(&mut self, on: bool) {
        if self.shuffle == on {
            return;
        }
        self.shuffle = on;
        if self.order.is_empty() {
            return;
        }
        let current = self.order[self.at.max(0) as usize];
        if on {
            self.shuffle_order(Some(current));
            self.at = 0;
        } else {
            self.order = (0..self.tracks.len()).collect();
            self.at = current as i32;
        }
    }

    pub fn repeat(&self) -> Repeat {
        self.repeat
    }

    pub fn cycle_repeat(&mut self) -> Repeat {
        self.repeat = self.repeat.cycle();
        self.repeat
    }

    /// Puts the order in a random one, with `first` at its head if given.
    /// The randomness is a seeded xorshift: what matters is the order not
    /// following the queue's, and tests get the same order for the same queue.
    fn shuffle_order(&mut self, first: Option<usize>) {
        let mut seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9e37_79b9_7f4a_7c15)
            ^ (self.order.len() as u64).wrapping_mul(0x2545_f491_4f6c_dd1d);
        for i in (1..self.order.len()).rev() {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let j = (seed % (i as u64 + 1)) as usize;
            self.order.swap(i, j);
        }
        if let Some(first) = first {
            if let Some(pos) = self.order.iter().position(|&v| v == first) {
                self.order.swap(0, pos);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str) -> Track {
        Track {
            id: id.into(),
            source: Some("local".into()),
            ..Track::default()
        }
    }

    fn ids(queue: &Queue) -> Vec<String> {
        queue.order().iter().map(|&i| queue.tracks()[i].id.clone()).collect()
    }

    #[test]
    fn replace_starts_where_asked() {
        let mut queue = Queue::default();
        assert!(queue.replace(vec![track("a"), track("b"), track("c")], Some(1)));
        assert_eq!(queue.at(), 1);
        assert_eq!(queue.current().unwrap().id, "b");
        assert_eq!(queue.next_position(), Some(2));
        assert_eq!(queue.prev_position(), Some(0));
    }

    #[test]
    fn next_stops_at_the_end_and_prev_wraps() {
        let mut queue = Queue::default();
        queue.replace(vec![track("a"), track("b")], Some(1));
        assert_eq!(queue.next_position(), None);
        queue.set_at(0);
        assert_eq!(queue.prev_position(), Some(1));
    }

    #[test]
    fn shuffled_order_keeps_the_pick_first() {
        let mut queue = Queue::default();
        queue.set_shuffle(true);
        let tracks: Vec<Track> = (0..20).map(|i| track(&i.to_string())).collect();
        queue.replace(tracks, Some(7));
        assert_eq!(queue.current().unwrap().id, "7");
        assert_eq!(ids(&queue).len(), 20);
        assert_eq!(queue.at(), 0);
    }

    #[test]
    fn turning_shuffle_off_keeps_the_track() {
        let mut queue = Queue::default();
        queue.replace((0..10).map(|i| track(&i.to_string())).collect(), Some(3));
        queue.set_shuffle(true);
        let current = queue.current().unwrap().id.clone();
        queue.set_shuffle(false);
        assert_eq!(queue.current().unwrap().id, current);
        assert_eq!(ids(&queue)[0], "0");
    }

    #[test]
    fn append_unique_skips_what_is_queued() {
        let mut queue = Queue::default();
        queue.replace(vec![track("a"), track("b")], Some(0));
        queue.append_unique(vec![track("b"), track("c")]);
        assert_eq!(queue.tracks().len(), 3);
        assert_eq!(ids(&queue), vec!["a", "b", "c"]);
    }

    #[test]
    fn truncate_keeps_what_played() {
        let mut queue = Queue::default();
        queue.replace(vec![track("a"), track("b"), track("c")], Some(1));
        queue.truncate_after_current();
        assert_eq!(queue.tracks().len(), 2);
        assert_eq!(queue.current().unwrap().id, "b");
        assert_eq!(queue.next_position(), None);
    }
}
