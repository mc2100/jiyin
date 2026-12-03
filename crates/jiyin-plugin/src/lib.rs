//! Music source plugins as MyGo Music runs them.
//!
//! A plugin is a folder with a `plugin.json` that introduces a source and one
//! module — JavaScript or TypeScript — that exports a function for each thing
//! the source does. This crate loads the manifest, strips the types from a
//! TypeScript module, compiles it without running it,
//! starts it in its own QuickJS runtime on first use, gives it the same `host`
//! global MyGo gives it, and answers the [`Source`] methods by calling those
//! exports.
//!
//! The JSON shapes and function names are MyGo's, so the plugin community's
//! sources run here unchanged.

mod community;
mod headers;
mod install;
mod lang;
mod manifest;
mod plugin;
mod runtime;
mod typescript;
mod version;

pub use community::{
    community, short_name, CommunityPage, Listing, COMMUNITY_PER_PAGE, TOPIC,
};
pub use headers::{RequestHeaders, KIND_AUDIO, KIND_IMAGE};
pub use install::{
    install_dir, install_repo, install_zip, inspect, parse_repo, read_origin, write_origin,
    InstallError, Installed, Origin, Pending,
};
pub use jiyin_core::Source;
pub use lang::{language, set_language, LANGUAGES};
pub use manifest::{Manifest, Permissions, Programs};
pub use plugin::{discover, Plugin, PluginError, Shared};
pub use version::{is_newer, version_numbers, NeedsNewerApp};

/// The version of the app, which decides whether a plugin's `minAppVersion`
/// lets it load. Left empty in development, when any plugin loads.
pub fn set_app_version(version: impl Into<String>) {
    *crate::plugin::APP_VERSION.write().unwrap() = version.into();
}

/// Says how the app opens a page in the listener's browser.
pub fn set_open_url(open: impl Fn(String) -> Result<(), String> + Send + Sync + 'static) {
    crate::plugin::OPEN_URL.write().unwrap().replace(std::sync::Arc::new(open));
}

/// Says how the app shows a sign-in page and answers its cookies. Reserved for
/// the platform layer.
#[allow(clippy::type_complexity)]
pub fn set_web_sign_in(
    show: impl Fn(crate::plugin::WebSignIn) -> Result<String, String> + Send + Sync + 'static,
) {
    crate::plugin::WEB_SIGN_IN.write().unwrap().replace(std::sync::Arc::new(show));
}
