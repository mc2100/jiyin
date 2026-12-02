//! `plugin.json`: how a plugin introduces its source and asks for what it
//! needs beyond its own folder.

use crate::headers::{check_request_headers, RequestHeaders};
use crate::version::{version_numbers, NeedsNewerApp};
use jiyin_core::{Info, Playback};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::path::{Component, Path};

/// What a plugin asks for beyond its own sandbox.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Permissions {
    /// The hosts `fetch` can reach: `*.example.com` for those below it, and
    /// `*` for any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub network: Vec<String>,
    /// The programs it may start, once the listener granted it.
    #[serde(default, skip_serializing_if = "Programs::is_empty")]
    pub process: Programs,
}

impl Permissions {
    /// Whether the network permission reaches `host`.
    pub fn reaches(&self, host: &str) -> bool {
        let host = host.to_lowercase();
        self.network.iter().any(|h| {
            let h = h.to_lowercase();
            h == "*" || h == host || (h.starts_with("*.") && host.ends_with(&h[1..]))
        })
    }

    /// Whether the network permission reaches every host `pattern` does:
    /// pattern is a host or `*.domain`.
    pub fn covers_pattern(&self, pattern: &str) -> bool {
        let pattern = pattern.to_lowercase();
        self.network.iter().any(|h| {
            let h = h.to_lowercase();
            if h == "*" || h == pattern {
                return true;
            }
            if let Some(h) = h.strip_prefix("*.") {
                let suffix = format!(".{h}");
                let trimmed = pattern.strip_prefix('*').unwrap_or(&pattern);
                return trimmed.ends_with(&suffix);
            }
            false
        })
    }
}

/// The programs a plugin may start: each a path from its folder or absolute,
/// such as `bin/helper-*`, or a name looked up on PATH, such as `ffmpeg`, and
/// `*` for any. `true` is short for any, from before programs were named.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Programs(pub Vec<String>);

impl Programs {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether it may start any program.
    pub fn any(&self) -> bool {
        self.0.iter().any(|p| p == "*")
    }

    /// Whether `command`, as `host.spawn` has it after resolving a path from
    /// `dir`, is one of the programs. A path only matches a path, and a name a
    /// name, so a program that is somewhere else, but called the same, isn't
    /// one.
    pub fn allows(&self, dir: &Path, command: &str) -> bool {
        let bare = !command.contains('/') && !command.contains('\\');
        let command = if bare {
            command.to_string()
        } else if Path::new(command).is_absolute() {
            clean_path(command)
        } else {
            clean_path(
                &dir.join(command.replace('/', std::path::MAIN_SEPARATOR_STR))
                    .to_string_lossy(),
            )
        };
        for pattern in &self.0 {
            if pattern == "*" {
                return true;
            }
            let pattern_is_bare = !pattern.contains('/') && !pattern.contains('\\');
            if pattern_is_bare != bare {
                continue;
            }
            let mut pattern = if bare {
                pattern.clone()
            } else if Path::new(pattern).is_absolute() {
                clean_path(pattern)
            } else {
                let joined = dir.join(pattern.replace('/', std::path::MAIN_SEPARATOR_STR));
                clean_path(&joined.to_string_lossy())
            };
            let mut name = command.clone();
            if cfg!(windows) {
                pattern = pattern.to_lowercase();
                name = name.to_lowercase();
                if bare && Path::new(&pattern).extension().is_none() {
                    name = name.strip_suffix(".exe").unwrap_or(&name).to_string();
                }
            }
            if glob_match(&pattern, &name) {
                return true;
            }
        }
        false
    }
}

impl Serialize for Programs {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Programs {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            All(bool),
            Names(Vec<String>),
        }
        match Raw::deserialize(deserializer)? {
            Raw::All(false) => Ok(Programs::default()),
            Raw::All(true) => Ok(Programs(vec!["*".to_string()])),
            Raw::Names(names) => Ok(Programs(names)),
        }
    }
}

fn clean_path(path: &str) -> String {
    let path = path.replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for component in Path::new(&path).components() {
        match component {
            Component::ParentDir => {
                parts.pop();
            }
            Component::CurDir => {}
            Component::RootDir => parts.push(""),
            Component::Prefix(prefix) => parts.push(prefix.as_os_str().to_str().unwrap_or("")),
            Component::Normal(part) => parts.push(part.to_str().unwrap_or("")),
        }
    }
    let mut out = parts.join(std::path::MAIN_SEPARATOR_STR);
    if path.starts_with('/') && !out.starts_with(std::path::MAIN_SEPARATOR) {
        out.insert(0, std::path::MAIN_SEPARATOR);
    }
    out
}

/// Matches like `filepath.Match`, so `*` doesn't cross a directory and `?`
/// matches one character that isn't one.
fn glob_match(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    let (mut pi, mut ni) = (0usize, 0usize);
    let mut star: Option<(usize, usize)> = None;
    while ni < n.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) && p[pi] != '*' {
            if p[pi] == '?' && is_sep(n[ni]) {
                break;
            }
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some((pi, ni));
            pi += 1;
        } else if let Some((sp, sn)) = star {
            if is_sep(n[sn]) {
                break;
            }
            pi = sp + 1;
            ni = sn + 1;
            star = Some((sp, sn + 1));
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len() && ni == n.len()
}

fn is_sep(c: char) -> bool {
    c == '/' || c == '\\'
}

/// A plugin's `plugin.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Manifest {
    #[serde(flatten)]
    pub info: Info,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub main: String,
    /// A picture of the plugin in its folder: square, at least 120 pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The oldest version of the app the plugin works with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_app_version: Option<String>,
    #[serde(default)]
    pub permissions: Permissions,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub request_headers: Vec<RequestHeaders>,
}

impl Manifest {
    /// Fills in what a manifest may leave out, and checks what it can't.
    pub fn normalize(&mut self, dir: &Path, app_version: &str) -> Result<(), String> {
        if self.info.id.is_empty() {
            return Err(format!("{}: plugin.json needs an id", dir.display()));
        }
        if !plugin_id_ok(&self.info.id) {
            return Err(format!(
                "{}: a plugin can't be called {:?}",
                dir.display(),
                self.info.id
            ));
        }
        if self.info.name.is_empty() {
            self.info.name = self.info.id.clone();
        }
        if self.info.playback == jiyin_core::Playback::Stream {
            // Stream is the zero value, and the default.
        } else {
            self.info.playback = Playback::Remote;
        }
        if self.main.is_empty() {
            self.main = "index.js".to_string();
        }
        if let Some(min) = self.min_app_version.as_deref().filter(|v| !v.is_empty()) {
            if version_numbers(min).is_none() {
                return Err(format!(
                    "{}: minAppVersion isn't a version such as 0.1.8: {:?}",
                    dir.display(),
                    min
                ));
            }
            if version_numbers(app_version).is_some()
                && crate::version::is_newer(min, app_version)
            {
                return Err(NeedsNewerApp {
                    plugin: self.info.name.clone(),
                    version: min.to_string(),
                }
                .to_string());
            }
        }
        check_request_headers(self, dir)?;
        if !is_local(&self.main) {
            return Err(format!(
                "{}: main must be a file in the plugin's folder: {:?}",
                dir.display(),
                self.main
            ));
        }
        Ok(())
    }

    pub fn id(&self) -> &str {
        &self.info.id
    }
}

/// A plugin's ID names its data folder, so it may not lead out of it into
/// another plugin's, as `..` would.
pub fn plugin_id_ok(id: &str) -> bool {
    let mut chars = id.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    id.chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-')
}

/// Whether a path stays inside the directory it is relative to.
pub fn is_local(path: &str) -> bool {
    let path = Path::new(path);
    !path.is_absolute()
        && path
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
        && path
            .components()
            .any(|c| matches!(c, Component::Normal(_)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_match_names_and_paths_apart() {
        let dir = Path::new("/plugins/example");
        let programs = Programs(vec!["ffmpeg".into(), "bin/helper-*".into()]);
        assert!(programs.allows(dir, "ffmpeg"));
        assert!(!programs.allows(dir, "/usr/bin/ffmpeg"));
        assert!(programs.allows(dir, "bin/helper-one"));
        assert!(!programs.allows(dir, "bin/other"));
        assert!(Programs(vec!["*".into()]).allows(dir, "anything"));
    }

    #[test]
    fn globs_do_not_cross_a_directory() {
        assert!(glob_match("bin/*", "bin/a"));
        assert!(!glob_match("bin/*", "bin/a/b"));
        assert!(glob_match("*.js", "index.js"));
        assert!(!glob_match("*.js", "src/index.js"));
    }

    #[test]
    fn network_patterns_reach_below_them() {
        let perms = Permissions {
            network: vec!["*.example.com".into()],
            ..Permissions::default()
        };
        assert!(perms.reaches("api.example.com"));
        assert!(!perms.reaches("example.com"));
        assert!(!perms.reaches("example.org"));
    }
}
