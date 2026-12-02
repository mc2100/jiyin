//! The headers the app sends with what it fetches itself of a plugin's hosts:
//! pictures and audio. A service may keep those behind its session, which a
//! plugin's own `fetch` carries, but a cover's URL can't:
//!
//! ```json
//! "requestHeaders": [{
//!   "hosts": ["{setting:server}"],
//!   "kinds": ["image", "audio"],
//!   "headers": {"cookie": "music-token={storage:token}"}
//! }]
//! ```
//!
//! `{setting:key}` is what the listener filled in, and `{storage:key}` what the
//! plugin keeps, as each is when the request goes out.

use crate::manifest::{Manifest, Permissions};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use url::Url;

/// Kinds of what the app fetches for a plugin.
pub const KIND_IMAGE: &str = "image";
pub const KIND_AUDIO: &str = "audio";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestHeaders {
    /// Hosts of the network permission it is for: `api.example.com`,
    /// `*.example.com`, or `{setting:key}`, the host a setting names.
    pub hosts: Vec<String>,
    /// What it is for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<String>,
    pub headers: BTreeMap<String, String>,
}

/// Reports what is wrong with a manifest's requestHeaders, if anything.
pub fn check_request_headers(manifest: &Manifest, dir: &Path) -> Result<(), String> {
    for (i, rule) in manifest.request_headers.iter().enumerate() {
        if rule.hosts.is_empty() || rule.headers.is_empty() {
            return Err(format!(
                "{}: requestHeaders[{i}] needs hosts and headers",
                dir.display()
            ));
        }
        for kind in &rule.kinds {
            if kind != KIND_IMAGE && kind != KIND_AUDIO {
                return Err(format!(
                    "{}: requestHeaders[{i}]: kind {kind:?} isn't image or audio",
                    dir.display()
                ));
            }
        }
        for host in &rule.hosts {
            if let Some(rest) = host.strip_prefix("{setting:") {
                let Some(key) = rest.strip_suffix('}') else {
                    return Err(format!(
                        "{}: requestHeaders[{i}]: host {host:?} is neither a host nor {{setting:key}}",
                        dir.display()
                    ));
                };
                if key.is_empty() || key.contains(['{', '}']) {
                    return Err(format!(
                        "{}: requestHeaders[{i}]: host {host:?} is neither a host nor {{setting:key}}",
                        dir.display()
                    ));
                }
                continue;
            }
            if host == "*" || host.contains(['{', '}', '/', ':']) {
                return Err(format!(
                    "{}: requestHeaders[{i}]: host {host:?} isn't a host or *.domain",
                    dir.display()
                ));
            }
            if !manifest.permissions.covers_pattern(host) {
                return Err(format!(
                    "{}: requestHeaders[{i}]: host {host:?} is outside the network permission",
                    dir.display()
                ));
            }
        }
        for name in rule.headers.keys() {
            if name.eq_ignore_ascii_case("host") || name.eq_ignore_ascii_case("content-length") {
                return Err(format!(
                    "{}: requestHeaders[{i}]: {name} isn't a header it can set",
                    dir.display()
                ));
            }
        }
    }
    Ok(())
}

/// Answers the headers to fetch `url` with, of what the rules give for `kind`,
/// their placeholders filled in as the settings and storage are now. A header
/// with a placeholder of nothing is left out, as before the listener has
/// signed in. Answers nothing for a URL not of the plugin's hosts.
pub fn headers_for(
    rules: &[RequestHeaders],
    permissions: &Permissions,
    settings: &BTreeMap<String, String>,
    storage: &BTreeMap<String, serde_json::Value>,
    url: &Url,
    kind: &str,
) -> Option<HashMap<String, String>> {
    if rules.is_empty() || (url.scheme() != "http" && url.scheme() != "https") {
        return None;
    }
    let host = url.host_str()?.to_lowercase();
    let mut out: Option<HashMap<String, String>> = None;
    for rule in rules {
        if !rule.kinds.is_empty() && !rule.kinds.iter().any(|k| k == kind) {
            continue;
        }
        if !rule_reaches(rule, permissions, settings, &host) {
            continue;
        }
        for (name, value) in &rule.headers {
            let Some(filled) = fill(value, settings, storage) else {
                continue;
            };
            out.get_or_insert_with(HashMap::new)
                .entry(name.clone())
                .or_insert(filled);
        }
    }
    out
}

fn rule_reaches(
    rule: &RequestHeaders,
    permissions: &Permissions,
    settings: &BTreeMap<String, String>,
    host: &str,
) -> bool {
    for pattern in &rule.hosts {
        if let Some(rest) = pattern.strip_prefix("{setting:") {
            let key = rest.trim_end_matches('}');
            if let Some(value) = settings.get(key) {
                if server_host(value) == host && permissions.reaches(host) {
                    return true;
                }
            }
            continue;
        }
        let pattern = pattern.to_lowercase();
        if pattern == host
            || pattern
                .strip_prefix("*.")
                .is_some_and(|suffix| host.ends_with(&format!(".{suffix}")))
        {
            return true;
        }
    }
    false
}

/// The host of a server as a setting names it: a URL, such as
/// `https://nas.local:5666`, or a host, with its port or not.
pub fn server_host(setting: &str) -> String {
    let text = setting.trim();
    if text.is_empty() {
        return String::new();
    }
    let text = if text.contains("://") {
        text.to_string()
    } else {
        format!("http://{text}")
    };
    Url::parse(&text)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_lowercase()))
        .unwrap_or_default()
}

fn fill(
    value: &str,
    settings: &BTreeMap<String, String>,
    storage: &BTreeMap<String, serde_json::Value>,
) -> Option<String> {
    let mut ok = true;
    let mut out = String::new();
    let mut rest = value;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let Some(end) = tail.find('}') else {
            out.push_str(tail);
            rest = "";
            break;
        };
        let token = &tail[1..end];
        let replacement = if let Some(key) = token.strip_prefix("setting:") {
            settings.get(key).cloned().unwrap_or_default()
        } else if let Some(key) = token.strip_prefix("storage:") {
            match storage.get(key) {
                Some(serde_json::Value::String(s)) => s.clone(),
                Some(serde_json::Value::Null) | None => String::new(),
                Some(other) => other.to_string(),
            }
        } else {
            out.push_str(&tail[..=end]);
            rest = &tail[end + 1..];
            continue;
        };
        if replacement.is_empty() {
            ok = false;
        }
        out.push_str(&replacement);
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    if out.contains(['\r', '\n']) {
        return None;
    }
    if ok {
        Some(out)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_placeholders_and_leaves_out_empty_ones() {
        let mut settings = BTreeMap::new();
        settings.insert("server".into(), "https://nas.local:5666".into());
        let mut storage = BTreeMap::new();
        storage.insert("token".into(), serde_json::json!("abc"));
        assert_eq!(
            fill("x={setting:server}&t={storage:token}", &settings, &storage),
            Some("x=https://nas.local:5666&t=abc".into())
        );
        assert_eq!(fill("t={storage:missing}", &settings, &storage), None);
        assert_eq!(server_host("nas.local:5666"), "nas.local");
    }
}
