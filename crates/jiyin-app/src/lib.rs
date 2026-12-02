//! The application: the sources it has, the plugins behind them, and the one
//! player they all play through.

use jiyin_core::Source;
use jiyin_local::Local;
use jiyin_plugin::Plugin;
use jiyin_player::Player;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

pub struct App {
    pub sources: Vec<Arc<dyn Source>>,
    pub plugins: Vec<Arc<Plugin>>,
    pub player: Player,
    pub data_dir: PathBuf,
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
        let by_id: HashMap<String, Arc<dyn Source>> = sources
            .iter()
            .map(|source| (source.info().id, source.clone()))
            .collect();
        let by_id = Arc::new(by_id);
        let player = Player::new(
            Arc::new(move |id| by_id.get(id).cloned()),
            data_dir.join("cache"),
        );
        Self {
            sources,
            plugins,
            player,
            data_dir,
        }
    }

    pub fn source(&self, id: &str) -> Option<Arc<dyn Source>> {
        self.sources
            .iter()
            .find(|source| source.info().id == id)
            .cloned()
    }
}
