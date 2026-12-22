//! The web client used for searching, feeds, trackers and web seeds.
//!
//! Those addresses are chosen by strangers. Checking the address itself is not
//! enough, because a public name can lead to, or redirect to, a private one. So
//! the actual IP of every connection is checked here, at the last moment.

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use futures::future::BoxFuture;
use http_body_util::{BodyExt, Empty};
use hyper::client::conn::http1::{SendRequest, handshake};
use hyper::header::{CONNECTION, CONTENT_TYPE, HOST, LOCATION, RANGE, USER_AGENT};
use hyper::{Request, Response};
use hyper_util::rt::TokioIo;
use parking_lot::Mutex;
use rustls::pki_types::ServerName;
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use url::Url;

use crate::text::is_private_ip;

const MAX_REDIRECTS: usize = 4;
const SLOW: Duration = Duration::from_secs(3);
const SMALL: usize = 64 * 1024;
const ANSWER_TIME: Duration = Duration::from_secs(30);
const CONNECT_TIME: Duration = Duration::from_secs(10);
const KEEP_FOR: Duration = Duration::from_secs(20);
const KEEP_PER_HOST: usize = 8;
/// How long nothing may arrive before a connection counts as dead.
const SILENCE: Duration = Duration::from_secs(20);
/// Before the next address is tried as well. Many networks have IPv6 addresses that lead nowhere.
const NEXT_ADDRESS: Duration = Duration::from_millis(250);

type Dial = Arc<dyn Fn(String, u16) -> BoxFuture<'static, io::Result<TcpStream>> + Send + Sync>;
type Sender = SendRequest<Empty<Bytes>>;
/// A pretend internet for tests: status, headers and body for an address.
pub type Pretend = Arc<dyn Fn(&Url) -> (u16, Vec<(&'static str, String)>, Vec<u8>) + Send + Sync>;

pub struct Http {
    dial: Dial,
    tls: TlsConnector,
    idle: Mutex<HashMap<String, Vec<(Sender, Instant)>>>,
    pretend: Option<Pretend>,
}

pub struct Ask<'a> {
    pub url: Url,
    /// Checked for the address and for every redirect.
    pub allowed: &'a (dyn Fn(&Url) -> bool + Send + Sync),
    pub max_bytes: usize,
    pub time: Duration,
    /// First and last byte.
    pub range: Option<(u64, u64)>,
}

#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    pub kind: String,
    pub body: Vec<u8>,
    /// Where it was finally found.
    pub url: Url,
}

#[derive(Debug, PartialEq)]
pub enum Failure {
    Status(u16),
    Refused(String),
    TooLarge,
    Network(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Status(code) => write!(f, "status {code}"),
            Failure::Refused(why) => write!(f, "refused: {why}"),
            Failure::TooLarge => write!(f, "answer too large"),
            Failure::Network(why) => write!(f, "{why}"),
        }
    }
}

fn network(e: impl std::fmt::Display) -> Failure {
    Failure::Network(e.to_string())
}

/// Connects only if none of the addresses behind the name are blocked.
pub fn guarded(blocked: fn(IpAddr) -> bool) -> Dial {
    Arc::new(move |host, port| {
        Box::pin(async move {
            let begin = Instant::now();
            let found: Vec<_> = tokio::net::lookup_host((host.as_str(), port)).await?.collect();
            if begin.elapsed() > SLOW {
                crate::log(&format!("slow: looking up {host} took {:.1?}", begin.elapsed()));
            }
            if found.is_empty() || found.iter().any(|a| blocked(a.ip())) {
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, "private address"));
            }
            quickest(found).await
        })
    })
}

/// Connects to whichever address answers first, giving each a short head start.
async fn quickest(found: Vec<SocketAddr>) -> io::Result<TcpStream> {
    // Take turns between the two kinds of address, starting with the preferred one.
    let first = found[0].is_ipv6();
    let (same, other): (Vec<_>, Vec<_>) = found.into_iter().partition(|a| a.is_ipv6() == first);
    let mut turns = Vec::new();
    for i in 0..same.len().max(other.len()) {
        turns.extend(same.get(i).into_iter().chain(other.get(i)).copied());
    }
    let mut tries = tokio::task::JoinSet::new();
    let mut turns = turns.into_iter();
    let mut last = io::Error::from(io::ErrorKind::NotConnected);
    if let Some(address) = turns.next() {
        tries.spawn(TcpStream::connect(address));
    }
    loop {
        tokio::select! {
            done = tries.join_next() => match done {
                Some(Ok(Ok(stream))) => return Ok(stream),
                Some(Ok(Err(e))) => last = e,
                Some(Err(_)) => {}
                None => return Err(last),
            },
            () = tokio::time::sleep(NEXT_ADDRESS), if turns.len() > 0 => {}
        }
        if let Some(address) = turns.next() {
            tries.spawn(TcpStream::connect(address));
        }
    }
}

impl Default for Http {
    fn default() -> Self {
        Self::with(guarded(is_private_ip), rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() })
    }
}

impl Http {
    pub fn with(dial: Dial, roots: rustls::RootCertStore) -> Self {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("the TLS versions are fixed")
            .with_root_certificates(roots)
            .with_no_client_auth();
        Self { dial, tls: TlsConnector::from(Arc::new(config)), idle: Default::default(), pretend: None }
    }

    pub fn pretending(pretend: Pretend) -> Self {
        Self { pretend: Some(pretend), ..Self::default() }
    }

    pub async fn get(&self, ask: Ask<'_>) -> Result<Reply, Failure> {
        let mut body = Vec::new();
        let mut reply = self.stream(ask, &mut |_, data| body.extend_from_slice(&data)).await?;
        reply.body = body;
        Ok(reply)
    }

    /// Hands over the answer as it arrives, with its status, instead of all at once.
    pub async fn stream(&self, ask: Ask<'_>, each: &mut (dyn FnMut(u16, Bytes) + Send)) -> Result<Reply, Failure> {
        tokio::time::timeout(ask.time, self.follow(&ask, each)).await.unwrap_or_else(|_| Err(network("took too long")))
    }

    async fn follow(&self, ask: &Ask<'_>, each: &mut (dyn FnMut(u16, Bytes) + Send)) -> Result<Reply, Failure> {
        let mut url = ask.url.clone();
        for _ in 0..=MAX_REDIRECTS {
            if !(ask.allowed)(&url) {
                return Err(Failure::Refused(url.host_str().unwrap_or("no host").to_owned()));
            }
            if let Some(pretend) = &self.pretend {
                let (status, headers, body) = pretend(&url);
                let header = |name| headers.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_str());
                if let Some(next) = redirect(status, header("location"), &url)? {
                    url = next;
                    continue;
                }
                if !(200..300).contains(&status) {
                    return Err(Failure::Status(status));
                }
                if body.len() > ask.max_bytes {
                    return Err(Failure::TooLarge);
                }
                let kind = header("content-type").unwrap_or("").to_owned();
                each(status, body.into());
                return Ok(Reply { status, kind, body: Vec::new(), url });
            }
            let (response, sender, key) = self.send(&url, ask.range).await?;
            let status = response.status().as_u16();
            let location = response.headers().get(LOCATION).and_then(|v| v.to_str().ok());
            if let Some(next) = redirect(status, location, &url)? {
                // What a redirect says besides doesn't matter, but the connection can be used again.
                if read(response, SMALL, &mut |_| {}).await.is_ok() {
                    self.keep(key, sender);
                }
                url = next;
                continue;
            }
            if !response.status().is_success() {
                return Err(Failure::Status(status));
            }
            let kind = response.headers().get(CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_owned();
            read(response, ask.max_bytes, &mut |data| each(status, data)).await?;
            self.keep(key, sender);
            return Ok(Reply { status, kind, body: Vec::new(), url });
        }
        Err(Failure::Refused("too many redirects".into()))
    }

    async fn send(&self, url: &Url, range: Option<(u64, u64)>) -> Result<(Response<hyper::body::Incoming>, Sender, String), Failure> {
        let host = url.host_str().ok_or_else(|| network("no host"))?;
        let secure = url.scheme() == "https";
        let port = url.port_or_known_default().unwrap_or(80);
        let key = format!("{secure} {host} {port}");
        let request = || {
            let path = &url[url::Position::BeforePath..url::Position::AfterQuery];
            let mut request = Request::get(if path.is_empty() { "/" } else { path })
                .header(HOST, &url[url::Position::BeforeHost..url::Position::AfterPort])
                .header(USER_AGENT, "ElectroMagnet/1.0")
                .header(CONNECTION, "keep-alive");
            if let Some((from, to)) = range {
                request = request.header(RANGE, format!("bytes={from}-{to}"));
            }
            request.body(Empty::<Bytes>::new()).map_err(network)
        };
        let begin = Instant::now();
        // A connection kept from earlier may have been closed by the other side.
        while let Some(mut sender) = self.reuse(&key) {
            if sender.ready().await.is_ok()
                && let Ok(Ok(response)) = tokio::time::timeout(ANSWER_TIME, sender.send_request(request()?)).await
            {
                return Ok((response, sender, key));
            }
        }
        let mut sender = tokio::time::timeout(CONNECT_TIME, self.connect(host, port, secure))
            .await
            .unwrap_or_else(|_| Err(network("could not connect in time")))?;
        let connected = begin.elapsed();
        let response = tokio::time::timeout(ANSWER_TIME, sender.send_request(request()?)).await.map_err(|_| network("no answer"))?.map_err(network)?;
        if begin.elapsed() > SLOW {
            crate::log(&format!("slow: {host} took {connected:.1?} to connect and {:.1?} to answer", begin.elapsed() - connected));
        }
        Ok((response, sender, key))
    }

    async fn connect(&self, host: &str, port: u16, secure: bool) -> Result<Sender, Failure> {
        let host = host.trim_start_matches('[').trim_end_matches(']');
        let tcp = (self.dial)(host.to_owned(), port).await.map_err(|e| match e.kind() {
            io::ErrorKind::PermissionDenied => Failure::Refused(e.to_string()),
            _ => network(e),
        })?;
        let _ = tcp.set_nodelay(true);
        if !secure {
            let (sender, connection) = handshake(TokioIo::new(tcp)).await.map_err(network)?;
            tokio::spawn(connection);
            return Ok(sender);
        }
        let name = ServerName::try_from(host.to_owned()).map_err(network)?;
        let tls = self.tls.connect(name, tcp).await.map_err(network)?;
        let (sender, connection) = handshake(TokioIo::new(tls)).await.map_err(network)?;
        tokio::spawn(connection);
        Ok(sender)
    }

    fn reuse(&self, key: &str) -> Option<Sender> {
        let mut idle = self.idle.lock();
        let kept = idle.get_mut(key)?;
        kept.retain(|(sender, since)| !sender.is_closed() && since.elapsed() < KEEP_FOR);
        kept.pop().map(|(sender, _)| sender)
    }

    fn keep(&self, key: String, sender: Sender) {
        let mut idle = self.idle.lock();
        idle.retain(|_, kept| {
            kept.retain(|(s, since)| !s.is_closed() && since.elapsed() < KEEP_FOR);
            !kept.is_empty()
        });
        let kept = idle.entry(key).or_default();
        if kept.len() < KEEP_PER_HOST {
            kept.push((sender, Instant::now()));
        }
    }
}

fn redirect(status: u16, location: Option<&str>, from: &Url) -> Result<Option<Url>, Failure> {
    match location {
        Some(to) if (300..400).contains(&status) => from.join(to).map(Some).map_err(network),
        _ => Ok(None),
    }
}

async fn read(response: Response<hyper::body::Incoming>, max: usize, each: &mut (dyn FnMut(Bytes) + Send)) -> Result<(), Failure> {
    let mut body = response.into_body();
    let mut length = 0;
    while let Some(frame) = tokio::time::timeout(SILENCE, body.frame()).await.map_err(|_| network("went silent"))? {
        if let Ok(data) = frame.map_err(network)?.into_data() {
            length += data.len();
            if length > max {
                return Err(Failure::TooLarge);
            }
            each(data);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_address_that_leads_nowhere_costs_little_time() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let good = listener.local_addr().unwrap();
        // This one never answers: its queue is full and nobody is taking from it.
        let socket = tokio::net::TcpSocket::new_v4().unwrap();
        socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let silent = socket.local_addr().unwrap();
        let _full = socket.listen(0).unwrap();
        let _waiting: Vec<_> = (0..4).map(|_| tokio::spawn(TcpStream::connect(silent))).collect();
        tokio::time::sleep(Duration::from_millis(100)).await;

        let begin = Instant::now();
        assert_eq!(quickest(vec![silent, good]).await.unwrap().peer_addr().unwrap(), good);
        assert!(begin.elapsed() < Duration::from_secs(1), "{:?}", begin.elapsed());
        // One that refuses costs nothing at all.
        drop(listener);
        assert!(quickest(vec![good]).await.is_err());
    }
}
