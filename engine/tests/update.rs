//! Installing the app over an iPhone version that still had the old engine.

mod common;

use common::{Phone, config, demo, done};
use serde_json::json;

#[tokio::test]
async fn the_list_and_the_files_of_the_old_engine_are_kept() {
    let demo = demo(&[]);
    let hash = &demo.meta.hash;
    let folder = tempfile::tempdir().unwrap();
    let write = |path: &str, bytes: &[u8]| {
        let path = folder.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    };
    // As it saved them, in every detail.
    let list = json!({
        "version": 1,
        "settings": { "downloadLimit": -1, "uploadLimit": 50_000 },
        "torrents": [{
            "infoHash": hash, "name": "Demo Film", "title": "My film", "addedAt": 1_766_000_000_000u64, "completedAt": 1_766_000_100_000u64,
            "paused": false, "magnet": format!("magnet:?xt=urn:btih:{hash}&dn=Demo%20Film"), "length": demo.meta.files.iter().map(|f| f.length).sum::<u64>(), "progress": 1,
        }],
    });
    write("data/state.json", &serde_json::to_vec_pretty(&list).unwrap());
    write("data/secret.json", json!({ "token": "old-key-old-key-old-key-old-key-" }).to_string().as_bytes());
    write(&format!("data/torrents/{hash}.torrent"), &demo.bytes);
    write("downloads/Demo Film/film.mp4", &demo.film);
    write("downloads/Demo Film/art/cover.jpg", &demo.cover);
    write("downloads/Demo Film/empty.txt", b"");
    write("downloads/Demo Film/notes a.txt", &demo.notes);

    // Nobody is there to download from, so it has to be satisfied with what it finds.
    let offline = config(&folder);
    let phone = Phone::start(folder.into(), offline).await;
    let torrent = phone.until(hash, done).await;
    assert_eq!((&torrent["name"], &torrent["progress"], &torrent["addedAt"]), (&json!("My film"), &json!(1.0), &json!(1_766_000_000_000u64)));
    assert_eq!(phone.get("/api/settings").await.json()["uploadLimit"], 50_000);
    assert_eq!(std::fs::read_dir(phone.file("")).unwrap().count(), 1, "no second copy");
    assert!(std::fs::read(phone.file("Demo Film/film.mp4")).unwrap() == demo.film);
}
