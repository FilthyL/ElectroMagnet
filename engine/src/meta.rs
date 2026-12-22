//! Reads .torrent files. Limits are checked before the torrent library sees them.

use std::collections::HashSet;

use bytes::Bytes;
use librqbit::{ByteBufOwned, ValidatedTorrentMetaV1Info};

use crate::text::{Checked, InputError, bad, disk_part, display_name, filter_trackers, filter_web_seeds, hex};

pub const MAX_TORRENT_BYTES: usize = 10 * 1024 * 1024;
const MAX_FILES: usize = 100_000;
const MAX_PIECE_LENGTH: u32 = 64 * 1024 * 1024;
const MAX_LENGTH: u64 = 1 << 50; // 1 PiB; anything larger is nonsense
const MAX_DEPTH: usize = 32;

pub type Info = ValidatedTorrentMetaV1Info<ByteBufOwned>;

#[derive(Debug, Clone, PartialEq)]
pub struct File {
    pub name: String,
    /// Where it goes, inside the downloads folder.
    pub path: String,
    pub length: u64,
    /// The path as the torrent writes it, for asking web seeds.
    pub original: Vec<String>,
    /// Filler between files. It is never saved or shown.
    pub padding: bool,
}

#[derive(Debug, Clone)]
pub struct Meta {
    pub hash: String,
    pub name: String,
    pub files: Vec<File>,
    /// Only to be shared through its own tracker.
    pub private: bool,
    pub length: u64,
    pub piece_length: u32,
    pub pieces: Vec<u8>,
    pub trackers: Vec<String>,
    pub web_seeds: Vec<String>,
    /// The folder's name as the torrent writes it, if it is a folder.
    pub folder: Option<String>,
    info: Bytes,
}

/// The files of a torrent and where each one goes. Used both for the list on
/// screen and by the storage, so the two can't disagree.
pub fn files(info: &Info) -> Vec<File> {
    let folder = info.info().files.is_some().then(|| info.name().map_or_else(|| "torrent".into(), |n| n.into_owned()));
    let mut taken = HashSet::new();
    info.iter_file_details()
        .map(|file| {
            let original = file.filename.to_vec();
            let parts = folder.iter().chain(&original).filter(|p| !matches!(p.as_str(), "" | "." | ".."));
            let mut path = parts.map(|p| disk_part(p)).collect::<Vec<_>>().join("/");
            let padding = file.attrs().padding;
            if path.is_empty() {
                path.push('_');
            }
            // Leaving out characters, or upper and lower case, can make two names the same.
            while !padding && !taken.insert(path.to_lowercase()) {
                let start = path.rfind('/').map_or(0, |i| i + 1);
                path.insert(start, '_');
            }
            let name = original.last().and_then(|n| display_name(n)).unwrap_or_else(|| "file".into());
            File { name, path, length: file.len, original, padding }
        })
        .collect()
}

/// The same files under another name, such as "Film (2)" or "film (2).mp4".
pub fn numbered(files: &[File], copy: u32) -> Vec<File> {
    let rename = |path: &str| match path.split_once('/') {
        Some((folder, rest)) => format!("{folder} ({})/{rest}", copy + 1),
        None => match path.rfind('.').filter(|dot| *dot > 0) {
            Some(dot) => format!("{} ({}){}", &path[..dot], copy + 1, &path[dot..]),
            None => format!("{path} ({})", copy + 1),
        },
    };
    files.iter().map(|f| File { path: if copy == 0 { f.path.clone() } else { rename(&f.path) }, ..f.clone() }).collect()
}

impl Meta {
    /// The same torrent, saved under another name.
    pub fn as_copy(&self, copy: u32) -> Self {
        Self { files: numbered(&self.files, copy), ..self.clone() }
    }

    /// `plain` as another copy, with the trackers of this one.
    pub fn as_copy_of(&self, plain: &Self, copy: u32) -> Self {
        Self { trackers: self.trackers.clone(), web_seeds: self.web_seeds.clone(), ..plain.as_copy(copy) }
    }

    pub fn read(bytes: &[u8]) -> Checked<Self> {
        let unreadable = || bad("That .torrent file could not be read.");
        if bytes.is_empty() {
            return Err(bad("That file is empty."));
        }
        if bytes.len() > MAX_TORRENT_BYTES {
            return Err(InputError::new(413, "That .torrent file is too large."));
        }
        if bytes[0] != b'd' {
            return Err(bad("That is not a .torrent file."));
        }
        let top = Top::read(bytes).ok_or_else(unreadable)?;
        let info = Bytes::copy_from_slice(top.info.ok_or_else(unreadable)?);
        // Only the description of the files goes further. Everything else in the
        // file, such as its trackers, has been read and filtered here.
        let small = wrap(&info);
        let parsed = librqbit::torrent_from_bytes(&small).map_err(|_| unreadable())?;
        let hash = hex(&parsed.info_hash.0);
        // Added up here first, in a way that can't overflow.
        let description = &parsed.info.data;
        let lengths = description.files.iter().flatten().map(|f| f.length).chain(description.length);
        if lengths.map(u128::from).sum::<u128>() > MAX_LENGTH.into() {
            return Err(bad("This torrent reports an impossible size."));
        }
        let valid = librqbit::CloneToOwned::clone_to_owned(&parsed.info.data, Some(&small)).validate().map_err(|e| match e {
            librqbit_core::Error::BadTorrentPathTraversal | librqbit_core::Error::BadTorrentSeparatorInName => {
                bad("This torrent tries to write files outside the downloads folder, so it was blocked.")
            }
            librqbit_core::Error::BadTorrentNoFiles => bad("This torrent has no files."),
            _ => bad("That .torrent file could not be read."),
        })?;
        if valid.iter_file_lengths().count() > MAX_FILES {
            return Err(bad("This torrent has too many files."));
        }
        let length = valid.lengths().total_length();
        if length == 0 || length > MAX_LENGTH {
            return Err(bad("This torrent reports an impossible size."));
        }
        let piece_length = valid.info().piece_length;
        if piece_length == 0 || piece_length > MAX_PIECE_LENGTH {
            return Err(bad("This torrent has an unsupported piece size."));
        }
        let name = valid.name().and_then(|n| display_name(&n)).unwrap_or_else(|| hash.clone());
        Ok(Self {
            hash,
            name,
            files: files(&valid),
            private: valid.info().private,
            length,
            piece_length,
            pieces: valid.info().pieces.as_ref().to_vec(),
            trackers: filter_trackers(top.trackers),
            web_seeds: filter_web_seeds(top.web_seeds),
            folder: valid.info().files.is_some().then(|| valid.name().unwrap_or_default().into_owned()),
            info,
        })
    }

    /// What the torrent library is given: the files only, without any addresses.
    pub fn bare(&self) -> Bytes {
        wrap(&self.info)
    }

    /// The whole thing, for keeping on disk.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = b"d13:announce-listl".to_vec();
        for tracker in &self.trackers {
            out.extend(format!("l{}:{tracker}e", tracker.len()).into_bytes());
        }
        out.extend(b"e4:info");
        out.extend(&self.info[..]);
        out.extend(b"8:url-listl");
        for seed in &self.web_seeds {
            out.extend(format!("{}:{seed}", seed.len()).into_bytes());
        }
        out.extend(b"ee");
        out
    }

    /// Checks the arrived bytes of a piece against the torrent.
    pub fn piece_is_right(&self, piece: u32, bytes: &[u8]) -> bool {
        let at = piece as usize * 20;
        self.pieces.get(at..at + 20) == Some(&sha1(bytes))
    }

    /// Every piece is as long as the others, except the last.
    pub fn piece_size(&self, piece: u32) -> u32 {
        let from = u64::from(piece) * u64::from(self.piece_length);
        self.length.saturating_sub(from).min(self.piece_length.into()) as u32
    }

    pub fn piece_count(&self) -> u32 {
        u32::try_from(self.pieces.len() / 20).unwrap_or(u32::MAX)
    }
}

/// Torrents name their pieces this way.
pub fn sha1(bytes: &[u8]) -> [u8; 20] {
    let digest = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA1_FOR_LEGACY_USE_ONLY, bytes);
    digest.as_ref().try_into().unwrap_or_default()
}

/// A new .torrent for one file.
pub fn single_file(name: &str, length: u64, piece: usize, hashes: &[u8]) -> Vec<u8> {
    let mut out = format!("d4:infod6:lengthi{length}e4:name{}:{name}12:piece lengthi{piece}e6:pieces{}:", name.len(), hashes.len()).into_bytes();
    out.extend_from_slice(hashes);
    out.extend(b"ee");
    out
}

fn wrap(info: &[u8]) -> Bytes {
    [b"d4:info", info, b"e"].concat().into()
}

/// The parts of a .torrent file outside its description of the files.
#[derive(Default)]
struct Top<'a> {
    info: Option<&'a [u8]>,
    trackers: Vec<&'a str>,
    web_seeds: Vec<&'a str>,
}

impl<'a> Top<'a> {
    fn read(bytes: &'a [u8]) -> Option<Self> {
        let mut top = Self::default();
        let mut at = 1;
        while bytes.get(at) != Some(&b'e') {
            let (key, value_at) = string(bytes, at)?;
            let end = skip(bytes, value_at)?;
            let value = &bytes[value_at..end];
            match key {
                b"info" => top.info = Some(value),
                b"announce" => top.trackers.splice(0..0, strings(value)).for_each(drop),
                b"announce-list" => top.trackers.extend(strings(value)),
                b"url-list" => top.web_seeds.extend(strings(value)),
                _ => {}
            }
            at = end;
        }
        Some(top)
    }
}

/// The text starting at `at`, and where it ends.
fn string(bytes: &[u8], at: usize) -> Option<(&[u8], usize)> {
    let colon = at + bytes.get(at..)?.iter().take(12).position(|b| *b == b':')?;
    let length: usize = std::str::from_utf8(&bytes[at..colon]).ok()?.parse().ok()?;
    let end = (colon + 1).checked_add(length)?;
    Some((bytes.get(colon + 1..end)?, end))
}

/// Where the value starting at `at` ends. Refuses values nested absurdly deep,
/// which could otherwise exhaust memory further on.
fn skip(bytes: &[u8], mut at: usize) -> Option<usize> {
    let mut depth = 0;
    loop {
        match bytes.get(at)? {
            b'd' | b'l' => {
                depth += 1;
                at += 1;
                if depth > MAX_DEPTH {
                    return None;
                }
            }
            b'e' if depth > 0 => {
                depth -= 1;
                at += 1;
            }
            // 18 digits always fit; larger numbers could overflow further on.
            b'i' => at += bytes[at..].iter().take(20).position(|b| *b == b'e')? + 1,
            b'0'..=b'9' => at = string(bytes, at)?.1,
            _ => return None,
        }
        if depth == 0 {
            return Some(at);
        }
    }
}

/// Every text inside a value that `skip` has accepted.
fn strings(value: &[u8]) -> Vec<&str> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(b) = value.get(at) {
        match b {
            b'0'..=b'9' => {
                let Some((text, end)) = string(value, at) else { break };
                found.extend(std::str::from_utf8(text));
                at = end;
            }
            b'i' => at += value[at..].iter().position(|b| *b == b'e').unwrap_or(value.len()) + 1,
            _ => at += 1,
        }
    }
    found
}
