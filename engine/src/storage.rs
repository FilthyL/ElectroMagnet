//! Where torrents are written. The names come from strangers, so this is the
//! last line of defence: every path is built from cleaned parts and always ends
//! up inside the downloads folder. Files are opened when needed and only a few
//! stay open, so a torrent with thousands of files can't use up the system's.

use std::any::TypeId;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, bail};
use librqbit::storage::filesystem::{FilesystemStorageFactory, OurFileExt};
use librqbit::storage::{BoxStorageFactory, StorageFactory, StorageFactoryExt, TorrentStorage};
use librqbit::{ManagedTorrentShared, TorrentMetadata};
use parking_lot::Mutex;

use crate::meta::{self, Meta};
use crate::text::hex;
use crate::webseed::parts;

const MAX_OPEN: usize = 48;
const MAX_COPIES: u32 = 100;
const MAX_WRONG: usize = 16;
/// The system's number for "no such device", used when a chosen folder is gone.
pub const NO_DEVICE: i32 = 19;
const NOT_ALLOWED: i32 = 13;
const NO_SPACE: i32 = 28;

/// Opens files in a folder that was chosen with the phone's own folder picker.
/// Only the phone's system can reach those, so the app does it for us.
pub trait Picker: Send + Sync {
    fn open(&self, folder: &str, path: &str, create: bool) -> io::Result<File>;
    /// Deletes a file, or a folder if nothing is left inside.
    fn delete(&self, folder: &str, path: &str, is_folder: bool);
}

enum Found {
    Ours,
    Other,
    Unsure,
    Nothing,
}

/// Where the files of a torrent go.
#[derive(Clone)]
pub enum Place {
    Downloads(PathBuf),
    Picked(String, Arc<dyn Picker>),
}

impl Place {
    pub fn open(&self, path: &str, create: bool) -> io::Result<File> {
        let full = |root: &Path| inside(root, path).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e));
        match self {
            Place::Downloads(root) => {
                let path = full(root)?;
                if let (true, Some(folder)) = (create, path.parent()) {
                    fs::create_dir_all(folder)?;
                }
                OpenOptions::new().read(true).write(true).create(create).truncate(false).open(path)
            }
            Place::Picked(folder, picker) => {
                full(Path::new("/"))?;
                picker.open(folder, path, create)
            }
        }
    }

    /// Deletes these files, then any folders that are left empty.
    pub fn delete(&self, files: &[meta::File]) {
        let mut folders = Vec::new();
        for path in files.iter().filter(|f| !f.padding).map(|f| f.path.as_str()).filter(|p| inside(Path::new("/"), p).is_ok()) {
            match self {
                Place::Downloads(root) => drop(fs::remove_file(root.join(path))),
                Place::Picked(folder, picker) => picker.delete(folder, path, false),
            }
            folders.extend(Path::new(path).ancestors().skip(1).filter_map(Path::to_str).filter(|p| !p.is_empty()));
        }
        folders.sort_by_key(|p| std::cmp::Reverse(p.len()));
        folders.dedup();
        for path in folders {
            match self {
                Place::Downloads(root) => drop(fs::remove_dir(root.join(path))), // refuses if anything is left inside
                Place::Picked(folder, picker) => picker.delete(folder, path, true),
            }
        }
    }

    /// Whether any of these files was written to after `mark` was.
    pub fn changed_since(&self, files: &[meta::File], mark: &Path) -> bool {
        let Ok(mark) = fs::metadata(mark).and_then(|m| m.modified()) else { return true };
        let time = |f: &meta::File| self.open(&f.path, false)?.metadata()?.modified();
        files.iter().filter(|f| !f.padding).any(|f| time(f).is_ok_and(|t| t > mark))
    }

    /// Which copy of the torrent's name to use, so that nothing else is touched:
    /// 0 for the name itself, then "Name (2)" and so on. Files that belong to
    /// another app or to an earlier installation of this one can't be used, and
    /// files that hold something else must not be overwritten.
    pub fn free_copy(&self, meta: &Meta) -> io::Result<u32> {
        for copy in 0..MAX_COPIES {
            let files = meta::numbered(&meta.files, copy);
            if self.can_use(meta, &files)? {
                return Ok(copy);
            }
        }
        Err(io::Error::from_raw_os_error(NOT_ALLOWED))
    }

    fn can_use(&self, meta: &Meta, files: &[meta::File]) -> io::Result<bool> {
        let (mut start, mut proven, mut unsure) = (0, false, false);
        let mut tried = HashSet::new();
        for file in files {
            let from = start;
            start += file.length;
            if file.padding {
                continue;
            }
            let there = match self.open(&file.path, false) {
                Ok(there) => there,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    // Some phones say so about files that are only hidden from this app.
                    let folder = file.path.rfind('/').map_or("", |slash| &file.path[..slash]);
                    if tried.insert(folder.to_owned()) || self.has_folder(folder) {
                        match self.open(&file.path, true) {
                            Ok(new) => drop(new),
                            Err(e) if e.raw_os_error() == Some(NO_SPACE) => return Err(e),
                            Err(_) => return Ok(false),
                        }
                        self.delete(std::slice::from_ref(file));
                    }
                    continue;
                }
                Err(e) if e.raw_os_error() == Some(NO_DEVICE) => return Err(e),
                Err(_) => return Ok(false),
            };
            match self.judge(meta, files, from, file.length, &there)? {
                Found::Ours => proven = true,
                Found::Nothing => {}
                Found::Unsure => unsure = true,
                Found::Other => return Ok(false),
            }
        }
        Ok(proven || !unsure)
    }

    fn has_folder(&self, folder: &str) -> bool {
        match self {
            Place::Downloads(root) => !folder.is_empty() && root.join(folder).is_dir(),
            Place::Picked(..) => false, // nothing is hidden there
        }
    }

    /// Whether a file that is already there is an earlier download of this one,
    /// finished or not. One right piece is proof enough.
    fn judge(&self, meta: &Meta, files: &[meta::File], from: u64, length: u64, file: &File) -> io::Result<Found> {
        let there = file.metadata()?.len();
        let size = u64::from(meta.piece_length);
        let mut found = Found::Nothing;
        let mut wrong = 0;
        for piece in from / size..(from + length).div_ceil(size) {
            // Parts that never arrived are empty. That says nothing either way.
            let at = (piece * size).max(from) - from;
            let mut start = vec![0; there.saturating_sub(at).min(4096) as usize];
            if file.pread_exact(at, &mut start).is_err() || start.iter().all(|b| *b == 0) {
                continue;
            }
            if self.piece(meta, files, piece as u32).is_some_and(|bytes| meta.piece_is_right(piece as u32, &bytes)) {
                return Ok(Found::Ours);
            }
            // A piece shared with another file may be wrong because of that one.
            let alone = piece * size >= from && piece * size + u64::from(meta.piece_size(piece as u32)) <= from + length;
            found = if alone || matches!(found, Found::Other) { Found::Other } else { Found::Unsure };
            wrong += 1;
            if wrong == MAX_WRONG {
                break;
            }
        }
        Ok(found)
    }

    fn piece(&self, meta: &Meta, files: &[meta::File], piece: u32) -> Option<Vec<u8>> {
        let start = u64::from(piece) * u64::from(meta.piece_length);
        let mut bytes = vec![0; meta.piece_size(piece) as usize];
        let mut at = 0;
        for (index, from, to) in parts(files, start, start + bytes.len() as u64) {
            let part = &mut bytes[at..at + (to - from) as usize];
            at += part.len();
            if !files[index].padding {
                self.open(&files[index].path, false).ok()?.pread_exact(from, part).ok()?;
            }
        }
        Some(bytes)
    }
}

/// Where each torrent goes, by info hash, and which copy of its name it uses.
#[derive(Clone, Default)]
pub struct Places(Arc<Mutex<HashMap<String, (Place, u32)>>>);

impl Places {
    pub fn set(&self, hash: &str, place: Place, copy: u32) {
        self.0.lock().insert(hash.to_owned(), (place, copy));
    }

    pub fn forget(&self, hash: &str) {
        self.0.lock().remove(hash);
    }
}

/// The full path of a file, or an error if it would leave the folder.
pub fn inside(root: &Path, path: &str) -> anyhow::Result<PathBuf> {
    let relative = Path::new(path);
    if path.is_empty() || !relative.components().all(|c| matches!(c, Component::Normal(_))) {
        bail!("refused to use a path outside the downloads folder");
    }
    Ok(root.join(relative))
}

impl StorageFactory for Places {
    type Storage = Storage;

    fn create(&self, shared: &ManagedTorrentShared, metadata: &TorrentMetadata) -> anyhow::Result<Storage> {
        let (place, copy) = self.0.lock().get(&hex(&shared.info_hash.0)).cloned().context("no place for this torrent")?;
        let files = meta::numbered(&meta::files(&metadata.info), copy)
            .into_iter()
            .map(|f| if f.padding { Ok(None) } else { inside(Path::new("/"), &f.path).map(|_| Some(f.path)) })
            .collect::<anyhow::Result<_>>()?;
        Ok(Storage { shared: Arc::new(Shared { place, files, open: Default::default() }), taken: AtomicBool::new(false) })
    }

    /// Files are stored in the ordinary way, which is what remembering progress
    /// between restarts depends on.
    fn is_type_id(&self, id: TypeId) -> bool {
        id == TypeId::of::<Self>() || id == TypeId::of::<FilesystemStorageFactory>()
    }

    fn clone_box(&self) -> BoxStorageFactory {
        self.clone().boxed()
    }
}

struct Shared {
    place: Place,
    /// None for filler, which isn't stored.
    files: Vec<Option<String>>,
    open: Mutex<VecDeque<(usize, Arc<File>)>>,
}

pub struct Storage {
    shared: Arc<Shared>,
    taken: AtomicBool,
}

impl Storage {
    fn path(&self, id: usize) -> anyhow::Result<&str> {
        if self.taken.load(Ordering::Relaxed) {
            bail!("this torrent was stopped");
        }
        self.shared.files.get(id).and_then(|f| f.as_deref()).context("no such file")
    }

    fn file(&self, id: usize, create: bool) -> anyhow::Result<Arc<File>> {
        let path = self.path(id)?;
        let mut open = self.shared.open.lock();
        if let Some(at) = open.iter().position(|(i, _)| *i == id) {
            let entry = open.remove(at).context("just found")?;
            let file = entry.1.clone();
            open.push_back(entry);
            return Ok(file);
        }
        let file = Arc::new(self.shared.place.open(path, create)?);
        if open.len() >= MAX_OPEN {
            open.pop_front();
        }
        open.push_back((id, file.clone()));
        Ok(file)
    }
}

impl TorrentStorage for Storage {
    fn init(&mut self, _: &ManagedTorrentShared, _: &TorrentMetadata) -> anyhow::Result<()> {
        Ok(())
    }

    fn pread_exact(&self, id: usize, offset: u64, buf: &mut [u8]) -> anyhow::Result<()> {
        self.file(id, false)?.pread_exact(offset, buf)
    }

    fn pwrite_all(&self, id: usize, offset: u64, buf: &[u8]) -> anyhow::Result<()> {
        self.file(id, true)?.pwrite_all(offset, buf)
    }

    fn remove_file(&self, _: usize, _: &Path) -> anyhow::Result<()> {
        bail!("files are removed by the engine")
    }

    fn remove_directory_if_empty(&self, _: &Path) -> anyhow::Result<()> {
        bail!("folders are removed by the engine")
    }

    /// Creates the file. It grows as data arrives, so nothing is reserved ahead
    /// of time; only something longer already there is cut to size.
    fn ensure_file_length(&self, id: usize, length: u64) -> anyhow::Result<()> {
        let file = self.file(id, true)?;
        if file.metadata()?.len() > length {
            file.set_len(length)?;
        }
        Ok(())
    }

    fn take(&self) -> anyhow::Result<Box<dyn TorrentStorage>> {
        self.taken.store(true, Ordering::Relaxed);
        Ok(Box::new(Self { shared: self.shared.clone(), taken: AtomicBool::new(false) }))
    }
}
