//! What a MyGo plugin can expect of the runtime: async exports, `fetch`,
//! timers, `URL`, `host.storage`, `host.setting`, and `crypto` — the surface
//! plugins actually use.

use jiyin_plugin::{Plugin, Source};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn fixture() -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "jiyin-plugin-runtime-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("locales")).unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming().take(4).flatten() {
            let mut stream = stream;
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let request = String::from_utf8_lossy(&buf[..n]).to_string();
            let target = request
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap_or("/");
            let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let q = query
                .split('&')
                .find_map(|p| p.strip_prefix("q="))
                .unwrap_or("");
            let body = format!("{{\"query\":\"{q}\"}}");
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    std::fs::write(
        dir.join("plugin.json"),
        r#"{
            "id": "runtime-test",
            "name": "Runtime Test",
            "main": "index.js",
            "permissions": { "network": ["127.0.0.1"], "process": true }
        }"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("index.js"),
        format!(
            r#"
            export async function home() {{
              await new Promise((resolve) => setTimeout(resolve, 20));
              const u = new URL("/search", "http://127.0.0.1:{port}");
              u.searchParams.set("q", "你好 world");
              return {{ title: u.toString(), q: u.searchParams.get("q") }};
            }}

            export async function search({{ query }}) {{
              const response = await fetch("http://127.0.0.1:{port}/echo?q=" + encodeURIComponent(query));
              return await response.json();
            }}

            export function stored() {{
              host.storage.set("k", {{ n: 1 }});
              return host.storage.get("k");
            }}

            export function hash() {{
              return host.crypto.md5("abc");
            }}

            export function settingValue() {{
              return host.setting("api");
            }}

            export function translated() {{
              return host.t("Greeting");
            }}
            "#
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("locales").join("zh-CN.json"),
        r#"{ "Greeting": "问候语" }"#,
    )
    .unwrap();
    dir
}

#[test]
fn runs_plugins_written_in_typescript() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "jiyin-plugin-typescript-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("plugin.json"),
        r#"{
            "id": "typescript-test",
            "name": "TypeScript Test",
            "main": "index.ts"
        }"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("index.ts"),
        r#"
        interface Track { name: string; duration?: number }

        enum Kind { Track = "track", Album = "album" }

        function label(kind: Kind): string {
          return `kind:${kind}`;
        }

        export async function home(): Promise<{ title: string; kind: string; names: string[] }> {
          const tracks: Track[] = [{ name: "晴天", duration: 269 }, { name: "七里香" }];
          const first = tracks[0] as Track;
          return {
            title: first.name,
            kind: label(Kind.Track),
            names: tracks.map((track: Track) => track.name),
          };
        }
        "#,
    )
    .unwrap();
    let data = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "jiyin-plugin-typescript-data-{}",
        std::process::id()
    ));
    let plugin = Plugin::load(&dir, &data).unwrap();
    assert!(plugin.can("home"));

    let home: serde_json::Value =
        serde_json::from_str(&plugin.call_export("home", None).unwrap()).unwrap();
    assert_eq!(home["title"], "晴天");
    assert_eq!(home["kind"], "kind:track");
    assert_eq!(home["names"], serde_json::json!(["晴天", "七里香"]));

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn runs_what_plugins_expect() {
    jiyin_plugin::set_app_version("999.0.0");
    jiyin_plugin::set_language("zh-CN");
    let dir = fixture();
    let data = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "jiyin-plugin-runtime-data-{}",
        std::process::id()
    ));
    let plugin = Arc::new(Plugin::load(&dir, &data).unwrap());
    assert!(plugin.can("home"));
    assert!(plugin.can("search"));
    assert!(!plugin.can("lyrics"));

    let home: jiyin_core::Browse =
        serde_json::from_str(&plugin.call_export("home", None).unwrap()).unwrap();
    assert!(home.title.unwrap().contains("/search?q="));

    let found: serde_json::Value = serde_json::from_str(
        &plugin
            .call_export("search", Some(serde_json::json!({"query": "林俊杰"})))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(found["query"], "%E6%9E%97%E4%BF%8A%E6%9D%B0");

    let stored: serde_json::Value =
        serde_json::from_str(&plugin.call_export("stored", None).unwrap()).unwrap();
    assert_eq!(stored["n"], 1);
    let stored_on_disk: serde_json::Value = serde_json::from_slice(
        &std::fs::read(data.join("runtime-test").join("storage.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(stored_on_disk["k"]["n"], 1);

    let hash = plugin.call_export("hash", None).unwrap();
    assert_eq!(hash, "\"900150983cd24fb0d6963f7d28e17f72\"");

    plugin.set_setting("api", "secret").unwrap();
    assert_eq!(
        plugin.call_export("settingValue", None).unwrap(),
        "\"secret\""
    );
    assert_eq!(
        plugin.call_export("translated", None).unwrap(),
        "\"问候语\""
    );

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&data);
}
