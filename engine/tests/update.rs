//! A list saved by beta 4 has to open in this version with nothing lost.
//!
//! `data/beta-4` was written by the engine of beta 4 itself: this file was put next to
//! its own tests, and `save_a_list` was run there.

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::{Card, Phone, config, noise, torrent};
use electromagnet::server::Config;
use serde_json::{Value, json};
use tempfile::TempDir;

/// Three torrents: one complete, one paused halfway, and one in a folder of the owner's.
fn lists() -> [(&'static str, Vec<u8>, Vec<u8>); 3] {
    [("Complete", 200_000), ("Halfway", 400_000), ("On the card", 120_000)].map(|(name, length)| {
        let film = noise(length, length as u64);
        let extra = noise(40_000, 9);
        (name, torrent(name, &[(&["film.mp4"], &film), (&["extra.bin"], &extra)], "", &[]), film)
    })
}

async fn open(folder: &Arc<TempDir>, card: &Path) -> Phone {
    let config = Config { picker: Some(Arc::new(Card::new(card))), ..config(folder) };
    Phone::start(folder.clone(), config).await
}

/// The files as they are on the phone. Halfway: the first half of its film.
fn put_files(folder: &TempDir, card: &Path) {
    for (name, _, film) in lists() {
        let to = if name == "On the card" { card.join(name) } else { folder.path().join("downloads").join(name) };
        std::fs::create_dir_all(&to).unwrap();
        let part = if name == "Halfway" { film.len() / 2 } else { film.len() };
        std::fs::write(to.join("film.mp4"), &film[..part]).unwrap();
        if name != "Halfway" {
            std::fs::write(to.join("extra.bin"), noise(40_000, 9)).unwrap();
        }
    }
}

/// What the owner sees and has set, by name of the torrent. Leaves out what changes by the second.
async fn seen(phone: &Phone) -> BTreeMap<String, Value> {
    let mut all = BTreeMap::from([("settings".to_owned(), phone.get("/api/settings").await.json())]);
    all.get_mut("settings").unwrap().as_object_mut().unwrap().retain(|k, _| k != "freeSpace");
    if all["settings"]["ownFolder"] != true {
        // The normal folder is somewhere else in every test.
        all.get_mut("settings").unwrap()["downloadDir"] = json!("");
    }
    for t in phone.get("/api/torrents").await.json()["torrents"].as_array().unwrap() {
        let hash = t["infoHash"].as_str().unwrap();
        let there = phone.get(&format!("/api/torrents/{hash}")).await.json();
        let keep = ["infoHash", "name", "torrentName", "status", "length", "progress", "downloaded", "folder", "order", "downloadLimit", "uploadLimit", "addedAt", "completedAt", "magnet", "files", "kind", "fileCount", "pieceCount"];
        let mut kept = json!({});
        keep.iter().for_each(|k| kept[*k] = there[*k].clone());
        let addresses = phone.get(&format!("/api/torrents/{hash}/trackers")).await.json()["trackers"].as_array().unwrap().iter().filter(|t| t["own"] == true).map(|t| t["address"].clone()).collect::<Vec<_>>();
        kept["trackers"] = json!(addresses);
        all.insert(there["torrentName"].as_str().unwrap().to_owned(), kept);
    }
    all
}

async fn rested(phone: &Phone, hashes: &[String]) {
    for hash in hashes {
        phone.until(hash, |t| !matches!(t["status"].as_str(), Some("checking" | "metadata" | "error"))).await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "only to save a list with an older version"]
async fn save_a_list() {
    let to = PathBuf::from(std::env::var("SAVE_TO").unwrap());
    let (folder, card) = (Arc::new(TempDir::new().unwrap()), TempDir::new().unwrap());
    put_files(&folder, card.path());
    let phone = open(&folder, card.path()).await;
    let mut hashes = Vec::new();
    for (name, file, _) in lists() {
        if name == "On the card" {
            phone.app.engine.choose_folder("card", "Memory card/Films");
        }
        let added = phone.upload(&file).await;
        assert_eq!(added.status, 201, "{}", added.json());
        hashes.push(added.json()["infoHash"].as_str().unwrap().to_owned());
    }
    rested(&phone, &hashes).await;
    let post = async |path: String, body: Value| assert_eq!(phone.send("POST", &path, body.clone()).await.status, 200, "{path} {body}");
    let half = format!("/api/torrents/{}", hashes[1]);
    post(format!("{half}/files"), json!({ "wanted": [0] })).await;
    post(format!("{half}/name"), json!({ "name": "My own name" })).await;
    post(format!("{half}/limits"), json!({ "downloadLimit": 300_000, "uploadLimit": 50_000 })).await;
    post(format!("{half}/trackers"), json!({ "trackers": "udp://tracker.example.org:80/announce" })).await;
    post(format!("{half}/pause"), json!({})).await;
    post(
        "/api/settings".into(),
        json!({ "downloadLimit": 2_000_000, "uploadLimit": 100_000, "night": true, "nightFrom": 1380, "nightTo": 420, "nightDown": 500_000, "nightUp": -1,
                "atOnce": 3, "seedRatio": 2, "seedMinutes": 1440, "wifiOnly": true, "vpnOnly": false, "chargingOnly": false, "batterySaver": true }),
    )
    .await;
    rested(&phone, &hashes).await;
    std::fs::create_dir_all(&to).unwrap();
    std::fs::write(to.join("seen.json"), serde_json::to_vec_pretty(&json!(seen(&phone).await)).unwrap()).unwrap();
    phone.app.engine.close().await;
    for part in ["state.json", "torrents", "resume"] {
        let from = folder.path().join("data").join(part);
        if from.is_dir() {
            std::fs::create_dir_all(to.join(part)).unwrap();
            for file in std::fs::read_dir(from).unwrap().map(|f| f.unwrap()) {
                std::fs::copy(file.path(), to.join(part).join(file.file_name())).unwrap();
            }
        } else {
            std::fs::copy(from, to.join(part)).unwrap();
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_list_of_beta_4_opens_with_nothing_lost() {
    let saved = Path::new("tests/data/beta-4");
    let before: BTreeMap<String, Value> = serde_json::from_slice(&std::fs::read(saved.join("seen.json")).unwrap()).unwrap();
    let (folder, card) = (Arc::new(TempDir::new().unwrap()), TempDir::new().unwrap());
    put_files(&folder, card.path());
    let data = folder.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::copy(saved.join("state.json"), data.join("state.json")).unwrap();
    for part in ["torrents", "resume"] {
        std::fs::create_dir_all(data.join(part)).unwrap();
        for file in std::fs::read_dir(saved.join(part)).unwrap().map(|f| f.unwrap()) {
            std::fs::copy(file.path(), data.join(part).join(file.file_name())).unwrap();
        }
    }

    let phone = open(&folder, card.path()).await;
    let hashes: Vec<String> = before.iter().filter(|(name, _)| *name != "settings").map(|(_, t)| t["infoHash"].as_str().unwrap().to_owned()).collect();
    assert_eq!(hashes.len(), 3);
    rested(&phone, &hashes).await;
    let after = seen(&phone).await;
    for (name, then) in &before {
        for (what, value) in then.as_object().unwrap() {
            assert_eq!(&after[name][what], value, "{name}: {what}");
        }
    }
    assert_eq!(after.len(), before.len());
    let half = &after["Halfway"];
    assert_eq!((half["status"].as_str(), half["name"].as_str()), (Some("paused"), Some("My own name")));
    assert_eq!((after["On the card"]["folder"].as_str(), after["settings"]["downloadDir"].as_str()), (Some("card"), Some("Memory card/Films")));
    assert_eq!(after["settings"]["maxSeeds"], false, "never on before the owner has decided");
}
