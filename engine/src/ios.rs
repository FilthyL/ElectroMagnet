//! The calls the iPhone app makes, and the one that is made to it. They are
//! described for Swift in ios/App/engine.h.

use std::ffi::{CStr, CString, c_char};
use std::fs::File;
use std::io;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use parking_lot::Mutex;
use serde_json::json;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;
use tokio::task::AbortHandle;

use crate::server::{App, Config};
use crate::storage::{NO_DEVICE, Picker, Place};

const PORT: u16 = 8787;

/// Gives the path of a folder that was chosen with the phone's picker, or null if
/// it can't be reached any more. The answer is freed with `electromagnet_free`.
pub type Find = extern "C" fn(folder: *const c_char) -> *mut c_char;

/// Finds chosen folders by asking the app. iOS then lets the engine use them directly.
struct Chosen(Find);

impl Chosen {
    fn place(&self, folder: &str) -> io::Result<Place> {
        let folder = CString::new(folder)?;
        // SAFETY: the app gives up this text, which it made with `electromagnet_text`.
        let path = unsafe { take((self.0)(folder.as_ptr())) };
        path.map(|path| Place::Downloads(path.into())).ok_or_else(|| io::Error::from_raw_os_error(NO_DEVICE))
    }
}

impl Picker for Chosen {
    fn open(&self, folder: &str, path: &str, create: bool) -> io::Result<File> {
        self.place(folder)?.open(path, create)
    }

    fn delete(&self, folder: &str, path: &str, is_folder: bool) {
        let Ok(Place::Downloads(root)) = self.place(folder) else { return };
        let Ok(path) = crate::storage::inside(&root, path) else { return };
        let _ = if is_folder { std::fs::remove_dir(path) } else { std::fs::remove_file(path) };
    }
}

struct Setup {
    runtime: Runtime,
    data: PathBuf,
    downloads: PathBuf,
    picker: Arc<dyn Picker>,
}

struct Running {
    app: Arc<App>,
    port: u16,
    serving: AbortHandle,
}

static SETUP: OnceLock<Setup> = OnceLock::new();
static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

impl Setup {
    /// Starts everything, on this port if it is free.
    async fn start(&self, port: u16) -> anyhow::Result<Running> {
        let app = App::start(Config {
            picker: Some(self.picker.clone()),
            downloads_name: Some("On My iPhone/ElectroMagnet".to_owned()),
            #[cfg(feature = "testing")]
            offline: std::env::var_os("TEST_PEER").is_some(),
            #[cfg(feature = "testing")]
            peers: std::env::var("TEST_PEER").ok().and_then(|p| p.parse().ok()).into_iter().collect(),
            ..Config::new(self.data.clone(), self.downloads.clone())
        })
        .await?;
        // With a rule about the phone, nothing moves until the app has judged it.
        let rules = &app.engine.status()["rules"];
        for (rule, reason) in [("vpnOnly", "vpn"), ("wifiOnly", "wifi"), ("chargingOnly", "charging"), ("batterySaver", "battery")] {
            if rules[rule] == true {
                app.engine.hold(reason);
                break;
            }
        }
        // Only this phone can connect. Another app may already be using the port.
        let listener = match TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await {
            Ok(listener) => listener,
            Err(_) => TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?,
        };
        let port = listener.local_addr()?.port();
        let serving = tokio::spawn(app.clone().serve(listener, None)).abort_handle();
        Ok(Running { app, port, serving })
    }

    /// iOS can take all connections away while the app is paused. Then everything
    /// starts anew. Another app could have answered at our address meanwhile, so
    /// what the page used to sign in no longer works either.
    async fn check(&self, old: Running) -> anyhow::Result<Running> {
        if old.app.answers_at(old.port).await {
            return Ok(old);
        }
        crate::log("the connections were gone, starting new ones");
        old.serving.abort();
        old.app.engine.close().await;
        old.app.auth.new_key()?;
        self.start(old.port).await
    }
}

/// Runs something with the engine, if it is there. A crash stays inside.
fn with<R>(act: impl FnOnce(&App) -> R) -> Option<R> {
    let app = RUNNING.lock().as_ref()?.app.clone();
    let _in = SETUP.get()?.runtime.enter();
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| act(&app))).ok()
}

/// # Safety
/// `text` is null, or points to text that ends with a zero byte.
unsafe fn read(text: *const c_char) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: promised by the caller.
    unsafe { CStr::from_ptr(text) }.to_str().ok().map(str::to_owned)
}

/// # Safety
/// `text` is null, or came from `give` and isn't used again.
unsafe fn take(text: *mut c_char) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: promised by the caller.
    unsafe { CString::from_raw(text) }.into_string().ok()
}

fn give(text: String) -> *mut c_char {
    CString::new(text).map_or(std::ptr::null_mut(), CString::into_raw)
}

fn ready(outcome: std::thread::Result<anyhow::Result<Running>>) -> *mut c_char {
    let answer = match outcome.unwrap_or_else(|_| Err(anyhow::anyhow!("crashed"))) {
        Ok(running) => {
            let answer = json!({ "port": running.port, "key": running.app.auth.key() });
            *RUNNING.lock() = Some(running);
            answer
        }
        Err(e) => {
            crate::log(&format!("could not start: {e:#}"));
            json!({ "error": "could not start" })
        }
    };
    give(answer.to_string())
}

/// Starts the engine. Returns `{port, key}`, or `{error}`. Called once.
///
/// # Safety
/// The texts end with a zero byte.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn electromagnet_begin(data: *const c_char, downloads: *const c_char, find: Find) -> *mut c_char {
    // SAFETY: promised by the caller.
    let folders = unsafe { (read(data), read(downloads)) };
    ready(std::panic::catch_unwind(|| {
        let (Some(data), Some(downloads)) = folders else { anyhow::bail!("no folders") };
        let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().thread_name("engine").build()?;
        let setup = Setup { runtime, data: data.into(), downloads: downloads.into(), picker: Arc::new(Chosen(find)) };
        if SETUP.set(setup).is_err() {
            anyhow::bail!("already started");
        }
        let setup = SETUP.wait();
        setup.runtime.block_on(setup.start(PORT))
    }))
}

/// To be called when the app comes back to the screen. Makes sure that the engine
/// can still be reached, and returns the same as `electromagnet_begin`. Takes a
/// moment, and must not be called twice at the same time.
#[unsafe(no_mangle)]
pub extern "C" fn electromagnet_check() -> *mut c_char {
    let Some(setup) = SETUP.get() else { return std::ptr::null_mut() };
    let running = RUNNING.lock().take();
    ready(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match running {
        Some(running) => setup.runtime.block_on(setup.check(running)),
        None => setup.runtime.block_on(setup.start(PORT)), // it failed the last time
    })))
}

/// Returns what `Engine::status` says, or null while it is starting.
#[unsafe(no_mangle)]
pub extern "C" fn electromagnet_activity() -> *mut c_char {
    with(|app| app.engine.status()).map_or(std::ptr::null_mut(), |status| give(status.to_string()))
}

/// New torrents go to this folder from now on. An empty `folder` means the normal one.
///
/// # Safety
/// The texts end with a zero byte.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn electromagnet_choose(folder: *const c_char, label: *const c_char) {
    // SAFETY: promised by the caller.
    if let (Some(folder), Some(label)) = unsafe { (read(folder), read(label)) } {
        with(|app| app.engine.choose_folder(&folder, &label));
    }
}

/// Why nothing may run right now, such as "wifi". Empty if all is well.
///
/// # Safety
/// The text ends with a zero byte.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn electromagnet_hold(reason: *const c_char) {
    // SAFETY: promised by the caller.
    if let Some(reason) = unsafe { read(reason) } {
        with(|app| app.engine.hold(&reason));
    }
}

/// Whether a VPN is on.
#[unsafe(no_mangle)]
pub extern "C" fn electromagnet_vpn(on: bool) {
    with(|app| app.engine.vpn(on));
}

/// Copies a text for the engine, as an answer to `Find`.
///
/// # Safety
/// The text ends with a zero byte.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn electromagnet_text(text: *const c_char) -> *mut c_char {
    // SAFETY: promised by the caller.
    unsafe { read(text) }.map_or(std::ptr::null_mut(), give)
}

/// Gives back a text that came from here.
///
/// # Safety
/// It is null or came from one of these functions, and isn't used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn electromagnet_free(text: *mut c_char) {
    // SAFETY: promised by the caller.
    drop(unsafe { take(text) });
}

/// Closes the engine's address without telling it, the way iOS does.
#[cfg(feature = "testing")]
#[unsafe(no_mangle)]
pub extern "C" fn electromagnet_lose_connections() {
    if let Some(running) = &*RUNNING.lock() {
        running.serving.abort();
    }
}
