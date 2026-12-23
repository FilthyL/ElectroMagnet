//! ElectroMagnet's torrent engine. The Android app loads it as a library; on a
//! computer it runs as a program and is opened in a browser.

#![forbid(unsafe_op_in_unsafe_fn)]
#![cfg_attr(not(target_os = "android"), forbid(unsafe_code))]

#[cfg(target_os = "android")]
mod android;
pub mod auth;
pub mod engine;
pub mod http;
pub mod meta;
mod pace;
pub mod router;
pub mod rules;
pub mod search;
pub mod server;
pub mod sources;
pub mod storage;
pub mod text;
pub mod trackers;
pub mod webseed;

/// Notes for whoever is looking into a problem. Never holds keys or links.
pub fn log(message: &str) {
    #[cfg(target_os = "android")]
    android::log(message);
    #[cfg(not(target_os = "android"))]
    if std::env::var_os("ELECTROMAGNET_QUIET").is_none() {
        eprintln!("  {message}");
    }
}
