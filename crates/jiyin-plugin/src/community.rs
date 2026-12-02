//! The plugins the community publishes on GitHub, found by the topic MyGo's
//! README asks for, so the same plugins show here.

use serde::Deserialize;
use std::time::Duration;

/// The topic on GitHub that the README asks plugins to have.
pub const TOPIC: &str = "mygo-music-plugin";

/// How many plugins a page of the community has.
pub const COMMUNITY_PER_PAGE: usize = 30;

const COMMUNITY_LIMIT: usize = 1000;

/// A plugin someone published: a public repository with the topic.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listing {
    /// `owner/repo`, to install it from.
    pub repo: String,
    /// The repository's name, without the app's in front.
    pub name: String,
    pub owner: String,
    /// The owner's picture.
    pub avatar: String,
    pub description: String,
    /// Its page on GitHub.
    pub url: String,
    pub stars: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommunityPage {
    pub listings: Vec<Listing>,
    pub more: bool,
}

/// Lists the plugins on GitHub that `query` finds, by their names and what they
/// say of themselves, or all of them without one: the most starred first, as
/// the website does.
pub fn community(query: &str, page: i64) -> Result<CommunityPage, String> {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        total_count: i64,
        #[serde(default)]
        items: Vec<Item>,
    }
    #[derive(Deserialize)]
    struct Item {
        full_name: String,
        name: String,
        #[serde(default)]
        description: Option<String>,
        html_url: String,
        #[serde(default)]
        stargazers_count: i64,
        owner: Owner,
    }
    #[derive(Deserialize)]
    struct Owner {
        login: String,
        #[serde(default)]
        avatar_url: String,
    }

    let page = page.max(1);
    let q = format!("{} topic:{} archived:false", query.trim(), TOPIC)
        .trim()
        .to_string();
    let url = format!(
        "https://api.github.com/search/repositories?q={}&sort=stars&per_page={COMMUNITY_PER_PAGE}&page={page}",
        urlencode(&q)
    );
    let answer: Answer = github_json(&url)?;
    let listings: Vec<Listing> = answer
        .items
        .into_iter()
        .map(|r| Listing {
            repo: r.full_name,
            name: short_name(&r.name),
            owner: r.owner.login,
            avatar: r.owner.avatar_url,
            description: r.description.unwrap_or_default(),
            url: r.html_url,
            stars: r.stargazers_count,
        })
        .collect();
    let seen = page as usize * COMMUNITY_PER_PAGE;
    let more = listings.len() == COMMUNITY_PER_PAGE
        && seen < answer.total_count.min(COMMUNITY_LIMIT as i64) as usize;
    Ok(CommunityPage { listings, more })
}

/// A plugin's name without the app's in front, as repositories tend to be
/// named: `mygo-music-youtube-music` is `youtube-music`.
pub fn short_name(name: &str) -> String {
    let lower = name.to_lowercase();
    let prefix = if lower.starts_with("mygo-music-plugin-") {
        "mygo-music-plugin-"
    } else if lower.starts_with("mygo-music-") {
        "mygo-music-"
    } else {
        return name.to_string();
    };
    let out = &name[prefix.len()..];
    if out.is_empty() {
        name.to_string()
    } else {
        out.to_string()
    }
}

fn urlencode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn github_json<T: for<'de> Deserialize<'de>>(url: &str) -> Result<T, String> {
    let mut request = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(60))
        .user_agent("jiyin")
        .build()
        .get(url)
        .set("Accept", "application/vnd.github+json");
    if let Some(token) = github_token() {
        request = request.set("Authorization", &format!("Bearer {token}"));
    }
    let response = request.call();
    let response = match response {
        Ok(r) => r,
        Err(ureq::Error::Status(status, r)) => {
            return Err(format!("GitHub answered {status}: {}", r.status_text()))
        }
        Err(err) => return Err(format!("GitHub is unreachable: {err}")),
    };
    response
        .into_json()
        .map_err(|err| format!("GitHub's answer isn't what it should be: {err}"))
}

/// The listener's own token for GitHub, if they have one, which allows more
/// requests an hour.
pub fn github_token() -> Option<String> {
    let token = std::env::var("GITHUB_TOKEN")
        .or_else(|_| std::env::var("GH_TOKEN"))
        .unwrap_or_default();
    let token = token.trim();
    if token.is_empty() {
        None
    } else {
        Some(token.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_names_drop_the_app_prefix() {
        assert_eq!(short_name("mygo-music-youtube-music"), "youtube-music");
        assert_eq!(short_name("mygo-music-plugin-spotify"), "spotify");
        assert_eq!(short_name("other"), "other");
    }
}
