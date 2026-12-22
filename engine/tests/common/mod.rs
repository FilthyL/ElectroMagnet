#![allow(dead_code)]

use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use electromagnet::http::Http;
use electromagnet::meta::Meta;
use electromagnet::server::{App, Config};
use electromagnet::storage::{Picker, Place};
use librqbit::{AddTorrent, AddTorrentOptions, ListenerOptions, Session, SessionOptions};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub const HASH: &str = "c9e15763f722f23e98a29decdfae341b98d53056";
pub const PIECE: usize = 32 * 1024;

fn text(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend(format!("{}:", bytes.len()).bytes());
    out.extend(bytes);
}

/// A torrent of these files, with correct hashes. `top` is added in front of the
/// description, for trackers and such; its keys must come before "info".
pub fn torrent(name: &str, files: &[(&[&str], &[u8])], top: &str, seeds: &[&str]) -> Vec<u8> {
    let all: Vec<u8> = files.iter().flat_map(|(_, body)| body.iter().copied()).collect();
    let mut out = format!("d{top}4:infod5:filesl").into_bytes();
    for (path, body) in files {
        out.extend(format!("d6:lengthi{}e4:pathl", body.len()).bytes());
        path.iter().for_each(|part| text(&mut out, part.as_bytes()));
        out.extend(b"ee");
    }
    out.extend(b"e4:name");
    text(&mut out, name.as_bytes());
    out.extend(format!("12:piece lengthi{PIECE}e6:pieces").bytes());
    let hashes: Vec<u8> = all
        .chunks(PIECE)
        .flat_map(|p| aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA1_FOR_LEGACY_USE_ONLY, p).as_ref().to_vec())
        .collect();
    text(&mut out, &hashes);
    out.extend(b"e8:url-listl");
    seeds.iter().for_each(|seed| text(&mut out, seed.as_bytes()));
    out.extend(b"ee");
    out
}

/// Bytes that look random but are the same every time.
pub fn noise(length: usize, seed: u64) -> Vec<u8> {
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    (0..length)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect()
}

pub struct Answer {
    pub status: u16,
    pub head: String,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn header(&self, name: &str) -> &str {
        let line = |l: &str| l.split_once(": ").filter(|(n, _)| n.eq_ignore_ascii_case(name)).is_some();
        self.head.lines().find(|l| line(l)).map_or("", |l| l.split_once(": ").unwrap().1)
    }

    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|_| panic!("not JSON: {}", String::from_utf8_lossy(&self.body)))
    }
}

pub async fn request(to: SocketAddr, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Answer {
    let mut stream = TcpStream::connect(to).await.unwrap();
    let mut head = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\nContent-Length: {}\r\n", body.len());
    if !headers.iter().any(|(n, _)| *n == "Host") {
        head += &format!("Host: {to}\r\n");
    }
    headers.iter().for_each(|(n, v)| head += &format!("{n}: {v}\r\n"));
    stream.write_all(format!("{head}\r\n").as_bytes()).await.unwrap();
    let _ = stream.write_all(body).await; // may be refused halfway
    let mut all = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(20), stream.read_to_end(&mut all)).await;
    let end = all.windows(4).position(|w| w == b"\r\n\r\n").expect("an answer");
    let head = String::from_utf8_lossy(&all[..end]).into_owned();
    Answer { status: head[9..12].parse().unwrap(), head, body: all[end + 4..].to_vec() }
}

pub struct Phone {
    pub app: Arc<App>,
    pub at: SocketAddr,
    pub cookie: String,
    pub folder: Arc<TempDir>,
}

pub fn config(folder: &TempDir) -> Config {
    Config { offline: true, extra_hosts: HashSet::new(), ..Config::new(folder.path().join("data"), folder.path().join("downloads")) }
}

impl Phone {
    pub async fn new(http: Http) -> Self {
        let folder = TempDir::new().unwrap();
        let config = Config { http: Arc::new(http), ..config(&folder) };
        Self::start(folder.into(), config).await
    }

    pub async fn start(folder: Arc<TempDir>, config: Config) -> Self {
        let app = App::start(config).await.unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        tokio::spawn(app.clone().serve(listener, None));
        let mut phone = Self { app, at, cookie: String::new(), folder };
        let reply = phone.send("POST", "/api/login", json!({ "secret": phone.app.auth.key() })).await;
        assert_eq!(reply.status, 200);
        phone.cookie = reply.header("set-cookie").split(';').next().unwrap().to_owned();
        phone
    }

    pub async fn get(&self, path: &str) -> Answer {
        request(self.at, "GET", path, &[("Cookie", &self.cookie)], b"").await
    }

    pub async fn send(&self, method: &str, path: &str, body: Value) -> Answer {
        let headers = [("Cookie", self.cookie.as_str()), ("X-Electromagnet", "1"), ("Content-Type", "application/json")];
        request(self.at, method, path, &headers, body.to_string().as_bytes()).await
    }

    pub async fn upload(&self, file: &[u8]) -> Answer {
        let headers = [("Cookie", self.cookie.as_str()), ("X-Electromagnet", "1"), ("Content-Type", "application/x-bittorrent")];
        request(self.at, "POST", "/api/torrents", &headers, file).await
    }

    /// Waits until a torrent looks as wanted.
    pub async fn until(&self, hash: &str, wanted: impl Fn(&Value) -> bool) -> Value {
        let mut last = Value::Null;
        for _ in 0..400 {
            last = self.get(&format!("/api/torrents/{hash}")).await.json();
            if wanted(&last) {
                return last;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("never happened, last: {last:#}");
    }

    pub fn file(&self, path: &str) -> std::path::PathBuf {
        self.folder.path().join("downloads").join(path)
    }
}

// ---------- something to download, and someone who has it ----------

pub struct Demo {
    pub bytes: Vec<u8>,
    pub meta: Meta,
    pub film: Vec<u8>,
    pub cover: Vec<u8>,
    pub notes: Vec<u8>,
}

pub fn demo(seeds: &[&str]) -> Demo {
    // Different every time: phones in tests that run side by side can find each other.
    static DEMOS: AtomicU64 = AtomicU64::new(3);
    let (film, cover, notes) = (noise(3_000_001, 1), noise(50_000, 2), noise(10, DEMOS.fetch_add(1, Ordering::Relaxed)));
    let files: [(&[&str], &[u8]); 4] = [(&["film.mp4"], &film), (&["art", "cover.jpg"], &cover), (&["empty.txt"], b""), (&["notes: a?.txt"], &notes)];
    let bytes = torrent("Demo Film", &files, "", seeds);
    Demo { meta: Meta::read(&bytes).unwrap(), bytes, film, cover, notes }
}

/// Someone else who has all the files.
pub async fn someone(demo: &Demo, upload: Option<u32>) -> (Arc<Session>, SocketAddr, TempDir) {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().join("Demo Film");
    std::fs::create_dir_all(root.join("art")).unwrap();
    std::fs::write(root.join("film.mp4"), &demo.film).unwrap();
    std::fs::write(root.join("art/cover.jpg"), &demo.cover).unwrap();
    std::fs::write(root.join("empty.txt"), "").unwrap();
    std::fs::write(root.join("notes: a?.txt"), &demo.notes).unwrap();
    let options = SessionOptions {
        dht: None,
        disable_local_service_discovery: true,
        listen: Some(ListenerOptions { listen_addr: "127.0.0.1:0".parse().unwrap(), ..Default::default() }),
        ..Default::default()
    };
    let session = Session::new_with_opts(folder.path().into(), options).await.unwrap();
    session.ratelimits.set_upload_bps(upload.and_then(std::num::NonZeroU32::new));
    let options = AddTorrentOptions { overwrite: true, ..Default::default() };
    let handle = session.add_torrent(AddTorrent::from_bytes(demo.bytes.clone()), Some(options)).await.unwrap().into_handle().unwrap();
    handle.wait_until_completed().await.unwrap();
    let at = session.listen_addr().unwrap();
    (session, at, folder)
}

pub fn with_peer(folder: &TempDir, peer: SocketAddr) -> Config {
    Config { peers: vec![peer], ..config(folder) }
}

pub async fn phone_with_peer(peer: SocketAddr) -> Phone {
    let folder = tempfile::tempdir().unwrap();
    let config = with_peer(&folder, peer);
    Phone::start(folder.into(), config).await
}

pub fn done(t: &Value) -> bool {
    t["status"] == "seeding"
}

/// Stands in for the phone's system: "card" is a folder that can be pulled out.
pub struct Card(std::path::PathBuf, AtomicU64);

impl Card {
    pub fn new(folder: &std::path::Path) -> Self {
        Self(folder.to_owned(), AtomicU64::new(1))
    }

    pub fn missing(folder: &std::path::Path) -> Self {
        Self(folder.to_owned(), AtomicU64::new(0))
    }

    pub fn put_in(&self) {
        self.1.store(1, Ordering::Relaxed);
    }
}

impl Picker for Card {
    fn open(&self, folder: &str, path: &str, create: bool) -> std::io::Result<std::fs::File> {
        if folder != "card" || self.1.load(Ordering::Relaxed) == 0 {
            return Err(std::io::Error::from_raw_os_error(19));
        }
        Place::Downloads(self.0.clone()).open(path, create)
    }

    fn delete(&self, folder: &str, path: &str, is_folder: bool) {
        assert_eq!(folder, "card");
        let _ = if is_folder { std::fs::remove_dir(self.0.join(path)) } else { std::fs::remove_file(self.0.join(path)) };
    }
}
