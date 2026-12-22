//! Signing in, sessions, limits on guessing, and which requests are answered at all.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use aws_lc_rs::digest::{SHA256, digest};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::text::hex;

pub const COOKIE: &str = "al_session";
const SESSION_TIME: u64 = 30 * 24 * 60 * 60 * 1000;
const PAIR_TIME: u64 = 10 * 60 * 1000;
const PAIR_LETTERS: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789"; // no 0/O/1/I/L
const GUESS_WINDOW: u64 = 15 * 60 * 1000;
const MAX_GUESSES: usize = 10;
const MAX_GUESSES_IN_ALL: usize = 50;

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub fn random(count: usize) -> Vec<u8> {
    let mut bytes = vec![0; count];
    aws_lc_rs::rand::fill(&mut bytes).expect("the system provides random numbers");
    bytes
}

pub fn random_text(count: usize) -> String {
    URL_SAFE_NO_PAD.encode(random(count))
}

fn sha256(text: &str) -> String {
    hex(digest(&SHA256, text.as_bytes()).as_ref())
}

/// Replaces a file in one step, readable by its owner only.
pub fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(format!(".{}.tmp", random_text(6)));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = options.open(&temporary).and_then(|mut f| f.write_all(bytes)).and_then(|()| fs::rename(&temporary, path));
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

pub fn private_folder(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

pub fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

#[derive(Default)]
struct State {
    key: String,
    sessions: HashMap<String, u64>, // hash of the id, and when it ends
    pair_codes: HashMap<String, u64>,
    guesses: HashMap<IpAddr, Vec<u64>>,
}

pub struct Auth {
    folder: PathBuf,
    state: Mutex<State>,
}

impl Auth {
    pub fn open(folder: &Path) -> io::Result<Self> {
        private_folder(folder)?;
        let auth = Self { folder: folder.to_owned(), state: Default::default() };
        let saved = read_json(&folder.join("secret.json")).and_then(|v| Some(v["token"].as_str()?.to_owned())).filter(|k| k.len() >= 32);
        match saved {
            Some(key) => auth.state.lock().key = key,
            None => auth.new_key()?,
        }
        if let Some(Value::Object(sessions)) = read_json(&folder.join("sessions.json")) {
            let valid = sessions.into_iter().filter_map(|(hash, end)| Some((hash, end.as_f64()? as u64)));
            auth.state.lock().sessions = valid.filter(|(hash, end)| hash.len() == 64 && *end > now()).collect();
        }
        Ok(auth)
    }

    pub fn key(&self) -> String {
        self.state.lock().key.clone()
    }

    /// Makes a new access key and signs out every device.
    pub fn new_key(&self) -> io::Result<()> {
        let key = random_text(24); // 192 bits
        write_private(&self.folder.join("secret.json"), json!({ "token": key }).to_string().as_bytes())?;
        let mut state = self.state.lock();
        state.key = key;
        state.sessions.clear();
        self.save(&state);
        Ok(())
    }

    fn save(&self, state: &State) {
        if let Err(e) = write_private(&self.folder.join("sessions.json"), json!(state.sessions).to_string().as_bytes()) {
            crate::log(&format!("could not save sessions: {e}"));
        }
    }

    pub fn is_locked(&self, ip: IpAddr) -> bool {
        let mut state = self.state.lock();
        let now = now();
        state.guesses.retain(|_, times| {
            times.retain(|t| now.saturating_sub(*t) < GUESS_WINDOW);
            !times.is_empty()
        });
        state.guesses.get(&ip).is_some_and(|t| t.len() >= MAX_GUESSES) || state.guesses.values().map(Vec::len).sum::<usize>() >= MAX_GUESSES_IN_ALL
    }

    /// Takes the access key or a pairing code, and returns a new session.
    pub fn sign_in(&self, secret: &str, ip: IpAddr) -> Option<String> {
        let mut state = self.state.lock();
        let secret = secret.trim();
        let mut right = !secret.is_empty() && secret.len() <= 200 && same(&sha256(secret), &sha256(&state.key));
        if !right {
            let code: String = secret.chars().take(200).filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect();
            // A code works once.
            right = code.len() == 9 && state.pair_codes.remove(&sha256(&code)).is_some_and(|end| end > now());
        }
        if !right {
            state.guesses.entry(ip).or_default().push(now());
            return None;
        }
        state.guesses.remove(&ip);
        let session = random_text(32);
        state.sessions.insert(sha256(&session), now() + SESSION_TIME);
        self.save(&state);
        Some(session)
    }

    /// A short code for signing in another device, such as the Home Screen app.
    pub fn pair(&self) -> (String, u64) {
        let mut state = self.state.lock();
        let now = now();
        state.pair_codes.retain(|_, end| *end > now);
        if state.pair_codes.len() >= 5
            && let Some(oldest) = state.pair_codes.iter().min_by_key(|(_, end)| **end).map(|(code, _)| code.clone())
        {
            state.pair_codes.remove(&oldest);
        }
        let code: String = random(9).iter().map(|b| PAIR_LETTERS[*b as usize % PAIR_LETTERS.len()] as char).collect();
        state.pair_codes.insert(sha256(&code), now + PAIR_TIME);
        (format!("{}-{}-{}", &code[..3], &code[3..6], &code[6..]), now + PAIR_TIME)
    }

    pub fn is_signed_in(&self, session: Option<&str>) -> bool {
        session.is_some_and(|s| s.len() <= 100 && self.state.lock().sessions.get(&sha256(s)).is_some_and(|end| *end > now()))
    }

    pub fn sign_out(&self, session: Option<&str>) {
        let mut state = self.state.lock();
        if session.is_some_and(|s| state.sessions.remove(&sha256(s)).is_some()) {
            self.save(&state);
        }
    }
}

/// Compares without revealing, through timing, how much was right.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |diff, (x, y)| diff | (x ^ y)) == 0
}

pub fn cookie(session: Option<&str>, secure: bool) -> String {
    let (value, age) = session.map_or(("", 0), |s| (s, SESSION_TIME / 1000));
    format!("{COOKIE}={value}; Path=/; HttpOnly; SameSite=Strict; Max-Age={age}{}", if secure { "; Secure" } else { "" })
}

/// Only answer to host names we expect. This stops DNS rebinding, where a web
/// page points its own name at an address on your network.
pub fn host_allowed(header: &str, extra: &HashSet<String>) -> bool {
    let header = header.to_ascii_lowercase();
    if header.is_empty() || header.len() > 255 {
        return false;
    }
    let host = match header.strip_prefix('[') {
        Some(rest) => rest.split(']').next().filter(|h| h.len() < rest.len()).unwrap_or(""),
        None => match header.rsplit_once(':') {
            Some((host, port)) if port.bytes().all(|b| b.is_ascii_digit()) => host,
            _ => &header,
        },
    };
    if host.parse::<IpAddr>().is_ok() || host == "localhost" || extra.contains(host) {
        return true;
    }
    let named = |end: &str| host.strip_suffix(end).is_some_and(|name| !name.is_empty() && name.split('.').all(|part| !part.is_empty()));
    host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-') && (named(".local") || named(".ts.net"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_expected_host_names_are_answered() {
        let extra = HashSet::from(["mypc.lan".to_owned()]);
        for good in ["192.168.1.20:8787", "[::1]:8787", "localhost", "mypc.local:8787", "box.tail1234.ts.net", "mypc.lan"] {
            assert!(host_allowed(good, &extra), "{good}");
        }
        for wrong in ["evil.example.com", "attacker.com", "local", ".local", "", "[::1", "a b.local", "other.lan"] {
            assert!(!host_allowed(wrong, &extra), "{wrong}");
        }
    }
}
