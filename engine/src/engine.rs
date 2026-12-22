//! The list of torrents: adding, pausing, removing and remembering them. The
//! downloading itself is done by librqbit.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use librqbit::api::TorrentIdOrHash;
use librqbit::dht::DhtPersistenceConfig;
use librqbit::limits::LimitsConfig;
use librqbit::storage::StorageFactoryExt;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, Api, ConnectionOptions, DhtSessionConfig, ListenerOptions, ManagedTorrent, PeerConnectionOptions, Session, SessionOptions,
    SessionPersistenceConfig, TorrentStats, TorrentStatsState,
};
use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::sync::Semaphore;
use tokio::task::AbortHandle;

use crate::auth::{now, private_folder, read_json, write_private};
use crate::http::Http;
use crate::meta::{File, Meta};
use crate::storage::{NO_DEVICE, Picker, Place, Places};
use crate::text::{Checked, InputError, Magnet, display_name, extension, is_info_hash, parse_magnet};
use crate::trackers::{Trackers, more_trackers};
use crate::webseed::WebSeeds;

type ManagedTorrentHandle = Arc<ManagedTorrent>;

const MAX_TORRENTS: usize = 500;
const MAX_RATE: f64 = 10.0 * 1024.0 * 1024.0 * 1024.0; // bytes/s; anything above is "unlimited"
const MIN_RATE: u32 = 16 * 1024; // one block, the least that can be asked for at once
const MAX_PEERS: usize = 200; // for each torrent
const HISTORY_LENGTH: usize = 90; // seconds of download speed kept for the graph
const MAP_CELLS: usize = 336; // squares in the piece map on the detail screen
const MAX_COVER_BYTES: u64 = 4 * 1024 * 1024;
const BLOCKED: &str = "Blocked: this torrent tried to write files outside your downloads folder.";

const KINDS: [(&str, &[&str]); 6] = [
    ("video", &["mp4", "m4v", "mov", "mkv", "avi", "webm", "mpg", "mpeg", "ts", "wmv"]),
    ("audio", &["mp3", "m4a", "m4b", "aac", "flac", "wav", "ogg", "opus"]),
    ("image", &["jpg", "jpeg", "png", "gif", "webp", "tif", "tiff"]),
    ("book", &["pdf", "epub", "mobi", "azw3", "cbz", "cbr", "txt"]),
    (
        "game",
        &[
            "nes", "sfc", "smc", "gb", "gbc", "gba", "nds", "3ds", "n64", "z64", "v64", "gen", "smd", "sms", "gg", "chd", "cso", "pbp", "rvz",
            "wbfs", "xci", "nsp", "pak", "wad", "d64", "adf",
        ],
    ),
    ("disc", &["iso", "img", "dmg"]),
];

/// The folder new torrents go to, if one was chosen.
#[derive(Debug, Clone, Default, PartialEq)]
struct Choice {
    /// How the phone's system calls it.
    id: String,
    /// How people call it.
    label: String,
}

pub struct Config {
    /// Opens folders chosen with the phone's folder picker.
    pub picker: Option<Arc<dyn Picker>>,
    pub downloads: PathBuf,
    pub data: PathBuf,
    /// No finding of other people at all. Only used by tests.
    pub offline: bool,
    /// Ask the router to let others connect.
    pub open_port: bool,
    /// People to connect to for every torrent. Only used by tests.
    pub peers: Vec<SocketAddr>,
}

#[derive(Default)]
struct Entry {
    hash: String,
    name: String,
    /// Shown instead of the torrent's own name, which is often a file name.
    title: Option<String>,
    added: u64,
    completed: Option<u64>,
    paused: bool,
    magnet: Option<String>,
    length: u64,
    progress: f64,
    error: Option<String>,
    /// The chosen folder it is saved in. Empty for the normal one.
    folder: String,
    /// Which copy of its name it is saved under. Decided when it first starts.
    copy: Option<u32>,
    meta: Option<Arc<Meta>>,
    run: Option<Run>,
}

/// A torrent that is in use, as opposed to one that is only in the list.
struct Run {
    id: u64,
    /// Set while asking other people what the torrent contains.
    looking: Option<AbortHandle>,
    handle: Option<ManagedTorrentHandle>,
    seeds: Option<WebSeeds>,
}

#[derive(Default)]
struct State {
    entries: HashMap<String, Entry>,
    download_limit: i64,
    upload_limit: i64,
    folder: Choice,
    history: VecDeque<u64>,
    runs: u64,
    changed: bool,
}

pub struct Engine {
    config: Config,
    session: Arc<Session>,
    http: Arc<Http>,
    trackers: Trackers,
    state: Mutex<State>,
    places: Places,
    /// Held while the library adds, pauses or removes something.
    gate: tokio::sync::Mutex<()>,
    covers: Semaphore,
    clock: Mutex<Option<AbortHandle>>,
}

/// A file that can be read while it is still arriving.
pub struct OpenFile {
    pub handle: ManagedTorrentHandle,
    pub index: usize,
    pub name: String,
    pub length: u64,
}

fn round(n: f64) -> f64 {
    (n * 10_000.0).round() / 10_000.0
}

fn part(have: u64, all: u64) -> f64 {
    if have >= all { 1.0 } else { ((have as f64 / all as f64) * 10_000.0).floor() / 10_000.0 }
}

fn not_found() -> InputError {
    InputError::new(404, "No such torrent.")
}

impl Entry {
    fn is_blocked(&self) -> bool {
        self.error.as_deref().is_some_and(|e| e.starts_with("Blocked"))
    }

    fn handle(&self) -> Option<&ManagedTorrentHandle> {
        self.run.as_ref()?.handle.as_ref()
    }

    /// Numbers for a torrent whose files on disk have been checked.
    fn ready(&self) -> Option<TorrentStats> {
        let stats = self.handle()?.stats();
        (!self.paused && matches!(stats.state, TorrentStatsState::Live)).then_some(stats)
    }

    fn learn(&mut self, meta: Arc<Meta>) {
        self.name.clone_from(&meta.name);
        self.length = meta.length;
        self.meta = Some(meta);
    }

    fn files(&self) -> &[File] {
        self.meta.as_ref().map_or(&[], |m| &m.files)
    }

    fn note(&mut self, stats: &TorrentStats) -> bool {
        self.progress = if stats.finished { 1.0 } else { part(stats.progress_bytes, self.length).min(0.9999) };
        let just_done = stats.finished && self.completed.is_none();
        if just_done {
            self.completed = Some(now());
        }
        just_done
    }

    fn summary(&mut self) -> Value {
        let ready = self.ready();
        if let Some(stats) = &ready {
            self.note(stats);
        }
        let status = match &ready {
            _ if self.error.is_some() => "error",
            _ if self.paused => "paused",
            None => "metadata",
            Some(stats) if stats.finished => "seeding",
            Some(_) => "downloading",
        };
        let live = ready.as_ref().and_then(|s| s.live.as_ref());
        let speed = |mbps: f64| (mbps * 1024.0 * 1024.0).round() as u64;
        let down = live.map_or(0, |l| speed(l.download_speed.mbps));
        let done = ready.as_ref().map_or_else(|| (self.progress * self.length as f64).round() as u64, |s| s.progress_bytes);
        let uploaded = ready.as_ref().map_or(0, |s| s.uploaded_bytes);
        let peers = live.map(|l| &l.snapshot.peer_stats);
        let extra = self.run.as_ref().and_then(|r| r.seeds.as_ref()).map_or(0, WebSeeds::extra);
        // What the trackers say there is. People who are connected surely exist.
        let known = librqbit_tracker_comms::swarm(&self.hash);
        let (seeds, others) = peers.map_or((0, 0), |p| {
            let seeds = (p.live_seeders as usize).saturating_sub(extra);
            (seeds, (p.live as usize).saturating_sub(extra).saturating_sub(seeds))
        });
        let files = self.files();
        // Only offered once the picture has fully arrived and been verified.
        let cover = ready.as_ref().and_then(|s| cover_index(files).filter(|c| s.file_progress.get(*c) == Some(&files[*c].length)));
        json!({
            "infoHash": self.hash,
            "name": self.title.as_ref().unwrap_or(&self.name),
            "status": status,
            "error": self.error,
            "length": self.length,
            "progress": self.progress,
            "downloaded": done,
            "uploaded": uploaded,
            "downloadSpeed": down,
            "uploadSpeed": live.map_or(0, |l| speed(l.upload_speed.mbps)),
            "peers": seeds + others,
            "seeds": seeds,
            "seedsKnown": known.map(|(s, _)| (s as usize).max(seeds)),
            "leechersKnown": known.map(|(_, l)| (l as usize).max(others)),
            "eta": (status == "downloading" && down > 0).then(|| self.length.saturating_sub(done).div_ceil(down.max(1)) * 1000),
            "ratio": (ready.is_some() && self.length > 0).then(|| round(uploaded as f64 / self.length as f64)),
            "addedAt": self.added,
            "completedAt": self.completed,
            "fileCount": self.meta.as_ref().map(|m| m.files.iter().filter(|f| !f.padding).count()),
            "kind": main_kind(files),
            "cover": cover,
        })
    }
}

impl Engine {
    pub async fn start(config: Config, http: Arc<Http>) -> anyhow::Result<Arc<Self>> {
        let mut config = config;
        fs::create_dir_all(&config.downloads).context("cannot use the downloads folder")?;
        private_folder(&config.data.join("torrents"))?;
        private_folder(&config.data.join("resume"))?;
        // Links are followed once, here, so later paths can be compared.
        config.downloads = config.downloads.canonicalize()?;
        librqbit_tracker_comms::set_address_filter(|ip| !crate::text::is_private_ip(ip));
        let places = Places::default();
        let session = match open_session(&config, &places, false).await {
            Ok(session) => session,
            Err(e) => {
                crate::log(&format!("no IPv6: {e:#}"));
                open_session(&config, &places, true).await?
            }
        };
        let engine = Arc::new(Self {
            trackers: Trackers::start(http.clone()).await?,
            session,
            http,
            config,
            places,
            state: Mutex::new(State { download_limit: -1, upload_limit: -1, history: vec![0; HISTORY_LENGTH].into(), ..Default::default() }),
            gate: Default::default(),
            covers: Semaphore::new(3),
            clock: Default::default(),
        });
        engine.restore();
        let clock = engine.clone();
        let clock = tokio::spawn(async move {
            let mut every = tokio::time::interval(Duration::from_secs(1));
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                every.tick().await;
                clock.tick().await;
            }
        });
        *engine.clock.lock() = Some(clock.abort_handle());
        Ok(engine)
    }

    pub fn downloads(&self) -> &Path {
        &self.config.downloads
    }

    // ---------- adding ----------

    pub fn add_magnet(self: &Arc<Self>, text: &str) -> Checked<Value> {
        let magnet = parse_magnet(text)?;
        self.add(magnet, None, None)
    }

    pub fn add_file(self: &Arc<Self>, bytes: &[u8], title: Option<&str>) -> Checked<Value> {
        let meta = Meta::read(bytes)?;
        let magnet =
            Magnet { hash: meta.hash.clone(), name: Some(meta.name.clone()), trackers: meta.trackers.clone(), web_seeds: meta.web_seeds.clone() };
        self.add(magnet, Some(Arc::new(meta)), title.and_then(display_name))
    }

    fn add(self: &Arc<Self>, magnet: Magnet, meta: Option<Arc<Meta>>, title: Option<String>) -> Checked<Value> {
        let mut state = self.state.lock();
        if state.entries.contains_key(&magnet.hash) {
            return Err(InputError::new(409, "That torrent is already in your list."));
        }
        if state.entries.len() >= MAX_TORRENTS {
            return Err(InputError::new(429, "You have too many torrents. Remove some first."));
        }
        let mut entry = Entry {
            name: magnet.name.clone().unwrap_or_else(|| magnet.hash.clone()),
            magnet: Some(magnet.link()),
            hash: magnet.hash,
            title,
            folder: state.folder.id.clone(),
            added: now(),
            ..Default::default()
        };
        if let Some(meta) = meta {
            self.keep(&meta);
            entry.learn(meta);
        }
        let summary = entry.summary();
        let hash = entry.hash.clone();
        state.entries.insert(hash.clone(), entry);
        state.changed = true;
        self.run(&mut state, &hash);
        Ok(summary)
    }

    fn torrent_file(&self, hash: &str) -> PathBuf {
        self.config.data.join("torrents").join(format!("{hash}.torrent"))
    }

    fn keep(&self, meta: &Meta) {
        if let Err(e) = write_private(&self.torrent_file(&meta.hash), &meta.to_bytes()) {
            crate::log(&format!("could not keep a torrent file: {e}"));
        }
    }

    // ---------- running ----------

    fn run(self: &Arc<Self>, state: &mut State, hash: &str) {
        state.runs += 1;
        let id = state.runs;
        let Some(entry) = state.entries.get_mut(hash) else { return };
        entry.run = Some(Run { id, looking: None, handle: None, seeds: None });
        let (engine, hash) = (self.clone(), hash.to_owned());
        tokio::spawn(async move {
            if let Err(e) = engine.clone().bring_up(&hash, id).await {
                crate::log(&format!("{hash}: {e:#}"));
                engine.with_run(&hash, id, |entry| {
                    entry.error = Some(friendly(&format!("{e:?}")));
                    entry.run = None;
                });
            }
        });
    }

    /// Does something with an entry, but only while it is still on the same run.
    fn with_run<R>(&self, hash: &str, id: u64, act: impl FnOnce(&mut Entry) -> R) -> Option<R> {
        let mut state = self.state.lock();
        let entry = state.entries.get_mut(hash).filter(|e| e.run.as_ref().is_some_and(|r| r.id == id))?;
        let result = act(entry);
        state.changed = true;
        Some(result)
    }

    async fn bring_up(self: Arc<Self>, hash: &str, id: u64) -> anyhow::Result<()> {
        let mut peers = self.config.peers.clone();
        let Some((known, magnet)) = self.with_run(hash, id, |e| (e.meta.clone(), e.magnet.clone())) else { return Ok(()) };
        let meta = match known {
            Some(meta) => meta,
            None => {
                let magnet = parse_magnet(magnet.as_deref().unwrap_or(hash)).map_err(|e| anyhow::anyhow!(e.message))?;
                // Runs separately, so that it can be stopped at any moment.
                let look = tokio::spawn(self.clone().look_up(magnet));
                self.with_run(hash, id, |e| if let Some(run) = &mut e.run { run.looking = Some(look.abort_handle()) });
                if self.with_run(hash, id, |_| ()).is_none() {
                    look.abort();
                }
                let (meta, seen) = match look.await {
                    Ok(Ok(found)) => found,
                    Ok(Err(refused)) => {
                        self.with_run(hash, id, |entry| {
                            entry.paused = refused.message.starts_with("Blocked");
                            entry.error = Some(refused.message);
                            entry.run = None;
                        });
                        return Ok(());
                    }
                    Err(e) if e.is_panic() => anyhow::bail!("failed while looking it up"),
                    Err(_) => return Ok(()), // stopped
                };
                peers.extend(seen);
                let meta = Arc::new(meta);
                if self.with_run(hash, id, |entry| entry.learn(meta.clone())).is_none() {
                    return Ok(());
                }
                self.keep(&meta);
                meta
            }
        };
        let seeds = match meta.web_seeds.is_empty() || self.config.offline {
            true => None,
            false => Some(WebSeeds::start(self.http.clone(), meta.clone()).await?),
        };
        peers.extend(seeds.iter().flat_map(|s| &s.addresses));

        let _gate = self.gate.lock().await;
        if self.with_run(hash, id, |e| e.paused).unwrap_or(true) {
            return Ok(());
        }
        let Some((folder, copy)) = self.with_run(hash, id, |e| (e.folder.clone(), e.copy)) else { return Ok(()) };
        let place = self.place(&folder)?;
        let (copy, meta) = match copy {
            Some(copy) => (copy, meta),
            None => {
                let (place, plain) = (place.clone(), meta.clone());
                let copy = tokio::task::spawn_blocking(move || place.free_copy(&plain)).await??;
                let meta = Arc::new(meta.as_copy(copy));
                self.with_run(hash, id, |e| (e.copy, e.meta) = (Some(copy), Some(meta.clone())));
                (copy, meta)
            }
        };
        self.places.set(hash, place.clone(), copy);
        // The library remembers what has arrived and only samples it afterwards.
        // Files that changed since then are checked completely.
        let (files, resume) = (meta.clone(), self.resume_file(hash, "bitv"));
        tokio::task::spawn_blocking(move || {
            if place.changed_since(&files.files, &resume) {
                let _ = fs::remove_file(resume);
            }
        })
        .await?;
        let options = AddTorrentOptions {
            overwrite: true,
            output_folder: Some(self.config.downloads.to_string_lossy().into_owned()),
            initial_peers: Some(peers),
            trackers: Some(self.meeting_points(&meta.trackers, meta.private)),
            ..Default::default()
        };
        let handle = match self.session.add_torrent(AddTorrent::from_bytes(meta.bare()), Some(options)).await? {
            AddTorrentResponse::Added(_, handle) => handle,
            _ => anyhow::bail!("already running"),
        };
        let kept = self.with_run(hash, id, |entry| {
            if let Some(run) = &mut entry.run {
                (run.handle, run.seeds, run.looking) = (Some(handle.clone()), seeds, None);
            }
        });
        if kept.is_none() {
            return self.session.delete(handle.id().into(), false).await; // removed in the meantime
        }
        // Fetch the artwork first so the list looks right straight away.
        if let Some(cover) = cover_index(&meta.files) {
            let engine = self.clone();
            tokio::spawn(async move {
                let Ok(_turn) = engine.covers.acquire().await else { return };
                let fetch = async {
                    let mut picture = handle.stream(cover).await?;
                    tokio::io::copy(&mut picture, &mut tokio::io::sink()).await?;
                    anyhow::Ok(())
                };
                let _ = tokio::time::timeout(Duration::from_secs(45), fetch).await;
            });
        }
        Ok(())
    }

    fn place(&self, folder: &str) -> anyhow::Result<Place> {
        if folder.is_empty() {
            return Ok(Place::Downloads(self.config.downloads.clone()));
        }
        let picker = self.config.picker.clone().ok_or_else(|| std::io::Error::from_raw_os_error(NO_DEVICE))?;
        Ok(Place::Picked(folder.to_owned(), picker))
    }

    /// Where to ask for people who share a torrent.
    fn meeting_points(&self, own: &[String], private: bool) -> Vec<String> {
        own.iter().map(|t| self.trackers.stand_in(t)).chain(more_trackers(own, private).map(str::to_owned)).collect()
    }

    /// Asks other people what a magnet link contains. Keeps trying until it is
    /// found or stopped, and only fails if the answer isn't acceptable.
    async fn look_up(self: Arc<Self>, magnet: Magnet) -> Checked<(Meta, Vec<SocketAddr>)> {
        let mut link = format!("magnet:?xt=urn:btih:{}", magnet.hash);
        // Links of private torrents always name their tracker, so without one it is public.
        for tracker in self.meeting_points(&magnet.trackers, !magnet.trackers.is_empty()) {
            link.push_str(&format!("&tr={}", crate::text::url_encode(&tracker)));
        }
        let mut wait = 5;
        loop {
            // Nothing is written yet: the list of files is only read, and then checked here.
            let peers = Some(self.config.peers.clone()).filter(|p| !p.is_empty());
            let options = AddTorrentOptions { list_only: true, initial_peers: peers, ..Default::default() };
            match self.session.add_torrent(AddTorrent::from_url(&link), Some(options)).await {
                Ok(AddTorrentResponse::ListOnly(found)) => {
                    let mut meta = Meta::read(&found.torrent_bytes)
                        .map_err(|e| if e.message.contains("outside") { InputError::new(400, BLOCKED) } else { e })?;
                    if meta.hash != magnet.hash {
                        return Err(InputError::new(400, "Something went wrong with this torrent."));
                    }
                    (meta.trackers, meta.web_seeds) = (magnet.trackers, magnet.web_seeds);
                    return Ok((meta, found.seen_peers));
                }
                Ok(_) => {}
                Err(e) if is_escape(&e) => return Err(InputError::new(400, BLOCKED)),
                Err(e) => crate::log(&format!("{}: not found yet: {e:#}", magnet.hash)),
            }
            tokio::time::sleep(Duration::from_secs(wait)).await;
            wait = (wait * 2).min(120);
        }
    }

    // ---------- controls ----------

    pub async fn pause(self: &Arc<Self>, hash: &str) -> Checked<Value> {
        self.change(hash, |entry| {
            entry.paused = true;
            if let Some(looking) = entry.run.as_mut().and_then(|r| r.looking.take()) {
                looking.abort();
            }
        })?;
        let _gate = self.gate.lock().await;
        let handle = self.change(hash, |entry| {
            if entry.handle().is_none() {
                entry.run = None;
            }
            entry.handle().cloned().filter(|_| entry.paused)
        })?;
        if let Some(handle) = handle {
            let _ = self.session.pause(&handle).await; // fails only if it already is
        }
        self.change(hash, Entry::summary)
    }

    pub async fn resume(self: &Arc<Self>, hash: &str) -> Checked<Value> {
        if self.change(hash, |e| e.is_blocked())? {
            return Err(InputError::new(409, "This torrent was blocked for safety and cannot be resumed."));
        }
        let _gate = self.gate.lock().await;
        let folder = self.state.lock().folder.id.clone();
        let running = self.change(hash, |entry| {
            // It never got to save anything, so it can still go to the folder chosen now.
            if entry.copy.is_none() {
                entry.folder.clone_from(&folder);
            }
            entry.paused = false;
            entry.error = None;
            entry.run.is_some().then(|| entry.handle().cloned())
        })?;
        match running {
            Some(Some(handle)) if handle.is_paused() => {
                if let Err(e) = self.session.unpause(&handle).await {
                    crate::log(&format!("{hash}: {e:#}"));
                }
            }
            Some(_) => {}
            None => self.run(&mut self.state.lock(), hash),
        }
        self.change(hash, Entry::summary)
    }

    pub async fn remove(&self, hash: &str, delete_files: bool) -> Checked<()> {
        let entry = {
            let mut state = self.state.lock();
            state.changed = true;
            state.entries.remove(hash).ok_or_else(not_found)?
        };
        if let Some(looking) = entry.run.as_ref().and_then(|r| r.looking.as_ref()) {
            looking.abort();
        }
        let _gate = self.gate.lock().await;
        if let Some(handle) = entry.handle() {
            self.forget(handle).await;
        }
        for file in [self.torrent_file(hash), self.resume_file(hash, "torrent"), self.resume_file(hash, "bitv")] {
            let _ = fs::remove_file(file);
        }
        self.places.forget(hash);
        librqbit_tracker_comms::forget_swarm(hash);
        // Without a copy it never got as far as writing anything.
        if let (Some(meta), Some(_), true, false, Ok(place)) = (entry.meta.clone(), entry.copy, delete_files, entry.is_blocked(), self.place(&entry.folder)) {
            let _ = tokio::task::spawn_blocking(move || place.delete(&meta.files)).await;
        }
        Ok(())
    }

    fn resume_file(&self, hash: &str, kind: &str) -> PathBuf {
        self.config.data.join("resume").join(format!("{hash}.{kind}"))
    }

    async fn forget(&self, handle: &ManagedTorrentHandle) {
        if let Err(e) = self.session.delete(TorrentIdOrHash::Id(handle.id()), false).await {
            crate::log(&format!("could not stop a torrent: {e:#}"));
        }
    }

    fn change<R>(&self, hash: &str, act: impl FnOnce(&mut Entry) -> R) -> Checked<R> {
        let mut state = self.state.lock();
        let result = act(state.entries.get_mut(hash).ok_or_else(not_found)?);
        state.changed = true;
        Ok(result)
    }

    pub fn settings(&self) -> Value {
        let state = self.state.lock();
        let normal = state.folder.id.is_empty();
        let folder = if normal { self.config.downloads.to_string_lossy().into_owned() } else { state.folder.label.clone() };
        json!({ "downloadLimit": state.download_limit, "uploadLimit": state.upload_limit, "downloadDir": folder, "ownFolder": !normal })
    }

    /// Where new torrents go from now on: a folder from the phone's picker, or
    /// the normal one if `id` is empty. Only the app itself can call this, never
    /// a web page.
    pub fn choose_folder(&self, id: &str, label: &str) {
        let mut state = self.state.lock();
        state.folder = Choice { id: id.to_owned(), label: display_name(label).unwrap_or_default() };
        state.changed = true;
    }

    pub fn change_settings(&self, input: &Value) -> Value {
        let clean = |v: &Value| {
            let n = v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()).unwrap_or(-1.0);
            if n > 0.0 && n < MAX_RATE { n as i64 } else { -1 }
        };
        {
            let mut state = self.state.lock();
            if let Some(limit) = input.get("downloadLimit") {
                state.download_limit = clean(limit);
            }
            if let Some(limit) = input.get("uploadLimit") {
                state.upload_limit = clean(limit);
            }
            state.changed = true;
            let rate = |limit: i64| std::num::NonZeroU32::new(u32::try_from(limit).map_or(if limit > 0 { u32::MAX } else { 0 }, |l| if l == 0 { 0 } else { l.max(MIN_RATE) }));
            self.session.ratelimits.set_download_bps(rate(state.download_limit));
            self.session.ratelimits.set_upload_bps(rate(state.upload_limit));
        }
        self.settings()
    }

    // ---------- reading ----------

    pub fn list(&self) -> Vec<Value> {
        let mut state = self.state.lock();
        let mut entries: Vec<_> = state.entries.values_mut().collect();
        entries.sort_by(|a, b| b.added.cmp(&a.added).then_with(|| a.hash.cmp(&b.hash)));
        entries.into_iter().map(Entry::summary).collect()
    }

    pub fn stats(&self) -> Value {
        let state = self.state.lock();
        let (down, up) = state.speed();
        json!({ "downloadSpeed": down, "uploadSpeed": up, "history": state.history })
    }

    pub fn detail(&self, hash: &str) -> Checked<Value> {
        let mut state = self.state.lock();
        let entry = state.entries.get_mut(hash).ok_or_else(not_found)?;
        let mut detail = entry.summary();
        let ready = entry.ready();
        let files: Vec<_> = entry.files().iter().enumerate().filter(|(_, f)| !f.padding).map(|(index, f)| {
            let have = ready.as_ref().and_then(|s| s.file_progress.get(index)).map(|have| part(*have, f.length));
            json!({ "index": index, "name": f.name, "path": f.path, "length": f.length, "progress": have.or((entry.progress >= 1.0).then_some(1.0)) })
        }).collect();
        let shape = ready.as_ref().and(entry.meta.as_ref());
        let pieces = ready.as_ref().filter(|s| !s.finished).and_then(|_| {
            let (have, count) = Api::new(self.session.clone(), None).api_dump_haves(entry.handle()?.id().into()).ok()?;
            Some(piece_map(count as usize, MAP_CELLS, |i| have.get(i).is_some_and(|b| *b)))
        });
        detail["folder"] = json!(entry.folder);
        detail["torrentName"] = json!(entry.name);
        detail["magnet"] = json!(entry.magnet);
        detail["files"] = json!(files);
        detail["pieces"] = json!(pieces);
        detail["pieceCount"] = json!(shape.map(|m| m.piece_count()));
        detail["pieceLength"] = json!(shape.map(|m| m.piece_length));
        Ok(detail)
    }

    pub fn open(&self, hash: &str, index: usize) -> Checked<OpenFile> {
        let state = self.state.lock();
        let entry = state.entries.get(hash).ok_or_else(not_found)?;
        if entry.ready().is_none() {
            return Err(InputError::new(409, if entry.paused { "Resume the torrent to open its files." } else { "This torrent is not ready yet." }));
        }
        let file = entry.files().get(index).filter(|f| !f.padding).ok_or_else(|| InputError::new(404, "No such file."))?;
        Ok(OpenFile { handle: entry.handle().cloned().ok_or_else(not_found)?, index, name: file.name.clone(), length: file.length })
    }

    /// What the phone's notification shows, and whether the phone has to stay awake.
    pub fn status(&self) -> Value {
        let mut state = self.state.lock();
        let (mut busy, mut speed) = (0, 0);
        for entry in state.entries.values_mut() {
            let summary = entry.summary();
            if matches!(summary["status"].as_str(), Some("downloading" | "metadata")) {
                busy += 1;
                speed += summary["downloadSpeed"].as_u64().unwrap_or(0);
            }
        }
        let done = state.entries.values().filter(|e| e.completed.is_some()).max_by_key(|e| e.completed);
        let done = done.map(|e| json!({ "id": e.hash, "name": e.title.as_ref().unwrap_or(&e.name), "at": e.completed }));
        json!({ "downloading": busy, "speed": speed, "done": done })
    }

    // ---------- every second ----------

    async fn tick(&self) {
        let mut failed = Vec::new();
        let mut astray = Vec::new();
        let save = {
            let mut state = self.state.lock();
            let (down, _) = state.speed();
            state.history.push_back(down);
            state.history.pop_front();
            let mut changed = false;
            for entry in state.entries.values_mut() {
                let Some(handle) = entry.handle().cloned() else { continue };
                let stats = handle.stats();
                match stats.state {
                    TorrentStatsState::Error => {
                        crate::log(&format!("{}: {}", entry.hash, stats.error.as_deref().unwrap_or("stopped")));
                        entry.error = Some(friendly(stats.error.as_deref().unwrap_or("")));
                        entry.run = None;
                        failed.push(handle);
                        changed = true;
                    }
                    TorrentStatsState::Live if entry.paused => astray.push((handle, true)),
                    TorrentStatsState::Live => changed |= entry.note(&stats),
                    // Pausing during the first check of the disk only takes effect later.
                    TorrentStatsState::Paused | TorrentStatsState::Initializing { paused: true } if !entry.paused => astray.push((handle, false)),
                    _ => {}
                }
            }
            state.changed |= changed;
            std::mem::take(&mut state.changed).then(|| state.to_json())
        };
        if !failed.is_empty() || !astray.is_empty() {
            // If something is being added or paused right now, wait for the next round.
            let Ok(_gate) = self.gate.try_lock() else {
                for handle in failed {
                    let _ = self.gate.lock().await;
                    self.forget(&handle).await;
                }
                return;
            };
            for handle in failed {
                self.forget(&handle).await;
            }
            for (handle, pause) in astray {
                let _ = if pause { self.session.pause(&handle).await } else { self.session.unpause(&handle).await };
            }
        }
        if let Some(data) = save {
            self.write(data).await;
        }
    }

    // ---------- remembering ----------

    async fn write(&self, data: Value) {
        let path = self.config.data.join("state.json");
        let written = tokio::task::spawn_blocking(move || write_private(&path, &serde_json::to_vec_pretty(&data)?)).await;
        if !matches!(written, Ok(Ok(()))) {
            crate::log("could not save the list");
            self.state.lock().changed = true;
        }
    }

    fn restore(self: &Arc<Self>) {
        let Some(saved) = read_json(&self.config.data.join("state.json")) else { return };
        self.change_settings(&saved["settings"]);
        let mut state = self.state.lock();
        let text = |key: &str| saved["settings"]["folder"][key].as_str().unwrap_or("").to_owned();
        state.folder = Choice { id: text("id"), label: text("label") };
        for item in saved["torrents"].as_array().into_iter().flatten() {
            let Some(hash) = item["infoHash"].as_str().filter(|h| is_info_hash(h)) else { continue };
            let number = |key: &str| item[key].as_f64().filter(|n| *n > 0.0);
            let mut entry = Entry {
                hash: hash.to_owned(),
                name: item["name"].as_str().and_then(display_name).unwrap_or_else(|| hash.to_owned()),
                title: item["title"].as_str().and_then(display_name),
                added: number("addedAt").map_or_else(now, |n| n as u64),
                completed: number("completedAt").map(|n| n as u64),
                paused: item["paused"].as_bool().unwrap_or(false),
                magnet: item["magnet"].as_str().map(str::to_owned),
                length: number("length").unwrap_or(0.0) as u64,
                progress: number("progress").unwrap_or(0.0).min(1.0),
                folder: item["folder"].as_str().unwrap_or("").to_owned(),
                // Lists from before there were copies don't mention them.
                copy: item["copy"].as_u64().map(|n| n as u32).or_else(|| self.resume_file(hash, "bitv").exists().then_some(0)),
                ..Default::default()
            };
            if let Some(mut meta) = fs::read(self.torrent_file(hash)).ok().and_then(|b| Meta::read(&b).ok()).filter(|m| m.hash == hash) {
                // Files that came through a magnet link may lack its addresses.
                if let Some(magnet) = entry.magnet.as_deref().and_then(|m| parse_magnet(m).ok()) {
                    if meta.trackers.is_empty() {
                        meta.trackers = magnet.trackers;
                    }
                    if meta.web_seeds.is_empty() {
                        meta.web_seeds = magnet.web_seeds;
                    }
                }
                entry.learn(Arc::new(meta.as_copy(entry.copy.unwrap_or(0))));
            }
            let paused = entry.paused;
            state.entries.insert(hash.to_owned(), entry);
            if !paused {
                self.run(&mut state, hash);
            }
        }
    }

    /// Saves everything and stops.
    pub async fn close(&self) {
        if let Some(clock) = self.clock.lock().take() {
            clock.abort();
        }
        let data = self.state.lock().to_json();
        self.write(data).await;
        self.session.stop().await;
    }
}

impl State {
    fn speed(&self) -> (u64, u64) {
        let speeds = self.entries.values().filter(|e| !e.paused).filter_map(|e| e.handle()?.live());
        speeds.fold((0, 0), |(down, up), live| (down + live.down_speed_estimator().bps(), up + live.up_speed_estimator().bps()))
    }

    fn to_json(&self) -> Value {
        let torrents: Vec<_> = self.entries.values().map(|e| {
            json!({
                "infoHash": e.hash,
                "name": e.name,
                "title": e.title,
                "addedAt": e.added,
                "completedAt": e.completed,
                "paused": e.paused || e.is_blocked(),
                "magnet": e.magnet,
                "length": e.length,
                "progress": e.progress,
                "folder": e.folder,
                "copy": e.copy,
            })
        }).collect();
        let folder = json!({ "id": self.folder.id, "label": self.folder.label });
        json!({ "version": 1, "settings": { "downloadLimit": self.download_limit, "uploadLimit": self.upload_limit, "folder": folder }, "torrents": torrents })
    }
}

async fn open_session(config: &Config, places: &Places, ipv4_only: bool) -> anyhow::Result<Arc<Session>> {
    let resume = config.data.join("resume");
    // The library remembers which pieces have arrived, so files aren't checked
    // in full at every start. Its own list isn't used: ours decides what runs.
    let _ = fs::remove_file(resume.join("session.json"));
    let options = SessionOptions {
        dht: (!config.offline).then(|| DhtSessionConfig {
            persistence: Some(DhtPersistenceConfig { config_filename: Some(config.data.join("dht.json")), ..Default::default() }),
            ..Default::default()
        }),
        disable_trackers: config.offline,
        disable_local_service_discovery: config.offline,
        fastresume: true,
        persistence: Some(SessionPersistenceConfig::Json { folder: Some(resume) }),
        listen: (!config.offline).then(|| ListenerOptions { enable_upnp_port_forwarding: config.open_port, ipv4_only, ..Default::default() }),
        // Many addresses on the list are gone by now; don't wait long for those.
        connect: Some(ConnectionOptions {
            peer_opts: Some(PeerConnectionOptions { connect_timeout: Some(Duration::from_secs(5)), ..Default::default() }),
            ..Default::default()
        }),
        default_storage_factory: Some(places.clone().boxed()),
        ratelimits: LimitsConfig::default(),
        runtime_worker_threads: Some(24),
        ipv4_only,
        peer_limit: Some(MAX_PEERS),
        client_name_and_version: Some(concat!("ElectroMagnet ", env!("CARGO_PKG_VERSION")).to_owned()),
        ..Default::default()
    };
    Session::new_with_opts(config.downloads.clone(), options).await
}

fn is_escape(error: &anyhow::Error) -> bool {
    use librqbit_core::Error::{BadTorrentPathTraversal, BadTorrentSeparatorInName};
    error.chain().any(|e| matches!(e.downcast_ref(), Some(BadTorrentPathTraversal | BadTorrentSeparatorInName)))
}

fn friendly(error: &str) -> String {
    let message = if error.contains("os error 28") || error.contains("No space left") {
        "The disk is full."
    } else if error.contains("os error 13") || error.contains("Permission denied") || error.contains("os error 1)") {
        "No permission to write to the downloads folder."
    } else if error.contains("os error 19)") {
        "The folder it is saved in can’t be reached. If it is on a memory card, put that back. Otherwise choose the folder again in Settings."
    } else if error.contains("os error 27)") {
        "This memory card can’t hold files this large."
    } else {
        "Something went wrong with this torrent."
    };
    message.to_owned()
}

/// What a torrent mostly is, judged by which kind of file takes up most space.
pub fn main_kind(files: &[File]) -> &'static str {
    let mut totals: Vec<(&str, u64)> = Vec::new();
    for file in files.iter().filter(|f| !f.padding) {
        let ext = extension(&file.name);
        let kind = KINDS.iter().find(|(_, list)| list.contains(&ext.as_str())).map_or("other", |(kind, _)| kind);
        match totals.iter_mut().find(|(k, _)| *k == kind) {
            Some((_, total)) => *total += file.length,
            None => totals.push((kind, file.length)),
        }
    }
    totals.iter().rev().max_by_key(|(_, total)| *total).map_or("other", |(kind, _)| kind)
}

/// The picture to use as artwork, if any. Named covers win, then the only picture.
pub fn cover_index(files: &[File]) -> Option<usize> {
    const NAMES: [&str; 7] = ["cover", "poster", "folder", "front", "album", "artwork", "__ia_thumb"];
    let is_picture = |f: &File| !f.padding && ["jpg", "jpeg", "png", "webp"].contains(&extension(&f.name).as_str()) && (1..=MAX_COVER_BYTES).contains(&f.length);
    let is_named = |f: &File| {
        let name = f.name.to_ascii_lowercase();
        NAMES.iter().any(|n| name.strip_prefix(n).is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')))
    };
    let mut pictures = files.iter().enumerate().filter(|(_, f)| is_picture(f));
    if let Some((index, _)) = pictures.clone().find(|(_, f)| is_named(f)) {
        return Some(index);
    }
    let only = pictures.next()?.0;
    pictures.next().is_none().then_some(only)
}

/// Which parts have arrived, as one digit per cell: 0 is nothing, 1-8 is partly there, 9 is complete.
pub fn piece_map(count: usize, cells: usize, have: impl Fn(usize) -> bool) -> String {
    let cells = cells.min(count);
    (0..cells).map(|c| {
        let (from, to) = (c * count / cells, (c + 1) * count / cells);
        let there = (from..to).filter(|i| have(*i)).count();
        let digit = if there == to - from { 9 } else { (there * 8).div_ceil(to - from) };
        char::from(b'0' + digit as u8)
    }).collect()
}
