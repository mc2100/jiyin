//! Why a source couldn't answer. The kinds are the ones the app branches on:
//! sign in, set something up, the track isn't playable, the source doesn't do
//! it, or something the source wants the listener to read.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceErrorKind {
    /// The listener has to sign in for this.
    SignIn,
    /// A setting the source needs is missing.
    Setup,
    /// The track can't be played.
    Unavailable,
    /// The source doesn't do this.
    Unsupported,
    /// Anything else, with the source's own words.
    Message,
}

impl SourceErrorKind {
    pub fn message(self) -> &'static str {
        match self {
            Self::SignIn => "sign in first",
            Self::Setup => "the plugin needs setting up",
            Self::Unavailable => "not available",
            Self::Unsupported => "not supported by this source",
            Self::Message => "the plugin failed",
        }
    }
}

impl fmt::Display for SourceErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for SourceErrorKind {}

/// An error of a kind above, with what the source said of it for the listener:
/// what to fill in, or what to install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceError {
    kind: SourceErrorKind,
    reason: String,
}

impl SourceError {
    pub fn new(kind: SourceErrorKind, reason: impl Into<String>) -> Self {
        Self {
            kind,
            reason: reason.into(),
        }
    }

    pub fn sign_in(reason: impl Into<String>) -> Self {
        Self::new(SourceErrorKind::SignIn, reason)
    }

    pub fn setup(reason: impl Into<String>) -> Self {
        Self::new(SourceErrorKind::Setup, reason)
    }

    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self::new(SourceErrorKind::Unavailable, reason)
    }

    pub fn unsupported(reason: impl Into<String>) -> Self {
        Self::new(SourceErrorKind::Unsupported, reason)
    }

    pub fn message(reason: impl Into<String>) -> Self {
        Self::new(SourceErrorKind::Message, reason)
    }

    pub fn kind(&self) -> SourceErrorKind {
        self.kind
    }

    /// What the source said of why it happened, if it said anything.
    pub fn reason_text(&self) -> &str {
        &self.reason
    }
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.reason.is_empty() {
            write!(f, "{}", self.kind)
        } else {
            write!(f, "{}: {}", self.kind, self.reason)
        }
    }
}

impl std::error::Error for SourceError {}
