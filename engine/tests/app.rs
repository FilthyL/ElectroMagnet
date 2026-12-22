//! The web interface: signing in, who is answered, and the torrent list.

mod common;

use common::{HASH, Phone, request, torrent};
use electromagnet::http::Http;
use serde_json::json;

const JSON: (&str, &str) = ("Content-Type", "application/json");
const OURS: (&str, &str) = ("X-Electromagnet", "1");

#[tokio::test(flavor = "multi_thread")]
async fn pages_are_served_with_strict_headers_and_nothing_else_is() {
    let phone = Phone::new(Http::default()).await;
    let page = phone.get("/").await;
    assert_eq!(page.status, 200);
    let policy = page.header("content-security-policy");
    assert!(policy.contains("script-src 'self'") && policy.contains("frame-ancestors 'none'"));
    assert_eq!((page.header("x-content-type-options"), page.header("x-frame-options"), page.header("referrer-policy")), ("nosniff", "DENY", "no-referrer"));
    let text = String::from_utf8(page.body).unwrap();
    assert!(!text.contains("<script>") && !text.contains("onclick=") && !text.contains("style=\""));
    let tagged = request(phone.at, "GET", "/app.js", &[("If-None-Match", phone.get("/app.js").await.header("etag"))], b"").await;
    assert_eq!((tagged.status, tagged.body.len()), (304, 0));

    for path in ["/../server/index.js", "/..%2fserver%2findex.js", "/%2e%2e/Cargo.toml", "/data/secret.json", "//etc/passwd", "/api"] {
        assert_eq!(phone.get(path).await.status, 404, "{path}");
    }
    assert_eq!(phone.send("POST", "/", json!({})).await.status, 405);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_licences_of_everything_inside_are_included() {
    let phone = Phone::new(Http::default()).await;
    let text = String::from_utf8(phone.get("/licenses.txt").await.body).unwrap();
    for name in ["ElectroMagnet\n====", "Rust standard library\n====", "librqbit 9.1.0", "rustls 0.23", "aws-lc-sys 0.", "webpki-roots 1."] {
        assert!(text.contains(name), "{name}");
    }
    for tool in ["cmake 0.", "tempfile 3.", "rcgen 0."] {
        assert!(!text.contains(tool), "only used for building: {tool}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn strangers_and_other_websites_are_refused() {
    let phone = Phone::new(Http::default()).await;
    let at = phone.at;
    assert_eq!(request(at, "GET", "/api/session", &[("Host", "evil.example.com")], b"").await.status, 421);
    assert_eq!(request(at, "GET", "/api/torrents", &[], b"").await.status, 401);
    assert_eq!(request(at, "GET", "/api/torrents", &[("Cookie", "al_session=forged")], b"").await.status, 401);
    assert_eq!(request(at, "GET", "/api/session", &[], b"").await.json()["authenticated"], false);
    assert_eq!(phone.get("/api/session").await.json()["authenticated"], true);

    assert_eq!(request(at, "POST", "/api/login", &[JSON], b"{}").await.status, 403);
    for origin in ["https://evil.example.com", "null", "http://127.0.0.1"] {
        assert_eq!(request(at, "POST", "/api/login", &[JSON, OURS, ("Origin", origin)], b"{}").await.status, 403, "{origin}");
    }
    let own = format!("http://{at}");
    assert_eq!(request(at, "POST", "/api/login", &[JSON, OURS, ("Origin", &own)], b"{}").await.status, 401);
}

#[tokio::test(flavor = "multi_thread")]
async fn signing_in_and_out() {
    let phone = Phone::new(Http::default()).await;
    let sign_in = async |secret: &str| request(phone.at, "POST", "/api/login", &[JSON, OURS], json!({ "secret": secret }).to_string().as_bytes()).await;
    let wrong = sign_in("nope").await;
    assert_eq!((wrong.status, wrong.header("set-cookie")), (401, ""));
    let right = sign_in(&phone.app.auth.key()).await;
    assert!(right.header("set-cookie").contains("HttpOnly; SameSite=Strict"));

    let code = phone.send("POST", "/api/pair", json!({})).await.json()["code"].as_str().unwrap().to_owned();
    assert!(code.len() == 11 && code.split('-').all(|part| part.len() == 3));
    assert_eq!(sign_in(&code.to_lowercase()).await.status, 200);
    assert_eq!(sign_in(&code).await.status, 401, "works once");

    phone.send("POST", "/api/logout", json!({})).await;
    assert_eq!(phone.get("/api/torrents").await.status, 401);

    let mut last = 0;
    for i in 0..11 {
        last = sign_in(&format!("guess-{i}")).await.status;
    }
    assert_eq!(last, 429);
    assert_eq!(sign_in(&phone.app.auth.key()).await.status, 429, "even the right key has to wait");
    #[cfg(unix)]
    for file in ["secret.json", "sessions.json"] {
        let mode = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(phone.folder.path().join("data").join(file)).unwrap().permissions());
        assert_eq!(mode & 0o777, 0o600, "{file}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_survives_a_restart_but_not_a_new_key() {
    let phone = Phone::new(Http::default()).await;
    phone.app.engine.close().await;
    let again = Phone::start(phone.folder.clone(), common::config(&phone.folder)).await;
    let old = [("Cookie", phone.cookie.as_str())];
    assert_eq!(request(again.at, "GET", "/api/torrents", &old, b"").await.status, 200);
    again.app.auth.new_key().unwrap();
    assert_eq!(request(again.at, "GET", "/api/torrents", &old, b"").await.status, 401);
    assert_ne!(again.app.auth.key(), phone.app.auth.key());
}

#[tokio::test(flavor = "multi_thread")]
async fn adding_checks_its_input() {
    let phone = Phone::new(Http::default()).await;
    let add = async |magnet: serde_json::Value| phone.send("POST", "/api/torrents", json!({ "magnet": magnet })).await;
    let added = add(json!(format!("magnet:?xt=urn:btih:{HASH}&dn=Big%20Buck%20Bunny"))).await;
    assert_eq!((added.status, added.json()["name"].as_str()), (201, Some("Big Buck Bunny")));
    assert_eq!(add(json!(format!("magnet:?xt=urn:btih:{HASH}"))).await.status, 409);
    for wrong in [json!("http://127.0.0.1/evil.torrent"), json!("/etc/passwd"), json!("../../x"), json!({ "a": 1 }), json!(5)] {
        assert_eq!(add(wrong.clone()).await.status, 400, "{wrong}");
    }
    let headers = [("Cookie", phone.cookie.as_str()), OURS, JSON];
    assert_eq!(request(phone.at, "POST", "/api/torrents", &headers, b"{not json").await.status, 400);
    assert_eq!(request(phone.at, "POST", "/api/torrents", &headers, &vec![b' '; 70_000]).await.status, 413);
    assert_eq!(request(phone.at, "POST", "/api/torrents", &headers[..2], b"{}").await.status, 415);

    let odd = phone.upload(&torrent("<img src=x onerror=alert(1)>", &[(&["a.txt"], b"hello")], "", &[])).await;
    assert_eq!((odd.status, odd.json()["name"].as_str()), (201, Some("<img src=x onerror=alert(1)>"))); // the page shows it as text
    assert_eq!(phone.upload(&vec![b'd'; 11 * 1024 * 1024]).await.status, 413);
    let list = phone.get("/api/torrents").await.json();
    assert_eq!(list["torrents"].as_array().unwrap().len(), 2);
    assert_eq!(list["stats"]["history"].as_array().unwrap().len(), 90);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_magnet_link_can_be_paused_resumed_and_removed() {
    let phone = Phone::new(Http::default()).await;
    phone.send("POST", "/api/torrents", json!({ "magnet": HASH })).await;
    let path = format!("/api/torrents/{HASH}");
    let detail = phone.get(&path).await.json();
    assert_eq!((detail["status"].as_str(), detail["fileCount"].is_null()), (Some("metadata"), true));
    assert!(detail["magnet"].as_str().unwrap().starts_with("magnet:?xt=urn:btih:"));
    for _ in 0..3 {
        assert_eq!(phone.send("POST", &format!("{path}/pause"), json!({})).await.json()["status"], "paused");
        assert_eq!(phone.get(&format!("{path}/files/0")).await.status, 409);
        assert_eq!(phone.send("POST", &format!("{path}/resume"), json!({})).await.json()["status"], "metadata");
    }
    for wrong in ["/files/-1", "/files/..%2f..%2fetc", "/files/99999999", "/files", "/nope"] {
        let status = phone.get(&format!("{path}{wrong}")).await.status;
        assert!([404, 409].contains(&status), "{wrong}: {status}");
    }
    assert_eq!(phone.get("/api/torrents/xyz").await.status, 404);
    assert_eq!(phone.send("DELETE", &format!("{path}?deleteFiles=1"), json!({})).await.status, 200);
    assert_eq!(phone.get(&path).await.status, 404);
    assert_eq!(phone.send("DELETE", &path, json!({})).await.status, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_are_kept_within_reason() {
    let phone = Phone::new(Http::default()).await;
    let set = phone.send("POST", "/api/settings", json!({ "downloadLimit": -50, "uploadLimit": "lots" })).await.json();
    assert_eq!((set["downloadLimit"].as_i64(), set["uploadLimit"].as_i64()), (Some(-1), Some(-1)));
    let set = phone.send("POST", "/api/settings", json!({ "downloadLimit": 1000, "uploadLimit": 5e30 })).await.json();
    assert_eq!((set["downloadLimit"].as_i64(), set["uploadLimit"].as_i64()), (Some(1000), Some(-1)));
    assert!(phone.get("/api/settings").await.json()["downloadDir"].as_str().unwrap().ends_with("downloads"));
}
