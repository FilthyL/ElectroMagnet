//! The list of torrents: adding, pausing, removing and remembering them. The
//! downloading itself is done by librqbit.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::fs;
use std::net::SocketAddr;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Context;
use bytes::Buf;
use http_body_util::BodyExt;
use hyper::body::Body;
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
use crate::meta::{File, Meta, numbered, single_file};
use crate::pace::Pace;
use crate::router::{self, Door};
use crate::rules::{self, PHONE_REASONS, Rules, TURN};
use crate::storage::{NO_DEVICE, Picker, Place, Places};
use crate::text::{Checked, InputError, Magnet, bad, disk_part, display_name, extension, filter_trackers, is_info_hash, parse_magnet};
use crate::trackers::{Trackers, more_trackers};
use crate::webseed::WebSeeds;

type ManagedTorrentHandle = Arc<ManagedTorrent>;

const MAX_TORRENTS: usize = 500;
const MAX_RATE: f64 = 10.0 * 1024.0 * 1024.0 * 1024.0; // bytes/s; anything above is "unlimited"
const MIN_RATE: u32 = 16 * 1024; // one block, the least that can be asked for at once
const MAX_CREATED: u64 = 1 << 40;
const MAX_PEERS: usize = 200; // for each torrent
const MORE_PEERS: usize = 400; // with "Max seeds"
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

impl Config {
    fn is_offline(&self) -> bool {
        #[cfg(feature = "testing")]
        return self.offline;
        #[cfg(not(feature = "testing"))]
        false
    }

    fn friends(&self) -> Vec<SocketAddr> {
        #[cfg(feature = "testing")]
        return self.peers.clone();
        #[cfg(not(feature = "testing"))]
        Vec::new()
    }
}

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
    /// What to call that folder, if its path would mean nothing to people.
    pub downloads_name: Option<String>,
    pub data: PathBuf,
    /// No finding of other people at all.
    #[cfg(feature = "testing")]
    pub offline: bool,
    /// Ask the router to let others connect.
    pub open_port: bool,
    /// People to connect to for every torrent.
    #[cfg(feature = "testing")]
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
    /// The files that are wanted. None for all of them.
    only: Option<BTreeSet<usize>>,
    /// Stays still until someone has said which files are wanted.
    choosing: bool,
    /// Why it isn't running although it isn't paused, see `rules`.
    waiting: Option<&'static str>,
    /// Its place in the queue. Lower comes first.
    order: u64,
    download_limit: i64,
    upload_limit: i64,
    /// From earlier runs. The library only counts the current one.
    uploaded_before: u64,
    uploaded_now: u64,
    seeded_seconds: u64,
    /// While its files go to another folder: how far that is.
    moving: Option<f64>,
    pace: Pace,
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
    rules: Rules,
    /// Everything rests until it is let go again.
    all_paused: bool,
    /// Why the phone's app makes everything wait.
    held: Option<&'static str>,
    /// Whether a VPN is on, if somebody can tell.
    vpn: Option<bool>,
    /// The port the router keeps open for others, if any.
    door: Option<Door>,
    /// The speed limits in use, to notice when others apply.
    limits: Option<(i64, i64)>,
    total_down: u64,
    total_up: u64,
    /// What the library had counted when the totals were last updated.
    counted: (u64, u64),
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
    saving: tokio::sync::Mutex<()>,
    /// Calls for a `tick` at once instead of within a second.
    now: tokio::sync::Notify,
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

    /// Whether it should be still, for whatever reason.
    fn rests(&self) -> bool {
        self.paused || self.waiting.is_some() || self.moving.is_some() || (self.choosing && self.meta.is_some())
    }

    fn is_done(&self) -> bool {
        self.completed.is_some()
    }

    fn wants(&self, index: usize) -> bool {
        self.only.as_ref().is_none_or(|only| only.contains(&index))
    }

    /// The size of the files that are wanted.
    fn measure(&mut self) {
        if let Some(meta) = &self.meta {
            self.length = meta.files.iter().enumerate().filter(|(i, _)| self.wants(*i)).map(|(_, f)| f.length).sum();
        }
    }

    /// Numbers for a torrent whose files on disk have been checked.
    fn ready(&self) -> Option<TorrentStats> {
        let stats = self.handle()?.stats();
        (!self.rests() && matches!(stats.state, TorrentStatsState::Live)).then_some(stats)
    }

    fn learn(&mut self, meta: Arc<Meta>) {
        self.name.clone_from(&meta.name);
        self.meta = Some(meta);
        self.measure();
    }

    fn files(&self) -> &[File] {
        self.meta.as_ref().map_or(&[], |m| &m.files)
    }

    fn note(&mut self, stats: &TorrentStats) -> bool {
        self.uploaded_now = stats.uploaded_bytes;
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
            _ if self.moving.is_some() => "moving",
            _ if self.paused => "paused",
            _ if self.choosing && self.meta.is_some() => "choosing",
            _ if self.waiting.is_some() => "waiting",
            None => "metadata",
            Some(stats) if stats.finished => "seeding",
            Some(_) => "downloading",
        };
        let live = ready.as_ref().and_then(|s| s.live.as_ref());
        let (down, up) = live.map_or((0, 0), |_| self.pace.speed());
        let checked = ready.as_ref().map_or_else(|| (self.progress * self.length as f64).round() as u64, |s| s.progress_bytes);
        // Pieces only count once they are complete and checked. What has arrived of
        // the next ones is shown too, or big pieces would make it stand still and jump.
        let arriving = live.zip(self.meta.as_ref()).map_or(0, |(l, meta)| {
            let most = u64::from(meta.piece_length) * (l.snapshot.peer_stats.live as u64).max(1);
            l.snapshot.fetched_bytes.saturating_sub(l.snapshot.downloaded_and_checked_bytes).min(most)
        });
        let done = if status == "downloading" { (checked + arriving).min(self.length.saturating_sub(1)).max(checked) } else { checked };
        let progress = if status == "downloading" { part(done, self.length).max(self.progress) } else { self.progress };
        let uploaded = self.uploaded_before + self.uploaded_now;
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
        let cover = ready.as_ref().and_then(|s| cover_index(files).filter(|c| self.wants(*c) && s.file_progress.get(*c) == Some(&files[*c].length)));
        json!({
            "infoHash": self.hash,
            "name": self.title.as_ref().unwrap_or(&self.name),
            "status": status,
            "error": self.error,
            "length": self.length,
            "progress": progress,
            "downloaded": done,
            "uploaded": uploaded,
            "downloadSpeed": down,
            "uploadSpeed": up,
            "peers": seeds + others,
            "seeds": seeds,
            "seedsKnown": known.map(|(s, _)| (s as usize).max(seeds)),
            "leechersKnown": known.map(|(_, l)| (l as usize).max(others)),
            "eta": (status == "downloading" && down > 0).then(|| self.length.saturating_sub(done).div_ceil(self.pace.steady().max(1)) * 1000),
            "ratio": (self.length > 0).then(|| round(uploaded as f64 / self.length as f64)),
            "waitingFor": self.waiting,
            "order": self.order,
            "moving": self.moving,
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
            saving: Default::default(),
            now: Default::default(),
            clock: Default::default(),
        });
        engine.restore();
        let clock = engine.clone();
        let clock = tokio::spawn(async move {
            let mut every = tokio::time::interval(Duration::from_secs(1));
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = every.tick() => {}
                    () = clock.now.notified() => {}
                }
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

    /// With `choose`, nothing is downloaded until someone picks the files.
    pub fn add_magnet(self: &Arc<Self>, text: &str, title: Option<&str>, choose: bool) -> Checked<Value> {
        let magnet = parse_magnet(text)?;
        self.add(magnet, None, title.and_then(display_name), choose)
    }

    pub fn add_file(self: &Arc<Self>, bytes: &[u8], title: Option<&str>, choose: bool) -> Checked<Value> {
        let meta = Meta::read(bytes)?;
        let magnet =
            Magnet { hash: meta.hash.clone(), name: Some(meta.name.clone()), trackers: meta.trackers.clone(), web_seeds: meta.web_seeds.clone() };
        self.add(magnet, Some(Arc::new(meta)), title.and_then(display_name), choose)
    }

    fn add(self: &Arc<Self>, magnet: Magnet, meta: Option<Arc<Meta>>, title: Option<String>, choose: bool) -> Checked<Value> {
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
            order: state.entries.values().map(|e| e.order + 1).max().unwrap_or(0),
            choosing: choose,
            download_limit: -1,
            upload_limit: -1,
            ..Default::default()
        };
        if let Some(meta) = meta {
            self.keep(&meta);
            entry.learn(meta);
        }
        let hash = entry.hash.clone();
        state.entries.insert(hash.clone(), entry);
        state.changed = true;
        self.arrange(&mut state);
        Ok(state.entries.get_mut(&hash).ok_or_else(not_found)?.summary())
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

    /// Decides who may run and who waits, and starts what isn't running yet.
    /// Those that have to stop are stopped by the next `tick`.
    fn arrange(self: &Arc<Self>, state: &mut State) {
        let all = if state.all_paused { Some("all") } else { state.held };
        let mut turns = if state.rules.at_once == 0 { usize::MAX } else { state.rules.at_once as usize };
        let mut line: Vec<_> = state.entries.values().filter(|e| !e.is_blocked()).map(|e| (e.order, e.added, e.hash.clone())).collect();
        line.sort();
        let mut start = Vec::new();
        for (_, _, hash) in line {
            let Some(entry) = state.entries.get_mut(&hash) else { continue };
            let still = entry.paused || entry.error.is_some() || entry.moving.is_some() || (entry.choosing && entry.meta.is_some());
            entry.waiting = if still {
                None
            } else if all.is_some() {
                all
            } else if entry.is_done() {
                None
            } else if turns == 0 {
                Some(TURN)
            } else {
                turns -= 1;
                None
            };
            if entry.rests() {
                // Looking up a link has no handle that could be paused.
                if let Some(looking) = entry.run.as_mut().filter(|r| r.handle.is_none()).and_then(|r| r.looking.take()) {
                    looking.abort();
                    entry.run = None;
                }
            } else if entry.error.is_none() && entry.run.is_none() {
                start.push(hash);
            }
        }
        for hash in start {
            self.run(state, &hash);
        }
    }

    fn run(self: &Arc<Self>, state: &mut State, hash: &str) {
        state.runs += 1;
        let id = state.runs;
        let Some(entry) = state.entries.get_mut(hash) else { return };
        entry.run = Some(Run { id, looking: None, handle: None, seeds: None });
        let (engine, hash) = (self.clone(), hash.to_owned());
        tokio::spawn(async move {
            if let Err(e) = engine.clone().bring_up(&hash, id).await {
                crate::log(&format!("a torrent had a problem: {e:#}"));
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
        let mut peers = self.config.friends();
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
                if self.with_run(hash, id, |entry| if entry.choosing { entry.run = None; true } else { false }).unwrap_or(true) {
                    return Ok(());
                }
                meta
            }
        };
        let seeds = match meta.web_seeds.is_empty() || self.config.is_offline() {
            true => None,
            false => Some(WebSeeds::start(self.http.clone(), meta.clone()).await?),
        };
        peers.extend(seeds.iter().flat_map(|s| &s.addresses));

        let _gate = self.gate.lock().await;
        // Resting in the meantime: forget this run, so that a new one can follow.
        if self.with_run(hash, id, |e| if e.rests() { e.run = None; true } else { false }).unwrap_or(true) {
            return Ok(());
        }
        let most = if self.state.lock().rules.max_seeds { MORE_PEERS } else { MAX_PEERS };
        let wanted = self.with_run(hash, id, |e| (e.folder.clone(), e.copy, e.only.clone(), e.download_limit, e.upload_limit));
        let Some((folder, copy, only, down, up)) = wanted else { return Ok(()) };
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
            only_files: only.as_ref().map(|only| only.iter().copied().collect()),
            ratelimits: LimitsConfig { download_bps: rate(down), upload_bps: rate(up) },
            peer_limit: Some(most),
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
        if let Some(cover) = cover_index(&meta.files).filter(|c| only.is_none_or(|only| only.contains(c))) {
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
            let peers = Some(self.config.friends()).filter(|p| !p.is_empty());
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
                Err(e) => crate::log(&format!("a link was not found yet: {e:#}")),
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
            Some(Some(handle)) if handle.is_paused() && !self.change(hash, |e| e.rests())? => {
                if let Err(e) = self.session.unpause(&handle).await {
                    crate::log(&format!("a torrent had a problem: {e:#}"));
                }
            }
            _ => {}
        }
        self.arrange(&mut self.state.lock());
        self.change(hash, Entry::summary)
    }

    /// Which files are wanted. Also starts a torrent that was waiting for this.
    pub async fn choose_files(self: &Arc<Self>, hash: &str, wanted: &[usize]) -> Checked<Value> {
        let _gate = self.gate.lock().await;
        let handle = self.change(hash, |entry| {
            let Some(meta) = &entry.meta else { return Err(InputError::new(409, "Its files aren’t known yet.")) };
            let files = || meta.files.iter().enumerate().filter(|(_, f)| !f.padding).map(|(i, _)| i);
            let only: BTreeSet<_> = files().filter(|i| wanted.contains(i)).collect();
            if only.is_empty() {
                return Err(bad("Choose at least one file."));
            }
            if entry.moving.is_some() || entry.handle().is_some_and(|h| matches!(h.stats().state, TorrentStatsState::Initializing { .. })) {
                return Err(InputError::new(409, "It is still being checked. Try again in a moment."));
            }
            let (all, count) = (only.len() == files().count(), meta.files.len());
            entry.only = (!all).then_some(only);
            entry.choosing = false;
            entry.measure();
            // Whether it is complete depends on what is wanted.
            entry.completed = None;
            Ok(entry.handle().cloned().map(|h| (h, count)))
        })??;
        if let Some((handle, count)) = handle {
            let only: HashSet<_> = self.change(hash, |e| (0..count).filter(|i| e.wants(*i)).collect())?;
            if let Err(e) = self.session.update_only_files(&handle, &only).await {
                crate::log(&format!("a torrent had a problem: {e:#}"));
                return Err(InputError::new(409, "It is still being checked. Try again in a moment."));
            }
        }
        self.arrange(&mut self.state.lock());
        self.change(hash, Entry::summary)
    }

    /// Speed limits for one torrent.
    pub async fn limit_one(self: &Arc<Self>, hash: &str, input: &Value) -> Checked<Value> {
        let changed = self.change(hash, |entry| {
            let new = (clean(&input["downloadLimit"]), clean(&input["uploadLimit"]));
            let old = (entry.download_limit, entry.upload_limit);
            (entry.download_limit, entry.upload_limit) = new;
            old != new
        })?;
        if changed {
            self.restart(hash, true).await?;
        }
        self.change(hash, Entry::summary)
    }

    /// Reads everything on disk again and fetches whatever is wrong.
    pub async fn recheck(self: &Arc<Self>, hash: &str) -> Checked<Value> {
        self.restart(hash, false).await?;
        self.change(hash, Entry::summary)
    }

    /// Stops a torrent and starts it anew, for changes the library only takes
    /// over at the start. With `trust` it remembers which pieces it has.
    async fn restart(self: &Arc<Self>, hash: &str, trust: bool) -> Checked<()> {
        let _gate = self.gate.lock().await;
        self.stop(hash, trust).await?;
        self.arrange(&mut self.state.lock());
        Ok(())
    }

    /// Takes a torrent away from the library, but not from the list.
    async fn stop(&self, hash: &str, trust: bool) -> Checked<()> {
        let handle = self.change(hash, |entry| {
            if let Some(looking) = entry.run.as_mut().and_then(|r| r.looking.take()) {
                looking.abort();
            }
            let handle = entry.handle().cloned();
            if let Some(stats) = handle.as_ref().map(|h| h.stats()).filter(|s| matches!(s.state, TorrentStatsState::Live)) {
                entry.note(&stats);
            }
            entry.uploaded_before += std::mem::take(&mut entry.uploaded_now);
            entry.error = None;
            entry.run = None;
            handle
        })?;
        let bits = self.resume_file(hash, "bitv");
        let mut known = None;
        if let Some(handle) = handle {
            let _ = self.session.pause(&handle).await;
            known = self.known_pieces(&handle);
            self.forget(&handle).await;
        }
        match known.filter(|_| trust) {
            // Only pieces that were checked are in there, so at worst a few are fetched again.
            Some(known) => drop(fs::write(&bits, known)),
            None if !trust => drop(fs::remove_file(&bits)),
            None => {}
        }
        Ok(())
    }

    /// The pieces it has. What the library has on disk about this can be a little behind.
    fn known_pieces(&self, handle: &ManagedTorrentHandle) -> Option<Vec<u8>> {
        Api::new(self.session.clone(), None).api_dump_haves(handle.id().into()).ok().map(|(have, _)| have.as_raw_slice().to_vec())
    }

    /// First in the queue, or last.
    pub fn move_in_queue(self: &Arc<Self>, hash: &str, first: bool) -> Checked<Value> {
        let mut state = self.state.lock();
        if !state.entries.contains_key(hash) {
            return Err(not_found());
        }
        let mut line: Vec<_> = state.entries.values().filter(|e| e.hash != hash).map(|e| (e.order, e.added, e.hash.clone())).collect();
        line.sort();
        let mut line: Vec<_> = line.into_iter().map(|(_, _, h)| h).collect();
        line.insert(if first { 0 } else { line.len() }, hash.to_owned());
        for (order, hash) in line.iter().enumerate() {
            if let Some(entry) = state.entries.get_mut(hash) {
                entry.order = order as u64;
            }
        }
        state.changed = true;
        self.arrange(&mut state);
        Ok(state.entries.get_mut(hash).ok_or_else(not_found)?.summary())
    }

    /// Changes the name in the list. The files keep theirs.
    pub fn rename(&self, hash: &str, title: &str) -> Checked<Value> {
        self.change(hash, |entry| {
            entry.title = display_name(title);
            entry.summary()
        })
    }

    pub async fn add_trackers(self: &Arc<Self>, hash: &str, text: &str) -> Checked<Value> {
        let new = filter_trackers(text.split_whitespace().take(50));
        if new.is_empty() {
            return Err(bad("Paste one or more tracker links, starting with https:// or udp://."));
        }
        let meta = self.change(hash, |entry| {
            let Some(meta) = &entry.meta else { return Err(InputError::new(409, "Its files aren’t known yet.")) };
            let mut meta = Meta::clone(meta);
            meta.trackers.extend(new.into_iter().filter(|t| !meta.trackers.contains(t)).collect::<Vec<_>>());
            meta.trackers.truncate(100);
            entry.meta = Some(Arc::new(meta.clone()));
            if let Some(mut magnet) = entry.magnet.as_deref().and_then(|m| parse_magnet(m).ok()) {
                magnet.trackers.clone_from(&meta.trackers);
                entry.magnet = Some(magnet.link());
            }
            Ok(meta)
        })??;
        self.keep(&meta);
        self.restart(hash, true).await?;
        self.trackers_of(hash)
    }

    /// Asks everyone for more people right away.
    pub async fn ask_again(self: &Arc<Self>, hash: &str) -> Checked<Value> {
        let _gate = self.gate.lock().await;
        if let Some(handle) = self.change(hash, |e| e.handle().filter(|_| !e.rests()).cloned())? {
            let again = async {
                self.session.pause(&handle).await?;
                self.session.unpause(&handle).await
            };
            if let Err(e) = again.await {
                crate::log(&format!("a torrent had a problem: {e:#}"));
            }
        }
        self.change(hash, Entry::summary)
    }

    /// The trackers in use, and what each of them says.
    pub fn trackers_of(&self, hash: &str) -> Checked<Value> {
        let state = self.state.lock();
        let entry = state.entries.get(hash).ok_or_else(not_found)?;
        let own = entry.meta.as_ref().map(|m| m.trackers.clone()).or_else(|| Some(parse_magnet(entry.magnet.as_deref()?).ok()?.trackers)).unwrap_or_default();
        let private = entry.meta.as_ref().is_some_and(|m| m.private);
        let said = librqbit_tracker_comms::swarm_by_tracker(hash);
        let line = |address: &str, used: &str, own: bool| {
            let said = said.get(used);
            json!({ "address": address, "own": own, "seeds": said.map(|s| s.0), "leechers": said.map(|s| s.1) })
        };
        let mut all: Vec<_> = own.iter().map(|t| line(t, &self.trackers.stand_in(t), true)).collect();
        all.extend(more_trackers(&own, private).map(|t| line(t, t, false)));
        Ok(json!({ "trackers": all, "private": private }))
    }

    /// Everyone who is connected.
    pub fn peers_of(&self, hash: &str) -> Checked<Value> {
        let state = self.state.lock();
        let entry = state.entries.get(hash).ok_or_else(not_found)?;
        let ours: HashSet<_> = entry.run.iter().filter_map(|r| r.seeds.as_ref()).flat_map(|s| s.addresses.iter().map(ToString::to_string)).collect();
        let Some(live) = entry.ready().and_then(|_| entry.handle()?.live()) else { return Ok(json!({ "peers": [] })) };
        let snapshot = serde_json::to_value(live.per_peer_stats_snapshot(Default::default())).unwrap_or_default();
        let mut web = (0, 0u64);
        let mut peers = Vec::new();
        for (address, peer) in snapshot["peers"].as_object().into_iter().flatten().filter(|(_, p)| p["state"] == "live") {
            let count = |key: &str| peer["counters"][key].as_u64().unwrap_or(0);
            if ours.contains(address) {
                web = (web.0 + 1, web.1 + count("fetched_bytes"));
                continue;
            }
            let client = peer["client_name"].as_str().and_then(display_name);
            peers.push(json!({ "address": address, "client": client, "down": count("fetched_bytes"), "up": count("uploaded_bytes") }));
        }
        peers.sort_by_key(|p| std::cmp::Reverse(p["down"].as_u64().unwrap_or(0) + p["up"].as_u64().unwrap_or(0)));
        if web.0 > 0 {
            peers.insert(0, json!({ "address": null, "client": "Web server", "down": web.1, "up": 0 }));
        }
        Ok(json!({ "peers": peers }))
    }

    /// The .torrent file, for sharing.
    pub fn torrent_of(&self, hash: &str) -> Checked<(String, Vec<u8>)> {
        let state = self.state.lock();
        let entry = state.entries.get(hash).ok_or_else(not_found)?;
        let meta = entry.meta.as_ref().ok_or_else(|| InputError::new(409, "Its files aren’t known yet."))?;
        Ok((entry.title.as_ref().unwrap_or(&entry.name).clone(), meta.to_bytes()))
    }

    // ---------- moving to another folder ----------

    /// Moves a torrent's files to the folder that is chosen now.
    pub async fn move_files(self: &Arc<Self>, hash: &str) -> Checked<Value> {
        let gate = self.gate.lock().await;
        let to = self.state.lock().folder.id.clone();
        self.change(hash, |entry| {
            if entry.moving.is_some() {
                return Err(InputError::new(409, "It is already being moved."));
            }
            if entry.folder == to {
                return Err(InputError::new(409, "It is already in that folder."));
            }
            entry.moving = Some(0.0);
            Ok(())
        })??;
        self.stop(hash, true).await?;
        drop(gate);
        let (engine, hash_too) = (self.clone(), hash.to_owned());
        tokio::spawn(async move {
            let moved = engine.clone().carry(&hash_too, &to).await;
            let _ = engine.change(&hash_too, |entry| {
                entry.moving = None;
                match moved {
                    Ok(()) => {}
                    Err(e) => {
                        crate::log(&format!("could not move a torrent: {e:#}"));
                        entry.error = Some(format!("Not moved. {}", friendly(&format!("{e:?}"))));
                    }
                }
            });
            engine.arrange(&mut engine.state.lock());
        });
        self.change(hash, Entry::summary)
    }

    async fn carry(self: Arc<Self>, hash: &str, to: &str) -> anyhow::Result<()> {
        let (from, copy, meta) = self.change(hash, |e| (e.folder.clone(), e.copy, e.meta.clone())).map_err(|e| anyhow::anyhow!(e.message))?;
        let (Some(meta), Some(_)) = (meta, copy) else {
            // Nothing was saved yet, so there is nothing to carry.
            let _ = self.change(hash, |e| e.folder = to.to_owned());
            return Ok(());
        };
        let (old, new) = (self.place(&from)?, self.place(to)?);
        let plain = Meta::read(&meta.to_bytes()).map_err(|e| anyhow::anyhow!(e.message))?;
        let (engine, name, wanted) = (self.clone(), hash.to_owned(), meta.clone());
        let (copy, target) = tokio::task::spawn_blocking(move || {
            let copy = new.free_copy(&plain)?;
            let target = wanted.as_copy_of(&plain, copy);
            let total: u64 = wanted.files.iter().map(|f| f.length).sum();
            let mut done = 0;
            for (a, b) in wanted.files.iter().zip(&target.files).filter(|(a, _)| !a.padding) {
                let Ok(mut source) = old.open(&a.path, false) else { continue }; // not wanted, or not there yet
                let mut into = new.open(&b.path, true)?;
                let mut buffer = vec![0; 1024 * 1024];
                loop {
                    let read = std::io::Read::read(&mut source, &mut buffer)?;
                    if read == 0 {
                        break;
                    }
                    std::io::Write::write_all(&mut into, &buffer[..read])?;
                    done += read as u64;
                    // Removed from the list in the meantime.
                    if engine.change(&name, |e| e.moving = Some(part(done, total.max(1)))).is_err() {
                        new.delete(&target.files);
                        anyhow::bail!("removed");
                    }
                }
                into.sync_all()?;
            }
            // Everything has arrived, so the old files can go.
            old.delete(&wanted.files);
            anyhow::Ok((copy, target))
        })
        .await??;
        let bits = self.resume_file(hash, "bitv");
        if let Ok(known) = fs::read(&bits) {
            let _ = fs::write(&bits, known); // newer than the files again, so they aren't all read
        }
        let _ = self.change(hash, |e| (e.folder, e.copy, e.meta) = (to.to_owned(), Some(copy), Some(Arc::new(target))));
        Ok(())
    }

    // ---------- making a torrent ----------

    /// Saves what is sent as a file, and shares it as a new torrent.
    pub async fn create<B>(self: &Arc<Self>, name: &str, size: u64, mut data: B) -> Checked<Value>
    where
        B: Body + Unpin,
        B::Error: std::error::Error + Send + Sync + 'static,
    {
        let failed = |e: std::io::Error| InputError::new(500, &friendly(&format!("{e:?} {e}")));
        let name = display_name(name).map(|n| disk_part(&n)).ok_or_else(|| bad("That file has no name."))?;
        if size == 0 || size > MAX_CREATED {
            return Err(bad("That file is empty or too large."));
        }
        let place = self.place(&self.state.lock().folder.id.clone()).map_err(|_| InputError::new(500, &friendly("os error 19)")))?;
        // Around a thousand pieces, as is usual.
        let piece = (size / 1000).next_power_of_two().clamp(16 * 1024, 16 * 1024 * 1024) as usize;
        let one = |copy| numbered(&[File { name: name.clone(), path: name.clone(), length: size, original: vec![], padding: false }], copy).remove(0);
        let new = (0..100).map(one).find(|f| place.open(&f.path, false).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound));
        let new = new.ok_or_else(|| InputError::new(500, &friendly("Permission denied")))?;
        let mut file = place.open(&new.path, true).map_err(failed)?;
        let (mut hashes, mut part, mut left) = (Vec::new(), Vec::with_capacity(piece), size);
        let received = async {
            while left > 0 {
                let frame = tokio::time::timeout(Duration::from_secs(60), data.frame()).await.ok().flatten();
                let Some(Ok(frame)) = frame else { return Err(bad("The file didn’t arrive completely.")) };
                let Ok(mut bytes) = frame.into_data() else { continue };
                while bytes.has_remaining() {
                    let now = bytes.remaining().min(piece - part.len()).min(left as usize);
                    if now == 0 {
                        return Err(bad("The file is longer than announced."));
                    }
                    part.extend_from_slice(&bytes.copy_to_bytes(now));
                    left -= now as u64;
                    if part.len() == piece || left == 0 {
                        let full = std::mem::replace(&mut part, Vec::with_capacity(piece));
                        let done = tokio::task::spawn_blocking(move || {
                            std::io::Write::write_all(&mut file, &full)?;
                            std::io::Result::Ok((file, crate::meta::sha1(&full)))
                        });
                        let hash;
                        (file, hash) = done.await.map_err(|_| InputError::new(500, "Something went wrong."))?.map_err(failed)?;
                        hashes.extend(hash);
                    }
                }
            }
            Ok(())
        };
        let result = match received.await {
            Ok(()) => self.add_file(&single_file(&new.path, size, piece, &hashes), None, false),
            Err(e) => Err(e),
        };
        if result.is_err() {
            place.delete(&[new]);
        }
        result
    }

    // ---------- keeping a copy of the list ----------

    /// The whole list, to put back later or on another phone.
    pub fn backup(&self) -> Value {
        let state = self.state.lock();
        let mut entries: Vec<_> = state.entries.values().filter(|e| !e.is_blocked()).collect();
        entries.sort_by_key(|e| (e.order, e.added));
        let list: Vec<_> = entries.iter().map(|e| json!({ "title": e.title, "magnet": e.magnet, "only": e.only, "paused": e.paused })).collect();
        json!({ "electromagnet": 1, "torrents": list })
    }

    /// Adds what isn't there yet. Returns how many that were.
    pub fn restore_backup(self: &Arc<Self>, backup: &Value) -> Checked<usize> {
        if backup["electromagnet"] != 1 {
            return Err(bad("That isn’t a backup of ElectroMagnet."));
        }
        let mut added = 0;
        for item in backup["torrents"].as_array().into_iter().flatten().take(MAX_TORRENTS) {
            let Some(magnet) = item["magnet"].as_str() else { continue };
            let Ok(summary) = self.add_magnet(magnet, item["title"].as_str(), false) else { continue };
            added += 1;
            let only: Option<BTreeSet<usize>> = item["only"].as_array().map(|only| only.iter().filter_map(|i| i.as_u64().map(|i| i as usize)).collect());
            let _ = self.change(summary["infoHash"].as_str().unwrap_or(""), |entry| {
                entry.only = only.filter(|o| !o.is_empty());
                entry.paused = item["paused"].as_bool().unwrap_or(false);
            });
        }
        self.arrange(&mut self.state.lock());
        Ok(added)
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
        let folder = match (&self.config.downloads_name, normal) {
            (_, false) => state.folder.label.clone(),
            (Some(name), true) => name.clone(),
            (None, true) => self.config.downloads.to_string_lossy().into_owned(),
        };
        let mut all = json!({
            "vpn": state.vpn, "portOpen": state.door.as_ref().map(Door::is_open),
            "downloadLimit": state.download_limit, "uploadLimit": state.upload_limit, "downloadDir": folder, "ownFolder": !normal,
            "allPaused": state.all_paused, "totalDown": state.total_down, "totalUp": state.total_up,
        });
        if let (Some(all), Value::Object(rules)) = (all.as_object_mut(), state.rules.to_json()) {
            all.extend(rules);
        }
        all
    }

    /// Where new torrents go from now on: a folder from the phone's picker, or
    /// the normal one if `id` is empty. Only the app itself can call this, never
    /// a web page.
    pub fn choose_folder(&self, id: &str, label: &str) {
        let mut state = self.state.lock();
        state.folder = Choice { id: id.to_owned(), label: display_name(label).unwrap_or_default() };
        state.changed = true;
    }

    pub fn change_settings(self: &Arc<Self>, input: &Value) -> Value {
        let mut again = Vec::new();
        {
            let mut state = self.state.lock();
            if let Some(limit) = input.get("downloadLimit") {
                state.download_limit = clean(limit);
            }
            if let Some(limit) = input.get("uploadLimit") {
                state.upload_limit = clean(limit);
            }
            let before = state.rules.max_seeds;
            state.rules.change(input, clean);
            if state.rules.max_seeds != before {
                // The number of connections is fixed once a torrent runs.
                again.extend(state.entries.values().filter(|e| !e.is_done() && e.handle().is_some()).map(|e| e.hash.clone()));
            }
            self.answer_the_door(&mut state);
            if let Some(paused) = input.get("allPaused").and_then(Value::as_bool) {
                state.all_paused = paused;
                self.now.notify_one();
            }
            state.changed = true;
            self.limit(&mut state);
            self.arrange(&mut state);
        }
        if !again.is_empty() {
            let engine = self.clone();
            tokio::spawn(async move {
                for hash in again {
                    let _ = engine.restart(&hash, true).await;
                }
            });
        }
        self.settings()
    }

    /// Whoever can tell says whether a VPN is on. Until then no port is opened.
    pub fn vpn(&self, on: bool) {
        let mut state = self.state.lock();
        state.vpn = Some(on);
        self.answer_the_door(&mut state);
    }

    /// Opens a port on the router or closes it, whichever is right now.
    fn answer_the_door(&self, state: &mut State) {
        let busy = state.entries.values().any(|e| !e.rests() && e.handle().is_some());
        // Finding the router takes a permission on iPhones that only Apple hands out.
        let wanted = busy && !cfg!(target_os = "ios") && state.rules.opens_port(state.vpn);
        if wanted != state.door.is_some() {
            state.door = self.session.announce_port().filter(|_| wanted).map(|port| Door::open(port, router::EVERYONE));
        }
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
        json!({ "downloadSpeed": down, "uploadSpeed": up, "history": state.history, "allPaused": state.all_paused })
    }

    pub fn detail(&self, hash: &str) -> Checked<Value> {
        let mut state = self.state.lock();
        let entry = state.entries.get_mut(hash).ok_or_else(not_found)?;
        let mut detail = entry.summary();
        let ready = entry.ready();
        let files: Vec<_> = entry.files().iter().enumerate().filter(|(_, f)| !f.padding).map(|(index, f)| {
            let have = ready.as_ref().and_then(|s| s.file_progress.get(index)).map(|have| part(*have, f.length));
            json!({ "index": index, "wanted": entry.wants(index), "name": f.name, "path": f.path, "length": f.length, "progress": have.or((entry.progress >= 1.0).then_some(1.0)) })
        }).collect();
        let shape = ready.as_ref().and(entry.meta.as_ref());
        let pieces = ready.as_ref().filter(|s| !s.finished).and_then(|_| {
            let (have, count) = Api::new(self.session.clone(), None).api_dump_haves(entry.handle()?.id().into()).ok()?;
            Some(piece_map(count as usize, MAP_CELLS, |i| have.get(i).is_some_and(|b| *b)))
        });
        detail["folder"] = json!(entry.folder);
        detail["downloadLimit"] = json!(entry.download_limit);
        detail["uploadLimit"] = json!(entry.upload_limit);
        detail["private"] = json!(entry.meta.as_ref().is_some_and(|m| m.private));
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
        let counted = self.count(&mut state);
        state.changed |= counted;
        let (mut busy, mut speed, mut left, mut waiting, mut resting) = (0, 0, 0, 0, 0);
        for entry in state.entries.values_mut() {
            let summary = entry.summary();
            if matches!(summary["status"].as_str(), Some("downloading" | "metadata")) {
                busy += 1;
                speed += summary["downloadSpeed"].as_u64().unwrap_or(0);
                left += entry.length.saturating_sub(summary["downloaded"].as_u64().unwrap_or(0));
            }
            // Those that go on by themselves once the phone allows it again.
            resting += u32::from(entry.waiting == Some("all") && !entry.is_done());
            waiting += u32::from(entry.waiting.is_some_and(|w| PHONE_REASONS.contains(&w)) && !entry.is_done());
        }
        let done = state.entries.values().filter(|e| e.completed.is_some()).max_by_key(|e| e.completed);
        let done = done.map(|e| json!({ "id": e.hash, "name": e.title.as_ref().unwrap_or(&e.name), "at": e.completed }));
        json!({ "downloading": busy, "speed": speed, "left": left, "arrived": state.total_down, "done": done, "waiting": waiting, "resting": resting, "held": state.held, "vpn": state.vpn, "allPaused": state.all_paused, "rules": state.rules.to_json() })
    }

    /// Adds what was sent and received since the last time to the totals.
    fn count(&self, state: &mut State) -> bool {
        let counters = self.session.stats_snapshot().counters;
        let now = (counters.fetched_bytes, counters.uploaded_bytes);
        let (down, up) = (now.0.saturating_sub(state.counted.0), now.1.saturating_sub(state.counted.1));
        state.counted = now;
        state.total_down += down;
        state.total_up += up;
        down + up > 0
    }

    /// Uses the speed limits that apply at this time of day.
    fn limit(&self, state: &mut State) {
        let night = state.rules.is_night(rules::minute_now());
        let limits = if night { (state.rules.night_down, state.rules.night_up) } else { (state.download_limit, state.upload_limit) };
        if state.limits != Some(limits) {
            state.limits = Some(limits);
            self.session.ratelimits.set_download_bps(rate(limits.0));
            self.session.ratelimits.set_upload_bps(rate(limits.1));
        }
    }

    /// The phone's app says why nothing may run now, such as no Wi-Fi, or that all is well.
    pub fn hold(self: &Arc<Self>, reason: &str) {
        let mut state = self.state.lock();
        let held = PHONE_REASONS.into_iter().find(|r| *r == reason);
        if state.held != held {
            state.held = held;
            self.arrange(&mut state);
            self.now.notify_one(); // without Wi-Fi or the VPN, every moment counts
        }
    }

    pub fn is_held(&self) -> bool {
        let state = self.state.lock();
        state.held.is_some() || state.all_paused
    }

    pub fn pause_all(self: &Arc<Self>, pause: bool) {
        self.change_settings(&json!({ "allPaused": pause }));
    }

    // ---------- every second ----------

    async fn tick(self: &Arc<Self>) {
        let mut failed = Vec::new();
        let mut astray = Vec::new();
        {
            let mut state = self.state.lock();
            state.measure();
            self.answer_the_door(&mut state);
            let (down, _) = state.speed();
            state.history.push_back(down);
            state.history.pop_front();
            let mut changed = self.count(&mut state);
            self.limit(&mut state);
            let rules = state.rules.clone();
            for entry in state.entries.values_mut() {
                let Some(handle) = entry.handle().cloned() else { continue };
                let stats = handle.stats();
                match stats.state {
                    TorrentStatsState::Error => {
                        crate::log(&format!("a torrent stopped: {}", stats.error.as_deref().unwrap_or("unknown")));
                        entry.error = Some(friendly(stats.error.as_deref().unwrap_or("")));
                        entry.run = None;
                        failed.push(handle);
                        changed = true;
                    }
                    TorrentStatsState::Live if entry.rests() => {
                        entry.note(&stats);
                        entry.uploaded_before += std::mem::take(&mut entry.uploaded_now);
                        astray.push((handle, true));
                        changed = true;
                    }
                    TorrentStatsState::Live => {
                        changed |= entry.note(&stats);
                        if stats.finished {
                            entry.seeded_seconds += 1;
                            if rules.is_seeded_enough(entry.uploaded_before + entry.uploaded_now, entry.length, entry.seeded_seconds / 60) {
                                entry.paused = true;
                                changed = true;
                            }
                        }
                    }
                    // Pausing during the first check of the disk only takes effect later.
                    TorrentStatsState::Paused | TorrentStatsState::Initializing { paused: true } if !entry.rests() => astray.push((handle, false)),
                    _ => {}
                }
            }
            state.changed |= changed;
            self.arrange(&mut state);
        }
        if !failed.is_empty() || !astray.is_empty() {
            // If something is being added or paused right now, wait for the next round.
            let Ok(_gate) = self.gate.try_lock() else {
                for handle in failed {
                    let _ = self.gate.lock().await;
                    self.forget(&handle).await;
                }
                self.save().await;
                return;
            };
            for handle in failed {
                self.forget(&handle).await;
            }
            for (handle, pause) in astray {
                let _ = if pause { self.session.pause(&handle).await } else { self.session.unpause(&handle).await };
            }
        }
        self.save().await;
    }

    // ---------- remembering ----------

    /// Saves the list if anything changed. Called after everything someone does,
    /// because the phone may close the app at any moment.
    pub async fn save(&self) {
        // One at a time, so that an older list can't replace a newer one.
        let _turn = self.saving.lock().await;
        let data = {
            let mut state = self.state.lock();
            std::mem::take(&mut state.changed).then(|| state.to_json())
        };
        if let Some(data) = data {
            self.write(data).await;
        }
    }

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
        let total = |key: &str| saved["settings"][key].as_u64().unwrap_or(0);
        (state.total_down, state.total_up) = (total("totalDown"), total("totalUp"));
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
                only: item["only"].as_array().map(|only| only.iter().filter_map(|i| i.as_u64().map(|i| i as usize)).collect()),
                choosing: item["choosing"].as_bool().unwrap_or(false),
                order: number("order").map_or(0, |n| n as u64),
                download_limit: clean(&item["downloadLimit"]),
                upload_limit: clean(&item["uploadLimit"]),
                uploaded_before: number("uploaded").map_or(0, |n| n as u64),
                seeded_seconds: number("seeded").map_or(0, |n| n as u64),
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
            state.entries.insert(hash.to_owned(), entry);
        }
        self.arrange(&mut state);
    }

    /// Saves everything and stops.
    pub async fn close(&self) {
        if let Some(clock) = self.clock.lock().take() {
            clock.abort();
        }
        self.trackers.stop();
        let _gate = self.gate.lock().await;
        let mut running = Vec::new();
        {
            let mut state = self.state.lock();
            for entry in state.entries.values_mut() {
                entry.summary(); // takes over the latest numbers
                let Some(run) = entry.run.take() else { continue };
                if let Some(looking) = run.looking {
                    looking.abort();
                }
                running.extend(run.handle.map(|handle| (self.resume_file(&entry.hash, "bitv"), handle)));
            }
            state.changed = true;
            state.door = None;
        }
        self.save().await;
        for (bits, handle) in running {
            let _ = self.session.pause(&handle).await;
            // Otherwise all of its files would have to be read again next time.
            if let Some(known) = self.known_pieces(&handle) {
                let _ = fs::write(bits, known);
            }
        }
        self.session.stop().await;
    }
}

impl State {
    fn speed(&self) -> (u64, u64) {
        let speeds = self.entries.values().filter(|e| !e.rests()).map(|e| e.pace.speed());
        speeds.fold((0, 0), |sum, speed| (sum.0 + speed.0, sum.1 + speed.1))
    }

    fn measure(&mut self) {
        let now = Instant::now();
        for entry in self.entries.values_mut() {
            let counted = entry.handle().filter(|_| !entry.rests()).and_then(|h| h.live()).map(|l| l.stats_snapshot());
            match counted {
                Some(counted) => entry.pace.mark(now, counted.fetched_bytes, counted.uploaded_bytes),
                None => entry.pace.stop(),
            }
        }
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
                "only": e.only,
                "choosing": e.choosing,
                "order": e.order,
                "downloadLimit": e.download_limit,
                "uploadLimit": e.upload_limit,
                "uploaded": e.uploaded_before + e.uploaded_now,
                "seeded": e.seeded_seconds,
            })
        }).collect();
        let folder = json!({ "id": self.folder.id, "label": self.folder.label });
        let mut settings = self.rules.to_json();
        settings["downloadLimit"] = json!(self.download_limit);
        settings["uploadLimit"] = json!(self.upload_limit);
        settings["folder"] = folder;
        settings["allPaused"] = json!(self.all_paused);
        settings["totalDown"] = json!(self.total_down);
        settings["totalUp"] = json!(self.total_up);
        json!({ "version": 1, "settings": settings, "torrents": torrents })
    }
}

/// A limit as the library wants it.
fn rate(limit: i64) -> Option<NonZeroU32> {
    NonZeroU32::new(match u32::try_from(limit) {
        Ok(0) => 0,
        Ok(limit) => limit.max(MIN_RATE),
        Err(_) if limit > 0 => u32::MAX,
        Err(_) => 0,
    })
}

/// A limit as someone typed it. Anything odd means none.
fn clean(v: &Value) -> i64 {
    let n = v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()).unwrap_or(-1.0);
    if n > 0.0 && n < MAX_RATE { n as i64 } else { -1 }
}

async fn open_session(config: &Config, places: &Places, ipv4_only: bool) -> anyhow::Result<Arc<Session>> {
    let resume = config.data.join("resume");
    // The library remembers which pieces have arrived, so files aren't checked
    // in full at every start. Its own list isn't used: ours decides what runs.
    let _ = fs::remove_file(resume.join("session.json"));
    let options = SessionOptions {
        dht: (!config.is_offline()).then(|| DhtSessionConfig {
            persistence: Some(DhtPersistenceConfig { config_filename: Some(config.data.join("dht.json")), ..Default::default() }),
            ..Default::default()
        }),
        disable_trackers: config.is_offline(),
        // Finding people on the same Wi-Fi needs a permission on iPhones that only Apple hands out.
        disable_local_service_discovery: config.is_offline() || cfg!(target_os = "ios"),
        fastresume: true,
        persistence: Some(SessionPersistenceConfig::Json { folder: Some(resume) }),
        listen: (!config.is_offline()).then(|| ListenerOptions { enable_upnp_port_forwarding: config.open_port, ipv4_only, ..Default::default() }),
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
