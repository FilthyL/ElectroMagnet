//! Real downloads between two copies of the engine, and from web servers.

mod common;

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use common::{Phone, noise, request, torrent};
use electromagnet::http::Http;
use electromagnet::meta::Meta;
use electromagnet::server::Config;
use librqbit::{AddTorrent, AddTorrentOptions, ListenerOptions, Session, SessionOptions, SessionPersistenceConfig};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

struct Demo {
    bytes: Vec<u8>,
    meta: Meta,
    film: Vec<u8>,
    cover: Vec<u8>,
    notes: Vec<u8>,
}

fn demo(seeds: &[&str]) -> Demo {
    // Different every time: phones in tests that run side by side can find each other.
    static DEMOS: AtomicU64 = AtomicU64::new(3);
    let (film, cover, notes) = (noise(3_000_001, 1), noise(50_000, 2), noise(10, DEMOS.fetch_add(1, Ordering::Relaxed)));
    let files: [(&[&str], &[u8]); 4] = [(&["film.mp4"], &film), (&["art", "cover.jpg"], &cover), (&["empty.txt"], b""), (&["notes: a?.txt"], &notes)];
    let bytes = torrent("Demo Film", &files, "", seeds);
    Demo { meta: Meta::read(&bytes).unwrap(), bytes, film, cover, notes }
}

/// Someone else who has all the files.
async fn someone(demo: &Demo, upload: Option<u32>) -> (Arc<Session>, SocketAddr, TempDir) {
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

fn with_peer(folder: &TempDir, peer: SocketAddr) -> Config {
    Config { peers: vec![peer], ..common::config(folder) }
}

async fn phone_with_peer(peer: SocketAddr) -> Phone {
    let folder = tempfile::tempdir().unwrap();
    let config = with_peer(&folder, peer);
    Phone::start(folder.into(), config).await
}

fn assert_files(phone: &Phone, demo: &Demo) {
    assert!(std::fs::read(phone.file("Demo Film/film.mp4")).unwrap() == demo.film);
    assert!(std::fs::read(phone.file("Demo Film/art/cover.jpg")).unwrap() == demo.cover);
    assert_eq!(std::fs::read(phone.file("Demo Film/notes a.txt")).unwrap(), demo.notes);
}

fn done(t: &Value) -> bool {
    t["status"] == "seeding"
}

#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_file_downloads_plays_and_is_deleted() {
    let demo = demo(&[]);
    let (_session, peer, _keep) = someone(&demo, None).await;
    let phone = phone_with_peer(peer).await;
    let hash = demo.meta.hash.as_str();
    assert_eq!(phone.upload(&demo.bytes).await.status, 201);
    let detail = phone.until(hash, done).await;
    assert_files(&phone, &demo);
    assert_eq!((detail["progress"].as_f64(), detail["cover"].as_u64(), detail["fileCount"].as_u64()), (Some(1.0), Some(1), Some(4)));
    assert_eq!((detail["kind"].as_str(), detail["downloaded"].as_u64()), (Some("video"), detail["length"].as_u64()));
    assert!(detail["pieces"].is_null() && detail["completedAt"].as_u64().is_some());
    assert_eq!(detail["files"][3]["path"], "Demo Film/notes a.txt");
    let status = phone.app.engine.status();
    assert_eq!((status["downloading"].as_u64(), status["done"]["name"].as_str()), (Some(0), Some("Demo Film")));

    let film = format!("/api/torrents/{hash}/files/0");
    let whole = phone.get(&film).await;
    assert!(whole.status == 200 && whole.body == demo.film);
    assert_eq!((whole.header("content-type"), whole.header("accept-ranges")), ("video/mp4", "bytes"));
    let part = request(phone.at, "GET", &film, &[("Cookie", &phone.cookie), ("Range", "bytes=1000000-1200000")], b"").await;
    assert_eq!((part.status, part.header("content-range")), (206, "bytes 1000000-1200000/3000001"));
    assert!(part.body == demo.film[1_000_000..=1_200_000]);
    let end = request(phone.at, "GET", &film, &[("Cookie", &phone.cookie), ("Range", "bytes=-5")], b"").await;
    assert_eq!(end.body, demo.film[demo.film.len() - 5..]);
    let nonsense = request(phone.at, "GET", &film, &[("Cookie", &phone.cookie), ("Range", "bytes=3000001-")], b"").await;
    assert_eq!((nonsense.status, nonsense.header("content-range")), (416, "bytes */3000001"));
    let head = request(phone.at, "HEAD", &film, &[("Cookie", &phone.cookie)], b"").await;
    assert_eq!((head.status, head.header("content-length"), head.body.len()), (200, "3000001", 0));
    let saved = phone.get(&format!("{film}?download=1")).await;
    assert_eq!((saved.header("content-type"), saved.header("content-disposition").starts_with("attachment")), ("application/octet-stream", true));
    let notes = phone.get(&format!("/api/torrents/{hash}/files/3")).await;
    assert!(notes.header("content-disposition").starts_with("attachment") && notes.header("content-security-policy").contains("sandbox"));
    assert_eq!(phone.get(&format!("/api/torrents/{hash}/files/2")).await.body.len(), 0);
    assert_eq!(phone.get(&format!("/api/torrents/{hash}/files/4")).await.status, 404);

    std::fs::write(phone.file("mine.txt"), "x").unwrap();
    phone.send("DELETE", &format!("/api/torrents/{hash}?deleteFiles=1"), json!({})).await;
    assert!(!phone.file("Demo Film").exists() && phone.file("mine.txt").exists());
    let left = |name: &str| std::fs::read_dir(phone.folder.path().join("data").join(name)).unwrap().filter(|f| f.as_ref().unwrap().file_name().to_string_lossy().contains(hash)).count();
    assert_eq!((left("torrents"), left("resume")), (0, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_magnet_link_downloads_and_keeps_going_after_a_restart() {
    let demo = demo(&[]);
    let (session, peer, _keep) = someone(&demo, Some(600_000)).await;
    let phone = phone_with_peer(peer).await;
    let hash = demo.meta.hash.as_str();
    phone.send("POST", "/api/torrents", json!({ "magnet": hash })).await;
    let half = |t: &Value| t["progress"].as_f64().is_some_and(|p| p > 0.2);
    let detail = phone.until(hash, half).await;
    assert_eq!((detail["name"].as_str(), detail["status"].as_str()), (Some("Demo Film"), Some("downloading")));
    assert!(detail["pieces"].as_str().unwrap().contains('9'));
    assert_eq!((detail["peers"].as_u64(), detail["seeds"].as_u64()), (Some(1), Some(1)));

    let path = format!("/api/torrents/{hash}");
    let paused = phone.send("POST", &format!("{path}/pause"), json!({})).await.json();
    assert_eq!((paused["status"].as_str(), paused["downloadSpeed"].as_u64()), (Some("paused"), Some(0)));
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let still = phone.get(&path).await.json();
    assert_eq!((still["status"].as_str(), still["progress"].as_f64()), (Some("paused"), paused["progress"].as_f64()), "nothing arrives while paused");

    phone.app.engine.close().await;
    let config = with_peer(&phone.folder, peer);
    let again = Phone::start(phone.folder.clone(), config).await;
    let restored = again.get(&path).await.json();
    assert_eq!((restored["status"].as_str(), restored["progress"].as_f64()), (Some("paused"), paused["progress"].as_f64()));
    session.ratelimits.set_upload_bps(None);
    again.send("POST", &format!("{path}/resume"), json!({})).await;
    let running = again.until(hash, |t| t["status"] == "downloading" || done(t)).await;
    assert!(running["progress"].as_f64() >= paused["progress"].as_f64(), "what had arrived is kept");
    again.until(hash, done).await;
    assert_files(&again, &demo);

    // Damage on disk is noticed rather than shared.
    again.app.engine.close().await;
    let mut film = demo.film.clone();
    film[..200_000].fill(0);
    std::fs::write(again.file("Demo Film/film.mp4"), &film).unwrap();
    let repaired = Phone::start(again.folder.clone(), with_peer(&again.folder, peer)).await;
    repaired.until(hash, done).await;
    assert_files(&repaired, &demo);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_film_can_be_watched_while_it_arrives_and_limits_hold() {
    let demo = demo(&[]);
    let (_session, peer, _keep) = someone(&demo, None).await;
    let phone = phone_with_peer(peer).await;
    phone.send("POST", "/api/settings", json!({ "downloadLimit": 100_000 })).await;
    phone.upload(&demo.bytes).await;
    let hash = demo.meta.hash.as_str();
    phone.until(hash, |t| t["status"] == "downloading").await;
    let film = format!("/api/torrents/{hash}/files/0");
    // The very end, which would otherwise arrive last.
    let end = request(phone.at, "GET", &film, &[("Cookie", &phone.cookie), ("Range", "bytes=-1000")], b"").await;
    assert_eq!(end.body, demo.film[demo.film.len() - 1000..]);
    let now = phone.get(&format!("/api/torrents/{hash}")).await.json();
    assert!(now["progress"].as_f64().unwrap() < 0.9, "arrived out of order: {}", now["progress"]);

    // Someone who leaves halfway doesn't use up a place.
    for _ in 0..30 {
        let mut stream = TcpStream::connect(phone.at).await.unwrap();
        let head = format!("GET {film} HTTP/1.1\r\nHost: {}\r\nCookie: {}\r\nRange: bytes=2000000-\r\n\r\n", phone.at, phone.cookie);
        stream.write_all(head.as_bytes()).await.unwrap();
        let _ = stream.read(&mut [0; 100]).await;
    }
    assert_eq!(request(phone.at, "GET", &film, &[("Cookie", &phone.cookie), ("Range", "bytes=0-99")], b"").await.body, demo.film[..100]);
    phone.send("POST", "/api/settings", json!({ "downloadLimit": -1 })).await;
    phone.until(hash, done).await;
    assert_files(&phone, &demo);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_magnet_link_that_leads_outside_the_folder_is_blocked() {
    // A person who answers with a description containing "..".
    let bad = torrent("x", &[(&["..", "..", "evil.txt"], b"hello")], "", &[]);
    let start = bad.windows(6).position(|w| w == b"4:info").unwrap() + 6;
    let info = bad[start..bad.windows(10).position(|w| w == b"8:url-list").unwrap()].to_vec();
    let digest = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA1_FOR_LEGACY_USE_ONLY, &info);
    let hash = electromagnet::text::hex(digest.as_ref());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let peer = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            let info = info.clone();
            tokio::spawn(async move {
                let mut hello = [0; 68];
                stream.read_exact(&mut hello).await?;
                hello[48..].copy_from_slice(b"-XX0000-abcdefghijkl");
                hello[25] = 0x10;
                stream.write_all(&hello).await?;
                let say = |id: u8, body: &[u8]| [&(body.len() as u32 + 2).to_be_bytes()[..], &[20, id], body].concat();
                stream.write_all(&say(0, format!("d1:md11:ut_metadatai1ee13:metadata_sizei{}ee", info.len()).as_bytes())).await?;
                let mut theirs = 0;
                loop {
                    let mut body = vec![0; stream.read_u32().await? as usize];
                    stream.read_exact(&mut body).await?;
                    if body.starts_with(&[20, 0]) {
                        let text = String::from_utf8_lossy(&body);
                        theirs = text.split("ut_metadatai").nth(1).and_then(|t| t.split('e').next()?.parse().ok()).unwrap_or(0);
                    } else if body.first() == Some(&20) {
                        let head = format!("d8:msg_typei1e5:piecei0e10:total_sizei{}ee", info.len());
                        stream.write_all(&say(theirs, &[head.as_bytes(), &info].concat())).await?;
                    }
                }
                #[allow(unreachable_code)]
                std::io::Result::Ok(())
            });
        }
    });
    let phone = phone_with_peer(peer).await;
    phone.send("POST", "/api/torrents", json!({ "magnet": hash })).await;
    let blocked = phone.until(&hash, |t| t["status"] == "error").await;
    assert!(blocked["error"].as_str().unwrap().starts_with("Blocked"), "{}", blocked["error"]);
    assert_eq!(phone.send("POST", &format!("/api/torrents/{hash}/resume"), json!({})).await.status, 409);
    assert!(!phone.folder.path().parent().unwrap().join("evil.txt").exists() && !phone.folder.path().join("evil.txt").exists());
}

// ---------- web seeds and web trackers ----------

/// A web server that everything on the pretend internet leads to.
/// `busy` counts the most requests that were waiting at the same time.
async fn slow_web(root: &Path, sent: Arc<AtomicU64>, damaged: bool, delay: Duration, busy: Arc<AtomicU64>) -> Http {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    let root = root.to_owned();
    let now = Arc::new(AtomicU64::new(0));
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            let (root, sent, now, busy) = (root.clone(), sent.clone(), now.clone(), busy.clone());
            tokio::spawn(async move {
                let mut buffer = vec![0; 8192];
                while let Ok(n @ 1..) = stream.read(&mut buffer).await {
                    let text = String::from_utf8_lossy(&buffer[..n]).into_owned();
                    let path = text.split(' ').nth(1).unwrap().to_owned();
                    if let Some(rest) = path.strip_prefix("/items/") {
                        // The Internet Archive also sends you on to another server.
                        let reply = format!("HTTP/1.1 302 Found\r\nLocation: http://second.example.org/real/{rest}\r\nContent-Length: 0\r\n\r\n");
                        stream.write_all(reply.as_bytes()).await?;
                        continue;
                    }
                    let name = path.trim_start_matches("/real/").replace("%20", " ").replace("%3A", ":").replace("%3F", "?");
                    let Ok(mut body) = std::fs::read(root.join(&name)) else {
                        stream.write_all(b"HTTP/1.1 404 No\r\nContent-Length: 0\r\n\r\n").await?;
                        continue;
                    };
                    if damaged && name.ends_with("film.mp4") {
                        body[0] ^= 1;
                    }
                    busy.fetch_max(now.fetch_add(1, Ordering::Relaxed) + 1, Ordering::Relaxed);
                    tokio::time::sleep(delay).await;
                    now.fetch_sub(1, Ordering::Relaxed);
                    let range = text.lines().find_map(|l| l.strip_prefix("range: bytes=")).unwrap();
                    let (from, to) = range.split_once('-').unwrap();
                    let part = &body[from.parse().unwrap()..=to.trim().parse::<usize>().unwrap()];
                    sent.fetch_add(part.len() as u64, Ordering::Relaxed);
                    stream.write_all(format!("HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\n\r\n", part.len()).as_bytes()).await?;
                    stream.write_all(part).await?;
                }
                std::io::Result::Ok(())
            });
        }
    });
    Http::with(Arc::new(move |_, _| Box::pin(TcpStream::connect(at))), rustls::RootCertStore::empty())
}

async fn web(root: &Path, sent: Arc<AtomicU64>, damaged: bool) -> Http {
    slow_web(root, sent, damaged, Duration::ZERO, Default::default()).await
}

async fn online(http: Http, peers: Vec<SocketAddr>) -> Phone {
    let folder = tempfile::tempdir().unwrap();
    let config = Config { offline: false, http: Arc::new(http), peers, ..common::config(&folder) };
    Phone::start(folder.into(), config).await
}

#[tokio::test(flavor = "multi_thread")]
async fn web_seeds_alone_are_enough() {
    let demo = demo(&["http://files.example.org/items/"]);
    let (_session, _, folder) = someone(&demo, None).await;
    let sent = Arc::new(AtomicU64::new(0));
    let phone = online(web(folder.path(), sent.clone(), false).await, vec![]).await;
    phone.upload(&demo.bytes).await;
    phone.until(&demo.meta.hash, done).await;
    assert_files(&phone, &demo);
    let sent = sent.load(Ordering::Relaxed);
    assert!(sent < demo.meta.length * 11 / 10, "hardly anything is fetched twice: {sent}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slow_web_seed_is_asked_for_several_pieces_at_once() {
    let demo = demo(&["http://files.example.org/items/"]);
    let (_session, _, folder) = someone(&demo, None).await;
    let busy = Arc::new(AtomicU64::new(0));
    let phone = online(slow_web(folder.path(), Default::default(), false, Duration::from_millis(100), busy.clone()).await, vec![]).await;
    phone.upload(&demo.bytes).await;
    let half = phone.until(&demo.meta.hash, |t| t["progress"].as_f64().is_some_and(|p| p > 0.3)).await;
    assert_eq!((half["peers"].as_u64(), half["seeds"].as_u64()), (Some(1), Some(1)), "but it is still one place");
    phone.until(&demo.meta.hash, done).await;
    assert_files(&phone, &demo);
    let busy = busy.load(Ordering::Relaxed);
    assert!((5..=6).contains(&busy), "{busy} at once");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_damaged_web_seed_is_left_out_and_people_fill_the_gap() {
    let demo = demo(&["http://files.example.org/items/"]);
    let (_session, peer, folder) = someone(&demo, Some(200_000)).await;
    let phone = online(web(folder.path(), Default::default(), true).await, vec![peer]).await;
    phone.upload(&demo.bytes).await;
    phone.until(&demo.meta.hash, done).await;
    assert_files(&phone, &demo);
}

#[tokio::test(flavor = "multi_thread")]
async fn web_trackers_are_only_reached_through_the_guard() {
    // A tracker that is public by name, asked through our client, and gives a peer.
    let demo = demo(&[]);
    let (_session, peer, _keep) = someone(&demo, None).await;
    let asked = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let log = asked.clone();
    let http = Http::pretending(Arc::new(move |url| {
        log.lock().push(url.clone());
        let mut body = b"d8:intervali60e5:peers6:".to_vec();
        body.extend([127, 0, 0, 1]);
        body.extend(peer.port().to_be_bytes());
        body.push(b'e');
        (200, vec![], body)
    }));
    let phone = online(http, vec![]).await;
    let magnet = format!("magnet:?xt=urn:btih:{}&tr=https%3A%2F%2Ftracker.example.org%2Fannounce%3Fkey%3D1", demo.meta.hash);
    phone.send("POST", "/api/torrents", json!({ "magnet": magnet })).await;
    phone.until(&demo.meta.hash, done).await;
    assert_files(&phone, &demo);
    phone.app.engine.close().await; // saves the list
    let asked = asked.lock();
    let hash: String = (0..20).map(|i| format!("%{}", &demo.meta.hash[i * 2..i * 2 + 2])).collect();
    assert!(asked.iter().all(|u| u.as_str().starts_with("https://tracker.example.org/announce?key=1&")));
    assert!(asked[0].as_str().to_lowercase().contains("info_hash=") && !hash.is_empty());
    let saved = std::fs::read_to_string(phone.folder.path().join("data/state.json")).unwrap();
    assert!(!saved.contains("127.0.0.1"), "our own address is never saved: {saved}");
}

#[test]
fn the_resume_folder_uses_the_library_format() {
    // Compiles only while the library still remembers progress this way.
    let _ = SessionPersistenceConfig::Json { folder: None };
}
