//! Where torrents are written. The names come from strangers, so this is the
//! last line of defence: every path is built from cleaned parts and always ends
//! up inside the downloads folder. Files are opened when needed and only a few
//! stay open, so a torrent with thousands of files can't use up the system's.

use std::any::TypeId;
use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, bail};
use librqbit::storage::filesystem::{FilesystemStorageFactory, OurFileExt};
use librqbit::storage::{BoxStorageFactory, StorageFactory, StorageFactoryExt, TorrentStorage};
use librqbit::{ManagedTorrentShared, TorrentMetadata};
use parking_lot::Mutex;

use crate::meta;

const MAX_OPEN: usize = 48;

#[derive(Clone)]
pub struct Folder {
    pub root: PathBuf,
}

/// The full path of a file, or an error if it would leave the folder.
pub fn inside(root: &Path, path: &str) -> anyhow::Result<PathBuf> {
    let relative = Path::new(path);
    if path.is_empty() || !relative.components().all(|c| matches!(c, Component::Normal(_))) {
        bail!("refused to use a path outside the downloads folder");
    }
    Ok(root.join(relative))
}

impl StorageFactory for Folder {
    type Storage = Storage;

    fn create(&self, _: &ManagedTorrentShared, metadata: &TorrentMetadata) -> anyhow::Result<Storage> {
        let files = meta::files(&metadata.info)
            .iter()
            .map(|f| if f.padding { Ok(None) } else { inside(&self.root, &f.path).map(Some) })
            .collect::<anyhow::Result<_>>()?;
        Ok(Storage { shared: Arc::new(Shared { files, open: Default::default() }), taken: AtomicBool::new(false) })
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
    /// None for filler, which isn't stored.
    files: Vec<Option<PathBuf>>,
    open: Mutex<VecDeque<(usize, Arc<File>)>>,
}

pub struct Storage {
    shared: Arc<Shared>,
    taken: AtomicBool,
}

impl Storage {
    fn path(&self, id: usize) -> anyhow::Result<&Path> {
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
        if create {
            fs::create_dir_all(path.parent().context("no folder")?)?;
        }
        let file = Arc::new(OpenOptions::new().read(true).write(true).create(create).truncate(false).open(path)?);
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

/// Whether any of these files was written to after `mark` was.
pub fn changed_since(root: &Path, files: &[meta::File], mark: &Path) -> bool {
    let time = |path: &Path| fs::metadata(path)?.modified();
    let Ok(mark) = time(mark) else { return true };
    let mut paths = files.iter().filter(|f| !f.padding).filter_map(|f| inside(root, &f.path).ok());
    paths.any(|path| time(&path).is_ok_and(|t| t > mark))
}

/// Deletes these files, then any folders that are left empty.
pub fn delete(root: &Path, files: &[meta::File]) {
    let mut folders = Vec::new();
    for path in files.iter().filter(|f| !f.padding).filter_map(|f| inside(root, &f.path).ok()) {
        let _ = fs::remove_file(&path);
        let parents = path.ancestors().skip(1).take_while(|p| *p != root && p.starts_with(root));
        folders.extend(parents.map(Path::to_owned));
    }
    folders.sort_by_key(|p| std::cmp::Reverse(p.as_os_str().len()));
    folders.dedup();
    for folder in folders {
        let _ = fs::remove_dir(folder); // refuses if anything is left inside
    }
}
