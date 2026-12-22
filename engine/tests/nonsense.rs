//! Broken and hostile input of every kind may be refused, but must never crash
//! the engine, keep it busy, or lead to a file outside the downloads folder.

mod common;

use std::time::{Duration, Instant};

use common::{Phone, noise, torrent};
use electromagnet::http::Http;
use electromagnet::meta::Meta;
use electromagnet::sources::parse_feed;
use electromagnet::storage::inside;
use electromagnet::text::{disk_part, display_name, parse_magnet};
use futures::StreamExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use url::Url;

/// The same changes every time: bytes replaced, removed, repeated or cut off,
/// and pieces that mean something slipped in.
fn broken(good: &[u8], seed: u64) -> Vec<u8> {
    const PIECES: [&[u8]; 14] = [
        b"..", b"/", b"\\", b"\0", b"-1", b"99999999999999999999:", b"i-9223372036854775808e", b"llllllll", b"dddddddd", b"e", b"\xff\xfe", b"%2e%2e%2f",
        b"<item>", "\u{202e}é".as_bytes(),
    ];
    let mut bytes = good.to_vec();
    let mut dice = noise(64, seed).into_iter().map(usize::from).cycle();
    let mut roll = |below: usize| (dice.next().unwrap() * 65536 + dice.next().unwrap() * 256 + dice.next().unwrap()) % below.max(1);
    for _ in 0..=roll(6) {
        let at = roll(bytes.len());
        match roll(5) {
            0 if !bytes.is_empty() => bytes[at] = roll(256) as u8,
            1 => bytes.truncate(at),
            2 => drop(bytes.drain(at..(at + roll(20)).min(bytes.len()))),
            3 => {
                let copy = bytes[at..(at + roll(40)).min(bytes.len())].to_vec();
                bytes.splice(at..at, copy);
            }
            _ => drop(bytes.splice(at..at, PIECES[roll(PIECES.len())].iter().copied())),
        }
    }
    bytes
}

fn assert_stays_inside(meta: &Meta) {
    let root = std::path::Path::new("/downloads");
    for file in meta.files.iter().filter(|f| !f.padding) {
        let path = inside(root, &file.path).unwrap_or_else(|_| panic!("{:?}", file.path));
        assert!(path.starts_with(root) && path != root);
    }
}

#[test]
fn torrent_files() {
    let good = torrent("Demo", &[(&["a", "film.mp4"], &noise(70_000, 1)), (&["b.txt"], b"hello")], "8:announce20:http://a.example.org", &["http://b.example.org/"]);
    let mut accepted = 0;
    for seed in 0..20_000 {
        if let Ok(meta) = Meta::read(&broken(&good, seed)) {
            accepted += 1;
            assert_stays_inside(&meta);
            let again = Meta::read(&meta.to_bytes()).unwrap();
            assert_eq!((again.hash, again.files.len()), (meta.hash, meta.files.len()));
        }
    }
    assert!(accepted > 100, "the changes are small enough to matter: {accepted}");
    // Sizes that would overflow, alone or added up.
    let huge = |sizes: &[&str]| {
        let files: String = sizes.iter().enumerate().map(|(i, n)| format!("d6:lengthi{n}e4:pathl3:{i:03}ee")).collect();
        format!("d4:infod5:filesl{files}e4:name1:x12:piece lengthi16384e6:pieces20:{}ee", "x".repeat(20))
    };
    for sizes in [&["99999999999999999999"][..], &["18446744073709551615", "2"], &["999999999999999999"; 40], &["-5"]] {
        assert!(Meta::read(huge(sizes).as_bytes()).is_err(), "{sizes:?}");
    }
    assert!(Meta::read(huge(&["5", "7"]).as_bytes()).is_ok());
    // Nested so deeply that following it blindly would use up the memory set aside for it.
    for open in ["l", "d1:a"] {
        assert!(Meta::read(open.repeat(500_000).as_bytes()).is_err());
        assert!(Meta::read(format!("d4:info{}", open.repeat(500_000)).as_bytes()).is_err());
    }
}

#[test]
fn links_names_and_feeds() {
    let magnet = b"magnet:?xt=urn:btih:c9e15763f722f23e98a29decdfae341b98d53056&dn=Some+Film&tr=https%3A%2F%2Ft.example.org%2Fa&ws=https://w.example.org/";
    let feed = br#"<?xml version="1.0"?><rss><channel><title>A &amp; B</title><item><title><![CDATA[Film]]></title><enclosure url="/x.torrent" length="5"/></item></channel></rss>"#;
    let base = Url::parse("https://site.example.org/feed").unwrap();
    for seed in 0..20_000 {
        let text = String::from_utf8_lossy(&broken(magnet, seed)).into_owned();
        if let Ok(found) = parse_magnet(&text) {
            parse_magnet(&found.link()).unwrap();
        }
        let part = disk_part(&text);
        assert!(!part.is_empty() && part != "." && part != ".." && !part.contains(['/', '\\', '\0']), "{part:?}");
        display_name(&text);
        for item in parse_feed(&String::from_utf8_lossy(&broken(feed, seed)), &base).1 {
            let _ = format!("{item:?}");
        }
    }
    // Input made to take long: the time must grow with the length, not faster.
    let begin = Instant::now();
    for piece in ["<item>", "<item", "<![CDATA[", "<title>", "&amp;", "<enclosure url=\"", "<item><title>a", "="] {
        parse_feed(&piece.repeat(1_000_000 / piece.len()), &base);
    }
    assert!(begin.elapsed() < Duration::from_secs(20), "{:?}", begin.elapsed());
}

#[tokio::test(flavor = "multi_thread")]
async fn requests() {
    let phone = Phone::new(Http::default()).await;
    let good = format!("POST /api/torrents HTTP/1.1\r\nHost: {}\r\nCookie: {}\r\nX-Electromagnet: 1\r\nContent-Type: application/json\r\nContent-Length: 15\r\n\r\n{{\"magnet\":\"x\"}}\n", phone.at, phone.cookie);
    let tries = (0..600).map(|seed| {
        let (at, bytes) = (phone.at, broken(good.as_bytes(), seed));
        async move {
            let mut stream = TcpStream::connect(at).await.unwrap();
            let _ = stream.write_all(&bytes).await;
            let _ = stream.shutdown().await;
            let mut answer = Vec::new();
            let _ = tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut answer)).await;
            assert!(!answer.starts_with(b"HTTP/1.1 5"), "{}", String::from_utf8_lossy(&answer));
        }
    });
    futures::stream::iter(tries).buffer_unordered(50).collect::<Vec<()>>().await;
    assert_eq!(phone.get("/api/torrents").await.status, 200);
}
