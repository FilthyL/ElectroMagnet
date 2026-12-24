//! The calls of the iPhone app, made here the way Swift makes them. One test,
//! because there is only one engine in an app.
#![cfg(unix)]

mod common;

use std::ffi::{CStr, CString, c_char};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use common::{HASH, demo, request, someone};
use electromagnet::ios::*;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

static CARD: OnceLock<PathBuf> = OnceLock::new();

extern "C" fn find(folder: *const c_char) -> *mut c_char {
    // SAFETY: the engine passes proper texts.
    let folder = unsafe { CStr::from_ptr(folder) };
    let Some(card) = CARD.get().filter(|_| folder == c"card") else { return std::ptr::null_mut() };
    let path = CString::new(card.to_str().unwrap()).unwrap();
    unsafe { electromagnet_text(path.as_ptr()) }
}

fn answer(text: *mut c_char) -> Value {
    assert!(!text.is_null());
    // SAFETY: a text from the engine, given back right after.
    let value = serde_json::from_str(unsafe { CStr::from_ptr(text) }.to_str().unwrap()).unwrap();
    unsafe { electromagnet_free(text) };
    value
}

struct Page {
    at: SocketAddr,
    cookie: String,
}

impl Page {
    async fn open(ready: &Value) -> Self {
        let at = SocketAddr::from(([127, 0, 0, 1], ready["port"].as_u64().unwrap() as u16));
        let headers = [("X-Electromagnet", "1"), ("Content-Type", "application/json")];
        let reply = request(at, "POST", "/api/login", &headers, json!({ "secret": ready["key"] }).to_string().as_bytes()).await;
        assert_eq!(reply.status, 200);
        Self { at, cookie: reply.header("set-cookie").split(';').next().unwrap().to_owned() }
    }

    async fn send(&self, method: &str, path: &str, kind: &str, body: &[u8]) -> (u16, Value) {
        let headers = [("Cookie", self.cookie.as_str()), ("X-Electromagnet", "1"), ("Content-Type", kind)];
        let reply = request(self.at, method, path, &headers, body).await;
        (reply.status, reply.json())
    }

    async fn until(&self, wanted: impl Fn(&Value) -> bool) -> Value {
        let mut last = Value::Null;
        for _ in 0..400 {
            last = self.send("GET", "/api/torrents", "", b"").await.1["torrents"][0].clone();
            if wanted(&last) {
                return last;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("never happened, last: {last:#}");
    }
}

async fn call<R: Send + 'static>(what: impl FnOnce() -> R + Send + 'static) -> R {
    tokio::task::spawn_blocking(what).await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_iphone_can_run_it() {
    let demo = demo(&[]);
    let (session, peer, _files) = someone(&demo, Some(600_000)).await;
    let folder = tempfile::tempdir().unwrap();
    let card = tempfile::tempdir().unwrap();
    CARD.set(card.path().to_owned()).unwrap();
    // SAFETY: nothing else reads the environment yet.
    unsafe { std::env::set_var("TEST_PEER", peer.to_string()) };
    let path = |name: &str| CString::new(folder.path().join(name).to_str().unwrap()).unwrap();
    let (data, downloads) = (path("data"), path("downloads"));
    assert!(electromagnet_activity().is_null() && electromagnet_check().is_null());

    let ready = call(move || answer(unsafe { electromagnet_begin(data.as_ptr(), downloads.as_ptr(), find) })).await;
    let page = Page::open(&ready).await;
    let settings = page.send("GET", "/api/settings", "", b"").await.1;
    assert_eq!(settings["downloadDir"], "On My iPhone/ElectroMagnet");
    let added = page.send("POST", "/api/torrents", "application/x-bittorrent", &demo.bytes).await;
    assert_eq!(added.0, 201);
    page.until(|t| t["progress"].as_f64() > Some(0.1)).await;
    let status = answer(electromagnet_activity());
    assert!(status["downloading"] == 1 && status["left"].as_u64() > Some(0) && status["arrived"].as_u64() > Some(0), "{status}");

    // Nothing is wrong, so nothing changes.
    assert_eq!(call(|| answer(electromagnet_check())).await, ready);

    // A rule of the phone.
    unsafe { electromagnet_hold(c"charging".as_ptr()) };
    page.until(|t| t["status"] == "waiting" && t["waitingFor"] == "charging").await;
    unsafe { electromagnet_hold(c"".as_ptr()) };
    page.until(|t| t["status"] == "downloading").await;

    // What the page says about Max seeds depends on this.
    electromagnet_vpn(true);
    assert_eq!(answer(electromagnet_activity())["vpn"], true);
    assert_eq!(page.send("GET", "/api/settings", "", b"").await.1["vpn"], true);

    // The connections are taken away: it starts anew, with another key, and carries on.
    // A conversation that is still open must not go on with the engine that is replaced.
    let mut open = tokio::net::TcpStream::connect(page.at).await.unwrap();
    open.write_all(b"GET /api/session HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").await.unwrap();
    assert!(open.read(&mut [0; 4096]).await.unwrap() > 0);
    electromagnet_lose_connections();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let again = call(|| answer(electromagnet_check())).await;
    assert_ne!(again["key"], ready["key"]);
    assert!(!matches!(open.read(&mut [0; 4096]).await, Ok(1..)), "the old conversation has ended");
    let stale = request(page.at, "GET", "/api/torrents", &[("Cookie", &page.cookie)], b"").await;
    assert_eq!(stale.status, 401, "what was used before no longer works");
    let page = Page::open(&again).await;
    let back = page.until(|t| t["status"] == "downloading" || t["status"] == "seeding").await;
    assert!(back["progress"].as_f64() > Some(0.1), "it must not begin from the start: {back}");
    session.ratelimits.set_upload_bps(None);
    page.until(|t| t["status"] == "seeding").await;
    assert!(std::fs::read(folder.path().join("downloads/Demo Film/film.mp4")).unwrap() == demo.film);

    // A folder chosen with the phone's picker.
    unsafe { electromagnet_choose(c"card".as_ptr(), c"Films".as_ptr()) };
    assert_eq!(page.send("GET", "/api/settings", "", b"").await.1["downloadDir"], "Films");
    let hash = &demo.meta.hash;
    assert_ne!(hash, HASH);
    assert_eq!(page.send("POST", &format!("/api/torrents/{hash}/move"), "application/json", b"{}").await.0, 200);
    page.until(|t| t["status"] == "seeding").await;
    assert!(std::fs::read(card.path().join("Demo Film/film.mp4")).unwrap() == demo.film);
    assert!(!folder.path().join("downloads/Demo Film").exists());
    assert_eq!(page.send("DELETE", &format!("/api/torrents/{hash}?deleteFiles=1"), "application/json", b"").await.0, 200);
    assert!(std::fs::read_dir(card.path()).unwrap().next().is_none(), "nothing is left in the chosen folder");
}
