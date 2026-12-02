//! A song coming over HTTP while it plays, translated from MyGo Music's
//! `internal/player/download.go` and `stream.go`: the file grows as the bytes
//! come in, reads wait for what they need, and a whole song is kept for next
//! time.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

#[derive(Default)]
struct Progress {
    downloaded: u64,
    total: Option<u64>,
    done: bool,
    error: Option<String>,
}

struct Shared {
    progress: Mutex<Progress>,
    ready: Condvar,
    cancel: AtomicBool,
}

/// A song's bytes, coming in: a reader that waits at the edge of what has
/// arrived, as a decoder reads it.
pub struct Download {
    shared: Arc<Shared>,
    file: File,
    pos: u64,
}

impl Download {
    /// Asks for the song at `url`, and comes back once the source has answered
    /// with its size. The body comes in on a thread of its own into `part`,
    /// which is renamed to `kept` once it has all come in.
    pub fn start(
        url: &str,
        headers: &HashMap<String, String>,
        part: PathBuf,
        kept: PathBuf,
    ) -> Result<Download, String> {
        if let Some(dir) = part.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let response = request(url, headers)?;
        let total = response
            .header("Content-Length")
            .and_then(|value| value.parse::<u64>().ok());
        let write = File::create(&part).map_err(|e| e.to_string())?;
        let file = File::open(&part).map_err(|e| e.to_string())?;
        let shared = Arc::new(Shared {
            progress: Mutex::new(Progress {
                total,
                ..Progress::default()
            }),
            ready: Condvar::new(),
            cancel: AtomicBool::new(false),
        });
        let shared_body = shared.clone();
        let part_body = part.clone();
        std::thread::Builder::new()
            .name("jiyin-download".into())
            .spawn(move || fetch(response, write, shared_body, part_body, kept))
            .map_err(|e| e.to_string())?;
        Ok(Download {
            shared,
            file,
            pos: 0,
        })
    }

    /// The song's size, if the source said it.
    pub fn total(&self) -> Option<u64> {
        self.shared.progress.lock().unwrap().total
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        self.shared.cancel.store(true, Ordering::Relaxed);
    }
}

impl Read for Download {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut progress = self.shared.progress.lock().unwrap();
        loop {
            if let Some(error) = &progress.error {
                return Err(io::Error::new(io::ErrorKind::Other, error.clone()));
            }
            if self.pos < progress.downloaded {
                let want = ((progress.downloaded - self.pos) as usize).min(buf.len());
                drop(progress);
                self.file.seek(SeekFrom::Start(self.pos))?;
                let read = self.file.read(&mut buf[..want])?;
                self.pos += read as u64;
                return Ok(read);
            }
            if progress.done {
                return Ok(0);
            }
            progress = self.shared.ready.wait(progress).unwrap();
        }
    }
}

impl Seek for Download {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let mut progress = self.shared.progress.lock().unwrap();
        // The end is the song's size, before it has all come in.
        if matches!(from, SeekFrom::End(_)) && progress.total.is_none() {
            while !progress.done && progress.error.is_none() {
                progress = self.shared.ready.wait(progress).unwrap();
            }
        }
        if let Some(error) = &progress.error {
            return Err(io::Error::new(io::ErrorKind::Other, error.clone()));
        }
        let end = progress.total.unwrap_or(progress.downloaded);
        let next = match from {
            SeekFrom::Start(at) => at,
            SeekFrom::Current(by) => self.pos.saturating_add_signed(by),
            SeekFrom::End(by) => end.saturating_add_signed(by),
        };
        self.pos = next.min(end);
        Ok(self.pos)
    }
}

fn request(url: &str, headers: &HashMap<String, String>) -> Result<ureq::Response, String> {
    let mut request = agent(url).get(url);
    for (key, value) in headers {
        request = request.set(key, value);
    }
    match request.call() {
        Ok(response) if (200..300).contains(&response.status()) => Ok(response),
        Ok(response) => Err(format!("HTTP {}", response.status())),
        Err(error) => Err(error.to_string()),
    }
}

fn agent(url: &str) -> ureq::Agent {
    let mut builder = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(20));
    // The sandbox, and more than a few listeners, reach the world through a
    // proxy; what plays from this machine does not.
    let local = url::Url::parse(url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(|host| matches!(host, "127.0.0.1" | "localhost" | "::1")))
        .unwrap_or(false);
    let proxy = std::env::var("HTTPS_PROXY")
        .or_else(|_| std::env::var("https_proxy"))
        .or_else(|_| std::env::var("HTTP_PROXY"))
        .or_else(|_| std::env::var("http_proxy"));
    if !local {
        if let Ok(url) = proxy {
            if let Ok(proxy) = ureq::Proxy::new(&url) {
                builder = builder.proxy(proxy);
            }
        }
    }
    builder.build()
}

fn fetch(
    response: ureq::Response,
    mut write: File,
    shared: Arc<Shared>,
    part: PathBuf,
    kept: PathBuf,
) {
    let mut reader = response.into_reader();
    let mut buf = vec![0u8; 64 * 1024];
    let mut failed = None;
    loop {
        if shared.cancel.load(Ordering::Relaxed) {
            break;
        }
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(read) => {
                if let Err(error) = write.write_all(&buf[..read]) {
                    failed = Some(error.to_string());
                    break;
                }
                let mut progress = shared.progress.lock().unwrap();
                progress.downloaded += read as u64;
                shared.ready.notify_all();
            }
            Err(error) => {
                failed = Some(error.to_string());
                break;
            }
        }
    }
    drop(write);
    let cancelled = shared.cancel.load(Ordering::Relaxed);
    if cancelled {
        let _ = fs::remove_file(&part);
    } else if failed.is_none() {
        if let Err(error) = fs::rename(&part, &kept) {
            failed = Some(error.to_string());
        }
    }
    {
        let mut progress = shared.progress.lock().unwrap();
        if cancelled {
            progress.error = Some("cancelled".into());
        } else if let Some(error) = failed {
            progress.error = Some(error);
        } else {
            progress.done = true;
        }
    }
    shared.ready.notify_all();
}

/// Where whole songs are kept, by source, ID and quality.
#[derive(Clone, Debug)]
pub struct Cache {
    dir: PathBuf,
}

impl Cache {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// The file a song is kept in, once it has all come in.
    pub fn path(&self, source: &str, id: &str, quality: &str) -> PathBuf {
        use md5::{Digest, Md5};
        let key = format!("{source}\u{0}{id}\u{0}{quality}");
        let digest = hex::encode(Md5::digest(key.as_bytes()));
        self.dir.join(format!("{digest}.audio"))
    }

    /// Where a song is written while it comes in: beside its kept file, for
    /// the rename to be of the same disk.
    pub fn part(path: &Path) -> PathBuf {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        path.with_file_name(format!("{name}.part"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_wait_for_bytes_and_a_whole_song_is_kept() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            use std::io::Write;
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request);
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n01234")
                .unwrap();
            stream.flush().unwrap();
            std::thread::sleep(Duration::from_millis(150));
            stream.write_all(b"56789").unwrap();
        });
        let dir = std::env::temp_dir().join(format!("jiyin-download-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let kept = dir.join("song.audio");
        let mut download = Download::start(
            &format!("http://127.0.0.1:{port}/song"),
            &HashMap::new(),
            Cache::part(&kept),
            kept.clone(),
        )
        .unwrap();
        assert_eq!(download.total(), Some(10));
        let mut bytes = Vec::new();
        download.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"0123456789");
        download.seek(SeekFrom::Start(6)).unwrap();
        let mut rest = Vec::new();
        download.read_to_end(&mut rest).unwrap();
        assert_eq!(rest, b"6789");
        drop(download);
        server.join().unwrap();
        for _ in 0..50 {
            if kept.is_file() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(fs::read(&kept).unwrap(), b"0123456789");
        let _ = fs::remove_dir_all(&dir);
    }
}
