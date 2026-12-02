//! The application. M0 wires the sources and the plugin runtime; the GPUI
//! windows arrive with M3.

use jiyin_core::Source;
use jiyin_local::Local;
use jiyin_plugin::Plugin;
use std::path::PathBuf;
use std::sync::Arc;

pub struct App {
    pub sources: Vec<Arc<dyn Source>>,
    pub plugins: Vec<Arc<Plugin>>,
}

impl App {
    /// Loads the local source and the plugins in `plugins_dir`, keeping their
    /// data in `data_dir`.
    pub fn load(plugins_dir: PathBuf, data_dir: PathBuf) -> Self {
        let plugins: Vec<Arc<Plugin>> = jiyin_plugin::discover(&plugins_dir, &data_dir)
            .into_iter()
            .map(Arc::new)
            .collect();
        let mut sources: Vec<Arc<dyn Source>> = Vec::new();
        sources.push(Arc::new(Local::new(data_dir.join("local"))));
        for plugin in &plugins {
            sources.push(plugin.clone());
        }
        Self { sources, plugins }
    }

    pub fn source(&self, id: &str) -> Option<Arc<dyn Source>> {
        self.sources
            .iter()
            .find(|source| source.info().id == id)
            .cloned()
    }
}
