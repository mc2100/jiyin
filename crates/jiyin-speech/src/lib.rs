//! Speech for podcasts: transcription and captions, mirrored from MyGo
//! Music's `internal/speech`.
//!
//! The models (sherpa-onnx and Qwen3-ASR) are heavy and arrive with M6; this
//! crate fixes the seam now so the player and the views can call it later
//! without moving anything.

use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum SpeechError {
    #[error("speech isn't set up yet")]
    Unavailable,
    #[error("{0}")]
    Message(String),
}

/// One cue of a transcript.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cue {
    /// Milliseconds from the start.
    pub start: i64,
    pub end: i64,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Transcript {
    pub cues: Vec<Cue>,
    /// The language the model heard, if it says.
    pub language: Option<String>,
}

/// What turns a podcast's audio into captions.
pub trait Transcriber: Send + Sync {
    /// Whether the models are installed and ready.
    fn ready(&self) -> bool;

    /// Transcribes the audio at `path`.
    fn transcribe(&self, path: &Path) -> Result<Transcript, SpeechError>;
}

/// Where the models and their data live.
#[derive(Debug, Clone, Default)]
pub struct SpeechConfig {
    pub models_dir: PathBuf,
    pub cache_dir: PathBuf,
}
