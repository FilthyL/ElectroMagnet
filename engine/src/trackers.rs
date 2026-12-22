//! Web trackers are chosen by whoever made the torrent. The torrent library
//! would contact them directly, so it is given an address on this device
//! instead, and the real request is made here with the guarded client.

use std::convert::Infallible;
use std::io;
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bytes::Bytes;
use http_body_util::Full;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response};
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio::task::AbortHandle;
use url::Url;

use crate::auth::random_text;
use crate::http::{Ask, Http};
use crate::text::is_public_web;

/// Public meeting points, added to public torrents that name few of their own. They speed up finding people.
const TRACKERS: [&str; 8] = [
    "udp://tracker.opentrackr.org:1337/announce",
    "udp://open.stealth.si:80/announce",
    "udp://tracker.torrent.eu.org:451/announce",
    "udp://exodus.desync.com:6969/announce",
    "udp://open.demonii.com:1337/announce",
    "udp://explodie.org:6969/announce",
    "udp://tracker.dler.org:6969/announce",
    "udp://tracker.qu.ax:6969/announce",
];
const MAX_ANSWER: usize = 1024 * 1024;

pub struct Trackers {
    /// Unguessable, so other apps can't send requests through it.
    base: String,
    task: AbortHandle,
}

impl Drop for Trackers {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Trackers {
    pub async fn start(http: Arc<Http>) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let path = format!("/{}/", random_text(24));
        let base = format!("http://{}{path}", listener.local_addr()?);
        let task = tokio::spawn(async move {
            let limit = Arc::new(Semaphore::new(64));
            loop {
                let Ok(permit) = limit.clone().acquire_owned().await else { return };
                let Ok((stream, _)) = listener.accept().await else {
                    tokio::time::sleep(Duration::from_millis(100)).await; // out of file handles
                    continue;
                };
                let (http, path) = (http.clone(), path.clone());
                tokio::spawn(async move {
                    let _permit = permit;
                    let answer = service_fn(|request| answer(&http, &path, request));
                    let _ = http1::Builder::new()
                        .timer(TokioTimer::new())
                        .header_read_timeout(Duration::from_secs(20))
                        .serve_connection(TokioIo::new(stream), answer)
                        .await;
                });
            }
        });
        Ok(Self { base, task: task.abort_handle() })
    }

    pub fn stop(&self) {
        self.task.abort();
    }

    /// The address to give the torrent library in place of `tracker`.
    pub fn stand_in(&self, tracker: &str) -> String {
        if tracker.starts_with("udp:") { tracker.to_owned() } else { format!("{}{}", self.base, URL_SAFE_NO_PAD.encode(tracker)) }
    }
}

async fn answer<B>(http: &Http, path: &str, request: Request<B>) -> Result<Response<Full<Bytes>>, Infallible> {
    let (status, body) = match real(path, &request) {
        None => (404, Vec::new()),
        Some(url) => {
            let ask = Ask { url, allowed: &is_public_web, max_bytes: MAX_ANSWER, time: Duration::from_secs(20), range: None };
            http.get(ask).await.map_or((502, Vec::new()), |reply| (200, reply.body))
        }
    };
    let mut response = Response::new(Full::from(body));
    *response.status_mut() = hyper::StatusCode::from_u16(status).unwrap_or_default();
    Ok(response)
}

fn real<B>(path: &str, request: &Request<B>) -> Option<Url> {
    if request.method() != Method::GET {
        return None;
    }
    let tracker = URL_SAFE_NO_PAD.decode(request.uri().path().strip_prefix(path)?).ok()?;
    let tracker = String::from_utf8(tracker).ok()?;
    let join = if tracker.contains('?') { '&' } else { '?' };
    // The query holds raw bytes in escaped form and must be passed on untouched.
    Url::parse(&format!("{tracker}{join}{}", request.uri().query().unwrap_or(""))).ok()
}

/// The meeting points to use besides the torrent's own. A private torrent is
/// only ever mentioned to its own tracker.
pub fn more_trackers(own: &[String], private: bool) -> impl Iterator<Item = &'static str> {
    let wanted = if private { 0 } else { TRACKERS.len().saturating_sub(own.len()) };
    TRACKERS.into_iter().filter(|t| !own.iter().any(|o| o == t)).take(wanted)
}
