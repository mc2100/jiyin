//! The playback engine: a thread of its own owns the audio output and the
//! queue, so the views never wait on a device or a download. It is a
//! translation of MyGo Music's `internal/player/player.go`, without the
//! crossfades, which come with the audio effects in M6.

use crate::download::{Cache, Download};
use crate::queue::{Queue, Repeat};
use crate::{Feed, Snapshot, Sources};
use jiyin_core::{
    Playback, RemoteState, Source, SourceError, SourceErrorKind, SourceResult, Stream, Track,
};
use jiyin_lyrics::{from_source, Line};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

/// What the views ask of the engine.
pub(crate) enum Command {
    Play {
        tracks: Vec<Track>,
        start: Option<i32>,
        dir: i32,
        shuffled: bool,
    },
    PlayRadio {
        name: String,
        tracks: Vec<Track>,
        feed: Feed,
    },
    AttachRadio {
        name: String,
        feed: Feed,
    },
    EndRadio,
    Restore(crate::Session),
    Next,
    Prev,
    Jump(usize),
    Toggle,
    Seek(Duration),
    SetVolume(f32),
    SetQuality(String),
    SetNormalize(bool),
    ToggleShuffle,
    CycleRepeat,
    Loaded {
        gen: u64,
        result: Result<Loaded, SourceError>,
        skipped: usize,
        dir: i32,
    },
    Lyrics {
        gen: u64,
        lines: Vec<Line>,
    },
    Feed {
        gen: u64,
        tracks: Vec<Track>,
    },
    RemotePlayed {
        gen: u64,
        position: Duration,
    },
    RemoteFailed {
        gen: u64,
        message: String,
        sign_in: bool,
    },
    RemoteState {
        gen: u64,
        result: Result<Option<RemoteState>, (String, bool)>,
    },
}

/// A track's audio, open and ready to append to the output.
pub(crate) struct Loaded {
    decoder: rodio::Decoder<Audio>,
    stream: Stream,
}

/// The sound of a song: a file on disk, or bytes still coming in.
pub(crate) enum Audio {
    File(File),
    Network(Download),
}

impl Audio {
    fn byte_len(&self) -> Option<u64> {
        match self {
            Self::File(file) => file.metadata().ok().map(|meta| meta.len()),
            Self::Network(download) => download.total(),
        }
    }
}

impl Read for Audio {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::File(file) => file.read(buf),
            Self::Network(download) => download.read(buf),
        }
    }
}

impl Seek for Audio {
    fn seek(&mut self, from: SeekFrom) -> std::io::Result<u64> {
        match self {
            Self::File(file) => file.seek(from),
            Self::Network(download) => download.seek(from),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Idle,
    Local,
    Remote,
}

struct Radio {
    name: String,
    feed: Feed,
}

struct Remote {
    source: Arc<dyn Source>,
    started: bool,
    started_at: Instant,
    pos: Duration,
    at: Instant,
    running: bool,
    duration: Duration,
    fails: u8,
}

impl Remote {
    fn position_at(&self, now: Instant) -> Duration {
        let mut pos = self.pos;
        if self.running {
            pos += now.saturating_duration_since(self.at);
        }
        if self.duration > Duration::ZERO {
            pos.min(self.duration)
        } else {
            pos
        }
    }
}

pub(crate) struct Engine {
    shared: Arc<RwLock<Snapshot>>,
    sources: Sources,
    cache: Cache,
    quality: String,
    normalize: bool,
    queue: Queue,
    queue_arc: Arc<Vec<Track>>,
    order_arc: Arc<Vec<usize>>,
    tx: Sender<Command>,
    sink: Option<rodio::MixerDeviceSink>,
    out: Option<rodio::Player>,
    mode: Mode,
    gen: u64,
    playing: bool,
    loading: bool,
    error: String,
    volume: f32,
    gain: f32,
    pending: Duration,
    lyrics: Option<Arc<Vec<Line>>>,
    lyrics_loaded: bool,
    recorded: String,
    radio: Option<Radio>,
    radio_gen: u64,
    feeding: bool,
    awaiting: bool,
    remote: Option<Remote>,
    remote_tx: Sender<Box<dyn FnOnce() + Send>>,
    remote_polling: bool,
    remote_last_poll: Instant,
}

impl Engine {
    pub(crate) fn new(
        shared: Arc<RwLock<Snapshot>>,
        sources: Sources,
        cache_dir: PathBuf,
        tx: Sender<Command>,
    ) -> Self {
        // Remote commands run one after another, off the engine's thread, for
        // a pause and a play not to pass each other on the way to a plugin.
        let (remote_tx, remote_rx) = mpsc::channel::<Box<dyn FnOnce() + Send>>();
        std::thread::Builder::new()
            .name("jiyin-remote".into())
            .spawn(move || {
                while let Ok(job) = remote_rx.recv() {
                    job();
                }
            })
            .ok();
        Self {
            shared,
            sources,
            cache: Cache::new(cache_dir),
            quality: "high".into(),
            normalize: true,
            queue: Queue::default(),
            queue_arc: Arc::new(Vec::new()),
            order_arc: Arc::new(Vec::new()),
            tx,
            sink: None,
            out: None,
            mode: Mode::Idle,
            gen: 0,
            playing: false,
            loading: false,
            error: String::new(),
            volume: 0.8,
            gain: 1.0,
            pending: Duration::ZERO,
            lyrics: None,
            lyrics_loaded: false,
            recorded: String::new(),
            radio: None,
            radio_gen: 0,
            feeding: false,
            awaiting: false,
            remote: None,
            remote_tx,
            remote_polling: false,
            remote_last_poll: Instant::now(),
        }
    }

    pub(crate) fn run(mut self, rx: Receiver<Command>) {
        self.sync();
        loop {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(command) => self.handle(command),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            self.tick();
        }
        self.stop_audio();
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Play {
                tracks,
                start,
                dir,
                shuffled,
            } => {
                self.end_radio_now();
                if shuffled {
                    self.queue.set_shuffle(true);
                }
                if !self.queue.replace(tracks, start) {
                    return;
                }
                self.refresh_order();
                let position = self.queue.at().max(0) as usize;
                self.load(position, true, Duration::ZERO, 0, dir);
            }
            Command::PlayRadio { name, tracks, feed } => {
                let shuffle = self.queue.shuffle();
                self.queue.set_shuffle(false);
                self.end_radio_now();
                if !self.queue.replace(tracks, Some(0)) {
                    return;
                }
                self.refresh_order();
                self.queue.set_shuffle(shuffle);
                let position = self.queue.at().max(0) as usize;
                self.load(position, true, Duration::ZERO, 0, 1);
                self.radio = Some(Radio { name, feed });
                self.refill();
                self.sync();
            }
            Command::AttachRadio { name, feed } => {
                self.end_radio_now();
                self.radio = Some(Radio { name, feed });
                self.refill();
                self.sync();
            }
            Command::EndRadio => {
                let awaiting = self.awaiting;
                self.end_radio_now();
                self.queue.truncate_after_current();
                self.refresh_order();
                if awaiting {
                    self.playing = false;
                }
                self.sync();
            }
            Command::Restore(session) => {
                if !self.queue.restore(&session) {
                    return;
                }
                self.refresh_order();
                if !session.radio.is_empty() {
                    // A restored radio is attached by the app, which has the feed.
                }
                let position = self.queue.at().max(0) as usize;
                let from = Duration::from_millis(session.position.max(0) as u64);
                self.load(position, false, from, 0, 0);
            }
            Command::Next => self.next(),
            Command::Prev => self.prev(),
            Command::Jump(index) => {
                if let Some(position) = self.queue.position_of(index) {
                    self.load(position, true, Duration::ZERO, 0, 0);
                }
            }
            Command::Toggle => self.toggle(),
            Command::Seek(position) => self.seek(position),
            Command::SetVolume(volume) => self.set_volume(volume),
            Command::SetQuality(quality) => self.quality = quality,
            Command::SetNormalize(on) => {
                self.normalize = on;
                self.apply_gain();
            }
            Command::ToggleShuffle => {
                self.queue.set_shuffle(!self.queue.shuffle());
                self.refresh_order();
                self.sync();
            }
            Command::CycleRepeat => {
                self.queue.cycle_repeat();
                self.sync();
            }
            Command::Loaded {
                gen,
                result,
                skipped,
                dir,
            } => self.loaded(gen, result, skipped, dir),
            Command::Lyrics { gen, lines } => {
                if gen == self.gen {
                    self.lyrics = Some(Arc::new(lines));
                    self.lyrics_loaded = true;
                    self.sync();
                }
            }
            Command::Feed { gen, tracks } => self.fed(gen, tracks),
            Command::RemotePlayed { gen, position } => {
                if gen != self.gen {
                    return;
                }
                self.loading = false;
                if let Some(remote) = &mut self.remote {
                    remote.started = true;
                    remote.started_at = Instant::now();
                    remote.running = self.playing;
                    remote.pos = position;
                    remote.at = Instant::now();
                    remote.fails = 0;
                }
                self.pending = Duration::ZERO;
                if self.playing {
                    self.record();
                } else {
                    // Paused while it was on its way: play, then pause it.
                    self.playing = true;
                    self.remote_toggle();
                }
                self.sync();
            }
            Command::RemoteFailed {
                gen,
                message,
                sign_in,
            } => {
                if gen != self.gen {
                    return;
                }
                self.remote_polling = false;
                self.error = message;
                if sign_in {
                    self.playing = false;
                    if let Some(remote) = &mut self.remote {
                        remote.running = false;
                    }
                }
                self.sync();
            }
            Command::RemoteState { gen, result } => self.remote_state(gen, result),
        }
    }

    fn loaded(
        &mut self,
        gen: u64,
        result: Result<Loaded, SourceError>,
        skipped: usize,
        dir: i32,
    ) {
        if gen != self.gen {
            return;
        }
        self.loading = false;
        match result {
            Err(error) => {
                let fatal = matches!(
                    error.kind(),
                    SourceErrorKind::SignIn | SourceErrorKind::Setup
                );
                if fatal {
                    self.playing = false;
                    self.error = error_text(&error);
                    self.sync();
                } else {
                    self.failed(error_text(&error), skipped, dir);
                }
            }
            Ok(loaded) => {
                if self.out.is_none() && !self.open_sink() {
                    return;
                }
                let Some(out) = &self.out else { return };
                self.gain = norm_gain(&loaded.stream);
                self.mode = Mode::Local;
                out.append(loaded.decoder);
                self.apply_gain();
                if self.pending > Duration::ZERO {
                    let pending = std::mem::take(&mut self.pending);
                    let _ = out.try_seek(pending);
                }
                if self.playing {
                    out.play();
                    self.record();
                } else {
                    out.pause();
                }
                self.sync();
            }
        }
    }

    fn open_sink(&mut self) -> bool {
        match rodio::DeviceSinkBuilder::open_default_sink() {
            Ok(sink) => {
                self.out = Some(rodio::Player::connect_new(sink.mixer()));
                self.sink = Some(sink);
                true
            }
            Err(error) => {
                self.error = format!("audio output: {error}");
                self.playing = false;
                self.loading = false;
                self.sync();
                false
            }
        }
    }

    fn stop_audio(&mut self) {
        if let Some(out) = self.out.take() {
            out.stop();
        }
        self.mode = Mode::Idle;
    }

    fn source_of(&self, track: &Track) -> Option<Arc<dyn Source>> {
        let id = track.source.as_deref()?;
        (self.sources)(id)
    }

    /// Loads the track at `position` in the play order, to play or not, from
    /// `from`, skipping what can't play the way `dir` goes.
    fn load(&mut self, position: usize, play: bool, from: Duration, skipped: usize, dir: i32) {
        let Some(index) = self.queue.order().get(position).copied() else {
            return;
        };
        let Some(track) = self.queue.tracks().get(index).cloned() else {
            return;
        };
        self.stop_audio();
        self.gen += 1;
        let gen = self.gen;
        self.queue.set_at(position as i32);
        self.loading = true;
        self.playing = play;
        self.error.clear();
        self.pending = from;
        self.lyrics = None;
        self.lyrics_loaded = false;
        self.recorded.clear();
        self.refresh_order();
        self.sync();

        let Some(source) = self.source_of(&track) else {
            self.failed("The plugin of this song is gone".into(), skipped, dir);
            return;
        };
        self.load_lyrics(gen, source.clone(), track.id.clone());
        self.refill();
        if source.info().playback == Playback::Remote {
            self.load_remote(gen, source, play, from);
            return;
        }
        let quality = self.quality.clone();
        let cache = self.cache.clone();
        let tx = self.tx.clone();
        std::thread::Builder::new()
            .name("jiyin-load".into())
            .spawn(move || {
                let result = open_audio(source.as_ref(), &track, &quality, &cache);
                let _ = tx.send(Command::Loaded {
                    gen,
                    result,
                    skipped,
                    dir,
                });
            })
            .ok();
    }

    fn failed(&mut self, message: String, skipped: usize, dir: i32) {
        self.loading = false;
        self.error = message;
        let len = self.queue.order().len();
        if dir != 0 && skipped + 1 < len {
            let at = self.queue.at();
            let len = len as i32;
            let next = ((at + dir) % len + len) % len;
            let playing = self.playing;
            self.load(next as usize, playing, Duration::ZERO, skipped + 1, dir);
            return;
        }
        self.playing = false;
        self.sync();
    }

    fn load_lyrics(&self, gen: u64, source: Arc<dyn Source>, id: String) {
        let tx = self.tx.clone();
        std::thread::Builder::new()
            .name("jiyin-lyrics".into())
            .spawn(move || {
                let lines = if source.can("lyrics") {
                    source
                        .lyrics(&id)
                        .map(|lyrics| from_source(Some(&lyrics)))
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                let _ = tx.send(Command::Lyrics { gen, lines });
            })
            .ok();
    }

    fn load_remote(&mut self, gen: u64, source: Arc<dyn Source>, play: bool, from: Duration) {
        self.mode = Mode::Remote;
        self.remote = Some(Remote {
            source: source.clone(),
            started: false,
            started_at: Instant::now(),
            pos: from,
            at: Instant::now(),
            running: false,
            duration: Duration::ZERO,
            fails: 0,
        });
        self.loading = false;
        self.sync();
        if !play {
            return;
        }
        let (ids, start) = self.remote_queue(&source.info().id);
        let position = from;
        let milliseconds = from.as_millis() as i64;
        let tx = self.tx.clone();
        let _ = self.remote_tx.send(Box::new(move || {
            match source.remote_play(&ids, start, milliseconds) {
                Ok(()) => {
                    let _ = tx.send(Command::RemotePlayed { gen, position });
                }
                Err(error) => {
                    let _ = tx.send(Command::RemoteFailed {
                        gen,
                        message: error_text(&error),
                        sign_in: matches!(
                            error.kind(),
                            SourceErrorKind::SignIn | SourceErrorKind::Setup
                        ),
                    });
                }
            }
        }));
    }

    /// The IDs of the queue's tracks of `source`, in play order, and where
    /// the current one is among them.
    fn remote_queue(&self, source: &str) -> (Vec<String>, i64) {
        let mut ids = Vec::new();
        let mut start = 0;
        for (position, &index) in self.queue.order().iter().enumerate() {
            if position as i32 == self.queue.at() {
                start = ids.len() as i64;
            }
            let track = &self.queue.tracks()[index];
            if track.source.as_deref() == Some(source) {
                ids.push(track.id.clone());
            }
        }
        (ids, start)
    }

    fn remote_command(
        &self,
        source: Arc<dyn Source>,
        command: impl FnOnce(&dyn Source) -> SourceResult<()> + Send + 'static,
    ) {
        let gen = self.gen;
        let tx = self.tx.clone();
        let _ = self.remote_tx.send(Box::new(move || {
            if let Err(error) = command(source.as_ref()) {
                let _ = tx.send(Command::RemoteFailed {
                    gen,
                    message: error_text(&error),
                    sign_in: matches!(
                        error.kind(),
                        SourceErrorKind::SignIn | SourceErrorKind::Setup
                    ),
                });
            }
        }));
    }

    fn next(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        match self.queue.next_position() {
            Some(position) => self.load(position, self.playing, Duration::ZERO, 0, 1),
            None => {
                if self.radio.is_some() {
                    self.stop_for_feed();
                    self.await_feed();
                    return;
                }
                self.load(0, self.playing, Duration::ZERO, 0, 1);
            }
        }
    }

    fn prev(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        if let Some(position) = self.queue.prev_position() {
            self.load(position, self.playing, Duration::ZERO, 0, -1);
        }
    }

    fn toggle(&mut self) {
        if self.mode == Mode::Remote
            && self
                .remote
                .as_ref()
                .map(|remote| remote.started)
                .unwrap_or(false)
        {
            self.remote_toggle();
            return;
        }
        if self.out.is_none() {
            if self.loading {
                self.playing = !self.playing;
                self.sync();
            } else if !self.queue.is_empty() {
                let position = self.queue.at().max(0) as usize;
                let from = self.pending;
                self.load(position, true, from, 0, 0);
            }
            return;
        }
        self.playing = !self.playing;
        if let Some(out) = &self.out {
            if self.playing {
                out.play();
            } else {
                out.pause();
            }
        }
        if self.playing {
            self.record();
        }
        self.sync();
    }

    fn remote_toggle(&mut self) {
        let Some(remote) = &mut self.remote else { return };
        let source = remote.source.clone();
        if self.playing {
            remote.pos = remote.position_at(Instant::now());
            remote.at = Instant::now();
            remote.running = false;
            self.playing = false;
            self.remote_command(source, |source| source.remote_pause());
        } else {
            remote.at = Instant::now();
            remote.running = true;
            self.playing = true;
            self.remote_command(source, |source| source.remote_resume());
            self.remote_last_poll = Instant::now() - Duration::from_secs(2);
        }
        self.sync();
    }

    fn seek(&mut self, position: Duration) {
        if self.mode == Mode::Remote
            && self
                .remote
                .as_ref()
                .map(|remote| remote.started)
                .unwrap_or(false)
        {
            let source = self.remote.as_ref().map(|remote| remote.source.clone());
            if let Some(remote) = &mut self.remote {
                remote.pos = position;
                remote.at = Instant::now();
            }
            if let Some(source) = source {
                let milliseconds = position.as_millis() as i64;
                self.remote_command(source, move |source| source.remote_seek(milliseconds));
            }
            self.sync();
            return;
        }
        if let Some(out) = &self.out {
            let _ = out.try_seek(position);
        } else {
            self.pending = position;
        }
        self.sync();
    }

    fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        self.apply_gain();
        if self.mode == Mode::Remote && self.remote.as_ref().map(|r| r.started).unwrap_or(false) {
            if let Some(remote) = &self.remote {
                let source = remote.source.clone();
                let percent = (self.volume * 100.0).round() as i64;
                self.remote_command(source, move |source| source.remote_volume(percent));
            }
        }
        self.sync();
    }

    fn apply_gain(&self) {
        if let Some(out) = &self.out {
            let mut gain = self.volume * self.volume;
            if self.normalize {
                gain *= self.gain;
            }
            out.set_volume(gain);
        }
    }

    fn ended(&mut self) {
        if self.queue.repeat() == Repeat::One {
            if let Some(out) = &self.out {
                let _ = out.try_seek(Duration::ZERO);
                out.play();
            }
            return;
        }
        if self.queue.next_position().is_none() {
            if self.radio.is_some() {
                self.await_feed();
                return;
            }
            if self.queue.repeat() == Repeat::Off {
                self.playing = false;
                self.sync();
                return;
            }
        }
        self.next();
    }

    fn remote_ended(&mut self) {
        match self.queue.repeat() {
            Repeat::One => {
                let position = self.queue.at().max(0) as usize;
                self.load(position, true, Duration::ZERO, 0, 0);
            }
            _ => {
                if let Some(position) = self.queue.next_position() {
                    self.load(position, true, Duration::ZERO, 0, 1);
                } else if self.radio.is_some() {
                    self.stop_for_feed();
                    self.await_feed();
                } else if self.queue.repeat() == Repeat::All {
                    self.load(0, true, Duration::ZERO, 0, 1);
                } else {
                    self.playing = false;
                    if let Some(remote) = &mut self.remote {
                        remote.running = false;
                    }
                    self.sync();
                }
            }
        }
    }

    fn stop_for_feed(&mut self) {
        let playing = self.playing;
        if let Some(remote) = &self.remote {
            if remote.started && playing {
                let source = remote.source.clone();
                self.remote_command(source, |source| source.remote_pause());
            }
        }
        self.stop_audio();
        self.remote = None;
    }

    fn tick(&mut self) {
        match self.mode {
            Mode::Local => {
                if self.playing && !self.loading {
                    if let Some(out) = &self.out {
                        if out.empty() {
                            self.ended();
                        }
                    }
                }
            }
            Mode::Remote => {
                let started = self.remote.as_ref().map(|r| r.started).unwrap_or(false);
                if started
                    && self.playing
                    && !self.remote_polling
                    && self.remote_last_poll.elapsed() >= Duration::from_secs(1)
                {
                    self.poll_remote();
                }
            }
            Mode::Idle => {}
        }
        self.sync();
    }

    fn poll_remote(&mut self) {
        let Some(remote) = &self.remote else { return };
        if !remote.started {
            return;
        }
        self.remote_polling = true;
        self.remote_last_poll = Instant::now();
        let source = remote.source.clone();
        let gen = self.gen;
        let tx = self.tx.clone();
        std::thread::Builder::new()
            .name("jiyin-remote-poll".into())
            .spawn(move || {
                let result = source.remote_state().map(Some).map_err(|error| {
                    (
                        error_text(&error),
                        matches!(
                            error.kind(),
                            SourceErrorKind::SignIn | SourceErrorKind::Setup
                        ),
                    )
                });
                let _ = tx.send(Command::RemoteState { gen, result });
            })
            .ok();
    }

    fn remote_state(
        &mut self,
        gen: u64,
        result: Result<Option<RemoteState>, (String, bool)>,
    ) {
        self.remote_polling = false;
        if gen != self.gen || !self.playing {
            return;
        }
        let started = self.remote.as_ref().map(|r| r.started).unwrap_or(false);
        if !started {
            return;
        }
        match result {
            Err((message, fatal)) => {
                if let Some(remote) = &mut self.remote {
                    remote.fails += 1;
                }
                let fails = self.remote.as_ref().map(|r| r.fails).unwrap_or(0);
                if fatal || fails >= 3 {
                    self.playing = false;
                    if let Some(remote) = &mut self.remote {
                        let pos = remote.position_at(Instant::now());
                        remote.pos = pos;
                        remote.at = Instant::now();
                        remote.running = false;
                    }
                    self.error = message;
                }
                self.sync();
            }
            Ok(None) => {
                // A source may still speak of what it played before, having
                // just been told to play something else.
                let settling = self
                    .remote
                    .as_ref()
                    .map(|remote| remote.started_at.elapsed() < Duration::from_secs(3))
                    .unwrap_or(false);
                if settling {
                    self.sync();
                } else {
                    self.remote_ended();
                }
            }
            Ok(Some(state)) => self.remote_goes(state),
        }
    }

    fn remote_goes(&mut self, state: RemoteState) {
        let settling = self
            .remote
            .as_ref()
            .map(|remote| remote.started_at.elapsed() < Duration::from_secs(3))
            .unwrap_or(false);
        if let Some(remote) = &mut self.remote {
            remote.fails = 0;
        }
        let current = self.queue.current().cloned();
        if let (Some(track_id), Some(track)) = (state.track_id.clone(), current) {
            if track_id != track.id {
                if settling {
                    return;
                }
                let position = self.queue.tracks().iter().position(|candidate| {
                    candidate.id == track_id
                        && candidate.source.as_deref() == track.source.as_deref()
                });
                if let Some(position) = position.and_then(|index| self.queue.position_of(index)) {
                    self.follow(position, &state);
                    return;
                }
                self.playing = false;
                self.error = "Playing something else elsewhere".into();
                self.sync();
                return;
            }
        }
        if state.playing {
            let position = Duration::from_millis(state.position.max(0) as u64);
            if let Some(remote) = &mut self.remote {
                remote.pos = position;
                remote.at = Instant::now();
                remote.running = true;
                if state.duration > 0 {
                    remote.duration = Duration::from_millis(state.duration as u64);
                }
            }
            self.sync();
            return;
        }
        let position = Duration::from_millis(state.position.max(0) as u64);
        let end = self.duration();
        if end > Duration::ZERO && position + Duration::from_millis(2500) >= end {
            self.remote_ended();
            return;
        }
        if let Some(remote) = &mut self.remote {
            remote.pos = position;
            remote.at = Instant::now();
            remote.running = false;
        }
        self.playing = false;
        self.sync();
    }

    /// Makes the current track the one the source plays itself.
    fn follow(&mut self, position: usize, state: &RemoteState) {
        self.gen += 1;
        let gen = self.gen;
        self.queue.set_at(position as i32);
        self.refresh_order();
        self.lyrics = None;
        self.lyrics_loaded = false;
        self.recorded.clear();
        if let Some(remote) = &mut self.remote {
            remote.pos = Duration::from_millis(state.position.max(0) as u64);
            remote.at = Instant::now();
            remote.running = state.playing;
            remote.fails = 0;
            if state.duration > 0 {
                remote.duration = Duration::from_millis(state.duration as u64);
            }
        }
        self.playing = state.playing;
        if let Some(track) = self.queue.current().cloned() {
            if let Some(source) = self.source_of(&track) {
                self.load_lyrics(gen, source, track.id.clone());
            }
        }
        self.record();
        self.sync();
    }

    fn record(&mut self) {
        if !self.playing {
            return;
        }
        let Some(track) = self.queue.current().cloned() else {
            return;
        };
        let key = format!(
            "{}\u{0}{}",
            track.source.clone().unwrap_or_default(),
            track.id
        );
        if key == self.recorded {
            return;
        }
        self.recorded = key;
        if let Some(source) = self.source_of(&track) {
            std::thread::Builder::new()
                .name("jiyin-played".into())
                .spawn(move || source.played(track))
                .ok();
        }
    }

    fn refill(&mut self) {
        let Some(radio) = &self.radio else { return };
        if self.feeding {
            return;
        }
        let len = self.queue.order().len() as i32;
        if self.queue.at() < len - 2 {
            return;
        }
        self.feeding = true;
        let gen = self.radio_gen;
        let feed = radio.feed.clone();
        let tx = self.tx.clone();
        std::thread::Builder::new()
            .name("jiyin-radio".into())
            .spawn(move || {
                feed(Box::new(move |tracks| {
                    let _ = tx.send(Command::Feed { gen, tracks });
                }));
            })
            .ok();
    }

    fn await_feed(&mut self) {
        self.awaiting = true;
        self.refill();
        if !self.feeding && self.radio.is_none() {
            self.playing = false;
        }
        self.sync();
    }

    fn fed(&mut self, gen: u64, tracks: Vec<Track>) {
        if gen != self.radio_gen {
            return;
        }
        self.feeding = false;
        self.queue.append_unique(tracks);
        self.refresh_order();
        if !self.awaiting {
            self.sync();
            return;
        }
        if let Some(position) = self.queue.next_position() {
            self.awaiting = false;
            let from = Duration::ZERO;
            self.load(position, self.playing, from, 0, 1);
            return;
        }
        self.awaiting = false;
        self.playing = false;
        self.error = "The station has nothing more right now".into();
        self.sync();
    }

    fn end_radio_now(&mut self) {
        self.radio_gen += 1;
        self.radio = None;
        self.feeding = false;
        self.awaiting = false;
    }

    fn refresh_order(&mut self) {
        self.queue_arc = Arc::new(self.queue.tracks().to_vec());
        self.order_arc = Arc::new(self.queue.order().to_vec());
    }

    fn position(&self) -> Duration {
        match self.mode {
            Mode::Remote => match &self.remote {
                Some(remote) if remote.started => remote.position_at(Instant::now()),
                _ => self.pending,
            },
            Mode::Local => self
                .out
                .as_ref()
                .map(|out| out.get_pos())
                .unwrap_or(self.pending),
            Mode::Idle => self.pending,
        }
    }

    fn duration(&self) -> Duration {
        if let Some(remote) = &self.remote {
            if remote.duration > Duration::ZERO {
                return remote.duration;
            }
        }
        self.queue
            .current()
            .map(|track| track.length())
            .unwrap_or_default()
    }

    fn sync(&mut self) {
        let position = self.position();
        let duration = self.duration();
        let mut snapshot = self.shared.write().unwrap();
        snapshot.track = self.queue.current().cloned();
        snapshot.queue = self.queue_arc.clone();
        snapshot.order = self.order_arc.clone();
        snapshot.at = self.queue.at();
        snapshot.playing = self.playing;
        snapshot.loading = self.loading || self.awaiting;
        snapshot.ready = self.mode == Mode::Local && self.out.is_some()
            || self.remote.as_ref().map(|r| r.started).unwrap_or(false);
        snapshot.position = position;
        snapshot.duration = duration;
        snapshot.volume = self.volume;
        snapshot.shuffle = self.queue.shuffle();
        snapshot.repeat = self.queue.repeat();
        snapshot.error = self.error.clone();
        snapshot.lyrics = self.lyrics.clone();
        snapshot.lyrics_loaded = self.lyrics_loaded;
        snapshot.radio = self.radio.as_ref().map(|r| r.name.clone()).unwrap_or_default();
    }
}

fn open_audio(
    source: &dyn Source,
    track: &Track,
    quality: &str,
    cache: &Cache,
) -> Result<Loaded, SourceError> {
    let stream = source.stream(&track.id, quality)?;
    let audio = match file_path(&stream.url) {
        Some(path) => Audio::File(
            File::open(&path).map_err(|error| SourceError::message(error.to_string()))?,
        ),
        None => {
            let kept = cache.path(
                track.source.as_deref().unwrap_or(""),
                &track.id,
                quality,
            );
            if let Ok(file) = File::open(&kept) {
                Audio::File(file)
            } else {
                let part = Cache::part(&kept);
                Audio::Network(
                    Download::start(&stream.url, &stream.headers, part, kept)
                        .map_err(SourceError::message)?,
                )
            }
        }
    };
    let byte_len = audio.byte_len();
    let mut builder = rodio::Decoder::<Audio>::builder().with_data(audio);
    if let Some(byte_len) = byte_len {
        builder = builder.with_byte_len(byte_len);
    }
    builder = builder.with_seekable(true);
    let decoder = builder
        .build()
        .map_err(|error| SourceError::message(error.to_string()))?;
    Ok(Loaded { decoder, stream })
}

/// The path of a `file://` URL, if it is one.
fn file_path(url: &str) -> Option<PathBuf> {
    let parsed = url::Url::parse(url).ok()?;
    if parsed.scheme() != "file" {
        return None;
    }
    parsed.to_file_path().ok()
}

fn error_text(error: &SourceError) -> String {
    match error.kind() {
        SourceErrorKind::SignIn => "Sign in to play this song".into(),
        SourceErrorKind::Setup => {
            if error.reason_text().is_empty() {
                "The plugin needs setting up".into()
            } else {
                error.reason_text().to_string()
            }
        }
        SourceErrorKind::Unavailable => "This song isn't available".into(),
        SourceErrorKind::Unsupported => {
            if error.reason_text().is_empty() {
                "Not supported by this source".into()
            } else {
                error.reason_text().to_string()
            }
        }
        SourceErrorKind::Message => error.reason_text().to_string(),
    }
}

/// The gain that brings a track as loud as others, as its source measured it,
/// but never so loud that its peaks would clip.
fn norm_gain(stream: &Stream) -> f32 {
    if stream.gain == 0.0 && stream.peak == 0.0 {
        return 1.0;
    }
    let mut gain = 10f64.powf((stream.gain + 4.0) / 20.0);
    if stream.peak > 0.0 {
        gain = gain.min(1.0 / stream.peak);
    }
    gain as f32
}
