//! The desktop behind the app, mirrored from MyGo Music's platform glue.
//!
//! One copy of the app at a time is real now, and so is handing what the
//! listener asks for to the system: a page to their browser, a file or folder
//! to what opens it, and a file to its folder. The tray, the media keys and
//! what plays in the system's Now Playing fill in with the rest of M5.

use std::path::{Path, PathBuf};

/// The one running copy of the app, held for as long as it runs: letting
/// the guard go frees the name for the next copy.
pub struct SingleInstance {
    #[cfg(windows)]
    handle: isize,
    #[cfg(not(windows))]
    _lock: Option<std::fs::File>,
}

/// Asks to be the one copy of the app. `None` when another copy already
/// runs, so this one leaves without touching anything else.
pub fn single_instance() -> Option<SingleInstance> {
    #[cfg(windows)]
    {
        let name: Vec<u16> = "Local\\jiyin-single-instance\0".encode_utf16().collect();
        // The error before the call says nothing about what it finds.
        unsafe { mutex::SetLastError(0) };
        let handle = unsafe { mutex::CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if handle == 0 {
            // The name could not be asked for: run, rather than not at all.
            return Some(SingleInstance { handle: 0 });
        }
        if unsafe { mutex::GetLastError() } == mutex::ERROR_ALREADY_EXISTS {
            unsafe { mutex::CloseHandle(handle) };
            return None;
        }
        Some(SingleInstance { handle })
    }

    #[cfg(not(windows))]
    {
        use std::fs::OpenOptions;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(std::env::temp_dir().join("jiyin-single-instance.lock"))
            .ok();
        if let Some(file) = &lock {
            if file.try_lock().is_err() {
                return None;
            }
        }
        // Without a file to hold, the app still runs.
        Some(SingleInstance { _lock: lock })
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        #[cfg(windows)]
        if self.handle != 0 {
            unsafe { mutex::CloseHandle(self.handle) };
        }
    }
}

#[cfg(windows)]
mod mutex {
    use std::ffi::c_void;

    /// The error that says the name was already asked for.
    pub const ERROR_ALREADY_EXISTS: u32 = 183;

    #[link(name = "kernel32")]
    extern "system" {
        pub fn CreateMutexW(
            attributes: *const c_void,
            initial_owner: i32,
            name: *const u16,
        ) -> isize;
        pub fn CloseHandle(handle: isize) -> i32;
        pub fn GetLastError() -> u32;
        pub fn SetLastError(error: u32);
    }
}

/// The app's data folder, such as `%APPDATA%\jiyin`.
pub fn data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("JIYIN_DATA_DIR") {
        return PathBuf::from(dir);
    }
    #[cfg(windows)]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("jiyin");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("jiyin");
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(data) = std::env::var("XDG_DATA_HOME") {
            return PathBuf::from(data).join("jiyin");
        }
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(".local").join("share").join("jiyin");
        }
    }
    PathBuf::from("jiyin-data")
}

/// Opens an address in whatever the desktop opens addresses with: the
/// listener's browser for a page, their mail app for `mailto:`, and so on.
/// This is what a plugin's `host.openURL` and a link in a view reach.
pub fn open_url(url: &str) -> Result<(), String> {
    let url = url.trim();
    if url.is_empty() {
        return Err("there is no address to open".into());
    }
    hand_off(std::ffi::OsStr::new(url))
}

/// Opens a file or folder in whatever the desktop opens it with: a song in
/// its player, a folder in the file manager, a picture in its viewer.
pub fn open_path(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("{} is not there", path.display()));
    }
    hand_off(path.as_os_str())
}

/// Shows a file in its folder, selected, as a file manager does. A folder is
/// opened rather than shown, as there is nothing selecting it would mean.
pub fn reveal(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("{} is not there", path.display()));
    }
    if path.is_dir() {
        return open_path(path);
    }
    reveal_in_folder(path)
}

/// Hands a target to the system, without waiting for what opens it.
#[cfg(windows)]
fn hand_off(target: &std::ffi::OsStr) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            window: *mut std::ffi::c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show: i32,
        ) -> isize;
    }

    /// The little a call to the shell says instead of failing.
    const SW_SHOWNORMAL: i32 = 1;
    /// Everything up to this is an error code, not a handle.
    const FIRST_SUCCESS: isize = 32;

    let target: Vec<u16> = target.encode_wide().chain(Some(0)).collect();
    // SAFETY: `target` is a NUL-terminated string that outlives the call, and
    // the other arguments are the nulls the shell documents as "no more".
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            std::ptr::null(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if result <= FIRST_SUCCESS {
        return Err(format!("the shell could not open it ({result})"));
    }
    Ok(())
}

#[cfg(not(windows))]
fn hand_off(target: &std::ffi::OsStr) -> Result<(), String> {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener)
        .arg(target)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("{opener}: {error}"))
}

/// Shows a file selected in its folder.
#[cfg(windows)]
fn reveal_in_folder(path: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    // The switch and the quoted path are one argument to Explorer, which
    // takes the line as written rather than as Windows would quote it.
    std::process::Command::new("explorer")
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("explorer: {error}"))
}

#[cfg(not(windows))]
fn reveal_in_folder(path: &Path) -> Result<(), String> {
    let mut command;
    if cfg!(target_os = "macos") {
        command = std::process::Command::new("open");
        command.arg("-R").arg(path);
    } else {
        // Linux file managers have no one way to select a file: showing the
        // folder it is in is what every desktop can do.
        command = std::process::Command::new("xdg-open");
        command.arg(path.parent().unwrap_or(path));
    }
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("{error}"))
}

/// A key on the keyboard that plays music, wherever the listener is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKey {
    PlayPause,
    Next,
    Previous,
}

/// The media keys, held for as long as this lives: letting it go gives them
/// back to the desktop.
#[derive(Debug)]
pub struct MediaKeys {
    #[cfg(windows)]
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    #[cfg(windows)]
    thread: Option<std::thread::JoinHandle<()>>,
}

#[cfg(windows)]
impl Drop for MediaKeys {
    fn drop(&mut self) {
        self.stop
            .store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Takes the media keys for `handler`, which runs on a thread of its own.
/// `None` where the desktop does not give them up, or another app holds them:
/// the app still plays, just not from the keyboard's keys.
pub fn media_keys(handler: impl Fn(MediaKey) + Send + 'static) -> Option<MediaKeys> {
    #[cfg(windows)]
    {
        return keys::take(Box::new(handler));
    }
    #[cfg(not(windows))]
    {
        let _ = handler;
        None
    }
}

#[cfg(windows)]
mod keys {
    use super::{MediaKey, MediaKeys};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    const WM_HOTKEY: u32 = 0x0312;
    const PM_REMOVE: u32 = 0x0001;

    const VK_MEDIA_NEXT_TRACK: u32 = 0xB0;
    const VK_MEDIA_PREV_TRACK: u32 = 0xB1;
    const VK_MEDIA_PLAY_PAUSE: u32 = 0xB3;

    #[repr(C)]
    #[derive(Default)]
    struct Point {
        x: i32,
        y: i32,
    }

    /// The message a thread's queue hands over. It is `MSG`, which Windows
    /// leaves to the caller to declare.
    #[repr(C)]
    #[derive(Default)]
    struct Msg {
        window: isize,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        point: Point,
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterHotKey(window: isize, id: i32, modifiers: u32, key: u32) -> i32;
        fn UnregisterHotKey(window: isize, id: i32) -> i32;
        fn PeekMessageW(
            message: *mut Msg,
            window: isize,
            first: u32,
            last: u32,
            remove: u32,
        ) -> i32;
    }

    pub(super) fn take(handler: Box<dyn Fn(MediaKey) + Send>) -> Option<MediaKeys> {
        let stop = Arc::new(AtomicBool::new(false));
        let running = stop.clone();
        let (ready, taken) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("jiyin-media-keys".into())
            .spawn(move || {
                let wanted = [
                    (1, VK_MEDIA_PLAY_PAUSE, MediaKey::PlayPause),
                    (2, VK_MEDIA_NEXT_TRACK, MediaKey::Next),
                    (3, VK_MEDIA_PREV_TRACK, MediaKey::Previous),
                ];
                let mut held = Vec::new();
                for (id, key, action) in wanted {
                    // A key another app holds stays its own: the rest still work.
                    if unsafe { RegisterHotKey(0, id, 0, key) } != 0 {
                        held.push((id, action));
                    }
                }
                let _ = ready.send(!held.is_empty());
                if held.is_empty() {
                    return;
                }
                let mut message = Msg::default();
                while !running.load(Ordering::Relaxed) {
                    if unsafe { PeekMessageW(&mut message, 0, 0, 0, PM_REMOVE) } != 0 {
                        if message.message == WM_HOTKEY {
                            let id = message.w_param as i32;
                            if let Some((_, action)) =
                                held.iter().find(|(held_id, _)| *held_id == id)
                            {
                                handler(*action);
                            }
                        }
                    } else {
                        // Nothing to read: wait a moment rather than spin.
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                }
                for (id, _) in &held {
                    unsafe { UnregisterHotKey(0, *id) };
                }
            })
            .ok()?;
        if taken.recv().unwrap_or(false) {
            Some(MediaKeys {
                stop,
                thread: Some(thread),
            })
        } else {
            let _ = thread.join();
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_no_empty_address() {
        assert!(open_url("").is_err());
        assert!(open_url("   ").is_err());
    }

    #[test]
    fn opens_nothing_that_is_not_there() {
        let missing = std::env::temp_dir().join("jiyin-platform-nothing-is-here");
        assert!(open_path(&missing).is_err());
        assert!(reveal(&missing).is_err());
    }

    #[test]
    fn media_keys_are_held_and_given_back() {
        // Whether this desktop gives them up depends on what else runs; taking
        // them and letting them go must not hang either way.
        drop(media_keys(|_| {}));
    }
}
