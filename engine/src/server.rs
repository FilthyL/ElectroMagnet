//! The web interface: the app's screens, and the address they talk to.

use std::collections::{BTreeMap, HashSet};
use std::convert::Infallible;
use std::io;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bytes::Bytes;
use futures::StreamExt;
use http_body_util::combinators::UnsyncBoxBody;
use http_body_util::{BodyExt, Full, Limited, StreamBody};
use hyper::body::{Body, Frame};
use hyper::header::{HeaderName, HeaderValue};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode, header};
use hyper_util::rt::{TokioIo, TokioTimer};
use parking_lot::Mutex;
use serde_json::{Map, Value, json};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, Semaphore};
use tokio::task::JoinSet;
use tokio_rustls::TlsAcceptor;
use url::Url;

use crate::auth::{Auth, COOKIE, cookie, host_allowed, random, random_text};
use crate::engine::{self, Engine};
use crate::http::Http;
use crate::meta::MAX_TORRENT_BYTES;
use crate::search::{Archive, exact_first, words};
use crate::storage::Picker;
use crate::sources::{Found, Sources};
use crate::text::{Checked, InputError, bad, extension, is_info_hash, url_encode};

include!(concat!(env!("OUT_DIR"), "/assets.rs"));

const LOOK_EVERY: Duration = Duration::from_secs(30 * 60);
const MAX_BACKUP_BYTES: usize = 8 * 1024 * 1024;
const MAX_JSON_BYTES: usize = 64 * 1024;
const MAX_CONNECTIONS: usize = 256;

type Reply = Response<UnsyncBoxBody<Bytes, io::Error>>;

const SECURITY_HEADERS: [(&str, &str); 8] = [
    (
        "content-security-policy",
        "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data: blob:; media-src 'self' blob:; connect-src 'self'; font-src 'self'; manifest-src 'self'; worker-src 'self'; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'",
    ),
    ("x-content-type-options", "nosniff"),
    ("x-frame-options", "DENY"),
    ("referrer-policy", "no-referrer"),
    ("permissions-policy", "camera=(), microphone=(), geolocation=(), payment=(), usb=(), interest-cohort=()"),
    ("cross-origin-opener-policy", "same-origin"),
    ("cross-origin-resource-policy", "same-origin"),
    ("x-dns-prefetch-control", "off"),
];

/// Files that may be shown inside the app. Everything else is only ever a download.
fn inline_type(name: &str) -> Option<&'static str> {
    Some(match extension(name).as_str() {
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        "wav" => "audio/wav",
        "ogg" | "opus" => "audio/ogg",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => return None,
    })
}

pub struct Config {
    pub data: PathBuf,
    pub downloads: PathBuf,
    /// See `engine::Config::downloads_name`.
    pub downloads_name: Option<String>,
    /// See `engine::Config::picker`.
    pub picker: Option<Arc<dyn Picker>>,
    #[cfg(feature = "testing")]
    pub offline: bool,
    pub open_port: bool,
    #[cfg(feature = "testing")]
    pub peers: Vec<std::net::SocketAddr>,
    pub extra_hosts: HashSet<String>,
    pub trust_proxy: bool,
    pub http: Arc<Http>,
}

impl Config {
    pub fn new(data: PathBuf, downloads: PathBuf) -> Self {
        Self {
            data,
            downloads,
            downloads_name: None,
            picker: None,
            #[cfg(feature = "testing")]
            offline: false,
            open_port: false,
            #[cfg(feature = "testing")]
            peers: Vec::new(),
            extra_hosts: HashSet::new(),
            trust_proxy: false,
            http: Default::default(),
        }
    }
}

struct Asset {
    kind: &'static str,
    body: &'static [u8],
    tag: String,
}

pub struct App {
    pub auth: Auth,
    pub engine: Arc<Engine>,
    archive: Archive,
    sources: Sources,
    assets: BTreeMap<&'static str, Asset>,
    extra_hosts: HashSet<String>,
    trust_proxy: bool,
    open_files: Arc<Semaphore>,
    /// An address nobody else knows, see `answers_at`.
    knock: Mutex<String>,
    heard: Notify,
}

fn reply(status: u16, kind: &str, body: impl Into<Bytes>) -> Reply {
    let body = body.into();
    let length = body.len();
    let mut reply = Response::new(Full::new(body).map_err(|e: Infallible| match e {}).boxed_unsync());
    *reply.status_mut() = StatusCode::from_u16(status).unwrap_or_default();
    set(&mut reply, "content-type", kind);
    set(&mut reply, "cache-control", "no-store");
    set(&mut reply, "content-length", &length.to_string());
    reply
}

fn send(status: u16, body: &Value) -> Reply {
    reply(status, "application/json; charset=utf-8", body.to_string())
}

fn set<B>(reply: &mut Response<B>, name: &'static str, value: &str) {
    if let Ok(value) = HeaderValue::from_str(value) {
        reply.headers_mut().insert(HeaderName::from_static(name), value);
    }
}

fn refuse(error: &InputError) -> Reply {
    send(error.status, &json!({ "error": error.message }))
}

fn head<'a, B>(request: &'a Request<B>, name: &str) -> &'a str {
    request.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or("")
}

fn session<B>(request: &Request<B>) -> Option<&str> {
    head(request, "cookie").split(';').find_map(|pair| pair.trim().strip_prefix(COOKIE)?.strip_prefix('='))
}

/// Changes must carry a header that other web pages can't send, and come from our own page.
fn same_origin<B>(request: &Request<B>) -> bool {
    let origin = head(request, "origin");
    let from_here = !request.headers().contains_key("origin") || origin.split_once("://").is_some_and(|(_, host)| host.eq_ignore_ascii_case(head(request, "host")));
    head(request, "x-electromagnet") == "1" && from_here
}

async fn body<B: Body>(request: Request<B>, limit: usize) -> Checked<Bytes>
where
    B::Error: std::error::Error + Send + Sync + 'static,
{
    let too_large = || InputError::new(413, "That upload is too large.");
    if head(&request, "content-length").parse::<usize>().is_ok_and(|n| n > limit) {
        return Err(too_large());
    }
    match tokio::time::timeout(Duration::from_secs(120), Limited::new(request.into_body(), limit).collect()).await {
        Ok(Ok(body)) => Ok(body.to_bytes()),
        Ok(Err(e)) if e.is::<http_body_util::LengthLimitError>() => Err(too_large()),
        _ => Err(bad("Bad request")),
    }
}

async fn read_json<B: Body>(request: Request<B>) -> Checked<Map<String, Value>>
where
    B::Error: std::error::Error + Send + Sync + 'static,
{
    if !head(&request, "content-type").starts_with("application/json") {
        return Err(InputError::new(415, "Expected JSON."));
    }
    let bytes = body(request, MAX_JSON_BYTES).await?;
    match serde_json::from_slice(&bytes) {
        Ok(Value::Object(map)) => Ok(map),
        _ if bytes.is_empty() => Ok(Map::new()),
        _ => Err(bad("Invalid JSON.")),
    }
}

fn text<'a>(map: &'a Map<String, Value>, key: &str) -> &'a str {
    map.get(key).and_then(Value::as_str).unwrap_or("")
}

impl App {
    pub async fn start(config: Config) -> anyhow::Result<Arc<Self>> {
        let auth = Auth::open(&config.data)?;
        let settings = engine::Config {
            picker: config.picker,
            downloads: config.downloads,
            downloads_name: config.downloads_name,
            data: config.data.clone(),
            open_port: config.open_port,
            #[cfg(feature = "testing")]
            offline: config.offline,
            #[cfg(feature = "testing")]
            peers: config.peers,
        };
        let assets = ASSETS.iter().map(|(path, kind, body)| {
            let tag = URL_SAFE_NO_PAD.encode(aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, body));
            (*path, Asset { kind, body, tag: format!("\"{tag}\"") })
        });
        let app = Arc::new(Self {
            auth,
            engine: Engine::start(settings, config.http.clone()).await?,
            archive: Archive::new(config.http.clone()),
            sources: Sources::open(&config.data, config.http),
            assets: assets.collect(),
            extra_hosts: config.extra_hosts,
            trust_proxy: config.trust_proxy,
            open_files: Arc::new(Semaphore::new(12)),
            knock: Default::default(),
            heard: Default::default(),
        });
        let watched = Arc::downgrade(&app);
        tokio::spawn(async move {
            let mut every = tokio::time::interval(LOOK_EVERY);
            while let Some(app) = {
                every.tick().await;
                watched.upgrade()
            } {
                app.look_for_news().await;
            }
        });
        Ok(app)
    }

    /// Adds what is new in the sources that are followed.
    pub async fn look_for_news(&self) {
        if self.engine.is_held() {
            return;
        }
        for (source, item) in self.sources.news().await {
            let added = match self.sources.fetch(&source, &item).await {
                Ok(Found::Magnet(link)) => self.engine.add_magnet(&link, None, false),
                Ok(Found::File(bytes, title)) => self.engine.add_file(&bytes, Some(&title), false),
                Err(e) => Err(e),
            };
            if let Err(e) = added {
                crate::log(&format!("a new item was not added: {}", e.message));
            }
        }
    }

    /// Whether requests to this port still reach us, and not nobody or another app.
    pub async fn answers_at(&self, port: u16) -> bool {
        let secret = format!("/{}", random_text(24));
        self.knock.lock().clone_from(&secret);
        let knock = async {
            let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await?;
            stream.write_all(format!("GET {secret} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").as_bytes()).await?;
            self.heard.notified().await;
            io::Result::Ok(())
        };
        matches!(tokio::time::timeout(Duration::from_secs(3), knock).await, Ok(Ok(())))
    }

    /// Answers requests until it is stopped. That also ends the conversations that are
    /// still going on, so nobody keeps talking to an engine that has been replaced.
    pub async fn serve(self: Arc<Self>, listener: TcpListener, tls: Option<TlsAcceptor>) {
        let limit = Arc::new(Semaphore::new(MAX_CONNECTIONS));
        let mut visits = JoinSet::new();
        loop {
            while visits.try_join_next().is_some() {}
            let Ok(permit) = limit.clone().acquire_owned().await else { return };
            let (stream, from) = match listener.accept().await {
                Ok(connection) => connection,
                Err(_) => {
                    tokio::time::sleep(Duration::from_millis(100)).await; // out of file handles
                    continue;
                }
            };
            let _ = stream.set_nodelay(true);
            let (app, tls) = (self.clone(), tls.clone());
            visits.spawn(async move {
                let _permit = permit;
                let secure = tls.is_some();
                let answer = service_fn(move |request| {
                    let app = app.clone();
                    async move { Ok::<_, Infallible>(app.handle(request, from.ip().to_canonical(), secure).await) }
                });
                let mut http = http1::Builder::new();
                http.timer(TokioTimer::new()).header_read_timeout(Duration::from_secs(20)).max_headers(50).max_buf_size(64 * 1024);
                match tls {
                    None => drop(http.serve_connection(TokioIo::new(stream), answer).await),
                    Some(tls) => {
                        if let Ok(Ok(stream)) = tokio::time::timeout(Duration::from_secs(20), tls.accept(stream)).await {
                            let _ = http.serve_connection(TokioIo::new(stream), answer).await;
                        }
                    }
                }
            });
        }
    }

    async fn handle<B: Body>(self: Arc<Self>, request: Request<B>, ip: IpAddr, secure: bool) -> Reply
    where
        B::Error: std::error::Error + Send + Sync + 'static,
    {
        let secure = secure || (self.trust_proxy && head(&request, "x-forwarded-proto") == "https");
        let mut reply = self.answer(request, ip, secure).await.unwrap_or_else(|e| refuse(&e));
        for (name, value) in SECURITY_HEADERS {
            if !reply.headers().contains_key(name) {
                set(&mut reply, name, value);
            }
        }
        if secure {
            set(&mut reply, "strict-transport-security", "max-age=15552000");
        }
        reply
    }

    async fn answer<B: Body>(&self, request: Request<B>, ip: IpAddr, secure: bool) -> Checked<Reply>
    where
        B::Error: std::error::Error + Send + Sync + 'static,
    {
        if !host_allowed(head(&request, "host"), &self.extra_hosts) {
            return Err(InputError::new(421, "Unknown host name. Add it to ALLOWED_HOSTS if this is intended."));
        }
        let target = request.uri().path_and_query().map_or("", |p| p.as_str());
        if target.len() > 4096 || !target.starts_with('/') {
            return Err(bad("Bad request"));
        }
        let url = Url::parse(&format!("http://localhost{target}")).map_err(|_| bad("Bad request"))?;
        let reading = matches!(*request.method(), Method::GET | Method::HEAD);
        if self.knock.lock().as_str() == url.path() {
            self.heard.notify_one();
        }
        if url.path().starts_with("/api/") {
            if !reading && !same_origin(&request) {
                return Err(InputError::new(403, "Blocked cross-site request."));
            }
            let reply = self.api(request, &url, ip, secure).await;
            if !reading {
                self.engine.save().await;
            }
            return reply;
        }
        if !reading {
            return Err(InputError::new(405, "Method not allowed"));
        }
        Ok(self.asset(&request, url.path()))
    }

    fn asset<B>(&self, request: &Request<B>, path: &str) -> Reply {
        let Some(asset) = self.assets.get(if path == "/" { "/index.html" } else { path }) else {
            return send(404, &json!({ "error": "Not found" }));
        };
        let unchanged = head(request, "if-none-match") == asset.tag;
        let mut reply = reply(if unchanged { 304 } else { 200 }, asset.kind, if unchanged { &[][..] } else { asset.body });
        if unchanged {
            reply.headers_mut().remove(header::CONTENT_LENGTH);
        }
        set(&mut reply, "cache-control", "no-cache");
        set(&mut reply, "etag", &asset.tag);
        if path == "/sw.js" {
            set(&mut reply, "service-worker-allowed", "/");
        }
        reply
    }

    async fn api<B: Body>(&self, request: Request<B>, url: &Url, ip: IpAddr, secure: bool) -> Checked<Reply>
    where
        B::Error: std::error::Error + Send + Sync + 'static,
    {
        let method = request.method().as_str().to_owned();
        let choose = url.query_pairs().any(|(k, v)| k == "choose" && v == "1");
        let query = |key: &str| url.query_pairs().find(|(k, _)| k == key).map(|(_, v)| v.into_owned()).unwrap_or_default();
        let parts: Vec<_> = url.path()["/api/".len()..].split('/').collect();
        let ok = || send(200, &json!({ "ok": true }));

        match (method.as_str(), &parts[..]) {
            ("POST", ["login"]) => {
                if self.auth.is_locked(ip) {
                    return Err(InputError::new(429, "Too many wrong attempts. Wait 15 minutes and try again."));
                }
                let map = read_json(request).await?;
                let Some(session) = self.auth.sign_in(text(&map, "secret"), ip) else {
                    tokio::time::sleep(Duration::from_millis(400 + u64::from(random(1)[0]))).await;
                    return Err(InputError::new(401, "That key or code is not right."));
                };
                let mut reply = ok();
                set(&mut reply, "set-cookie", &cookie(Some(&session), secure));
                return Ok(reply);
            }
            ("GET", ["session"]) => return Ok(send(200, &json!({ "authenticated": self.auth.is_signed_in(session(&request)) }))),
            _ => {}
        }

        // Everything below needs a signed-in session.
        if !self.auth.is_signed_in(session(&request)) {
            return Err(InputError::new(401, "Please sign in."));
        }

        Ok(match (method.as_str(), &parts[..]) {
            ("POST", ["logout"]) => {
                self.auth.sign_out(session(&request));
                let mut reply = ok();
                set(&mut reply, "set-cookie", &cookie(None, secure));
                reply
            }
            ("POST", ["pair"]) => {
                let (code, end) = self.auth.pair();
                send(200, &json!({ "code": code, "expiresAt": end }))
            }
            ("GET", ["settings"]) => send(200, &self.engine.settings()),
            ("POST", ["settings"]) => send(200, &self.engine.change_settings(&read_json(request).await?.into())),
            ("GET", ["search"]) => {
                let (typed, kind) = (query("q"), query("kind"));
                let words = words(&typed);
                // Feeds don't say what kind of thing they list, so they only join "All".
                let feeds = async {
                    if matches!(kind.as_str(), "" | "all") && !words.is_empty() { self.sources.search(&words).await } else { Vec::new() }
                };
                let (found, mut results) = tokio::join!(self.archive.search(&typed, &kind), feeds);
                match found {
                    Ok(found) => results.extend(found),
                    Err(e) if results.is_empty() => return Err(e),
                    Err(_) => {}
                }
                send(200, &json!({ "results": exact_first(results, &words) }))
            }
            ("POST", ["search"]) => {
                let map = read_json(request).await?;
                let (id, source) = (text(&map, "id"), text(&map, "source"));
                let added = if source.is_empty() {
                    self.engine.add_file(&self.archive.torrent(id).await?, Some(text(&map, "title")), choose)?
                } else {
                    match self.sources.fetch(source, id).await? {
                        Found::Magnet(link) => self.engine.add_magnet(&link, None, choose)?,
                        Found::File(bytes, title) => self.engine.add_file(&bytes, Some(&title), choose)?,
                    }
                };
                send(201, &added)
            }
            ("GET", ["search", "cover"]) => {
                let (picture, kind) = self.archive.cover(&query("id")).await?;
                let mut reply = reply(200, kind, picture);
                set(&mut reply, "cache-control", "private, max-age=86400");
                set(&mut reply, "content-security-policy", "default-src 'none'; sandbox");
                reply
            }
            ("GET", ["sources"]) => send(200, &json!({ "sources": self.sources.list() })),
            ("POST", ["sources"]) => send(201, &self.sources.add(text(&read_json(request).await?, "url")).await?),
            ("DELETE", ["sources", id]) => {
                self.sources.remove(id)?;
                ok()
            }
            ("GET", ["torrents"]) => send(200, &json!({ "torrents": self.engine.list(), "stats": self.engine.stats() })),
            ("POST", ["torrents"]) => {
                let kind = head(&request, "content-type");
                if kind.starts_with("application/x-bittorrent") || kind.starts_with("application/octet-stream") {
                    send(201, &self.engine.add_file(&body(request, MAX_TORRENT_BYTES).await?, None, choose)?)
                } else {
                    let map = read_json(request).await?;
                    let link = text(&map, "magnet").trim();
                    if link.get(..4).is_some_and(|s| s.eq_ignore_ascii_case("http")) {
                        send(201, &self.engine.add_file(&self.sources.torrent_at(link).await?, None, choose)?)
                    } else {
                        send(201, &self.engine.add_magnet(link, None, choose)?)
                    }
                }
            }
            (_, ["torrents", hash, ..]) if !is_info_hash(hash) => return Err(InputError::new(404, "Not found")),
            ("GET", ["torrents", hash]) => send(200, &self.engine.detail(hash)?),
            ("DELETE", ["torrents", hash]) => {
                self.engine.remove(hash, query("deleteFiles") == "1").await?;
                ok()
            }
            ("POST", ["torrents", hash, "pause"]) => send(200, &self.engine.pause(hash).await?),
            ("POST", ["torrents", hash, "resume"]) => send(200, &self.engine.resume(hash).await?),
            ("POST", ["torrents", hash, "files"]) => {
                let map = read_json(request).await?;
                let wanted: Vec<_> = map.get("wanted").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_u64).map(|i| i as usize).collect();
                send(200, &self.engine.choose_files(hash, &wanted).await?)
            }
            ("POST", ["torrents", hash, "limits"]) => send(200, &self.engine.limit_one(hash, &read_json(request).await?.into()).await?),
            ("POST", ["torrents", hash, "recheck"]) => send(200, &self.engine.recheck(hash).await?),
            ("POST", ["torrents", hash, "first"]) => send(200, &self.engine.move_in_queue(hash, true)?),
            ("POST", ["torrents", hash, "last"]) => send(200, &self.engine.move_in_queue(hash, false)?),
            ("POST", ["torrents", hash, "name"]) => send(200, &self.engine.rename(hash, text(&read_json(request).await?, "name"))?),
            ("POST", ["torrents", hash, "move"]) => send(200, &self.engine.move_files(hash).await?),
            ("POST", ["torrents", hash, "announce"]) => send(200, &self.engine.ask_again(hash).await?),
            ("GET", ["torrents", hash, "trackers"]) => send(200, &self.engine.trackers_of(hash)?),
            ("POST", ["torrents", hash, "trackers"]) => send(200, &self.engine.add_trackers(hash, text(&read_json(request).await?, "trackers")).await?),
            ("GET", ["torrents", hash, "peers"]) => send(200, &self.engine.peers_of(hash)?),
            ("GET", ["torrents", hash, "torrent"]) => {
                let (name, bytes) = self.engine.torrent_of(hash)?;
                attachment(&format!("{name}.torrent"), "application/x-bittorrent", bytes)
            }
            ("GET", ["backup"]) => attachment("ElectroMagnet backup.json", "application/json", self.engine.backup().to_string().into_bytes()),
            ("POST", ["backup"]) => {
                let backup = serde_json::from_slice(&body(request, MAX_BACKUP_BYTES).await?).map_err(|_| bad("That isn’t a backup of ElectroMagnet."))?;
                send(200, &json!({ "added": self.engine.restore_backup(&backup)? }))
            }
            // Makes a torrent of a file that is sent here, and shares it.
            ("POST", ["create"]) => {
                let size = head(&request, "content-length").parse().map_err(|_| bad("Bad request"))?;
                send(201, &self.engine.create(&query("name"), size, Box::pin(request.into_body())).await?)
            }
            ("POST", ["sources", id]) => send(200, &self.sources.follow(id, text(&read_json(request).await?, "words"))?),
            ("GET" | "HEAD", ["torrents", hash, "files", index]) => {
                let no_file = || InputError::new(404, "No such file.");
                let index = Some(index).filter(|i| i.len() <= 6 && i.bytes().all(|b| b.is_ascii_digit())).and_then(|i| i.parse().ok());
                let file = self.engine.open(hash, index.ok_or_else(no_file)?)?;
                self.file(&request, file, query("download") == "1").await?
            }
            _ => return Err(InputError::new(404, "Not found")),
        })
    }

    async fn file<B>(&self, request: &Request<B>, file: engine::OpenFile, download: bool) -> Checked<Reply> {
        let total = file.length;
        let wanted = head(request, "range");
        let range = if wanted.is_empty() || total == 0 { Some((0, total.saturating_sub(1))) } else { range(wanted, total) };
        let Some((start, end)) = range else {
            let mut reply = reply(416, "text/plain", "");
            set(&mut reply, "content-range", &format!("bytes */{total}"));
            return Ok(reply);
        };
        let length = if total == 0 { 0 } else { end - start + 1 };
        let mut reply = reply(if wanted.is_empty() || total == 0 { 200 } else { 206 }, "application/octet-stream", "");
        let inline = inline_type(&file.name).filter(|_| !download);
        if let Some(kind) = inline {
            set(&mut reply, "content-type", kind);
        }
        let plain: String = file.name.chars().map(|c| if matches!(c, ' '..='~') && !matches!(c, '"' | '\\') { c } else { '_' }).take(150).collect();
        let short: String = file.name.chars().take(60).collect();
        let how = if inline.is_some() { "inline" } else { "attachment" };
        set(&mut reply, "content-disposition", &format!("{how}; filename=\"{plain}\"; filename*=UTF-8''{}", url_encode(&short)));
        set(&mut reply, "accept-ranges", "bytes");
        set(&mut reply, "content-length", &length.to_string());
        // Even if something tries to open this as a page, it gets no powers.
        set(&mut reply, "content-security-policy", "default-src 'none'; img-src 'self'; media-src 'self'; style-src 'unsafe-inline'; sandbox");
        if reply.status() == 206 {
            set(&mut reply, "content-range", &format!("bytes {start}-{end}/{total}"));
        }
        if request.method() == Method::GET && length > 0 {
            let busy = |_| InputError::new(503, "Too many files are open. Try again.");
            let turn = tokio::time::timeout(Duration::from_secs(20), self.open_files.clone().acquire_owned()).await.map_err(busy)?;
            let failed = |e: anyhow::Error| {
                crate::log(&format!("could not open a file: {e:#}"));
                InputError::new(500, "Something went wrong.")
            };
            let mut stream = file.handle.stream(file.index).await.map_err(failed)?;
            stream.seek(io::SeekFrom::Start(start)).await.map_err(|e| failed(e.into()))?;
            let chunks = futures::stream::try_unfold((stream, length, turn), |(mut stream, left, turn)| async move {
                if left == 0 {
                    return Ok(None);
                }
                let mut buffer = vec![0; left.min(128 * 1024) as usize];
                // Parts that haven't arrived yet are fetched first; this waits for them.
                let read = tokio::time::timeout(Duration::from_secs(180), stream.read(&mut buffer)).await??;
                if read == 0 {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                buffer.truncate(read);
                Ok(Some((Frame::data(Bytes::from(buffer)), (stream, left - read as u64, turn))))
            });
            *reply.body_mut() = BodyExt::boxed_unsync(StreamBody::new(chunks.boxed()));
        }
        Ok(reply)
    }
}

/// Something to save as a file.
fn attachment(name: &str, kind: &str, bytes: Vec<u8>) -> Reply {
    let mut reply = reply(200, kind, bytes);
    let plain: String = name.chars().map(|c| if matches!(c, ' '..='~') && !matches!(c, '"' | '\\') { c } else { '_' }).take(150).collect();
    set(&mut reply, "content-disposition", &format!("attachment; filename=\"{plain}\"; filename*=UTF-8''{}", url_encode(name)));
    reply
}

/// The first and last byte asked for, or nothing if that makes no sense.
fn range(wanted: &str, total: u64) -> Option<(u64, u64)> {
    let (from, to) = wanted.trim().strip_prefix("bytes=")?.split_once('-')?;
    let number = |n: &str| if n.bytes().all(|b| b.is_ascii_digit()) { n.parse::<u64>().ok() } else { None };
    let (start, end) = match (from, to) {
        ("", last) => (total - number(last)?.min(total), total - 1),
        (from, "") => (number(from)?, total - 1),
        (from, to) => (number(from)?, number(to)?.min(total - 1)),
    };
    (start <= end && start < total).then_some((start, end))
}

#[cfg(test)]
mod tests {
    use super::range;

    #[test]
    fn ranges() {
        assert_eq!(range("bytes=0-9", 100), Some((0, 9)));
        assert_eq!(range("bytes=90-", 100), Some((90, 99)));
        assert_eq!(range("bytes=-10", 100), Some((90, 99)));
        assert_eq!(range("bytes=-500", 100), Some((0, 99)));
        assert_eq!(range("bytes=5-500", 100), Some((5, 99)));
        for wrong in ["bytes=-", "bytes=9-3", "bytes=100-", "bytes=-0", "bytes=a-b", "items=0-1", "bytes=0-1,3-4", "bytes=+1-2", "bytes=99999999999999999999-"] {
            assert_eq!(range(wrong, 100), None, "{wrong}");
        }
    }
}
