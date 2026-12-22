//! The two calls the Android app makes: start, and what is going on.

use std::ffi::CString;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use jni::JNIEnv;
use jni::objects::{JClass, JString};
use jni::sys::jstring;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

use crate::server::{App, Config};

const PORT: u16 = 8787;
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

fn start(data: PathBuf, downloads: PathBuf) -> anyhow::Result<Value> {
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().thread_name("engine").build()?;
    let (app, port) = runtime.block_on(async {
        let app = App::start(Config::new(data, downloads)).await?;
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
extern "system" fn Java_app_electromagnet_Engine_begin(mut env: JNIEnv, _: JClass, data: JString, downloads: JString) -> jstring {
    let mut path = |text: &JString| env.get_string(text).map(|t| PathBuf::from(String::from(t)));
    let ready = match (path(&data), path(&downloads)) {
        (Ok(data), Ok(downloads)) => std::panic::catch_unwind(|| start(data, downloads)).unwrap_or_else(|_| Err(anyhow::anyhow!("crashed"))),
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
