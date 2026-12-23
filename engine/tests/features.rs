//! Everything you can do with a torrent besides downloading it, tried on real transfers.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{Phone, config, demo, done, noise, phone_with_peer, request, someone, with_peer};
use electromagnet::http::Http;
use electromagnet::meta::Meta;
use electromagnet::server::Config;
use serde_json::{Value, json};

async fn post(phone: &Phone, path: &str, body: Value) -> common::Answer {
    phone.send("POST", path, body).await
}

fn is(status: &'static str) -> impl Fn(&Value) -> bool {
    move |t| t["status"] == status
}

#[tokio::test(flavor = "multi_thread")]
async fn files_can_be_chosen_before_and_after() {
    let demo = demo(&[]);
    let (_session, peer, _keep) = someone(&demo, None).await;
    let phone = phone_with_peer(peer).await;
    let hash = demo.meta.hash.as_str();
    let at = format!("/api/torrents/{hash}");
    // From a magnet link: it finds out what is in there, then waits.
    let added = post(&phone, "/api/torrents?choose=1", json!({ "magnet": format!("magnet:?xt=urn:btih:{hash}") })).await;
    assert_eq!(added.status, 201);
    let there = phone.until(hash, is("choosing")).await;
    assert_eq!(there["files"].as_array().unwrap().len(), 4);
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(!phone.file("Demo Film").exists(), "nothing is saved yet");

    assert_eq!(post(&phone, &format!("{at}/files"), json!({ "wanted": [] })).await.status, 400);
    assert_eq!(post(&phone, &format!("{at}/files"), json!({ "wanted": [99, "x", -1] })).await.status, 400);
    assert_eq!(post(&phone, &format!("{at}/files"), json!({ "wanted": [1] })).await.status, 200);
    let there = phone.until(hash, done).await;
    assert_eq!((there["length"].as_u64(), there["progress"].as_f64()), (Some(50_000), Some(1.0)), "the size of what is wanted");
    assert_eq!((there["files"][0]["wanted"].as_bool(), there["files"][1]["wanted"].as_bool()), (Some(false), Some(true)));
    assert!(std::fs::read(phone.file("Demo Film/art/cover.jpg")).unwrap() == demo.cover);
    assert!(!phone.file("Demo Film/notes a.txt").exists() || std::fs::metadata(phone.file("Demo Film/notes a.txt")).unwrap().len() <= 10);

    // It is remembered, and the rest can still be fetched later.
    phone.app.engine.close().await;
    let phone = Phone::start(phone.folder.clone(), with_peer(&phone.folder, peer)).await;
    assert_eq!(phone.until(hash, done).await["length"], 50_000);
    post(&phone, &format!("{at}/files"), json!({ "wanted": [0, 1, 2, 3] })).await;
    let there = phone.until(hash, |t| done(t) && t["length"].as_u64() == Some(demo.meta.length)).await;
    assert_eq!(there["files"][0]["wanted"], true);
    assert!(std::fs::read(phone.file("Demo Film/film.mp4")).unwrap() == demo.film);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_queue_lets_only_so_many_download() {
    let (a, b, c) = (demo(&[]), demo(&[]), demo(&[]));
    let (_one, peer, _keep) = someone(&a, Some(400_000)).await;
    let phone = phone_with_peer(peer).await;
    post(&phone, "/api/settings", json!({ "atOnce": 1 })).await;
    for demo in [&a, &b, &c] {
        phone.upload(&demo.bytes).await;
    }
    phone.until(&a.meta.hash, is("downloading")).await;
    for demo in [&b, &c] {
        assert_eq!(phone.until(&demo.meta.hash, is("waiting")).await["waitingFor"], "turn");
    }
    // The last one goes first: the present one steps back and keeps what it has.
    phone.until(&a.meta.hash, |t| t["progress"].as_f64() > Some(0.1)).await;
    post(&phone, &format!("/api/torrents/{}/first", c.meta.hash), json!({})).await;
    phone.until(&c.meta.hash, is("downloading")).await;
    let waits = phone.until(&a.meta.hash, is("waiting")).await;
    assert!(waits["progress"].as_f64() > Some(0.1));
    // A paused one doesn't take up a turn, and without a limit all may go.
    post(&phone, &format!("/api/torrents/{}/pause", c.meta.hash), json!({})).await;
    phone.until(&a.meta.hash, is("downloading")).await;
    post(&phone, "/api/settings", json!({ "atOnce": 0 })).await;
    phone.until(&b.meta.hash, is("downloading")).await;
    phone.until(&a.meta.hash, done).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn everything_waits_while_the_phone_says_so() {
    let demo = demo(&[]);
    let (_session, peer, _keep) = someone(&demo, Some(400_000)).await;
    let phone = phone_with_peer(peer).await;
    let hash = demo.meta.hash.as_str();
    phone.app.engine.hold("wifi");
    phone.upload(&demo.bytes).await;
    assert_eq!(phone.until(hash, is("waiting")).await["waitingFor"], "wifi");
    let status = phone.app.engine.status();
    assert_eq!((status["downloading"].as_u64(), status["waiting"].as_u64(), status["held"].as_str()), (Some(0), Some(1), Some("wifi")));
    phone.app.engine.hold("");
    phone.until(hash, |t| t["progress"].as_f64() > Some(0.1)).await;

    // The network goes away in the middle. Nothing more may arrive.
    phone.app.engine.hold("vpn");
    phone.until(hash, is("waiting")).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    let before = phone.get("/api/settings").await.json()["totalDown"].clone();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(phone.get("/api/settings").await.json()["totalDown"], before);
    phone.app.engine.hold("nonsense");
    phone.until(hash, is("downloading")).await;

    // "Pause everything" is separate, and remembered.
    post(&phone, "/api/settings", json!({ "allPaused": true })).await;
    assert_eq!(phone.until(hash, is("waiting")).await["waitingFor"], "all");
    phone.app.engine.close().await;
    let phone = Phone::start(phone.folder.clone(), with_peer(&phone.folder, peer)).await;
    assert_eq!(phone.until(hash, is("waiting")).await["waitingFor"], "all");
    phone.app.engine.pause_all(false);
    phone.until(hash, done).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn max_seeds_can_be_switched_while_downloading() {
    let demo = demo(&[]);
    let (_session, peer, _keep) = someone(&demo, Some(400_000)).await;
    let phone = phone_with_peer(peer).await;
    let hash = demo.meta.hash.as_str();
    phone.upload(&demo.bytes).await;
    let before = phone.until(hash, |t| t["progress"].as_f64() > Some(0.2)).await["progress"].as_f64().unwrap();
    let on = post(&phone, "/api/settings", json!({ "maxSeeds": true, "direct": true })).await.json();
    assert_eq!((on["maxSeeds"].as_bool(), on["direct"].as_bool(), on["vpn"].is_null()), (Some(true), Some(true), true));
    tokio::time::sleep(Duration::from_millis(1200)).await;
    let after = phone.until(hash, is("downloading")).await["progress"].as_f64().unwrap();
    assert!(after > before - 0.05, "{before} {after}");
    phone.app.engine.vpn(true);
    assert_eq!(phone.app.engine.status()["vpn"], true);
    let off = post(&phone, "/api/settings", json!({ "maxSeeds": false })).await.json();
    assert_eq!((off["maxSeeds"].as_bool(), off["direct"].as_bool()), (Some(false), Some(false)));
    phone.until(hash, done).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn seeding_stops_by_the_rules() {
    let demo = demo(&[]);
    let (_session, peer, _keep) = someone(&demo, None).await;
    let phone = phone_with_peer(peer).await;
    let hash = demo.meta.hash.as_str();
    post(&phone, "/api/settings", json!({ "seedRatio": 0 })).await;
    phone.upload(&demo.bytes).await;
    let there = phone.until(hash, is("paused")).await;
    assert_eq!(there["progress"], 1.0, "complete, and no longer shared");
    let settings = phone.get("/api/settings").await.json();
    assert!(settings["totalDown"].as_u64() >= Some(demo.meta.length), "{settings}");
}

#[tokio::test(flavor = "multi_thread")]
async fn one_torrent_can_have_its_own_limit() {
    let demo = demo(&[]);
    let (_session, peer, _keep) = someone(&demo, Some(1_000_000)).await;
    let phone = phone_with_peer(peer).await;
    let hash = demo.meta.hash.as_str();
    phone.upload(&demo.bytes).await;
    phone.until(hash, |t| t["progress"].as_f64() > Some(0.15)).await;
    let set = post(&phone, &format!("/api/torrents/{hash}/limits"), json!({ "downloadLimit": 100_000 })).await;
    assert_eq!(set.status, 200);
    let there = phone.until(hash, is("downloading")).await;
    assert_eq!(there["downloadLimit"], 100_000);
    assert!(there["progress"].as_f64() > Some(0.1), "it keeps what it had");
    // It moves all the time, not only when another piece is complete.
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..30 {
        seen.insert(phone.get(&format!("/api/torrents/{hash}")).await.json()["downloaded"].as_u64().unwrap());
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(seen.iter().any(|n| !n.is_multiple_of(common::PIECE as u64) && !(demo.meta.length - n).is_multiple_of(common::PIECE as u64)), "{seen:?}");
    let measure = async || phone.get(&format!("/api/torrents/{hash}")).await.json()["downloaded"].as_u64().unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    let before = measure().await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    let moved = measure().await - before;
    assert!((50_000..=600_000).contains(&moved), "{moved} in three seconds");
    post(&phone, &format!("/api/torrents/{hash}/limits"), json!({})).await;
    phone.until(hash, done).await;
    assert!(std::fs::read(phone.file("Demo Film/film.mp4")).unwrap() == demo.film);
}

#[tokio::test(flavor = "multi_thread")]
async fn damage_is_found_and_repaired() {
    let demo = demo(&[]);
    let (_session, peer, _keep) = someone(&demo, None).await;
    let phone = phone_with_peer(peer).await;
    let hash = demo.meta.hash.as_str();
    phone.upload(&demo.bytes).await;
    phone.until(hash, done).await;
    let mut film = demo.film.clone();
    film[1_500_000..1_600_000].fill(7);
    std::fs::write(phone.file("Demo Film/film.mp4"), film).unwrap();
    post(&phone, &format!("/api/torrents/{hash}/recheck"), json!({})).await;
    phone.until(hash, done).await;
    assert!(std::fs::read(phone.file("Demo Film/film.mp4")).unwrap() == demo.film);
}

#[tokio::test(flavor = "multi_thread")]
async fn details_say_who_is_there_and_can_be_changed() {
    let demo = demo(&[]);
    let (_session, peer, _keep) = someone(&demo, Some(300_000)).await;
    let phone = phone_with_peer(peer).await;
    let hash = demo.meta.hash.as_str();
    let at = format!("/api/torrents/{hash}");
    phone.upload(&demo.bytes).await;
    phone.until(hash, |t| t["progress"].as_f64() > Some(0.05)).await;
    let peers = phone.get(&format!("{at}/peers")).await.json();
    assert_eq!((peers["peers"].as_array().unwrap().len(), peers["peers"][0]["address"].as_str()), (1, Some(peer.to_string().as_str())));
    assert!(peers["peers"][0]["down"].as_u64() > Some(0));

    let more = "udp://tracker.example.org:80/announce\nhttps://t.example.org/a\njavascript:alert(1) http://192.168.1.1/a";
    let trackers = post(&phone, &format!("{at}/trackers"), json!({ "trackers": more })).await.json();
    let own: Vec<_> = trackers["trackers"].as_array().unwrap().iter().filter(|t| t["own"] == true).map(|t| t["address"].as_str().unwrap()).collect();
    assert_eq!(own, ["udp://tracker.example.org:80/announce", "https://t.example.org/a"]);
    assert_eq!(post(&phone, &format!("{at}/trackers"), json!({ "trackers": "http://10.0.0.1/" })).await.status, 400);
    assert_eq!(post(&phone, &format!("{at}/announce"), json!({})).await.status, 200);

    assert_eq!(post(&phone, &format!("{at}/name"), json!({ "name": "My \u{202e}film\n" })).await.json()["name"], "My film");
    let shared = phone.get(&format!("{at}/torrent")).await;
    assert!(shared.header("content-disposition").contains("My film.torrent"), "{}", shared.head);
    let meta = Meta::read(&shared.body).unwrap();
    assert_eq!((meta.hash.as_str(), meta.trackers.len()), (hash, 2));
    phone.until(hash, done).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn files_can_move_to_another_folder() {
    let demo = demo(&[]);
    let (_session, peer, _keep) = someone(&demo, Some(1_500_000)).await;
    let outside = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let config = Config { picker: Some(Arc::new(common::Card::new(outside.path()))), ..with_peer(&folder, peer) };
    let phone = Phone::start(folder.into(), config).await;
    let hash = demo.meta.hash.as_str();
    let at = format!("/api/torrents/{hash}");
    phone.upload(&demo.bytes).await;
    phone.until(hash, |t| t["progress"].as_f64() > Some(0.2)).await;
    assert_eq!(post(&phone, &format!("{at}/move"), json!({})).await.status, 409, "it is there already");
    // Something else has that name in the new folder.
    std::fs::create_dir_all(outside.path().join("Demo Film")).unwrap();
    std::fs::write(outside.path().join("Demo Film/film.mp4"), noise(70_000, 5)).unwrap();
    phone.app.engine.choose_folder("card", "Memory card");
    assert_eq!(post(&phone, &format!("{at}/move"), json!({})).await.json()["status"], "moving");
    let there = phone.until(hash, |t| t["status"] == "downloading" || done(t)).await;
    assert_eq!((there["folder"].as_str(), there["files"][0]["path"].as_str()), (Some("card"), Some("Demo Film (2)/film.mp4")));
    assert!(there["progress"].as_f64() > Some(0.15), "it goes on from there: {there}");
    phone.until(hash, done).await;
    assert!(std::fs::read(outside.path().join("Demo Film (2)/film.mp4")).unwrap() == demo.film);
    assert_eq!(std::fs::metadata(outside.path().join("Demo Film/film.mp4")).unwrap().len(), 70_000);
    assert!(!phone.file("Demo Film").exists(), "nothing is left behind");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_becomes_a_torrent_that_others_can_download() {
    let folder = tempfile::tempdir().unwrap();
    let config = Config { offline: false, ..config(&folder) };
    let phone = Phone::start(folder.into(), config).await;
    let film = noise(3_000_000, 42);
    let send = async |name: &str, body: &[u8]| {
        let headers = [("Cookie", phone.cookie.as_str()), ("X-Electromagnet", "1"), ("Content-Type", "application/octet-stream")];
        request(phone.at, "POST", &format!("/api/create?name={name}"), &headers, body).await
    };
    let made = send("holiday%20film.mp4", &film).await;
    assert_eq!(made.status, 201, "{}", made.json());
    let hash = made.json()["infoHash"].as_str().unwrap().to_owned();
    let there = phone.until(&hash, done).await;
    assert_eq!((there["name"].as_str(), there["progress"].as_f64()), (Some("holiday film.mp4"), Some(1.0)));
    assert!(std::fs::read(phone.file("holiday film.mp4")).unwrap() == film);
    // The same name again must not replace the first one, and names can't lead elsewhere.
    let other = send("holiday%20film.mp4", &film[..100_000]).await.json();
    assert_eq!(other["name"], "holiday film (2).mp4");
    assert!(std::fs::read(phone.file("holiday film.mp4")).unwrap() == film);
    assert_eq!(send("..%2F..%2Fevil.txt", b"x").await.status, 201);
    assert!(!phone.folder.path().join("evil.txt").exists());
    assert_eq!(send("empty", b"").await.status, 400);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_list_can_be_saved_and_put_back() {
    let phone = Phone::new(Http::default()).await;
    for n in 1..=3 {
        post(&phone, "/api/torrents", json!({ "magnet": format!("magnet:?xt=urn:btih:{}&dn=Film+{n}", format!("{n:x}").repeat(40)) })).await;
    }
    post(&phone, &format!("/api/torrents/{}/pause", "2".repeat(40)), json!({})).await;
    post(&phone, &format!("/api/torrents/{}/name", "3".repeat(40)), json!({ "name": "Third" })).await;
    let backup = phone.get("/api/backup").await;
    assert!(backup.header("content-disposition").starts_with("attachment"));
    let new = Phone::new(Http::default()).await;
    assert_eq!(post(&new, "/api/backup", backup.json()).await.json()["added"], 3);
    assert_eq!(post(&new, "/api/backup", backup.json()).await.json()["added"], 0, "none twice");
    let list = new.get("/api/torrents").await.json();
    let named = |name: &str| list["torrents"].as_array().unwrap().iter().find(|t| t["name"] == name).cloned().unwrap();
    assert_eq!((named("Film 2")["status"].as_str(), named("Third")["status"].as_str()), (Some("paused"), Some("metadata")));
    for wrong in [json!({}), json!([]), json!({ "electromagnet": 1, "torrents": [{ "magnet": "file:///etc/passwd" }, 5] })] {
        assert_ne!(post(&new, "/api/backup", wrong).await.json()["added"], 1);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn links_to_torrent_files_work_and_sources_can_be_followed() {
    let (first, second, third) = (demo(&[]), demo(&[]), demo(&[]));
    let feed = Arc::new(parking_lot::Mutex::new(vec![("Weekly Film 1", "a")]));
    let (list, a, b, c) = (feed.clone(), first.bytes.clone(), second.bytes.clone(), third.bytes.clone());
    let phone = Phone::new(Http::pretending(Arc::new(move |url| match url.path() {
        "/a.torrent" => (200, vec![], a.clone()),
        "/b.torrent" => (200, vec![], b.clone()),
        "/c.torrent" => (200, vec![], c.clone()),
        "/feed" => {
            let items: String = list.lock().iter().map(|(title, file)| format!("<item><title>{title}</title><link>https://site.example.org/{file}.torrent</link></item>")).collect();
            (200, vec![], format!("<rss><channel><title>Site</title>{items}</channel></rss>").into_bytes())
        }
        _ => (200, vec![], b"<html>".to_vec()),
    }))).await;
    let count = async || phone.get("/api/torrents").await.json()["torrents"].as_array().unwrap().len();
    assert_eq!(post(&phone, "/api/torrents", json!({ "magnet": "https://site.example.org/page" })).await.status, 400);
    assert_eq!(post(&phone, "/api/torrents", json!({ "magnet": "https://192.168.1.1/a.torrent" })).await.status, 400);
    assert_eq!(post(&phone, "/api/torrents", json!({ "magnet": "https://site.example.org/a.torrent" })).await.json()["infoHash"], first.meta.hash.as_str());

    let source = post(&phone, "/api/sources", json!({ "url": "https://site.example.org/feed" })).await.json();
    let followed = post(&phone, &format!("/api/sources/{}", source["id"].as_str().unwrap()), json!({ "words": "weekly, FILM" })).await.json();
    assert_eq!(followed["follow"], "weekly film");
    phone.app.look_for_news().await;
    assert_eq!(count().await, 1, "what was there before isn't added");
    feed.lock().extend([("Weekly Film 2", "b"), ("Something else", "c")]);
    phone.app.engine.hold("wifi");
    phone.app.look_for_news().await;
    assert_eq!(count().await, 1, "not without Wi-Fi");
    phone.app.engine.hold("");
    phone.app.look_for_news().await;
    phone.app.look_for_news().await;
    assert_eq!(count().await, 2);
    assert_eq!(phone.get(&format!("/api/torrents/{}", second.meta.hash)).await.status, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_you_do_is_saved_before_the_answer() {
    // The phone may close the app right after a tap.
    let phone = Phone::new(Http::default()).await;
    let list = || std::fs::read_to_string(phone.folder.path().join("data/state.json")).unwrap_or_default();
    let hash = "a".repeat(40);
    post(&phone, "/api/torrents", json!({ "magnet": format!("magnet:?xt=urn:btih:{hash}") })).await;
    assert!(list().contains(&hash));
    post(&phone, &format!("/api/torrents/{hash}/pause"), json!({})).await;
    assert!(list().contains(r#""paused": true"#));
    post(&phone, "/api/settings", json!({ "atOnce": 3 })).await;
    assert!(list().contains(r#""atOnce": 3"#));
    phone.send("DELETE", &format!("/api/torrents/{hash}"), json!({})).await;
    assert!(!list().contains(&hash));
}
