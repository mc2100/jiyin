//! Loads a plugin and asks it something, as the app would. Run it on a plugin
//! folder, and on any export:
//!
//! ```text
//! cargo run -p jiyin-plugin --example check -- ../mygo-music-main/mygo-music-main/examples/demo-plugin home
//! ```

use jiyin_plugin::Plugin;

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(dir) = args.next() else {
        eprintln!("usage: check <plugin-folder> [export] [json-params]");
        std::process::exit(2);
    };
    if std::env::var("JIYIN_APP_VERSION").is_err() {
        jiyin_plugin::set_app_version("999.0.0");
    } else if let Ok(version) = std::env::var("JIYIN_APP_VERSION") {
        jiyin_plugin::set_app_version(version);
    }
    jiyin_plugin::set_open_url(|url| {
        println!("open {url}");
        Ok(())
    });
    let data = std::env::temp_dir().join("jiyin-plugin-check");
    let plugin = match Plugin::load(&dir, &data) {
        Ok(plugin) => plugin,
        Err(err) => {
            eprintln!("{err}");
            std::process::exit(1);
        }
    };
    println!("id:      {}", plugin.manifest().info.id);
    println!("name:    {}", plugin.manifest().info.name);
    println!(
        "version: {}",
        plugin.manifest().info.version.clone().unwrap_or_default()
    );
    println!(
        "exports: {}",
        plugin.exports().iter().cloned().collect::<Vec<_>>().join(", ")
    );
    let method = args.next();
    let Some(method) = method else {
        return;
    };
    let params = args.next().map(|text| {
        serde_json::from_str(&text).unwrap_or_else(|err| {
            eprintln!("params aren't JSON: {err}");
            std::process::exit(2);
        })
    });
    println!("calling {method}");
    match plugin.call_export(&method, params) {
        Ok(json) => println!("{json}"),
        Err(err) => {
            eprintln!("{err}");
            std::process::exit(1);
        }
    }
}
