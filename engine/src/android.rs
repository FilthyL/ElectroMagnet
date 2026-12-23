//! The calls the Android app makes, and the two that are made to it, for files
//! in a folder that was chosen with the phone's picker.

use std::ffi::CString;
use std::fs::File;
use std::io;
use std::net::Ipv4Addr;
use std::os::fd::FromRawFd;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use jni::objects::{GlobalRef, JClass, JString};
use jni::{JNIEnv, JavaVM};
use jni::sys::{jboolean, jstring};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

use crate::server::{App, Config};
use crate::storage::Picker;

const PORT: u16 = 8787;

/// Opens files in chosen folders by asking the app, which asks the phone.
struct Java {
    vm: JavaVM,
    class: GlobalRef,
}

impl Java {
    fn call(&self, name: &str, signature: &str, folder: &str, path: &str, flag: bool) -> io::Result<i32> {
        let failed = |_: jni::errors::Error| io::Error::other("the app did not answer");
        let mut env = self.vm.attach_current_thread().map_err(failed)?;
        let result = env.with_local_frame(8, |env| {
            let (folder, path) = (env.new_string(folder)?, env.new_string(path)?);
            env.call_static_method(<&JClass>::from(self.class.as_obj()), name, signature, &[(&folder).into(), (&path).into(), flag.into()])?.i()
        });
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
        }
        result.map_err(failed)
    }
}

impl Picker for Java {
    fn open(&self, folder: &str, path: &str, create: bool) -> io::Result<File> {
        match self.call("open", "(Ljava/lang/String;Ljava/lang/String;Z)I", folder, path, create)? {
            // SAFETY: the app gives up this file handle, so it is ours alone.
            handle if handle >= 0 => Ok(unsafe { File::from_raw_fd(handle) }),
            error => Err(io::Error::from_raw_os_error(-error)),
        }
    }

    fn delete(&self, folder: &str, path: &str, is_folder: bool) {
        let _ = self.call("delete", "(Ljava/lang/String;Ljava/lang/String;Z)I", folder, path, is_folder);
    }
}
static RUNNING: OnceLock<(Runtime, Arc<App>)> = OnceLock::new();

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(priority: i32, tag: *const std::ffi::c_char, text: *const std::ffi::c_char) -> i32;
}

pub fn log(message: &str) {
    if let Ok(text) = CString::new(message) {
        // SAFETY: both texts end with a zero byte and outlive the call.
        unsafe { __android_log_write(4, c"engine".as_ptr(), text.as_ptr()) };
    }
}

fn start(data: PathBuf, downloads: PathBuf, picker: Option<Arc<dyn Picker>>) -> anyhow::Result<Value> {
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().thread_name("engine").build()?;
    let (app, port) = runtime.block_on(async {
        let app = App::start(Config { picker, ..Config::new(data, downloads) }).await?;
        // Only this phone can connect. Another app may already be using the port.
        let listener = match TcpListener::bind((Ipv4Addr::LOCALHOST, PORT)).await {
            Ok(listener) => listener,
            Err(_) => TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?,
        };
        let port = listener.local_addr()?.port();
        tokio::spawn(app.clone().serve(listener, None));
        anyhow::Ok((app, port))
    })?;
    let ready = json!({ "port": port, "key": app.auth.key() });
    let _ = RUNNING.set((runtime, app));
    Ok(ready)
}

fn give(env: &JNIEnv, value: &Value) -> jstring {
    env.new_string(value.to_string()).map_or(std::ptr::null_mut(), |s| s.into_raw())
}

/// Returns `{port, key}`, or `{error}`.
#[unsafe(no_mangle)]
extern "system" fn Java_app_electromagnet_Engine_begin(mut env: JNIEnv, class: JClass, data: JString, downloads: JString) -> jstring {
    let mut path = |text: &JString| env.get_string(text).map(|t| PathBuf::from(String::from(t)));
    let (data, downloads) = (path(&data), path(&downloads));
    let java = env.get_java_vm().and_then(|vm| Ok(Java { vm, class: env.new_global_ref(class)? })).ok();
    let picker = java.map(|java| Arc::new(java) as Arc<dyn Picker>);
    let ready = match (data, downloads) {
        (Ok(data), Ok(downloads)) => std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| start(data, downloads, picker))).unwrap_or_else(|_| Err(anyhow::anyhow!("crashed"))),
        _ => Err(anyhow::anyhow!("no folders")),
    };
    give(&env, &ready.unwrap_or_else(|e| {
        log(&format!("could not start: {e:#}"));
        json!({ "error": "could not start" })
    }))
}

/// Returns `{downloading, speed, done}`, or null while starting.
#[unsafe(no_mangle)]
extern "system" fn Java_app_electromagnet_Engine_activity(env: JNIEnv, _: JClass) -> jstring {
    let status = RUNNING.get().and_then(|(_, app)| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.engine.status())).ok());
    status.map_or(std::ptr::null_mut(), |status| give(&env, &status))
}

/// New torrents go to this folder from now on. An empty `folder` means the normal one.
#[unsafe(no_mangle)]
extern "system" fn Java_app_electromagnet_Engine_choose(mut env: JNIEnv, _: JClass, folder: JString, label: JString) {
    let mut text = |text: &JString| env.get_string(text).map(String::from);
    if let (Some((_, app)), Ok(folder), Ok(label)) = (RUNNING.get(), text(&folder), text(&label)) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.engine.choose_folder(&folder, &label)));
    }
}

/// Why nothing may run right now, such as "wifi". Empty if all is well.
#[unsafe(no_mangle)]
extern "system" fn Java_app_electromagnet_Engine_hold(mut env: JNIEnv, _: JClass, reason: JString) {
    let reason = env.get_string(&reason).map(String::from);
    if let (Some((runtime, app)), Ok(reason)) = (RUNNING.get(), reason) {
        let _in = runtime.enter();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.engine.hold(&reason)));
    }
}

/// Whether a VPN is on.
#[unsafe(no_mangle)]
extern "system" fn Java_app_electromagnet_Engine_vpn(_: JNIEnv, _: JClass, on: jboolean) {
    if let Some((runtime, app)) = RUNNING.get() {
        let _in = runtime.enter();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.engine.vpn(on != 0)));
    }
}

/// The buttons of the notification.
#[unsafe(no_mangle)]
extern "system" fn Java_app_electromagnet_Engine_pauseAll(_: JNIEnv, _: JClass, pause: jboolean) {
    if let Some((runtime, app)) = RUNNING.get() {
        let _in = runtime.enter();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.engine.pause_all(pause != 0)));
    }
}
