//! A plugin's QuickJS runtime, its `host` global, and the calls in and out.
//!
//! The runtime lives on a thread of its own, as a plugin's code is free to
//! block, and the app may not. Calls go in through a channel and answers come
//! back through another, with a timeout: a plugin that never answers is left
//! behind and started again on the next call.
//!
//! Host calls are synchronous under QuickJS and hand back settled promises.
//! That keeps `await` semantics for plugins while avoiding an event loop that
//! would have to cross the language boundary. `fetch`, the timers, `URL` and
//! `crypto` cover the surface MyGo's plugins use.

use crate::headers::{headers_for, KIND_AUDIO};
use crate::lang;
use crate::manifest::{Manifest, Programs};
use crate::plugin::Shared;
use aes::cipher::{generic_array::GenericArray, BlockEncrypt, KeyInit};
use jiyin_core::{SignInPrompt, SourceError};
use rquickjs::function::Opt;
use rquickjs::{
    Context, Ctx, FromJs, Function, Module, Object, Persistent, Promise, Runtime, Value,
};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MEMORY_LIMIT: usize = 256 << 20;

#[derive(Clone)]
pub(crate) struct Worker {
    tx: mpsc::Sender<Job>,
}

struct Job {
    method: String,
    params: Option<String>,
    reply: mpsc::Sender<CallOutcome>,
}

enum CallOutcome {
    Json(String),
    Failed(SourceError),
}

impl Worker {
    pub(crate) fn spawn(
        manifest: Manifest,
        dir: PathBuf,
        data: PathBuf,
        shared: Arc<Mutex<Shared>>,
        exports: Arc<std::collections::BTreeSet<String>>,
    ) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel::<Job>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
        std::thread::Builder::new()
            .name(format!("plugin-{}", manifest.info.id))
            .spawn(move || match RuntimeState::new(manifest, dir, data, shared) {
                Ok(mut state) => {
                    let _ = ready_tx.send(Ok(()));
                    while let Ok(job) = rx.recv() {
                        let outcome = if exports.contains(&job.method) {
                            match state.execute(&job.method, job.params.as_deref()) {
                                Ok(json) => CallOutcome::Json(json),
                                Err(err) => CallOutcome::Failed(err),
                            }
                        } else {
                            CallOutcome::Failed(SourceError::unsupported(job.method.clone()))
                        };
                        let _ = job.reply.send(outcome);
                    }
                }
                Err(err) => {
                    let _ = ready_tx.send(Err(err));
                }
            })
            .map_err(|e| e.to_string())?;
        match ready_rx.recv_timeout(Duration::from_secs(20)) {
            Ok(Ok(())) => Ok(Self { tx }),
            Ok(Err(err)) => Err(err),
            Err(_) => Err("starting the plugin took too long".into()),
        }
    }

    pub(crate) fn call(
        &self,
        method: &str,
        params: Option<String>,
        timeout: Duration,
    ) -> Result<String, SourceError> {
        let (reply, got) = mpsc::channel();
        self.tx
            .send(Job {
                method: method.to_string(),
                params,
                reply,
            })
            .map_err(|_| SourceError::message("the plugin stopped; try again"))?;
        match got.recv_timeout(timeout) {
            Ok(CallOutcome::Json(json)) => Ok(json),
            Ok(CallOutcome::Failed(err)) => Err(err),
            Err(mpsc::RecvTimeoutError::Timeout) => Err(SourceError::message(format!(
                "the plugin didn't answer {method} in time"
            ))),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err(SourceError::message("the plugin stopped; try again"))
            }
        }
    }
}

struct RuntimeState {
    // Dropped in this order: the namespace before the context, and the context
    // before the runtime that owns them.
    ns: Persistent<Object<'static>>,
    ctx: Context,
    _rt: Runtime,
    programs: Arc<Mutex<Vec<Arc<Mutex<Child>>>>>,
}

impl Drop for RuntimeState {
    fn drop(&mut self) {
        for child in self.programs.lock().unwrap().drain(..) {
            if let Ok(mut child) = child.lock() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

impl RuntimeState {
    fn new(
        manifest: Manifest,
        dir: PathBuf,
        data: PathBuf,
        shared: Arc<Mutex<Shared>>,
    ) -> Result<Self, String> {
        let rt = Runtime::new().map_err(|e| e.to_string())?;
        rt.set_memory_limit(MEMORY_LIMIT);
        let ctx = Context::full(&rt).map_err(|e| e.to_string())?;
        let programs = Arc::new(Mutex::new(Vec::new()));
        let ns = ctx.with(|ctx| {
            install_host(
                &ctx,
                &manifest,
                &dir,
                &data,
                &shared,
                &programs,
            )?;
            ctx.eval::<(), _>(PRELUDE).map_err(|e| e.to_string())?;
            let path = dir.join(&manifest.main);
            let source = std::fs::read_to_string(&path)
                .map_err(|e| format!("{}: {e}", path.display()))?;
            if manifest.main.to_ascii_lowercase().ends_with(".ts") {
                return Err(format!(
                    "{}: TypeScript plugins aren't supported yet; ship its JavaScript",
                    path.display()
                ));
            }
            let name = path.to_string_lossy().to_string();
            let module =
                Module::declare(ctx.clone(), name, source).map_err(|e| e.to_string())?;
            let (module, promise) = module.eval().map_err(|e| e.to_string())?;
            pump(&ctx, &promise, Duration::from_secs(10))?;
            let namespace = module.namespace().map_err(|e| e.to_string())?;
            Ok::<_, String>(Persistent::save(&ctx, namespace))
        })?;
        Ok(Self {
            ns,
            ctx,
            _rt: rt,
            programs,
        })
    }

    fn execute(&mut self, method: &str, params: Option<&str>) -> Result<String, SourceError> {
        self.ctx.with(|ctx| {
            let ns = self.ns.clone().restore(&ctx).map_err(qerr)?;
            let function: Function = ns.get(method).map_err(qerr)?;
            let arg = match params {
                Some(json) => ctx.json_parse(json).map_err(qerr)?,
                None => Value::new_undefined(ctx.clone()),
            };
            let host_call: Function = ctx.globals().get("__hostCall").map_err(qerr)?;
            let promise: Promise = host_call.call((function, arg)).map_err(qerr)?;
            let settled = pump(&ctx, &promise, Duration::from_secs(30))
                .map_err(SourceError::message)?;
            let envelope = settled.into_object().ok_or_else(|| {
                SourceError::message("the plugin answered what isn't an object")
            })?;
            let ok: bool = envelope.get("ok").map_err(qerr)?;
            if ok {
                let value: Value = envelope.get("value").map_err(qerr)?;
                let json = match ctx.json_stringify(value).map_err(qerr)? {
                    Some(text) => text.to_string().map_err(qerr)?,
                    None => "null".to_string(),
                };
                Ok(json)
            } else {
                let code: String = envelope.get("code").unwrap_or_default();
                let message: String = envelope.get("message").unwrap_or_default();
                Err(as_source_error(&code, &message))
            }
        })
    }
}

fn qerr(error: rquickjs::Error) -> SourceError {
    SourceError::message(error.to_string())
}

fn as_source_error(code: &str, message: &str) -> SourceError {
    match code {
        "signIn" => SourceError::sign_in(message),
        "setup" => SourceError::setup(message),
        "unavailable" => SourceError::unavailable(message),
        "unsupported" => SourceError::unsupported(message),
        _ if message.is_empty() => SourceError::message("the plugin failed"),
        _ => SourceError::message(message),
    }
}

/// Runs jobs and timers until `promise` settles, or `timeout` passes.
fn pump<'js>(
    ctx: &Ctx<'js>,
    promise: &Promise<'js>,
    timeout: Duration,
) -> Result<Value<'js>, String> {
    let start = Instant::now();
    loop {
        if let Some(result) = promise.result::<Value>() {
            return result.map_err(|e| e.to_string());
        }
        ctx.drain_jobs().map_err(|e| e.to_string())?;
        if let Some(result) = promise.result::<Value>() {
            return result.map_err(|e| e.to_string());
        }
        let _ = ctx.eval::<(), _>("__runTimers()");
        if let Some(result) = promise.result::<Value>() {
            return result.map_err(|e| e.to_string());
        }
        if start.elapsed() > timeout {
            return Err("the plugin didn't answer in time".into());
        }
        let delay: f64 = ctx
            .eval("__nextTimerDelay()")
            .unwrap_or(f64::INFINITY);
        let wait = if delay.is_finite() && delay > 0.0 {
            delay.min(25.0)
        } else {
            2.0
        };
        std::thread::sleep(Duration::from_millis(wait as u64));
    }
}

fn install_host<'js>(
    ctx: &Ctx<'js>,
    manifest: &Manifest,
    dir: &Path,
    data: &Path,
    shared: &Arc<Mutex<Shared>>,
    programs: &Arc<Mutex<Vec<Arc<Mutex<Child>>>>>,
) -> Result<(), String> {
    let log_id = manifest.info.id.clone();
    ctx.globals()
        .set(
            "__host_console",
            Function::new(ctx.clone(), move |level: String, text: String| {
                eprintln!("plugin {log_id}: [{level}] {text}");
            })
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    let host = Object::new(ctx.clone()).map_err(|e| e.to_string())?;
    host.set("platform", platform())
        .map_err(|e| e.to_string())?;
    host.set("arch", arch()).map_err(|e| e.to_string())?;
    host.set("dir", dir.to_string_lossy().to_string())
        .map_err(|e| e.to_string())?;
    host.set("dataDir", data.to_string_lossy().to_string())
        .map_err(|e| e.to_string())?;

    let storage = Object::new(ctx.clone()).map_err(|e| e.to_string())?;
    let shared_get = shared.clone();
    storage.set(
        "get",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>, key: String| -> Result<Value<'js>, rquickjs::Error> {
            let value = shared_get.lock().unwrap().storage.get(&key).cloned();
            match value {
                Some(value) => ctx
                    .json_parse(serde_json::to_vec(&value).unwrap_or_default()),
                None => Ok(Value::new_undefined(ctx.clone())),
            }
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let shared_set = shared.clone();
    storage.set(
        "set",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>, key: String, value: Value<'js>| -> Result<(), rquickjs::Error> {
            let text = match ctx.json_stringify(value)? {
                Some(text) => text.to_string()?,
                None => "null".to_string(),
            };
            let parsed: serde_json::Value =
                serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
            let mut shared = shared_set.lock().unwrap();
            shared.storage.insert(key, parsed);
            let snapshot = shared.storage.clone();
            let data = shared.data_dir.clone();
            drop(shared);
            persist_json(&data, "storage.json", &snapshot)
                .map_err(|e| rquickjs::Error::new_from_js_message("host", "storage", e))?;
            Ok(())
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let shared_remove = shared.clone();
    storage.set(
        "remove",
        Function::new(ctx.clone(), move |key: String| -> Result<(), rquickjs::Error> {
            let mut shared = shared_remove.lock().unwrap();
            shared.storage.remove(&key);
            let snapshot = shared.storage.clone();
            let data = shared.data_dir.clone();
            drop(shared);
            persist_json(&data, "storage.json", &snapshot)
                .map_err(|e| rquickjs::Error::new_from_js_message("host", "storage", e))?;
            Ok(())
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    host.set("storage", storage).map_err(|e| e.to_string())?;

    host.set(
        "language",
        Function::new(ctx.clone(), || lang::language()).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let shared_t = shared.clone();
    host.set(
        "t",
        Function::new(ctx.clone(), move |text: String| -> String {
            let shared = shared_t.lock().unwrap();
            let language = lang::language();
            shared
                .locales
                .get(&language)
                .and_then(|texts| texts.get(&text))
                .filter(|tr| !tr.is_empty())
                .cloned()
                .unwrap_or(text)
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let shared_setting = shared.clone();
    host.set(
        "setting",
        Function::new(ctx.clone(), move |key: String| -> String {
            shared_setting
                .lock()
                .unwrap()
                .settings
                .get(&key)
                .cloned()
                .unwrap_or_default()
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    host.set(
        "openURL",
        Function::new(ctx.clone(), move |url: String| -> Result<(), rquickjs::Error> {
            match url::Url::parse(&url) {
                Ok(u) if u.scheme() == "https" || u.scheme() == "http" => {}
                _ => {
                    return Err(rquickjs::Error::new_from_js_message(
                        "host",
                        "openURL",
                        format!("not a web address: {url}"),
                    ))
                }
            }
            let open = crate::plugin::OPEN_URL.read().unwrap().clone();
            match open {
                Some(open) => open(url)
                    .map_err(|e| rquickjs::Error::new_from_js_message("host", "openURL", e)),
                None => Err(rquickjs::Error::new_from_js_message(
                    "host",
                    "openURL",
                    "can't open pages here",
                )),
            }
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    let shared_prompt = shared.clone();
    host.set(
        "signInPrompt",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>, value: Value<'js>| {
            let text = match ctx.json_stringify(value) {
                Ok(Some(text)) => text.to_string().unwrap_or_default(),
                _ => String::new(),
            };
            if let Ok(prompt) = serde_json::from_str::<SignInPrompt>(&text) {
                let show = shared_prompt.lock().unwrap().prompt.clone();
                if let Some(show) = show {
                    show(prompt);
                }
            }
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    let crypto = Object::new(ctx.clone()).map_err(|e| e.to_string())?;
    crypto
        .set(
            "md5",
            Function::new(ctx.clone(), |text: String| -> String {
                use md5::{Digest, Md5};
                let mut hasher = Md5::new();
                hasher.update(text.as_bytes());
                hex::encode(hasher.finalize())
            })
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    crypto
        .set(
            "aesEcbEncrypt",
            Function::new(ctx.clone(), |key: String, text: String| -> Result<String, rquickjs::Error> {
                let out = aes_ecb(key.as_bytes(), text.as_bytes()).map_err(|e| {
                    rquickjs::Error::new_from_js_message("host", "aesEcbEncrypt", e)
                })?;
                Ok(hex::encode(out))
            })
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    host.set("crypto", crypto).map_err(|e| e.to_string())?;

    let data_owned = data.to_path_buf();
    host.set(
        "removeDataDir",
        Function::new(ctx.clone(), move |name: String| -> Result<(), rquickjs::Error> {
            let path = Path::new(&name);
            let local = !path.is_absolute()
                && path
                    .components()
                    .all(|c| matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir))
                && path
                    .components()
                    .any(|c| matches!(c, std::path::Component::Normal(_)));
            if !local {
                return Err(rquickjs::Error::new_from_js_message(
                    "host",
                    "removeDataDir",
                    format!("not a folder of the plugin's data: {name}"),
                ));
            }
            std::fs::remove_dir_all(data_owned.join(name))
                .map_err(|e| {
                    rquickjs::Error::new_from_js_message(
                        "host",
                        "removeDataDir",
                        e.to_string(),
                    )
                })
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    let permissions = manifest.permissions.clone();
    host.set(
        "waitForRedirect",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>, options: Value<'js>| -> Result<Value<'js>, rquickjs::Error> {
            if permissions.network.is_empty() {
                return Err(rquickjs::Error::new_from_js_message(
                    "host",
                    "waitForRedirect",
                    "waitForRedirect needs the network permission",
                ));
            }
            let text = json_text(&ctx, options)?;
            let options: RedirectOptions = serde_json::from_str(&text).unwrap_or_default();
            let query = await_redirect(&options)
                .map_err(|e| rquickjs::Error::new_from_js_message("host", "waitForRedirect", e))?;
            let obj = Object::new(ctx.clone())?;
            for (key, value) in query {
                obj.set(key, value)?;
            }
            Ok(obj.into_value())
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    let web_plugin = manifest.info.id.clone();
    let web_name = manifest.info.name.clone();
    host.set(
        "webSignIn",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>, options: Value<'js>| -> Result<Value<'js>, rquickjs::Error> {
            let text = json_text(&ctx, options)?;
            let request: WebSignInRequest = serde_json::from_str(&text).unwrap_or_default();
            let show = crate::plugin::WEB_SIGN_IN.read().unwrap().clone();
            let show = show.ok_or_else(|| {
                rquickjs::Error::new_from_js_message(
                    "host",
                    "webSignIn",
                    "can't show a sign-in page here",
                )
            })?;
            let cookie = show(crate::plugin::WebSignIn {
                plugin: web_plugin.clone(),
                name: web_name.clone(),
                url: request.url,
                cookies_of: request.cookies_of,
                until: request.until,
                user_agent: request.user_agent,
            })
            .map_err(|e| rquickjs::Error::new_from_js_message("host", "webSignIn", e))?;
            let obj = Object::new(ctx.clone())?;
            obj.set("cookie", cookie)?;
            Ok(obj.into_value())
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    let spawn_host = SpawnHost {
        manifest: manifest.clone(),
        dir: dir.to_path_buf(),
        shared: shared.clone(),
        programs: programs.clone(),
    };
    host.set(
        "spawn",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>, command: String, args: Opt<Value<'js>>| {
            spawn_host.spawn(&ctx, command, args.0)
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    ctx.globals()
        .set("host", host)
        .map_err(|e| e.to_string())?;

    let shared_fetch = shared.clone();    ctx.globals()
        .set(
            "__native_fetch",
            Function::new(
                ctx.clone(),
                move |ctx: Ctx<'js>,
                      method: String,
                      url: String,
                      headers: Value<'js>,
                      body: Value<'js>|
                      -> Result<Value<'js>, rquickjs::Error> {
                    let body = if body.is_undefined() || body.is_null() {
                        None
                    } else {
                        Some(String::from_js(&ctx, body).unwrap_or_default())
                    };
                    let text = json_text(&ctx, headers)?;
                    let text = if text.is_empty() { "{}".to_string() } else { text };
                    let headers: BTreeMap<String, String> =
                        serde_json::from_str(&text).unwrap_or_default();
                    let granted = shared_fetch.lock().unwrap().granted;
                    let result = native_fetch(
                        &shared_fetch,
                        &method,
                        &url,
                        &headers,
                        body.as_deref(),
                        granted,
                    );
                    match result {
                        Ok(response) => response_object(&ctx, response),
                        Err(err) => {
                            let obj = Object::new(ctx.clone())?;
                            obj.set("error", err)?;
                            Ok(obj.into_value())
                        }
                    }
                },
            )
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    ctx.globals()
        .set(
            "__native_url",
            Function::new(ctx.clone(), |ctx: Ctx<'js>, input: String, base: Opt<String>| {
                url_object(&ctx, &input, base.0.as_deref().unwrap_or_default())
            })
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    Ok(())
}

fn json_text<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Result<String, rquickjs::Error> {
    match ctx.json_stringify(value)? {
        Some(text) => text.to_string(),
        None => Ok(String::new()),
    }
}

fn persist_json<T: serde::Serialize>(dir: &Path, name: &str, value: &T) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    let path = dir.join(name);
    let part = dir.join(format!("{name}.part"));
    std::fs::write(&part, text).map_err(|e| e.to_string())?;
    std::fs::rename(&part, &path).map_err(|e| e.to_string())
}

fn platform() -> &'static str {
    match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "darwin",
        _ => "linux",
    }
}

fn arch() -> &'static str {
    std::env::consts::ARCH
}

fn aes_ecb(key: &[u8], text: &[u8]) -> Result<Vec<u8>, String> {
    let mut padded = text.to_vec();
    let pad = 16 - padded.len() % 16;
    padded.extend(std::iter::repeat_n(pad as u8, pad));
    let mut out = padded.clone();
    match key.len() {
        16 => encrypt_blocks::<aes::Aes128>(key, &mut out),
        24 => encrypt_blocks::<aes::Aes192>(key, &mut out),
        32 => encrypt_blocks::<aes::Aes256>(key, &mut out),
        _ => return Err("the key has to be 16, 24 or 32 bytes".into()),
    }
    Ok(out)
}

fn encrypt_blocks<C>(key: &[u8], text: &mut [u8])
where
    C: BlockEncrypt + KeyInit,
{
    let cipher = C::new_from_slice(key).expect("key length was checked");
    for block in text.chunks_mut(16) {
        let block = GenericArray::from_mut_slice(block);
        cipher.encrypt_block(block);
    }
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RedirectOptions {
    #[serde(default)]
    port: u16,
    #[serde(default)]
    path: String,
    #[serde(default)]
    timeout: i64,
    #[serde(default)]
    page: String,
}

fn await_redirect(options: &RedirectOptions) -> Result<HashMap<String, String>, String> {
    let page = if options.page.is_empty() {
        "You're signed in. You can close this page."
    } else {
        options.page.as_str()
    };
    let wait = if options.timeout > 0 {
        Duration::from_millis(options.timeout as u64)
    } else {
        Duration::from_secs(300)
    };
    let listener = TcpListener::bind(("127.0.0.1", options.port))
        .map_err(|e| format!("can't listen for the sign-in: {e}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| e.to_string())?;
    let deadline = Instant::now() + wait;
    loop {
        match listener.accept() {
            Ok((mut stream, _)) => {
                if let Some(query) = handle_redirect(&mut stream, &options.path, page)? {
                    return Ok(query);
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    return Err("timed out waiting for the sign-in to come back".into());
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(err) => return Err(err.to_string()),
        }
    }
}

fn handle_redirect(
    stream: &mut TcpStream,
    path: &str,
    page: &str,
) -> Result<Option<HashMap<String, String>>, String> {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .ok();
    let mut reader = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);
    let mut request_line = String::new();
    reader
        .read_line(&mut request_line)
        .map_err(|e| e.to_string())?;
    let target = request_line.split_whitespace().nth(1).unwrap_or("/");
    let (request_path, query) = target.split_once('?').unwrap_or((target, ""));
    if !path.is_empty() && request_path != path {
        let body = "Not found";
        let response = format!(
            "HTTP/1.1 404 Not Found\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = stream.write_all(response.as_bytes());
        return Ok(None);
    }
    let mut pairs = HashMap::new();
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        pairs.insert(percent_decode(key), percent_decode(value));
    }
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        page.len(),
        page
    );
    let _ = stream.write_all(response.as_bytes());
    Ok(Some(pairs))
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                if let Ok(value) =
                    u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16)
                {
                    out.push(value);
                    i += 2;
                } else {
                    out.push(b'%');
                }
            }
            byte => out.push(byte),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct WebSignInRequest {
    #[serde(default)]
    url: String,
    #[serde(default)]
    cookies_of: String,
    #[serde(default)]
    until: Vec<String>,
    #[serde(default)]
    user_agent: Option<String>,
}

struct SpawnHost {
    manifest: Manifest,
    dir: PathBuf,
    shared: Arc<Mutex<Shared>>,
    programs: Arc<Mutex<Vec<Arc<Mutex<Child>>>>>,
}

impl SpawnHost {
    fn spawn<'js>(
        &self,
        ctx: &Ctx<'js>,
        command_name: String,
        args: Option<Value<'js>>,
    ) -> Result<Value<'js>, rquickjs::Error> {
        let programs: Programs = self.manifest.permissions.process.clone();
        if programs.is_empty() {
            return Err(js_err("spawn needs the process permission"));
        }
        if !self.shared.lock().unwrap().granted {
            return Err(js_err(
                "the listener hasn't allowed this plugin to start programs",
            ));
        }
        let mut command_args: Vec<String> = Vec::new();
        if let Some(args) = args {
            if let Some(array) = args.as_array() {
                for value in array.iter().flatten() {
                    command_args.push(String::from_js(ctx, value).unwrap_or_default());
                }
            }
        }
        let mut command = command_name.clone();
        if !Path::new(&command).is_absolute() && command.contains(['/', '\\']) {
            command = self
                .dir
                .join(&command)
                .to_string_lossy()
                .to_string();
        }
        if !programs.allows(&self.dir, &command) {
            return Err(js_err(format!(
                "{} isn't one of the programs in the plugin's process permission",
                command_name
            )));
        }
        let mut process = Command::new(&command);
        process
            .args(&command_args)
            .current_dir(&self.dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        hide_console(&mut process);
        let mut child = process.spawn().map_err(|e| js_err(e.to_string()))?;
        let pid = child.id();
        let stdin = Arc::new(Mutex::new(child.stdin.take()));
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let (line_tx, line_rx) = mpsc::channel::<Option<String>>();
        if let Some(stdout) = stdout {
            std::thread::spawn(move || {
                let reader = BufReader::new(stdout);
                for line in reader.lines().map_while(Result::ok) {
                    if line_tx.send(Some(line)).is_err() {
                        return;
                    }
                }
                let _ = line_tx.send(None);
            });
        } else {
            let _ = line_tx.send(None);
        }
        let tail = Arc::new(Mutex::new(String::new()));
        if let Some(stderr) = stderr {
            let tail = tail.clone();
            let id = self.manifest.info.id.clone();
            std::thread::spawn(move || {
                let reader = BufReader::new(stderr);
                for line in reader.lines().map_while(Result::ok) {
                    eprintln!("plugin {id}: {line}");
                    let mut tail = tail.lock().unwrap();
                    tail.push_str(&line);
                    tail.push('\n');
                    if tail.len() > 8 << 10 {
                        let start = tail.len() - (8 << 10);
                        *tail = tail[start..].to_string();
                    }
                }
            });
        }
        let child = Arc::new(Mutex::new(child));
        self.programs.lock().unwrap().push(child.clone());

        let object = Object::new(ctx.clone())?;
        object.set("pid", pid)?;
        let tail_out = tail.clone();
        object.set(
            "errorOutput",
            Function::new(ctx.clone(), move || tail_out.lock().unwrap().clone())?,
        )?;
        let stdin_write = stdin.clone();
        object.set(
            "write",
            Function::new(ctx.clone(), move |text: String| -> Result<(), rquickjs::Error> {
                let mut stdin = stdin_write.lock().unwrap();
                match stdin.as_mut() {
                    Some(stdin) => stdin
                        .write_all(text.as_bytes())
                        .map_err(|e| js_err(e.to_string())),
                    None => Err(js_err("the program's input is closed")),
                }
            })?,
        )?;
        let stdin_close = stdin.clone();
        object.set(
            "closeStdin",
            Function::new(ctx.clone(), move || -> Result<(), rquickjs::Error> {
                stdin_close.lock().unwrap().take();
                Ok(())
            })?,
        )?;
        let child_kill = child.clone();
        object.set(
            "kill",
            Function::new(ctx.clone(), move || -> Result<(), rquickjs::Error> {
                let mut child = child_kill.lock().unwrap();
                child.kill().map_err(|e| js_err(e.to_string()))
            })?,
        )?;
        let lines = Arc::new(Mutex::new(line_rx));
        object.set(
            "readLine",
            Function::new(ctx.clone(), move |ctx: Ctx<'js>| {
                let (promise, resolve, _) = ctx.promise()?;
                let line = lines.lock().unwrap().recv().ok().flatten();
                match line {
                    Some(line) => resolve.call::<_, ()>((line,))?,
                    None => resolve.call::<_, ()>((Value::new_null(ctx.clone()),))?,
                }
                Ok::<_, rquickjs::Error>(promise)
            })?,
        )?;
        let child_wait = child.clone();
        object.set(
            "wait",
            Function::new(ctx.clone(), move |ctx: Ctx<'js>| {
                let (promise, resolve, _) = ctx.promise()?;
                let code = loop {
                    match child_wait.lock().unwrap().try_wait() {
                        Ok(Some(status)) => break status.code().unwrap_or(0),
                        Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                        Err(_) => break 1,
                    }
                };
                resolve.call::<_, ()>((code,))?;
                Ok::<_, rquickjs::Error>(promise)
            })?,
        )?;
        Ok(object.into_value())
    }
}

fn js_err(message: impl Into<String>) -> rquickjs::Error {
    rquickjs::Error::new_from_js_message("host", "call", message.into())
}

fn hide_console(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = command;
    }
}

struct FetchResponse {
    status: u16,
    status_text: String,
    url: String,
    headers: Vec<(String, String)>,
    body: String,
}

fn native_fetch(
    shared: &Arc<Mutex<Shared>>,
    method: &str,
    url: &str,
    headers: &BTreeMap<String, String>,
    body: Option<&str>,
    granted: bool,
) -> Result<FetchResponse, String> {
    let parsed = url::Url::parse(url).map_err(|e| format!("not a web address: {e}"))?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err(format!("not a web address: {url}"));
    }
    let host = parsed.host_str().unwrap_or("");
    let (permissions, plugin_rules, settings, storage) = {
        let shared = shared.lock().unwrap();
        (
            shared.permissions.clone(),
            shared.request_headers.clone(),
            shared.settings.clone(),
            shared.storage.clone(),
        )
    };
    let local_allowed = granted && !permissions.process.is_empty();
    let allowed = permissions.reaches(host)
        || (local_allowed && (host == "127.0.0.1" || host == "localhost"));
    if !allowed {
        return Err(format!("the plugin can't reach {host}"));
    }
    let mut request_headers = headers.clone();
    if let Some(extra) = headers_for(
        &plugin_rules,
        &permissions,
        &settings,
        &storage,
        &parsed,
        KIND_AUDIO,
    ) {
        for (name, value) in extra {
            request_headers.entry(name).or_insert(value);
        }
    }
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(600))
        .user_agent("jiyin")
        .build();
    let mut request = agent.request(method, url);
    for (name, value) in &request_headers {
        request = request.set(name, value);
    }
    let result = match body {
        Some(body) => request.send_bytes(body.as_bytes()),
        None => request.call(),
    };
    let response = match result {
        Ok(response) => response,
        Err(ureq::Error::Status(_, response)) => response,
        Err(err) => return Err(err.to_string()),
    };
    let status = response.status();
    let status_text = response.status_text().to_string();
    let final_url = response.get_url().to_string();
    let mut out_headers = Vec::new();
    for name in response.headers_names() {
        if let Some(value) = response.header(&name) {
            out_headers.push((name, value.to_string()));
        }
    }
    let body = response
        .into_string()
        .map_err(|e| format!("reading the answer failed: {e}"))?;
    Ok(FetchResponse {
        status,
        status_text,
        url: final_url,
        headers: out_headers,
        body,
    })
}

fn response_object<'js>(
    ctx: &Ctx<'js>,
    response: FetchResponse,
) -> Result<Value<'js>, rquickjs::Error> {
    let object = Object::new(ctx.clone())?;
    object.set("status", response.status)?;
    object.set("statusText", response.status_text)?;
    object.set("url", response.url)?;
    let headers = Object::new(ctx.clone())?;
    for (name, value) in response.headers {
        headers.set(name, value)?;
    }
    object.set("headers", headers)?;
    object.set("body", response.body)?;
    Ok(object.into_value())
}

fn url_object<'js>(
    ctx: &Ctx<'js>,
    input: &str,
    base: &str,
) -> Result<Value<'js>, rquickjs::Error> {
    let parsed = if base.is_empty() {
        url::Url::parse(input)
    } else {
        url::Url::parse(base).and_then(|base| base.join(input))
    };
    let parsed = parsed.map_err(|e| js_err(format!("invalid URL: {e}")))?;
    let object = Object::new(ctx.clone())?;
    let port = parsed.port().map(|p| p.to_string()).unwrap_or_default();
    let host = match parsed.port() {
        Some(port) => format!("{}:{port}", parsed.host_str().unwrap_or("")),
        None => parsed.host_str().unwrap_or("").to_string(),
    };
    object.set("href", parsed.as_str())?;
    object.set("protocol", format!("{}:", parsed.scheme()))?;
    object.set("host", host)?;
    object.set("hostname", parsed.host_str().unwrap_or(""))?;
    object.set("port", port)?;
    object.set("pathname", parsed.path())?;
    object.set(
        "search",
        parsed
            .query()
            .map(|q| format!("?{q}"))
            .unwrap_or_default(),
    )?;
    object.set(
        "hash",
        parsed
            .fragment()
            .map(|f| format!("#{f}"))
            .unwrap_or_default(),
    )?;
    object.set("username", parsed.username())?;
    object.set("password", parsed.password().unwrap_or(""))?;
    object.set(
        "origin",
        parsed.origin().ascii_serialization(),
    )?;
    Ok(object.into_value())
}

const PRELUDE: &str = r#"
(function () {
  const g = globalThis;
  g.global = g;
  g.console = {
    log: (...a) => __host_console("log", a.map(x => typeof x === "string" ? x : String(x)).join(" ")),
    info: (...a) => __host_console("info", a.map(x => typeof x === "string" ? x : String(x)).join(" ")),
    warn: (...a) => __host_console("warn", a.map(x => typeof x === "string" ? x : String(x)).join(" ")),
    error: (...a) => __host_console("error", a.map(x => typeof x === "string" ? x : String(x)).join(" "))
  };

  let timerSeq = 0;
  const timers = new Map();
  g.setTimeout = function (fn, ms, ...args) {
    const id = ++timerSeq;
    timers.set(id, { fn, args, at: Date.now() + Math.max(0, ms | 0), every: 0 });
    return id;
  };
  g.setInterval = function (fn, ms, ...args) {
    const id = ++timerSeq;
    const every = Math.max(1, ms | 0);
    timers.set(id, { fn, args, at: Date.now() + every, every });
    return id;
  };
  g.clearTimeout = g.clearInterval = function (id) { timers.delete(id); };
  g.queueMicrotask = function (fn) { Promise.resolve().then(fn); };
  g.__runTimers = function () {
    const now = Date.now();
    for (const [id, t] of Array.from(timers)) {
      if (t.at <= now) {
        try { t.fn(...t.args); } catch (e) { console.error(e); }
        if (t.every) t.at = now + t.every; else timers.delete(id);
      }
    }
  };
  g.__nextTimerDelay = function () {
    let delay = Infinity;
    const now = Date.now();
    for (const t of timers.values()) delay = Math.min(delay, Math.max(0, t.at - now));
    return delay;
  };

  class URLSearchParams {
    constructor(init) {
      this._pairs = [];
      if (typeof init === "string") {
        const text = init.startsWith("?") ? init.slice(1) : init;
        for (const part of text.split("&")) {
          if (!part) continue;
          const i = part.indexOf("=");
          if (i < 0) this._pairs.push([dec(part), ""]);
          else this._pairs.push([dec(part.slice(0, i)), dec(part.slice(i + 1))]);
        }
      } else if (Array.isArray(init)) {
        for (const [k, v] of init) this._pairs.push([String(k), String(v)]);
      } else if (init && typeof init === "object") {
        for (const k of Object.keys(init)) this._pairs.push([k, String(init[k])]);
      }
    }
    append(k, v) { this._pairs.push([String(k), String(v)]); }
    set(k, v) {
      k = String(k);
      this._pairs = this._pairs.filter(p => p[0] !== k);
      this._pairs.push([k, String(v)]);
    }
    get(k) { const p = this._pairs.find(p => p[0] === String(k)); return p ? p[1] : null; }
    getAll(k) { return this._pairs.filter(p => p[0] === String(k)).map(p => p[1]); }
    has(k) { return this._pairs.some(p => p[0] === String(k)); }
    delete(k) { this._pairs = this._pairs.filter(p => p[0] !== String(k)); }
    forEach(cb, thisArg) { for (const [k, v] of this._pairs) cb.call(thisArg, v, k, this); }
    entries() { return this._pairs[Symbol.iterator](); }
    keys() { return this._pairs.map(p => p[0])[Symbol.iterator](); }
    values() { return this._pairs.map(p => p[1])[Symbol.iterator](); }
    [Symbol.iterator]() { return this.entries(); }
    toString() { return this._pairs.map(([k, v]) => enc(k) + "=" + enc(v)).join("&"); }
  }

  class URL {
    constructor(input, base) {
      const p = __native_url(String(input), base ? String(base) : "");
      this._origin = p.origin;
      this._pathname = p.pathname;
      this.protocol = p.protocol;
      this.host = p.host;
      this.hostname = p.hostname;
      this.port = p.port;
      this.username = p.username;
      this.password = p.password;
      this.hash = p.hash;
      this.searchParams = new URLSearchParams(p.search);
      Object.defineProperty(this, "href", { get: () => this.toString(), enumerable: true });
      Object.defineProperty(this, "search", {
        get: () => { const q = this.searchParams.toString(); return q ? "?" + q : ""; },
        enumerable: true
      });
    }
    get pathname() { return this._pathname; }
    set pathname(v) { this._pathname = String(v); }
    get origin() { return this._origin; }
    toString() {
      const auth = this.username ? this.username + (this.password ? ":" + this.password : "") + "@" : "";
      return this.protocol + "//" + auth + this.host + this.pathname + this.search + this.hash;
    }
    toJSON() { return this.toString(); }
  }
  g.URL = URL;
  g.URLSearchParams = URLSearchParams;
  function enc(s) { return encodeURIComponent(s).replace(/%20/g, "+"); }
  function dec(s) { try { return decodeURIComponent(s.replace(/\+/g, " ")); } catch (e) { return s; } }

  class Headers {
    constructor(init) {
      this._map = {};
      if (init && typeof init.forEach === "function" && !Array.isArray(init)) {
        init.forEach((v, k) => this.set(k, v));
      } else if (init) {
        for (const k of Object.keys(init)) this.set(k, init[k]);
      }
    }
    set(k, v) { this._map[String(k).toLowerCase()] = String(v); }
    append(k, v) { this.set(k, this.get(k) ? this.get(k) + ", " + v : v); }
    get(k) { const v = this._map[String(k).toLowerCase()]; return v === undefined ? null : v; }
    has(k) { return Object.prototype.hasOwnProperty.call(this._map, String(k).toLowerCase()); }
    delete(k) { delete this._map[String(k).toLowerCase()]; }
    forEach(cb, thisArg) { for (const k of Object.keys(this._map)) cb.call(thisArg, this._map[k], k, this); }
    entries() { return Object.entries(this._map)[Symbol.iterator](); }
    keys() { return Object.keys(this._map)[Symbol.iterator](); }
    values() { return Object.values(this._map)[Symbol.iterator](); }
    [Symbol.iterator]() { return this.entries(); }
    toObject() { return Object.assign({}, this._map); }
  }
  g.Headers = Headers;

  class Response {
    constructor(r) {
      this.status = r.status;
      this.statusText = r.statusText || "";
      this.ok = r.status >= 200 && r.status < 300;
      this.url = r.url || "";
      this.redirected = false;
      this.headers = new Headers(r.headers || {});
      this._body = r.body || "";
    }
    text() { return Promise.resolve(this._body); }
    json() { return new Promise((ok, bad) => { try { ok(JSON.parse(this._body)); } catch (e) { bad(e); } }); }
    arrayBuffer() {
      const text = this._body;
      const out = new Uint8Array(text.length);
      for (let i = 0; i < text.length; i++) out[i] = text.charCodeAt(i) & 255;
      return Promise.resolve(out.buffer);
    }
    clone() { return new Response({ status: this.status, statusText: this.statusText, url: this.url, headers: this.headers.toObject(), body: this._body }); }
  }
  g.Response = Response;

  g.fetch = function (input, init) {
    init = init || {};
    return new Promise((ok, bad) => {
      try {
        const url = typeof input === "string" ? input : String(input);
        const headers = {};
        if (init.headers && typeof init.headers.forEach === "function") init.headers.forEach((v, k) => headers[k] = String(v));
        else if (init.headers) Object.assign(headers, init.headers);
        const body = init.body == null ? undefined : String(init.body);
        const r = __native_fetch(String(init.method || "GET").toUpperCase(), url, headers, body);
        if (r && r.error) bad(new Error(r.error));
        else ok(new Response(r));
      } catch (e) { bad(e); }
    });
  };

  g.__hostCall = function (fn, arg) {
    return Promise.resolve().then(() => fn(arg)).then(
      (value) => ({ ok: true, value: value === undefined ? null : value }),
      (e) => ({ ok: false, code: (e && typeof e === "object" && e.code) || "", message: (e && typeof e === "object" && e.message) || String(e) })
    );
  };
})();
"#;
