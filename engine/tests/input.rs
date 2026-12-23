//! Everything that comes from strangers is checked.

mod common;

use common::{HASH, torrent};
use electromagnet::engine::{cover_index, main_kind, piece_map};
use electromagnet::meta::{File, Meta};
use electromagnet::storage;
use electromagnet::trackers::more_trackers;
use electromagnet::text::{disk_part, display_name, filter_trackers, filter_web_seeds, is_private_host, parse_magnet};

#[test]
fn private_and_local_hosts_are_recognised() {
    let private = [
        "localhost", "127.0.0.1", "10.1.2.3", "192.168.1.1", "172.20.0.1", "169.254.169.254", "100.64.1.1", "0.0.0.0", "::1", "[::1]", "fe80::1",
        "fd00::1", "::ffff:127.0.0.1", "[64:ff9b::a00:1]", "2002:7f00:1::", "router.local", "printer.lan", "2130706433", "0x7f000001", "0177.0.0.1", "127.1",
        "LOCALHOST.", "evil host", "",
    ];
    for host in private {
        assert!(is_private_host(host), "{host}");
    }
    for host in ["tracker.example.org", "8.8.8.8", "2606:4700::1111", "open.tracker.cl", "172.32.0.1", "64:ff9b::808:808", "1337x.example"] {
        assert!(!is_private_host(host), "{host}");
    }
}

#[test]
fn trackers_on_the_local_network_or_with_odd_schemes_are_dropped() {
    let list = [
        "udp://tracker.example.org:1337/announce",
        "http://192.168.1.1/admin?x=1",
        "http://localhost:8787/api/torrents",
        "http://[::1]/",
        "http://2130706433/",
        "http://0x7f.1/",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "http://user:pass@tracker.example.org/",
        "https://tracker.example.org",
        "udp://tracker.example.org:1337/announce",
    ];
    assert_eq!(filter_trackers(list), ["udp://tracker.example.org:1337/announce", "https://tracker.example.org/"]);
    assert_eq!(filter_web_seeds(["https://cdn.example.org/x", "udp://cdn.example.org", "http://10.0.0.1/"]), ["https://cdn.example.org/x"]);
}

#[test]
fn magnet_links_are_checked() {
    let magnet = parse_magnet(&format!(
        "magnet:?xt=urn:btih:{HASH}&dn=Hello&tr=udp%3A%2F%2Ftracker.example.org%3A1337&tr=http%3A%2F%2F192.168.0.1%2F&x.pe=10.0.0.2:6881&xs=http%3A%2F%2F127.0.0.1%2Fa.torrent"
    ))
    .unwrap();
    assert_eq!((magnet.hash.as_str(), magnet.name.as_deref()), (HASH, Some("Hello")));
    assert_eq!(magnet.trackers, ["udp://tracker.example.org:1337"]);
    assert!(!magnet.link().contains("10.0.0.2") && !magnet.link().contains("127.0.0.1"));
    assert_eq!(parse_magnet(&magnet.link()).unwrap(), magnet);
    assert_eq!(parse_magnet(&HASH.to_uppercase()).unwrap().hash, HASH);
    // The older way of writing the same hash.
    assert_eq!(parse_magnet("magnet:?xt=urn:btih:ZHQVOY7XELZD5GFCTXWN7LRUDOMNKMCW").unwrap().hash, HASH);

    let long = format!("magnet:?{}", "a".repeat(9000));
    let spaced = format!("magnet:?xt=urn:btih:{HASH}&dn=a b");
    for wrong in ["", "http://example.com/a.torrent", "/etc/passwd", "magnet:?dn=nohash", "magnet:?xt=urn:btih:zz", "é".repeat(20).as_str(), &long, &spaced] {
        assert!(parse_magnet(wrong).is_err(), "{wrong:.40}");
    }
}

#[test]
fn torrent_files_are_checked() {
    let good = Meta::read(&torrent("demo", &[(&["a.txt"], b"hello")], "", &[])).unwrap();
    assert_eq!((good.name.as_str(), good.files.len(), good.files[0].path.as_str()), ("demo", 1, "demo/a.txt"));
    assert_eq!(Meta::read(&good.to_bytes()).unwrap().hash, good.hash);
    assert_eq!(Meta::read(&good.bare()).unwrap().hash, good.hash);

    for path in [&["..", "..", "etc", "x"][..], &["a/../../x"], &["a\\..\\x"], &["/etc/passwd"]] {
        let error = Meta::read(&torrent("demo", &[(path, b"hello")], "", &[])).unwrap_err();
        assert!(error.message.contains("outside the downloads folder"), "{path:?}: {}", error.message);
    }
    for name in ["..", ".", "/", "../../x", ""] {
        if let Ok(meta) = Meta::read(&torrent(name, &[(&["x"], b"hello")], "", &[])) {
            assert!(meta.files.iter().all(|f| f.path.split('/').all(|part| !["", ".", ".."].contains(&part))), "{name}: {:?}", meta.files);
        }
    }
    let deep = [b"d4:info".to_vec(), vec![b'l'; 1_000_000]].concat();
    let huge = vec![b'd'; 11 * 1024 * 1024];
    for wrong in [&b""[..], &[1, 2, 3], b"d4:spam4:eggse", b"d", b"d4:infode", b"d99999999999:x", b"d4:info9999999:e", &deep, &huge] {
        assert!(Meta::read(wrong).is_err(), "{:?}", &wrong[..wrong.len().min(20)]);
    }
}

#[test]
fn addresses_inside_torrent_files_are_filtered() {
    let top = "8:announce23:http://192.168.0.1/post13:announce-listll27:udp://tracker.example.org:1el17:http://127.0.0.1/ee";
    let meta = Meta::read(&torrent("demo", &[(&["a.txt"], b"hello")], top, &["https://cdn.example.org/", "http://10.0.0.1/"]));
    let meta = meta.unwrap();
    assert_eq!(meta.trackers, ["udp://tracker.example.org:1"]);
    assert_eq!(meta.web_seeds, ["https://cdn.example.org/"]);
    let bare = String::from_utf8_lossy(&meta.bare()).into_owned();
    assert!(!bare.contains("192.168.0.1") && !bare.contains("cdn.example.org"));
    assert_eq!(Meta::read(&meta.to_bytes()).unwrap().trackers, meta.trackers);
}

#[test]
fn names_that_become_equal_on_disk_stay_apart() {
    let files: [(&[&str], &[u8]); 4] = [(&["a?.txt"], b"1"), (&["a.txt"], b"2"), (&["A.TXT"], b"3"), (&["b", "a.txt"], b"4")];
    let meta = Meta::read(&torrent("d", &files, "", &[])).unwrap();
    let paths: Vec<_> = meta.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["d/a.txt", "d/_a.txt", "d/__A.TXT", "d/b/a.txt"]);
}

#[test]
fn shown_names_lose_control_and_direction_characters() {
    assert_eq!(display_name("movie\u{202E}gpj.exe").unwrap(), "moviegpj.exe");
    assert_eq!(display_name("a\u{0}b\nc").unwrap(), "abc");
    assert_eq!(display_name("\u{202e} "), None);
    assert_eq!(display_name(&"é".repeat(1000)).unwrap().chars().count(), 300);
}

#[test]
fn names_on_disk_avoid_characters_android_and_windows_refuse() {
    assert_eq!(disk_part("Pixel Quest: What? A \"Game\""), "Pixel Quest What A Game");
    assert_eq!(disk_part("東京 été.mp3"), "東京 été.mp3");
    for (odd, plain) in [("..", "_"), ("???", "_"), ("a/../b", "a..b"), ("end. .", "end"), ("", "_"), ("a\u{0}b", "ab")] {
        assert_eq!(disk_part(odd), plain, "{odd}");
    }
    let long = disk_part(&format!("{}.mkv", "東".repeat(200)));
    assert!(long.len() <= 240 && long.ends_with("東.mkv"));
}

#[test]
fn nothing_outside_the_downloads_folder_is_touched() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().join("downloads");
    std::fs::create_dir_all(root.join("d/sub")).unwrap();
    for path in ["../x", "a/../../x", "/etc/passwd", ".", "", "a/./../.."] {
        assert!(storage::inside(&root, path).is_err(), "{path}");
    }
    for file in ["precious.txt", "downloads/d/sub/a", "downloads/d/keep"] {
        std::fs::write(folder.path().join(file), "x").unwrap();
    }
    let file = |path: &str| File { name: String::new(), path: path.into(), length: 1, original: vec![], padding: false };
    let place = storage::Place::Downloads(root.clone());
    assert!(place.open("../precious.txt", true).is_err());
    place.delete(&[file("../precious.txt"), file("d/sub/a"), file("missing")]);
    assert!(folder.path().join("precious.txt").exists() && root.join("d/keep").exists());
    assert!(!root.join("d/sub").exists(), "folders left empty are removed");
    place.delete(&[file("d/keep")]);
    assert!(!root.join("d").exists() && root.exists());
}

fn listed(name: &str, length: u64) -> File {
    File { name: name.into(), path: name.into(), length, original: vec![], padding: false }
}

#[test]
fn artwork_is_a_named_cover_or_the_only_picture_and_never_huge() {
    assert_eq!(cover_index(&[listed("a.mp4", 900), listed("screen1.jpg", 5), listed("Cover.jpg", 5)]), Some(2));
    assert_eq!(cover_index(&[listed("a.mp4", 900), listed("art.png", 5)]), Some(1));
    assert_eq!(cover_index(&[listed("1.jpg", 5), listed("frontier.jpg", 5)]), None);
    assert_eq!(cover_index(&[listed("cover.jpg", 50 * 1024 * 1024)]), None);
    assert_eq!(cover_index(&[listed("cover.svg", 5), listed("cover.html", 5)]), None);
    assert_eq!(cover_index(&[]), None);
}

#[test]
fn a_torrent_is_described_by_whatever_takes_up_most_of_it() {
    assert_eq!(main_kind(&[listed("film.mkv", 900), listed("cover.jpg", 5)]), "video");
    assert_eq!(main_kind(&[listed("01.mp3", 9), listed("02.mp3", 9), listed("clip.mp4", 10)]), "audio");
    assert_eq!(main_kind(&[listed("ubuntu.iso", 9)]), "disc");
    assert_eq!(main_kind(&[]), "other");
}

#[test]
fn the_piece_map_shows_which_parts_have_arrived() {
    assert_eq!(piece_map(8, 4, |i| i < 5), "9940");
    assert_eq!(piece_map(3, 72, |i| i < 5), "999");
    assert_eq!(piece_map(100, 1, |i| i == 0), "1"); // a little is never shown as nothing
    assert_eq!(piece_map(100, 1, |i| i > 0), "8"); // almost is never shown as complete
    assert_eq!(piece_map(5000, 72, |_| false), "0".repeat(72));
}

#[test]
fn private_torrents_are_only_mentioned_to_their_own_tracker() {
    let own = |n: usize| (0..n).map(|i| format!("https://t{i}.example.org/announce")).collect::<Vec<_>>();
    assert_eq!(more_trackers(&own(1), true).count(), 0);
    assert_eq!(more_trackers(&own(30), true).count(), 0);
    assert_eq!(more_trackers(&own(1), false).count(), 8);
    assert_eq!(more_trackers(&own(30), false).count(), 8, "its own may all be gone");
    let known: Vec<String> = more_trackers(&[], false).take(1).map(str::to_owned).collect();
    assert_eq!(more_trackers(&known, false).count(), 7, "none twice");
    let file = |end: &str| format!("d4:infod6:lengthi5e4:name1:x12:piece lengthi16384e6:pieces20:{}{end}ee", "x".repeat(20));
    assert!(Meta::read(file("7:privatei1e").as_bytes()).unwrap().private);
    assert!(!Meta::read(file("7:privatei0e").as_bytes()).unwrap().private);
    assert!(!Meta::read(file("").as_bytes()).unwrap().private);
}

#[test]
fn another_copy_gets_a_number() {
    let names = |list: &[&str], copy| {
        let files: Vec<_> = list.iter().map(|p| listed(p, 1)).collect();
        electromagnet::meta::numbered(&files, copy).into_iter().map(|f| f.path).collect::<Vec<_>>()
    };
    assert_eq!(names(&["Film/a.mp4", "Film/art/b.jpg"], 0), ["Film/a.mp4", "Film/art/b.jpg"]);
    assert_eq!(names(&["Film/a.mp4", "Film/art/b.jpg"], 1), ["Film (2)/a.mp4", "Film (2)/art/b.jpg"]);
    assert_eq!(names(&["film.1922.mp4", "README", ".hidden"], 2), ["film.1922 (3).mp4", "README (3)", ".hidden (3)"]);
}
