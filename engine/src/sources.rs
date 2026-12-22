//! Extra search sources: torrent RSS or Atom feeds that you add yourself.
//!
//! A feed is written by a stranger, so it is read with a small scanner that only
//! pulls out titles, sizes and links. There is no XML parser, so there are no
//! entities, includes or external files to abuse. Only public https is used.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_lc_rs::digest::{SHA256, digest};
use parking_lot::Mutex;
use serde_json::{Value, json};
use url::Url;

use crate::auth::{read_json, write_private};
use crate::http::{Ask, Http, Reply};
use crate::meta::MAX_TORRENT_BYTES;
use crate::search::words;
use crate::text::{Checked, InputError, MAX_MAGNET_LENGTH, bad, display_name, hex, is_public_web};

const MAX_SOURCES: usize = 20;
const MAX_ITEMS: usize = 1000;
const MAX_SEEN: usize = 5000;
const MAX_NEWS: usize = 10; // from one source at a time
const MAX_FEED_BYTES: usize = 4 * 1024 * 1024;
const MAX_ITEM_LENGTH: usize = 100_000;
const REMEMBER: Duration = Duration::from_secs(10 * 60);
const NO_FEED: &str = "No torrent feed there. Look for an RSS link on that site and paste that instead.";

fn short_hash(text: &str) -> String {
    hex(&digest(&SHA256, text.as_bytes()).as_ref()[..12])
}

pub fn is_public_https(url: &Url) -> bool {
    url.scheme() == "https" && url.host_str().is_some_and(|h| h.contains('.') || h.contains(':')) && is_public_web(url)
}

fn public_https(text: &str, base: Option<&Url>) -> Option<Url> {
    let url = match base {
        Some(base) => base.join(text),
        None => Url::parse(text),
    };
    url.ok().filter(is_public_https)
}

/// Turns &amp; and numbered characters back into text. Anything else is left as it is.
fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.bytes().take(12).position(|b| b == b';');
        let name = end.map_or("", |end| &rest[1..end]).to_ascii_lowercase();
        let number = match name.strip_prefix('#') {
            Some(n) => n.strip_prefix('x').map_or_else(|| n.parse().ok(), |hex| u32::from_str_radix(hex, 16).ok()),
            None => None,
        };
        let known = match name.as_str() {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => number.and_then(char::from_u32),
        };
        match (known, end) {
            (Some(c), Some(end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// A document, and the same in lower case for searching. Positions match.
#[derive(Clone, Copy)]
struct Doc<'a> {
    text: &'a str,
    lower: &'a str,
}

impl<'a> Doc<'a> {
    fn part(self, from: usize, to: usize) -> Doc<'a> {
        Doc { text: &self.text[from..to], lower: &self.lower[from..to] }
    }

    fn find(self, what: &str, from: usize) -> Option<usize> {
        self.lower.get(from..)?.find(what).map(|at| at + from)
    }

    /// Where the next <name …> tag starts and where its inside begins.
    fn tag(self, name: &str, mut from: usize) -> Option<(usize, usize)> {
        let open = format!("<{name}");
        loop {
            let at = self.find(&open, from)?;
            from = at + open.len();
            if self.lower.as_bytes().get(from).is_some_and(|b| b.is_ascii_whitespace() || *b == b'>' || *b == b'/') {
                return Some((at, self.find(">", from)? + 1));
            }
        }
    }

    /// The text of the first <name>…</name>, or nothing.
    fn text_of(self, name: &str) -> String {
        let inside = self.tag(name, 0).and_then(|(_, start)| Some(&self.text[start..self.find(&format!("</{name}"), start)?]));
        let inside = inside.unwrap_or("").trim();
        match inside.strip_prefix("<![CDATA[") {
            Some(plain) => plain.split("]]>").next().unwrap_or("").trim().to_owned(),
            None => decode(inside).trim().to_owned(),
        }
    }

    /// The attributes of every <name …> tag.
    fn tags(self, name: &str) -> Vec<HashMap<String, String>> {
        let mut found = Vec::new();
        let mut from = 0;
        while let Some((at, end)) = self.tag(name, from).filter(|_| found.len() < 50) {
            from = end;
            let mut stop = end.min(at + 10_000);
            while !self.text.is_char_boundary(stop) {
                stop -= 1;
            }
            found.push(attributes(&self.text[at + name.len() + 1..stop]));
        }
        found
    }
}

fn attributes(mut tag: &str) -> HashMap<String, String> {
    let mut found = HashMap::new();
    while let Some(equals) = tag.find('=') {
        let name = tag[..equals].split_whitespace().next_back().unwrap_or("").to_ascii_lowercase();
        let value = tag[equals + 1..].trim_start();
        let Some(quote) = value.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
            tag = value;
            continue;
        };
        let Some(end) = value[1..].find(quote) else { break };
        found.entry(name).or_insert_with(|| decode(&value[1..=end]));
        tag = &value[end + 2..];
    }
    found
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub size: u64,
    pub link: String,
}

fn is_magnet(link: &str) -> bool {
    link.get(..8).is_some_and(|start| start.eq_ignore_ascii_case("magnet:?"))
}

fn is_torrent_file(link: &str) -> bool {
    link.split('?').next().unwrap_or("").to_ascii_lowercase().ends_with(".torrent")
}

fn link_of(item: Doc, base: &Url) -> Option<String> {
    let mut links = vec![item.text_of("torrent:magneturi"), item.text_of("magneturi")];
    let atom = item.tags("link").into_iter().filter(|l| l.get("rel").is_some_and(|r| r == "enclosure"));
    for tag in item.tags("enclosure").into_iter().chain(atom) {
        let address = tag.get("url").or(tag.get("href")).cloned().unwrap_or_default();
        if tag.get("type").is_some_and(|t| t == "application/x-bittorrent") || is_torrent_file(&address) || is_magnet(&address) {
            links.push(address);
        }
    }
    links.extend([item.text_of("link"), item.text_of("guid")].into_iter().filter(|l| is_magnet(l) || is_torrent_file(l)));
    links.into_iter().filter(|l| !l.is_empty() && l.len() <= MAX_MAGNET_LENGTH).find_map(|link| {
        if is_magnet(&link) { Some(link) } else { public_https(&link, Some(base)).map(String::from) }
    })
}

/// The title of a feed and the torrents in it.
pub fn parse_feed(text: &str, base: &Url) -> (Option<String>, Vec<Item>) {
    let lower = text.to_ascii_lowercase();
    let doc = Doc { text, lower: &lower };
    let tag = if lower.contains("<item") { "item" } else { "entry" };
    let close = format!("</{tag}>");
    let mut items = Vec::new();
    let mut next = doc.tag(tag, 0);
    let head = doc.part(0, next.map_or(text.len(), |(at, _)| at));
    while let Some((at, _)) = next.filter(|_| items.len() < MAX_ITEMS) {
        let Some(end) = doc.find(&close, at) else { break };
        let mut stop = end.min(at + MAX_ITEM_LENGTH);
        while !text.is_char_boundary(stop) {
            stop -= 1;
        }
        let item = doc.part(at, stop);
        if let Some(link) = link_of(item, base) {
            let sizes = ["size", "torrent:contentlength", "contentlength"].map(|name| item.text_of(name));
            let attached = item.tags("enclosure").first().and_then(|e| e.get("length").cloned());
            let size = sizes.into_iter().chain(attached).find_map(|s| s.parse().ok().filter(|n| (1..1 << 53).contains(n)));
            let title = display_name(&item.text_of("title")).unwrap_or_else(|| "Untitled".into());
            items.push(Item { id: short_hash(&link), title, size: size.unwrap_or(0), link });
        }
        next = doc.tag(tag, end);
    }
    (display_name(&head.text_of("title")), items)
}

#[derive(Clone)]
struct Source {
    id: String,
    name: String,
    url: Url,
    /// New items with all of these words are added by themselves. Empty for none.
    follow: Vec<String>,
    /// Items that were already there or already added.
    seen: HashSet<String>,
}

#[derive(Default)]
struct State {
    sources: Vec<Source>,
    recent: HashMap<String, (Instant, Arc<Vec<Item>>)>,
}

pub struct Sources {
    file: PathBuf,
    http: Arc<Http>,
    state: Mutex<State>,
}

/// What a result turned out to be.
pub enum Found {
    Magnet(String),
    File(Vec<u8>, String),
}

impl Sources {
    pub fn open(folder: &Path, http: Arc<Http>) -> Self {
        let file = folder.join("sources.json");
        let saved = read_json(&file).unwrap_or_default();
        let sources = saved.as_array().into_iter().flatten().filter_map(|s| {
            let url = public_https(s["url"].as_str()?, None)?;
            let name = s["name"].as_str().and_then(display_name).unwrap_or_else(|| host(&url));
            let list = |key: &str| s[key].as_array().into_iter().flatten().filter_map(|w| w.as_str().map(str::to_owned));
            Some(Source { id: short_hash(url.as_str()), name, url, follow: list("follow").take(12).collect(), seen: list("seen").take(MAX_SEEN).collect() })
        });
        let state = State { sources: sources.take(MAX_SOURCES).collect(), ..Default::default() };
        Self { file, http, state: Mutex::new(state) }
    }

    fn save(&self, state: &State) -> Checked<()> {
        // Feed links can contain personal keys, so only the owner may read this.
        let list: Vec<_> = state.sources.iter().map(|s| json!({ "name": s.name, "url": s.url.as_str(), "follow": s.follow, "seen": s.seen })).collect();
        write_private(&self.file, json!(list).to_string().as_bytes()).map_err(|_| InputError::new(500, "Could not save your sources."))
    }

    /// What the page sees: never the full link, in case it holds a personal key.
    pub fn list(&self) -> Vec<Value> {
        self.state.lock().sources.iter().map(shown).collect()
    }

    async fn get(&self, url: &Url, max_bytes: usize) -> Checked<Reply> {
        let ask = Ask { url: url.clone(), allowed: &is_public_https, max_bytes, time: Duration::from_secs(15), range: None };
        self.http.get(ask).await.map_err(|e| {
            crate::log(&format!("source: {e}"));
            InputError::new(502, "Can’t reach that site right now.")
        })
    }

    pub async fn add(&self, text: &str) -> Checked<Value> {
        let text = text.trim();
        if text.is_empty() || text.len() > 2000 {
            return Err(bad("Paste a link to a site or a torrent feed."));
        }
        let has_scheme = text.split_once(':').is_some_and(|(s, rest)| !s.contains('.') && !rest.starts_with(|c: char| c.is_ascii_digit()));
        let mut url = public_https(&if has_scheme { text.to_owned() } else { format!("https://{text}") }, None)
            .ok_or_else(|| bad("Use a full https link to a public site."))?;
        if self.state.lock().sources.len() >= MAX_SOURCES {
            return Err(InputError::new(429, "You have too many sources. Remove one first."));
        }
        let page = self.get(&url, MAX_FEED_BYTES).await?;
        let body = String::from_utf8_lossy(&page.body).into_owned();
        let (mut name, mut items) = parse_feed(&body, &page.url);
        if items.is_empty() {
            // Maybe an ordinary web page: sites announce their feed in a <link> tag.
            url = announced(&body, &page.url).ok_or_else(|| bad(NO_FEED))?;
            let feed = self.get(&url, MAX_FEED_BYTES).await?;
            (name, items) = parse_feed(&String::from_utf8_lossy(&feed.body), &feed.url);
        }
        if items.is_empty() {
            return Err(bad(NO_FEED));
        }
        let source = Source { id: short_hash(url.as_str()), name: name.unwrap_or_else(|| host(&url)), url, follow: vec![], seen: Default::default() };
        let mut state = self.state.lock();
        if state.sources.iter().any(|s| s.id == source.id) {
            return Err(InputError::new(409, "You already added that source."));
        }
        state.recent.insert(source.id.clone(), (Instant::now(), Arc::new(items)));
        state.sources.push(source.clone());
        self.save(&state)?;
        Ok(shown(&source))
    }

    pub fn remove(&self, id: &str) -> Checked<()> {
        let mut state = self.state.lock();
        let at = state.sources.iter().position(|s| s.id == id).ok_or_else(|| InputError::new(404, "No such source."))?;
        state.sources.remove(at);
        state.recent.remove(id);
        self.save(&state)
    }

    async fn items(&self, source: &Source) -> Checked<Arc<Vec<Item>>> {
        if let Some((at, items)) = self.state.lock().recent.get(&source.id)
            && at.elapsed() < REMEMBER
        {
            return Ok(items.clone());
        }
        let page = self.get(&source.url, MAX_FEED_BYTES).await?;
        let items = Arc::new(parse_feed(&String::from_utf8_lossy(&page.body), &page.url).1);
        self.state.lock().recent.insert(source.id.clone(), (Instant::now(), items.clone()));
        Ok(items)
    }

    /// Items whose title has every word. A source that is down is skipped.
    pub async fn search(&self, words: &[String]) -> Vec<Value> {
        let sources = self.state.lock().sources.clone();
        let searches = sources.iter().map(|source| async move {
            let Ok(items) = self.items(source).await else { return Vec::new() };
            let hits = items.iter().filter(|i| {
                let title = i.title.to_lowercase();
                words.iter().all(|w| title.contains(w.as_str()))
            });
            hits.take(30)
                .map(|i| json!({ "id": i.id, "title": i.title, "size": i.size, "year": null, "kind": "other", "downloads": 0, "source": source.id, "sourceName": source.name }))
                .collect()
        });
        futures::future::join_all(searches).await.concat()
    }

    /// Adds new items by themselves from now on, if their title has all of these
    /// words. What is there already isn't added. No words turn it off.
    pub fn follow(&self, id: &str, text: &str) -> Checked<Value> {
        let mut state = self.state.lock();
        let there: HashSet<_> = state.recent.get(id).map(|(_, items)| items.iter().map(|i| i.id.clone()).collect()).unwrap_or_default();
        let source = state.sources.iter_mut().find(|s| s.id == id).ok_or_else(|| InputError::new(404, "No such source."))?;
        source.follow = words(text);
        source.seen = there;
        let shown = shown(source);
        self.save(&state)?;
        Ok(shown)
    }

    /// New items of the sources that are followed. A source that was never
    /// looked at since following began only has its present items noted.
    pub async fn news(&self) -> Vec<(String, String)> {
        let followed: Vec<_> = self.state.lock().sources.iter().filter(|s| !s.follow.is_empty()).cloned().collect();
        let mut news = Vec::new();
        for source in followed {
            self.state.lock().recent.remove(&source.id);
            let Ok(items) = self.items(&source).await else { continue };
            let mut state = self.state.lock();
            let Some(kept) = state.sources.iter_mut().find(|s| s.id == source.id && s.follow == source.follow) else { continue };
            let first = kept.seen.is_empty();
            let fresh = items.iter().filter(|i| !kept.seen.contains(&i.id)).filter(|i| {
                let title = i.title.to_lowercase();
                !first && kept.follow.iter().all(|w| title.contains(w.as_str()))
            });
            news.extend(fresh.take(MAX_NEWS).map(|i| (source.id.clone(), i.id.clone())));
            // Feeds only list the latest, so older ones needn't be remembered.
            kept.seen = items.iter().map(|i| i.id.clone()).collect();
            let _ = self.save(&state);
        }
        news
    }

    /// A .torrent file somewhere on the public web.
    pub async fn torrent_at(&self, link: &str) -> Checked<Vec<u8>> {
        let url = public_https(link, None).ok_or_else(|| bad("Use a full https link to a .torrent file, or a magnet link."))?;
        let file = self.get(&url, MAX_TORRENT_BYTES).await?.body;
        if file.first() == Some(&b'd') { Ok(file) } else { Err(bad("That link doesn’t lead to a .torrent file.")) }
    }

    /// The magnet link or the .torrent file of a result.
    pub async fn fetch(&self, source: &str, item: &str) -> Checked<Found> {
        let gone = || InputError::new(404, "That result is gone. Search again.");
        let source = self.state.lock().sources.iter().find(|s| s.id == source).cloned().ok_or_else(gone)?;
        let items = self.items(&source).await?;
        let item = items.iter().find(|i| i.id == item).ok_or_else(gone)?;
        if is_magnet(&item.link) {
            return Ok(Found::Magnet(item.link.clone()));
        }
        let url = public_https(&item.link, None).ok_or_else(gone)?;
        Ok(Found::File(self.get(&url, MAX_TORRENT_BYTES).await?.body, item.title.clone()))
    }
}

fn host(url: &Url) -> String {
    url.host_str().unwrap_or("").to_owned()
}

fn shown(source: &Source) -> Value {
    json!({ "id": source.id, "name": source.name, "host": host(&source.url), "follow": source.follow.join(" ") })
}

/// The feed a web page announces, if any.
fn announced(page: &str, base: &Url) -> Option<Url> {
    let mut end = page.len().min(200_000);
    while !page.is_char_boundary(end) {
        end -= 1;
    }
    let lower = page[..end].to_ascii_lowercase();
    let is = |tag: &HashMap<String, String>, name: &str, wanted: &[&str]| tag.get(name).is_some_and(|v| v.to_ascii_lowercase().split_whitespace().any(|w| wanted.contains(&w)));
    let tags = Doc { text: &page[..end], lower: &lower }.tags("link");
    let feed = tags.iter().find(|t| is(t, "rel", &["alternate"]) && is(t, "type", &["application/rss+xml", "application/atom+xml"]))?;
    public_https(feed.get("href")?, Some(base))
}
