//! Everything that comes from outside (magnet links, addresses, file names
//! inside torrents) is treated as hostile until it has passed through here.

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use url::Url;

pub const MAX_MAGNET_LENGTH: usize = 8 * 1024;
const MAX_TRACKERS: usize = 60;
const MAX_WEB_SEEDS: usize = 10;
const MAX_URL_LENGTH: usize = 2048;

/// A problem whose message is safe to show to the person using the app.
#[derive(Debug, Clone, PartialEq)]
pub struct InputError {
    pub status: u16,
    pub message: String,
}

impl InputError {
    pub fn new(status: u16, message: &str) -> Self {
        Self { status, message: message.to_owned() }
    }
}

pub fn bad(message: &str) -> InputError {
    InputError::new(400, message)
}

pub type Checked<T> = Result<T, InputError>;

pub fn is_info_hash(value: &str) -> bool {
    value.len() == 40 && value.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// True for addresses on this machine or the local network, and for ones that
/// no public server can have.
pub fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_private_v4(ip),
        IpAddr::V6(ip) => is_private_v6(ip),
    }
}

fn is_private_v4(ip: Ipv4Addr) -> bool {
    const RANGES: [([u8; 4], u32); 11] = [
        ([0, 0, 0, 0], 8),
        ([10, 0, 0, 0], 8),
        ([100, 64, 0, 0], 10),
        ([127, 0, 0, 0], 8),
        ([169, 254, 0, 0], 16),
        ([172, 16, 0, 0], 12),
        ([192, 0, 0, 0], 24),
        ([192, 168, 0, 0], 16),
        ([198, 18, 0, 0], 15),
        ([224, 0, 0, 0], 4),
        ([240, 0, 0, 0], 4),
    ];
    let value = u32::from(ip);
    RANGES.iter().any(|(base, bits)| (value ^ u32::from_be_bytes(*base)) >> (32 - bits) == 0)
}

fn is_private_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    let last_v4 = Ipv4Addr::from((u32::from(s[6]) << 16) | u32::from(s[7]));
    if s[..5] == [0; 5] {
        // ::, ::1, IPv4-compatible and IPv4-mapped addresses.
        return s[5] != 0xffff || is_private_v4(last_v4);
    }
    if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return is_private_v4(last_v4); // how IPv6-only mobile networks reach IPv4
    }
    if s[0] == 0x2002 {
        return is_private_v4(Ipv4Addr::from((u32::from(s[1]) << 16) | u32::from(s[2])));
    }
    s[0] & 0xfe00 == 0xfc00 || s[0] & 0xffc0 == 0xfe80 || s[0] & 0xff00 == 0xff00
}

/// True when a host name points at this machine or the local network.
///
/// Torrents can list trackers and web seeds at any address, so without this a
/// malicious torrent could make the app send requests to your router.
pub fn is_private_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    let host = lower.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(&lower);
    let host = host.strip_suffix('.').unwrap_or(host);
    if host.is_empty() || host == "localhost" {
        return true;
    }
    if [".localhost", ".local", ".internal", ".lan", ".home.arpa"].iter().any(|end| host.ends_with(end)) {
        return true;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        return is_private_ip(ip);
    }
    // Numeric forms such as 2130706433 or 0x7f.1 that some resolvers turn into addresses.
    let number = |part: &str| match part.strip_prefix("0x") {
        Some(hex) => hex.bytes().all(|b| b.is_ascii_hexdigit()),
        None => !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()),
    };
    if host.split('.').count() <= 4 && host.split('.').all(number) {
        return true;
    }
    !host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
}

fn safe_url(value: &str, schemes: &[&str]) -> Option<Url> {
    if value.len() > MAX_URL_LENGTH || value.chars().any(|c| c.is_control()) {
        return None;
    }
    let url = Url::parse(value).ok()?;
    let public = schemes.contains(&url.scheme())
        && url.username().is_empty()
        && url.password().is_none()
        && !is_private_host(url.host_str()?);
    public.then_some(url)
}

fn filter<'a>(list: impl IntoIterator<Item = &'a str>, schemes: &[&str], max: usize) -> Vec<String> {
    let mut seen = HashSet::new();
    list.into_iter()
        .filter_map(|item| safe_url(item, schemes))
        .map(String::from)
        .filter(|url| seen.insert(url.clone()))
        .take(max)
        .collect()
}

pub fn filter_trackers<'a>(list: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    filter(list, &["http", "https", "udp"], MAX_TRACKERS)
}

pub fn filter_web_seeds<'a>(list: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    filter(list, &["http", "https"], MAX_WEB_SEEDS)
}

/// An http or https address on the public internet.
pub fn is_public_web(url: &Url) -> bool {
    safe_url(url.as_str(), &["http", "https"]).is_some()
}

/// A name that is safe to show: no control or text-direction characters, and not endless.
pub fn display_name(name: &str) -> Option<String> {
    let clean: String = name
        .chars()
        .filter(|c| !matches!(c, '\u{0}'..='\u{1f}' | '\u{7f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .collect();
    let clean = clean.trim();
    (!clean.is_empty()).then(|| clean.chars().take(300).collect())
}

/// One part of a path as it is written to disk. Android and Windows refuse some
/// characters that are common in torrent names, so they are left out everywhere.
pub fn disk_part(part: &str) -> String {
    let clean: String = part
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '/' | '\\' | '\u{0}'..='\u{1f}' | '\u{7f}'))
        .collect();
    let clean = shorten(&clean);
    let clean = clean.trim_end_matches(['.', ' ']);
    if clean.is_empty() { "_".to_owned() } else { clean.to_owned() }
}

/// File systems allow 255 bytes per name. The extension is kept.
fn shorten(name: &str) -> String {
    const MAX: usize = 240;
    if name.len() <= MAX {
        return name.to_owned();
    }
    let (stem, ext) = match name.rfind('.') {
        Some(dot) if name.len() - dot <= 16 => name.split_at(dot),
        _ => (name, ""),
    };
    let mut end = MAX - ext.len();
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{ext}", &stem[..end])
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Magnet {
    pub hash: String,
    pub name: Option<String>,
    pub trackers: Vec<String>,
    pub web_seeds: Vec<String>,
}

/// Reads a magnet link, or a bare info hash, that someone typed or pasted.
///
/// Peer addresses written into a link (x.pe) and links to other files (xs, as)
/// are ignored: they are a way to point the app at a chosen machine.
pub fn parse_magnet(input: &str) -> Checked<Magnet> {
    let text = input.trim();
    if text.is_empty() {
        return Err(bad("Paste a magnet link."));
    }
    if text.len() > MAX_MAGNET_LENGTH {
        return Err(bad("That magnet link is too long."));
    }
    if text.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(bad("That magnet link contains invalid characters."));
    }
    if let Some(hash) = read_hash(text) {
        return Ok(Magnet { hash, ..Default::default() });
    }
    let Some(query) = text.get(..8).filter(|start| start.eq_ignore_ascii_case("magnet:?")).map(|_| &text[8..]) else {
        return Err(bad("Only magnet links are accepted here (they start with “magnet:?”)."));
    };
    let mut magnet = Magnet::default();
    let (mut trackers, mut seeds) = (Vec::new(), Vec::new());
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        // "tr" and numbered forms such as "tr.1".
        match key.split('.').next().unwrap_or("") {
            "xt" if magnet.hash.is_empty() => {
                if let Some(hash) = value.strip_prefix("urn:btih:").and_then(read_hash) {
                    magnet.hash = hash;
                }
            }
            "dn" => magnet.name = display_name(&value),
            "tr" => trackers.push(value.into_owned()),
            "ws" => seeds.push(value.into_owned()),
            _ => {}
        }
    }
    if magnet.hash.is_empty() {
        return Err(bad("That magnet link could not be read."));
    }
    magnet.trackers = filter_trackers(trackers.iter().map(String::as_str));
    magnet.web_seeds = filter_web_seeds(seeds.iter().map(String::as_str));
    Ok(magnet)
}

/// An info hash written as 40 hexadecimal or 32 base32 characters.
fn read_hash(text: &str) -> Option<String> {
    if text.len() == 40 && text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Some(text.to_ascii_lowercase());
    }
    if text.len() != 32 {
        return None;
    }
    let mut bytes = Vec::with_capacity(20);
    let (mut buffer, mut bits) = (0u32, 0);
    for b in text.bytes() {
        let value = match b.to_ascii_lowercase() {
            c @ b'a'..=b'z' => c - b'a',
            c @ b'2'..=b'7' => c - b'2' + 26,
            _ => return None,
        };
        buffer = (buffer << 5) | u32::from(value);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            bytes.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Some(hex(&bytes))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Escapes everything except letters, digits and - _ . ~
pub fn url_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

impl Magnet {
    pub fn link(&self) -> String {
        let mut link = format!("magnet:?xt=urn:btih:{}", self.hash);
        let mut add = |key: &str, value: &str| link.push_str(&format!("&{key}={}", url_encode(value)));
        if let Some(name) = &self.name {
            add("dn", name);
        }
        self.trackers.iter().for_each(|t| add("tr", t));
        self.web_seeds.iter().for_each(|s| add("ws", s));
        link
    }
}

pub fn extension(name: &str) -> String {
    match name.rfind('.') {
        Some(dot) if dot > 0 => name[dot + 1..].to_ascii_lowercase(),
        _ => String::new(),
    }
}
