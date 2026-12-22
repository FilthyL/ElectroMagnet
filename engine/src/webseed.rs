//! Web seeds: ordinary web servers that hold a torrent's files. The Internet
//! Archive relies on them. The torrent library doesn't know about them, so this
//! acts as a few peers on this device that have everything, and fetches each
//! piece from the web when the library asks for it. The library only asks each
//! peer for so much at a time, so it takes several to use a fast connection.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use bytes::Bytes;
use parking_lot::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, mpsc};
use tokio::task::{AbortHandle, JoinSet};
use url::Url;

use crate::http::{Ask, Failure, Http};
use crate::meta::{File, Meta};
use crate::text::{is_public_web, url_encode};

const MAX_BLOCK: u32 = 128 * 1024;
const MAX_MESSAGE: u32 = 256 * 1024;
const MEMORY: u32 = 24 * 1024 * 1024; // for pieces on their way
const MAX_AT_ONCE: u32 = 6; // as many connections as a web browser would open
const WHOLE_FILE: u64 = 4 * 1024 * 1024;
/// Shorter than the library's patience, so slow servers don't get us dropped.
const STILL_HERE: Duration = Duration::from_secs(4);

pub struct WebSeeds {
    pub addresses: Vec<SocketAddr>,
    open: Arc<AtomicUsize>,
    task: AbortHandle,
}

impl Drop for WebSeeds {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Source {
    http: Arc<Http>,
    meta: Arc<Meta>,
    /// Where each file was finally found, to skip the redirect next time.
    found: Mutex<HashMap<(usize, usize), Url>>,
    /// Pieces the servers have wrong or not at all. Those are left to other peers.
    missing: Mutex<HashSet<u32>>,
    room: Semaphore,
}

impl WebSeeds {
    pub async fn start(http: Arc<Http>, meta: Arc<Meta>) -> io::Result<Self> {
        let at_once = (MEMORY / meta.piece_length).clamp(1, MAX_AT_ONCE) as usize;
        let source = Arc::new(Source { http, meta, found: Default::default(), missing: Default::default(), room: Semaphore::new(at_once) });
        let open = Arc::new(AtomicUsize::new(0));
        let mut addresses = Vec::new();
        let mut peers = JoinSet::new();
        for _ in 0..at_once {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
            addresses.push(listener.local_addr()?);
            let (source, open) = (source.clone(), open.clone());
            peers.spawn(async move {
                // One visitor at a time: the library. Anyone else on this device has to know the torrent.
                while let Ok((stream, _)) = listener.accept().await {
                    open.fetch_add(1, Ordering::Relaxed);
                    let _ = serve(&source, stream).await;
                    open.fetch_sub(1, Ordering::Relaxed);
                }
            });
        }
        let task = tokio::spawn(async move { while peers.join_next().await.is_some() {} });
        Ok(Self { addresses, open, task: task.abort_handle() })
    }

    /// How many of the connected peers are really these, beyond the one they should count as.
    pub fn extra(&self) -> usize {
        self.open.load(Ordering::Relaxed).saturating_sub(1)
    }
}

type Block = (u32, u32); // where in the piece, and how long

async fn serve(source: &Arc<Source>, stream: TcpStream) -> io::Result<()> {
    let meta = &source.meta;
    let _ = stream.set_nodelay(true);
    let (mut read, mut write) = stream.into_split();
    let mut hello = [0; 68];
    tokio::time::timeout(Duration::from_secs(10), read.read_exact(&mut hello)).await??;
    if &hello[..20] != b"\x13BitTorrent protocol" || crate::text::hex(&hello[28..48]) != meta.hash {
        return Ok(());
    }
    hello[20..28].fill(0); // no extensions
    hello[48..].copy_from_slice(b"-EM1000-web-seed-000");
    write.write_all(&hello).await?;

    let count = meta.piece_count();
    let mut have = vec![0u8; count.div_ceil(8) as usize];
    {
        let missing = source.missing.lock();
        for piece in (0..count).filter(|p| !missing.contains(p)) {
            have[piece as usize / 8] |= 0x80 >> (piece % 8);
        }
    }
    message(&mut write, 5, &[&have]).await?;
    message(&mut write, 1, &[]).await?; // "you may ask"

    let (tx, mut asked) = mpsc::channel(256);
    let limits = meta.clone();
    let mut tasks = JoinSet::new();
    tasks.spawn(async move { while let Ok(Some(want)) = request(&mut read, &limits).await && tx.send(want).await.is_ok() {} });

    let mut coming: HashMap<u32, Coming> = HashMap::new();
    let mut ready: VecDeque<(u32, Vec<u8>)> = VecDeque::new();
    let mut fetching = JoinSet::new();
    let (news, mut arrived) = mpsc::channel::<(u32, Bytes)>(64);
    let mut tick = tokio::time::interval(STILL_HERE);
    loop {
        tokio::select! {
            want = asked.recv() => {
                let Some((piece, block)) = want else { return Ok(()) };
                if let Some((_, bytes)) = ready.iter().find(|(p, _)| *p == piece) {
                    send(&mut write, piece, block, bytes).await?;
                } else {
                    let coming = coming.entry(piece).or_insert_with(|| {
                        let (source, news) = (source.clone(), news.clone());
                        fetching.spawn(async move { (piece, source.piece(piece, &news).await) });
                        Coming::default()
                    });
                    coming.waiting.push(block);
                    coming.send(&mut write, piece, meta.piece_size(piece)).await?;
                }
            }
            Some((piece, data)) = arrived.recv() => {
                if let Some(coming) = coming.get_mut(&piece) {
                    coming.bytes.extend_from_slice(&data);
                    coming.send(&mut write, piece, meta.piece_size(piece)).await?;
                }
            }
            Some(done) = fetching.join_next() => {
                let Ok((piece, right)) = done else { return Ok(()) };
                // Whatever is still on its way from this piece comes first.
                while let Ok((piece, data)) = arrived.try_recv() {
                    if let Some(coming) = coming.get_mut(&piece) {
                        coming.bytes.extend_from_slice(&data);
                    }
                }
                let Some(coming) = coming.remove(&piece).filter(|_| right) else { return Ok(()) }; // start over without that piece
                for block in coming.waiting {
                    send(&mut write, piece, block, &coming.bytes).await?;
                }
                ready.push_back((piece, coming.bytes));
                if ready.len() > 1 { ready.pop_front(); }
            }
            _ = tick.tick() => write.write_all(&[0; 4]).await?,
        }
    }
}

/// A piece that is on its way.
#[derive(Default)]
struct Coming {
    bytes: Vec<u8>,
    waiting: Vec<Block>,
}

impl Coming {
    /// Passes on what has arrived, so the speed is steady and nothing has to
    /// wait for the whole piece. The end is kept back until the piece has been
    /// checked: without it, the library can't take a wrong piece for complete.
    async fn send(&mut self, to: &mut (impl AsyncWriteExt + Unpin), piece: u32, size: u32) -> io::Result<()> {
        let have = self.bytes.len() as u32;
        let mut at = 0;
        while let Some(&(from, length)) = self.waiting.get(at) {
            if from + length <= have && from + length < size {
                self.waiting.swap_remove(at);
                send(to, piece, (from, length), &self.bytes).await?;
            } else {
                at += 1;
            }
        }
        Ok(())
    }
}

async fn message(to: &mut (impl AsyncWriteExt + Unpin), kind: u8, parts: &[&[u8]]) -> io::Result<()> {
    let length = 1 + parts.iter().map(|p| p.len()).sum::<usize>();
    let mut out = Vec::with_capacity(4 + length);
    out.extend((length as u32).to_be_bytes());
    out.push(kind);
    parts.iter().for_each(|p| out.extend_from_slice(p));
    to.write_all(&out).await
}

async fn send(to: &mut (impl AsyncWriteExt + Unpin), piece: u32, (from, length): Block, bytes: &[u8]) -> io::Result<()> {
    let Some(block) = bytes.get(from as usize..(from + length) as usize) else { return Ok(()) };
    message(to, 7, &[&piece.to_be_bytes(), &from.to_be_bytes(), block]).await
}

/// The next block the library wants. Other messages don't matter here.
async fn request(from: &mut (impl AsyncReadExt + Unpin), meta: &Meta) -> io::Result<Option<(u32, Block)>> {
    loop {
        let length = from.read_u32().await?;
        if length == 0 {
            continue;
        }
        if length > MAX_MESSAGE {
            return Ok(None);
        }
        let mut body = vec![0; length as usize];
        from.read_exact(&mut body).await?;
        if body[0] != 6 {
            continue;
        }
        let number = |at: usize| body.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
        let (Some(piece), Some(start), Some(size)) = (number(1), number(5), number(9)) else { return Ok(None) };
        let fits = piece < meta.piece_count() && size <= MAX_BLOCK && start.checked_add(size).is_some_and(|end| end <= meta.piece_length);
        if !fits {
            return Ok(None);
        }
        return Ok(Some((piece, (start, size))));
    }
}

/// Which parts of which files make up a stretch of the torrent.
pub fn parts(files: &[File], from: u64, to: u64) -> Vec<(usize, u64, u64)> {
    let mut start = 0;
    let mut found = Vec::new();
    for (index, file) in files.iter().enumerate() {
        let end = start + file.length;
        if start.max(from) < end.min(to) {
            found.push((index, start.max(from) - start, end.min(to) - start));
        }
        start = end;
        if start >= to {
            break;
        }
    }
    found
}

impl Source {
    /// Fetches a piece and passes it on while it arrives. True if it turned out right.
    async fn piece(&self, piece: u32, news: &mpsc::Sender<(u32, Bytes)>) -> bool {
        let Ok(_room) = self.room.acquire().await else { return false };
        let size = self.meta.piece_size(piece) as usize;
        let mut bytes = Vec::with_capacity(size);
        let mut waits = [1, 5, 15, 30].into_iter();
        loop {
            let mut gone = 0;
            let before = bytes.len();
            for seed in 0..self.meta.web_seeds.len() {
                let had = bytes.len();
                match self.rest_of_piece(seed, piece, &mut bytes, news).await {
                    Ok(()) if self.meta.piece_is_right(piece, &bytes) => return true,
                    // Part of it has been passed on, and can't be taken back.
                    Ok(()) => {
                        self.missing.lock().insert(piece);
                        return false;
                    }
                    Err(Failure::Status(401 | 403 | 404 | 410) | Failure::Refused(_)) if bytes.len() == had => gone += 1,
                    Err(_) => {}
                }
            }
            if gone == self.meta.web_seeds.len() {
                break;
            }
            // Cut off half way: go on at once, as long as each try gets somewhere.
            if bytes.len() - before < size / 20 + 1 {
                let Some(wait) = waits.next() else { break };
                tokio::time::sleep(Duration::from_secs(wait)).await;
            }
        }
        self.missing.lock().insert(piece);
        false
    }

    /// Continues where the last attempt stopped.
    async fn rest_of_piece(&self, seed: usize, piece: u32, bytes: &mut Vec<u8>, news: &mpsc::Sender<(u32, Bytes)>) -> Result<(), Failure> {
        let start = u64::from(piece) * u64::from(self.meta.piece_length);
        let to = start + u64::from(self.meta.piece_size(piece));
        for (index, from, end) in parts(&self.meta.files, start + bytes.len() as u64, to) {
            let file = &self.meta.files[index];
            if file.padding {
                let zeros = Bytes::from(vec![0; (end - from) as usize]);
                bytes.extend_from_slice(&zeros);
                let _ = news.send((piece, zeros)).await;
                continue;
            }
            let known = self.found.lock().get(&(seed, index)).cloned();
            let url = known.or_else(|| address(&self.meta, seed, file)).ok_or(Failure::Status(404))?;
            let max = if file.length <= WHOLE_FILE { file.length } else { end - from };
            let ask = Ask { url, allowed: &is_public_web, max_bytes: max as usize, time: Duration::from_secs(15 * 60), range: Some((from, end - 1)) };
            let (mut skip, mut left) = (None, (end - from) as usize);
            let (parts, mut coming) = mpsc::unbounded_channel();
            let mut each = |status: u16, mut data: Bytes| {
                // A server that ignores ranges sends the whole file.
                let skip = skip.get_or_insert(if status == 206 { 0 } else { from as usize });
                let useless = data.len().min(*skip);
                *skip -= useless;
                let _ = data.split_to(useless);
                data.truncate(left);
                left -= data.len();
                if !data.is_empty() {
                    let _ = parts.send(data);
                }
            };
            let reply = {
                let mut fetch = std::pin::pin!(self.http.stream(ask, &mut each));
                loop {
                    tokio::select! {
                        biased;
                        Some(data) = coming.recv() => {
                            bytes.extend_from_slice(&data);
                            let _ = news.send((piece, data)).await;
                        }
                        reply = &mut fetch => break reply,
                    }
                }
            };
            while let Ok(data) = coming.try_recv() {
                bytes.extend_from_slice(&data);
                let _ = news.send((piece, data)).await;
            }
            match reply {
                Ok(_) if left > 0 => return Err(Failure::Network("wrong length".into())),
                Ok(reply) => drop(self.found.lock().insert((seed, index), reply.url)),
                Err(e) => {
                    self.found.lock().remove(&(seed, index));
                    return Err(e);
                }
            }
        }
        Ok(())
    }
}

/// Where a web seed keeps a file.
fn address(meta: &Meta, seed: usize, file: &File) -> Option<Url> {
    let mut address = meta.web_seeds.get(seed)?.clone();
    if meta.folder.is_none() && !address.ends_with('/') {
        return Url::parse(&address).ok();
    }
    if !address.ends_with('/') {
        address.push('/');
    }
    let path: Vec<_> = meta.folder.iter().chain(&file.original).map(|p| url_encode(p)).collect();
    Url::parse(&(address + &path.join("/"))).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stretch_is_split_over_the_right_files() {
        let file = |length| File { name: String::new(), path: String::new(), length, original: vec![], padding: false };
        let files = [file(10), file(0), file(5), file(100)];
        assert_eq!(parts(&files, 0, 10), [(0, 0, 10)]);
        assert_eq!(parts(&files, 8, 20), [(0, 8, 10), (2, 0, 5), (3, 0, 5)]);
        assert_eq!(parts(&files, 114, 115), [(3, 99, 100)]);
    }
}
