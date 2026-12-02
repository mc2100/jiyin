//! Versions as plugin manifests write them, and the one rule that uses them:
//! a plugin that needs an app newer than this one doesn't load.

use std::fmt;

/// Reads a version such as `0.1.8`, which is one to three numbers, each from
/// zero up, separated by dots. `0.1.8-dev` is not one, and neither is `1.2.3.4`.
pub fn version_numbers(version: &str) -> Option<Vec<u64>> {
    let text = version.trim();
    if text.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    for part in text.split('.') {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        out.push(part.parse().ok()?);
        if out.len() > 3 {
            return None;
        }
    }
    Some(out)
}

/// Whether `newer` is a later version than `older`, comparing them number by
/// number and missing ones as zero.
pub fn is_newer(newer: &str, older: &str) -> bool {
    let (Some(mut a), Some(mut b)) = (version_numbers(newer), version_numbers(older)) else {
        return false;
    };
    let len = a.len().max(b.len());
    a.resize(len, 0);
    b.resize(len, 0);
    a > b
}

/// Why a plugin doesn't load: it works with a newer version of the app than
/// this one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NeedsNewerApp {
    /// The plugin's name.
    pub plugin: String,
    /// The oldest version it works with.
    pub version: String,
}

impl fmt::Display for NeedsNewerApp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} needs jiyin {} or later",
            self.plugin, self.version
        )
    }
}

impl std::error::Error for NeedsNewerApp {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_versions_in_three_parts() {
        assert_eq!(version_numbers("0.1.8"), Some(vec![0, 1, 8]));
        assert_eq!(version_numbers("12"), Some(vec![12]));
        assert_eq!(version_numbers("0.1.8.1"), None);
        assert_eq!(version_numbers("0.1.8-dev"), None);
        assert_eq!(version_numbers(""), None);
    }

    #[test]
    fn compares_versions_by_their_numbers() {
        assert!(is_newer("0.2.0", "0.1.9"));
        assert!(is_newer("0.1.10", "0.1.9"));
        assert!(!is_newer("0.1.9", "0.1.10"));
        assert!(!is_newer("1.0", "1.0.0"));
    }
}
