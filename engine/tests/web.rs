//! Search, sources, and the guarded web client.

mod common;

use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{Phone, torrent};
use electromagnet::http::{Ask, Failure, Http, Pretend, guarded};
use electromagnet::search::{Archive, is_archive, is_item_id, words};
use electromagnet::sources::{Found, Sources, is_public_https, parse_feed};
use electromagnet::text::is_private_ip;
use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use url::Url;

type Asked = Arc<Mutex<Vec<Url>>>;
type Page = (u16, Vec<(&'static str, String)>, Vec<u8>);

fn pretend(answer: impl Fn(&Url) -> Page + Send + Sync + 'static) -> (Arc<Http>, Asked) {
    let asked = Asked::default();
    let log = asked.clone();
    let site: Pretend = Arc::new(move |url| {
        log.lock().push(url.clone());
        answer(url)
    });
    (Arc::new(Http::pretending(site)), asked)
}

fn moved(to: &str) -> Page {
    (302, vec![("location", to.into())], vec![])
}

// ---------- the client itself ----------

async fn fetch(http: &Http, address: &str) -> Result<Vec<u8>, Failure> {
    let ask = Ask { url: Url::parse(address).unwrap(), allowed: &|_| true, max_bytes: 1000, time: Duration::from_secs(5), range: None };
    http.get(ask).await.map(|r| r.body)
}

/// A real server that counts requests. /redirect leads to 127.0.0.2.
async fn site() -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("0.0.0.0:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(Mutex::new(Vec::new()));
    let log = hits.clone();
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            let log = log.clone();
            tokio::spawn(async move {
                let mut buffer = vec![0; 4096];
                while let Ok(n @ 1..) = stream.read(&mut buffer).await {
                    let path = String::from_utf8_lossy(&buffer[..n]).split(' ').nth(1).unwrap().to_owned();
                    let reply = match path.as_str() {
                        "/redirect" => format!("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.2:{port}/secret\r\nContent-Length: 0\r\n\r\n"),
                        "/big" => format!("HTTP/1.1 200 OK\r\nContent-Length: 2000\r\n\r\n{}", "x".repeat(2000)),
                        _ => "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok".into(),
                    };
                    log.lock().push(path);
                    stream.write_all(reply.as_bytes()).await.unwrap();
                }
            });
        }
    });
    (port, hits)
}

#[tokio::test]
async fn private_addresses_are_refused_even_behind_a_name() {
    let (port, hits) = site().await;
    let http = Http::default();
    for address in ["127.0.0.1", "localhost", "[::1]", "[::ffff:127.0.0.1]", "192.168.1.1", "169.254.169.254"] {
        let result = fetch(&http, &format!("http://{address}:{port}/")).await;
        assert!(matches!(result, Err(Failure::Refused(_))), "{address}: {result:?}");
    }
    assert!(hits.lock().is_empty());
}

#[tokio::test]
async fn redirects_to_a_private_address_are_refused() {
    // 127.0.0.1 stands for a public site here, and 127.0.0.2 for a private one.
    fn blocked(ip: IpAddr) -> bool {
        is_private_ip(ip) && ip.to_string() != "127.0.0.1"
    }
    let (port, hits) = site().await;
    let http = Http::with(guarded(blocked), rustls::RootCertStore::empty());
    assert_eq!(fetch(&http, &format!("http://127.0.0.1:{port}/")).await.unwrap(), b"ok");
    assert!(matches!(fetch(&http, &format!("http://127.0.0.1:{port}/redirect")).await, Err(Failure::Refused(_))));
    assert_eq!(fetch(&http, &format!("http://127.0.0.1:{port}/big")).await, Err(Failure::TooLarge));
    assert_eq!(*hits.lock(), ["/", "/redirect", "/big"], "never /secret");
}

#[tokio::test]
async fn only_trusted_certificates_are_accepted() {
    fn none(_: IpAddr) -> bool {
        false
    }
    let made = rcgen::generate_simple_self_signed(["site.example".to_owned(), "localhost".to_owned()]).unwrap();
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let key = rustls::pki_types::PrivateKeyDer::Pkcs8(made.signing_key.serialize_der().into());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![made.cert.der().clone()], key)
        .unwrap();
    let tls = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok(mut stream) = tls.accept(listener.accept().await.unwrap().0).await else { continue };
            let _ = stream.read(&mut [0; 4096]).await;
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nsecret").await;
        }
    });
    let mut roots = rustls::RootCertStore::empty();
    roots.add(made.cert.der().clone()).unwrap();
    let address = format!("https://localhost:{port}/");
    assert_eq!(fetch(&Http::with(guarded(none), roots.clone()), &address).await.unwrap(), b"secret");
    // Not signed by anyone we trust, and the right certificate for another name.
    assert!(fetch(&Http::with(guarded(none), rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() }), &address).await.is_err());
    assert!(fetch(&Http::with(guarded(none), roots), &format!("https://127.0.0.1:{port}/")).await.is_err());
}

// ---------- search ----------

const PNG: &[u8] = &[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0];

/// A stand-in for archive.org.
fn archive_site(url: &Url) -> Page {
    let docs = json!([
        { "identifier": "night_of_the_living_dead", "title": "Night of the Living Dead", "year": "1968", "mediatype": "movies", "item_size": 5_000_000_000u64, "downloads": 4_200_000 },
        { "identifier": "evil", "title": "<img src=x onerror=alert(1)>\u{202e}gpj", "mediatype": "__proto__", "item_size": "x" },
        { "identifier": "../../etc/passwd", "title": "bad id" },
        "not even an item",
    ]);
    match url.path() {
        "/advancedsearch.php" => (200, vec![], json!({ "response": { "docs": docs } }).to_string().into()),
        "/services/img/page" => (200, vec![("content-type", "image/png".into())], b"<script>alert(1)</script>".to_vec()),
        p if p.starts_with("/services/img/") => (200, vec![("content-type", "text/html".into())], PNG.to_vec()),
        p if p.starts_with("/download/away/") => moved("https://archive.org.evil.com/x.torrent"),
        p if p.starts_with("/download/downgrade/") => moved("http://archive.org/x.torrent"),
        p if p.starts_with("/download/loop/") => moved(url.as_str()),
        p if p.starts_with("/download/missing/") => (404, vec![], vec![]),
        p if p.starts_with("/download/huge/") => (200, vec![], vec![0; 11 * 1024 * 1024]),
        _ if url.host_str() == Some("archive.org") => moved("https://ia800500.us.archive.org/1/items/film.torrent"),
        _ => (200, vec![], torrent("film", &[(&["film.mp4"], b"hello")], "", &[])),
    }
}

#[test]
fn typed_text_becomes_plain_words() {
    assert_eq!(words("Night OR title:(x) \"y\" \\ *"), ["night", "or", "title", "x", "y"]);
    assert_eq!(words("Amélie 東京"), ["amélie", "東京"]);
    assert_eq!(words("“Pac‑Man” — 3½ 🎮 $5"), ["pac", "man", "3½", "5"]);
    assert_eq!(words(&"a ".repeat(100)).len(), 12);
    assert!(words(" \"*\" ").is_empty());
}

#[tokio::test]
async fn typed_text_cannot_become_query_syntax() {
    let (http, asked) = pretend(archive_site);
    let archive = Archive::new(http);
    archive.search("foo) OR mediatype:(web", "constructor").await.unwrap();
    let query = asked.lock()[0].query_pairs().find(|(k, _)| k == "q").unwrap().1.into_owned();
    let words = r#"("foo" AND "or" AND "mediatype" AND "web")"#;
    assert!(query.starts_with(&format!("(title:{words} OR creator:{words}) AND mediatype:(movies OR ")), "{query}");
    assert_eq!(archive.search(" \"*\" ", "all").await.unwrap_err().status, 400);
}

#[tokio::test]
async fn results_are_cleaned_and_bad_ones_dropped() {
    let results = Archive::new(pretend(archive_site).0).search("dead", "all").await.unwrap();
    assert_eq!(results.len(), 2);
    assert_eq!(results[0], json!({ "id": "night_of_the_living_dead", "title": "Night of the Living Dead", "year": 1968, "kind": "video", "size": 5_000_000_000u64, "downloads": 4_200_000 }));
    assert_eq!((results[1]["kind"].as_str(), results[1]["size"].as_u64()), (Some("other"), Some(0)));
    assert!(!results[1]["title"].as_str().unwrap().contains('\u{202e}'));
}

#[tokio::test]
async fn exact_titles_come_first_then_popularity() {
    let titles = ["Making of Metropolis", "Metropolis Trailer", "The Metropolis", "Metropolis (1927)", "Metropolis Part 2"];
    let docs: Vec<Value> = titles.iter().enumerate().map(|(i, t)| json!({ "identifier": format!("m{i}"), "title": t, "mediatype": "movies" })).collect();
    let (http, _) = pretend(move |_| (200, vec![], json!({ "response": { "docs": docs } }).to_string().into()));
    let results = Archive::new(http).search("metropolis", "all").await.unwrap();
    let order: Vec<_> = results.iter().map(|r| r["title"].as_str().unwrap()).collect();
    assert_eq!(order, ["Metropolis (1927)", "The Metropolis", "Making of Metropolis", "Metropolis Trailer", "Metropolis Part 2"]);
}

#[tokio::test]
async fn only_archive_org_is_ever_contacted() {
    assert!(is_archive(&Url::parse("https://ia8.us.archive.org/x").unwrap()));
    for wrong in ["http://archive.org", "https://evilarchive.org", "https://archive.org.evil.com", "https://archive.org:8443", "https://a@archive.org"] {
        assert!(!is_archive(&Url::parse(wrong).unwrap()), "{wrong}");
    }
    for id in ["../x", "", "a/b", ".hidden", "a?b", &"x".repeat(101)] {
        assert!(!is_item_id(id), "{id}");
    }
    let (http, asked) = pretend(archive_site);
    let archive = Archive::new(http);
    for (id, status) in [("away", 502), ("downgrade", 502), ("loop", 502), ("huge", 502), ("missing", 404), ("../../x", 404)] {
        assert_eq!(archive.torrent(id).await.unwrap_err().status, status, "{id}");
    }
    assert!(asked.lock().iter().all(is_archive));
}

#[tokio::test(flavor = "multi_thread")]
async fn search_over_the_api_adds_a_torrent() {
    let phone = Phone::new(Http::pretending(Arc::new(archive_site))).await;
    let stranger = Phone { cookie: String::new(), app: phone.app.clone(), folder: phone.folder.clone(), at: phone.at };
    assert_eq!(stranger.get("/api/search?q=dead").await.status, 401);
    assert_eq!(stranger.get("/api/search/cover?id=film").await.status, 401);

    let found = phone.get("/api/search?q=dead").await.json();
    assert_eq!(found["results"].as_array().unwrap().len(), 2);
    let added = phone.send("POST", "/api/search", json!({ "id": "film", "title": "A \u{202e}Real Title" })).await;
    assert_eq!(added.status, 201);
    assert_eq!(added.json()["name"], "A Real Title");
    let detail = phone.get(&format!("/api/torrents/{}", added.json()["infoHash"].as_str().unwrap())).await.json();
    assert_eq!(detail["torrentName"], "film");

    let cover = phone.get("/api/search/cover?id=film").await;
    assert_eq!((cover.header("content-type"), cover.body.as_slice()), ("image/png", PNG));
    assert!(cover.header("content-security-policy").contains("sandbox"));
    assert_eq!(phone.get("/api/search/cover?id=page").await.status, 404, "judged by its contents");
}

// ---------- sources ----------

const RSS: &str = r#"<?xml version="1.0"?><!DOCTYPE rss [<!ENTITY x SYSTEM "file:///etc/passwd">]>
<rss><channel><title>Linux &amp; Friends</title>
<item><title><![CDATA[Debian 13 <b>netinst</b>]]></title><enclosure url="/t/debian.torrent" length="800000000" type="application/x-bittorrent"/></item>
<item><title>Fedora 44 &x; Workstation</title><link>https://feeds.example.com/fedora.torrent?a=1&amp;b=2</link></item>
<item><title>Arch</title><torrent:magnetURI>magnet:?xt=urn:btih:dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c</torrent:magnetURI><size>5</size></item>
<item><title>A blog post</title><link>https://feeds.example.com/post</link><description>magnet:?xt=urn:btih:abc</description></item>
<item><title>Router</title><enclosure url="https://192.168.1.1/x.torrent" type="application/x-bittorrent"/></item>
<item><title>Script</title><enclosure url="javascript:alert(1)" type="application/x-bittorrent"/></item>
</channel></rss>"#;
const PAGE: &str = r#"<html><head><link rel="alternate" type="application/rss+xml" href="/feed.xml"></head></html>"#;

fn feed_site(url: &Url) -> Page {
    match url.path() {
        "/feed.xml" => (200, vec![], RSS.into()),
        "/" => (200, vec![], PAGE.into()),
        "/plain" => (200, vec![], b"<html>nothing</html>".to_vec()),
        "/inside" => moved("https://10.0.0.1/"),
        "/downgrade" => moved("http://feeds.example.com/feed.xml"),
        "/huge" => (200, vec![], vec![0; 5 * 1024 * 1024]),
        "/t/debian.torrent" => (200, vec![], b"torrent bytes".to_vec()),
        _ => (404, vec![], vec![]),
    }
}

#[test]
fn feeds_give_torrents_and_magnets_only() {
    let base = Url::parse("https://feeds.example.com/feed.xml").unwrap();
    let (title, items) = parse_feed(RSS, &base);
    assert_eq!(title.as_deref(), Some("Linux & Friends"));
    let items: Vec<_> = items.iter().map(|i| (i.title.as_str(), i.size, i.link.as_str())).collect();
    assert_eq!(items, [
        ("Debian 13 <b>netinst</b>", 800_000_000, "https://feeds.example.com/t/debian.torrent"),
        ("Fedora 44 &x; Workstation", 0, "https://feeds.example.com/fedora.torrent?a=1&b=2"),
        ("Arch", 5, "magnet:?xt=urn:btih:dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c"),
    ]);
    let atom = r#"<feed><title>F</title><entry><title>One</title><link rel="enclosure" type="application/x-bittorrent" href="one"/></entry></feed>"#;
    assert_eq!(parse_feed(atom, &base).1[0].link, "https://feeds.example.com/one");
}

#[test]
fn awkward_feeds_are_handled_quickly() {
    let base = Url::parse("https://a.example.com").unwrap();
    let started = Instant::now();
    parse_feed(&"<item>".repeat(300_000), &base);
    parse_feed(&format!("<item><title{}", " a".repeat(1_000_000)), &base);
    parse_feed(&format!("<item>{}></item>", "<enclosure ".repeat(200_000)), &base);
    parse_feed(&format!("<item><title>{}</title></item>", "&é;".repeat(300_000)), &base);
    parse_feed(&format!("<item><enclosure url=\"{}", "é".repeat(100_000)), &base);
    assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
}

#[tokio::test]
async fn only_public_https_sources_are_contacted() {
    for wrong in ["http://a.com", "https://localhost", "https://127.0.0.1", "https://[::1]/", "https://192.168.1.1", "https://nas", "https://u:p@a.com", "file:///etc/passwd"] {
        assert!(!is_public_https(&Url::parse(wrong).unwrap()), "{wrong}");
    }
    let folder = tempfile::tempdir().unwrap();
    let (http, asked) = pretend(feed_site);
    let sources = Sources::open(folder.path(), http);
    for wrong in ["http://feeds.example.com/feed.xml", "https://192.168.1.1/feed", "file:///etc/passwd", "localhost:8787", ""] {
        assert_eq!(sources.add(wrong).await.unwrap_err().status, 400, "{wrong}");
    }
    assert!(asked.lock().is_empty());
    for path in ["inside", "downgrade", "huge", "missing"] {
        assert_eq!(sources.add(&format!("https://feeds.example.com/{path}")).await.unwrap_err().status, 502, "{path}");
    }
    assert_eq!(sources.add("https://feeds.example.com/plain").await.unwrap_err().status, 400);
    assert!(asked.lock().iter().all(|u| u.as_str().starts_with("https://feeds.example.com/")));
}

#[tokio::test]
async fn a_site_link_finds_its_feed_which_is_searched_saved_and_removable() {
    let folder = tempfile::tempdir().unwrap();
    let added = Sources::open(folder.path(), pretend(feed_site).0);
    let source = added.add("feeds.example.com").await.unwrap();
    assert_eq!((source["name"].as_str(), source["host"].as_str(), source.get("url")), (Some("Linux & Friends"), Some("feeds.example.com"), None));
    assert_eq!(added.add("https://feeds.example.com/feed.xml").await.unwrap_err().status, 409);

    let again = Sources::open(folder.path(), pretend(feed_site).0);
    let hits = again.search(&words("debian 13")).await;
    assert_eq!((hits[0]["sourceName"].as_str(), hits[0].get("link")), (Some("Linux & Friends"), None));
    let open = async |hit: &Value| again.fetch(hit["source"].as_str().unwrap(), hit["id"].as_str().unwrap()).await;
    assert!(matches!(open(&hits[0]).await, Ok(Found::File(bytes, _)) if bytes == b"torrent bytes"));
    let arch = again.search(&words("arch")).await;
    assert!(matches!(open(&arch[0]).await, Ok(Found::Magnet(link)) if link.starts_with("magnet:")));
    let id = source["id"].as_str().unwrap();
    assert!(matches!(again.fetch(id, "nope").await, Err(e) if e.status == 404));
    again.remove(id).unwrap();
    assert!(again.list().is_empty());
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(folder.path().join("sources.json")).unwrap().permissions()) & 0o077, 0);
}
