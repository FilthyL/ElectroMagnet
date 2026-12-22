//! Search on the Internet Archive (archive.org): free films, music, books, games
//! and software, nearly all available as torrents. Only https://archive.org and
//! its own subdomains are contacted, and only plain, checked values are passed on.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;
use url::Url;

use crate::http::{Ask, Failure, Http, Reply};
use crate::meta::MAX_TORRENT_BYTES;
use crate::text::{Checked, InputError, bad, display_name};

const SITE: &str = "https://archive.org";
const MAX_RESULTS_BYTES: usize = 2 * 1024 * 1024;
const MAX_COVER_BYTES: usize = 2 * 1024 * 1024;
const ROWS: usize = 30;
const GAMES: &str = r#" AND (subject:(game OR games OR "video game" OR "video games") OR collection:(softwarelibrary_msdos_games OR classicpcgames OR consolelivingroom OR internetarcade))"#;

pub fn is_item_id(id: &str) -> bool {
    id.len() <= 100 && id.starts_with(|c: char| c.is_ascii_alphanumeric()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// Everything that isn't part of a word: spaces, control characters and punctuation.
fn is_gap(c: char) -> bool {
    c.is_whitespace()
        || c.is_control()
        || (c.is_ascii() && !c.is_ascii_alphanumeric())
        || matches!(c, '\u{80}'..='\u{a9}' | '\u{ab}'..='\u{b1}' | '´' | '¶'..='¸' | '»' | '¿' | '×' | '÷'
            | '\u{2000}'..='\u{206f}' | '\u{20a0}'..='\u{20cf}' | '\u{2190}'..='\u{2bff}' | '\u{2e00}'..='\u{2e7f}'
            | '\u{3000}'..='\u{3004}' | '\u{3008}'..='\u{3020}' | '\u{fe10}'..='\u{fe6f}' | '\u{feff}' | '\u{ff00}'..='\u{ff0f}'
            | '\u{ff1a}'..='\u{ff20}' | '\u{ff3b}'..='\u{ff40}' | '\u{ff5b}'..='\u{ff65}' | '\u{fff0}'..='\u{ffff}'
            | '\u{1f000}'..='\u{1ffff}')
}

/// Keeps only words, so nothing typed can act as query syntax.
pub fn words(text: &str) -> Vec<String> {
    let text: String = text.chars().take(2000).nfc().collect::<String>().to_lowercase();
    text.split(is_gap).filter(|w| !w.is_empty()).take(12).map(|w| w.chars().take(40).collect()).collect()
}

pub fn is_archive(url: &Url) -> bool {
    let host = url.host_str().unwrap_or("");
    url.scheme() == "https" && url.port().is_none() && url.username().is_empty() && url.password().is_none() && (host == "archive.org" || host.ends_with(".archive.org"))
}

pub struct Archive {
    http: Arc<Http>,
}

impl Archive {
    pub fn new(http: Arc<Http>) -> Self {
        Self { http }
    }

    async fn get(&self, address: &str, max_bytes: usize) -> Checked<Reply> {
        let url = Url::parse(address).map_err(|_| bad("Type something to search for."))?;
        let ask = Ask { url, allowed: &is_archive, max_bytes, time: Duration::from_secs(20), range: None };
        self.http.get(ask).await.map_err(|e| match e {
            Failure::Status(401 | 403 | 404) => InputError::new(404, "That item isn’t available as a torrent."),
            e => {
                crate::log(&format!("archive.org: {e}"));
                InputError::new(502, "Can’t reach the Internet Archive right now.")
            }
        })
    }

    pub async fn search(&self, text: &str, kind: &str) -> Checked<Vec<Value>> {
        let words = words(text);
        if words.is_empty() {
            return Err(bad("Type something to search for."));
        }
        // Quoting each word keeps AND, OR, NOT and TO from acting as operators.
        let quoted: Vec<_> = words.iter().map(|w| format!("\"{w}\"")).collect();
        let all = format!("({})", quoted.join(" AND "));
        // Titles and authors first. Descriptions mention all sorts of things, so
        // they are only searched when nothing else matches.
        let mut found = self.query(&format!("(title:{all} OR creator:{all})"), kind).await?;
        if found.is_empty() {
            found = self.query(&all, kind).await?;
        }
        Ok(exact_first(found, &words))
    }

    async fn query(&self, matching: &str, kind: &str) -> Checked<Vec<Value>> {
        let types = match kind {
            "video" => "movies",
            "audio" => "audio OR etree",
            "book" => "texts",
            "game" | "software" => "software",
            _ => "movies OR audio OR etree OR texts OR software OR image",
        };
        let games = if kind == "game" { GAMES } else { "" };
        let query = format!("{matching} AND mediatype:({types}){games} AND format:\"Archive BitTorrent\" AND NOT access-restricted-item:true");
        let mut fields = vec![("q", query), ("rows", ROWS.to_string()), ("page", "1".into()), ("output", "json".into()), ("sort[]", "downloads desc".into())];
        fields.extend(["identifier", "title", "year", "mediatype", "item_size", "downloads"].map(|name| ("fl[]", name.into())));
        let params = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(fields).finish();
        let reply = self.get(&format!("{SITE}/advancedsearch.php?{params}"), MAX_RESULTS_BYTES).await?;
        let answer: Value = serde_json::from_slice(&reply.body).unwrap_or_default();
        let Some(items) = answer["response"]["docs"].as_array() else {
            return Err(InputError::new(502, "The Internet Archive sent an answer we couldn’t read."));
        };
        Ok(items.iter().filter_map(|item| result(item, kind)).take(ROWS).collect())
    }

    pub async fn torrent(&self, id: &str) -> Checked<Vec<u8>> {
        self.item(id)?;
        Ok(self.get(&format!("{SITE}/download/{id}/{id}_archive.torrent"), MAX_TORRENT_BYTES).await?.body)
    }

    /// The picture for a result. Its type is judged by its first bytes, not by what it claims.
    pub async fn cover(&self, id: &str) -> Checked<(Vec<u8>, &'static str)> {
        self.item(id)?;
        let body = self.get(&format!("{SITE}/services/img/{id}"), MAX_COVER_BYTES).await?.body;
        let kind = match &body[..] {
            [0xff, 0xd8, 0xff, ..] => "image/jpeg",
            [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, ..] => "image/png",
            [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => "image/gif",
            _ => return Err(InputError::new(404, "No picture.")),
        };
        Ok((body, kind))
    }

    fn item(&self, id: &str) -> Checked<()> {
        if is_item_id(id) { Ok(()) } else { Err(InputError::new(404, "No such item.")) }
    }
}

fn result(item: &Value, asked: &str) -> Option<Value> {
    let id = item["identifier"].as_str().filter(|id| is_item_id(id))?;
    let first = |v: &Value| match v {
        Value::Array(list) => list.first().cloned().unwrap_or_default(),
        v => v.clone(),
    };
    // Numbers sometimes arrive as text.
    let number = |v: &Value| v.as_u64().or_else(|| v.as_f64().filter(|n| *n > 0.0).map(|n| n as u64)).or_else(|| v.as_str()?.parse().ok()).unwrap_or(0);
    let kind = match item["mediatype"].as_str().unwrap_or("") {
        _ if asked == "game" => "game",
        "movies" => "video",
        "audio" | "etree" => "audio",
        "texts" => "book",
        "software" => "disc",
        "image" => "image",
        _ => "other",
    };
    let year = number(&first(&item["year"]));
    Some(json!({
        "id": id,
        "title": first(&item["title"]).as_str().and_then(display_name).unwrap_or_else(|| id.to_owned()),
        "year": (1000..10_000).contains(&year).then_some(year),
        "kind": kind,
        "size": number(&item["item_size"]),
        "downloads": number(&item["downloads"]),
    }))
}

/// Exact titles first, then the rest in the order they came.
pub fn exact_first(mut results: Vec<Value>, wanted: &[String]) -> Vec<Value> {
    let is_year = |w: &str| w.len() == 4 && w.bytes().all(|b| b.is_ascii_digit()) && ["18", "19", "20"].contains(&&w[..2]);
    let bare = |title: &str| ["the ", "a ", "an "].iter().find_map(|a| title.strip_prefix(a)).unwrap_or(title).to_owned();
    let goal = wanted.join(" ");
    results.sort_by_cached_key(|r| {
        // The year isn't part of the title: "Metropolis (1927)" is exactly "metropolis".
        let title = words(r["title"].as_str().unwrap_or(""));
        let title: Vec<_> = title.into_iter().enumerate().filter(|(i, w)| *i == 0 || !is_year(w) || wanted.contains(w)).map(|(_, w)| w).collect();
        let title = title.join(" ");
        if title == goal { 0 } else { 2 - u8::from(bare(&title) == bare(&goal)) }
    });
    results
}
