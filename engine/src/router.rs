//! Lets others connect to this device by asking the router to pass on one port
//! (UPnP). Only with the owner's consent, see `Rules::opens_port`.
//!
//! Anything on the same Wi-Fi can answer the search for a router. So the answer
//! may only lead back to the address it came from, which has to be a local one.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Full, Limited};
use hyper::{Method, Request};
use hyper_util::rt::TokioIo;
use parking_lot::Mutex;
use tokio::net::{TcpStream, UdpSocket};
use tokio::task::AbortHandle;
use url::Url;

use crate::text::is_private_ip;

/// Where routers listen for this kind of search.
pub const EVERYONE: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(239, 255, 255, 250)), 1900);
const SERVICES: [&str; 3] =
    ["urn:schemas-upnp-org:service:WANIPConnection:2", "urn:schemas-upnp-org:service:WANIPConnection:1", "urn:schemas-upnp-org:service:WANPPPConnection:1"];
/// The router forgets the port after this time, for example when the app was closed.
const LEASE: Duration = Duration::from_secs(300);
const LISTEN: Duration = Duration::from_secs(3);
const PATIENCE: Duration = Duration::from_secs(5);
const MAX_ANSWER: usize = 256 * 1024;

#[derive(Clone)]
struct Router {
    control: Url,
    service: &'static str,
}

/// Keeps a port open until it is dropped.
pub struct Door {
    port: u16,
    router: Arc<Mutex<Option<Router>>>,
    task: AbortHandle,
}

impl Door {
    pub fn open(port: u16, search: SocketAddr) -> Self {
        let router: Arc<Mutex<Option<Router>>> = Default::default();
        let found = router.clone();
        let task = tokio::spawn(async move {
            loop {
                let known = found.lock().clone();
                let now = match known {
                    Some(router) if router.pass_on(port).await => Some(router),
                    _ => first_willing(port, search).await,
                };
                *found.lock() = now;
                tokio::time::sleep(LEASE / 2).await;
            }
        });
        Self { port, router, task: task.abort_handle() }
    }

    /// Whether the router agreed.
    pub fn is_open(&self) -> bool {
        self.router.lock().is_some()
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        self.task.abort();
        if let (Some(router), Ok(runtime)) = (self.router.lock().take(), tokio::runtime::Handle::try_current()) {
            let port = self.port;
            runtime.spawn(async move { router.stop_passing_on(port).await });
        }
    }
}

async fn first_willing(port: u16, search: SocketAddr) -> Option<Router> {
    for location in answers(search).await.unwrap_or_default() {
        let Ok(Ok(description)) = tokio::time::timeout(PATIENCE, ask(&location, None)).await else { continue };
        for router in services(&location, &String::from_utf8_lossy(&description)) {
            if router.pass_on(port).await {
                return Some(router);
            }
        }
    }
    None
}

/// The descriptions that devices on the same network offer.
async fn answers(search: SocketAddr) -> std::io::Result<Vec<Url>> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
    for kind in SERVICES {
        let text = format!("M-SEARCH * HTTP/1.1\r\nHOST: {EVERYONE}\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {kind}\r\n\r\n");
        socket.send_to(text.as_bytes(), search).await?;
    }
    let mut found: Vec<Url> = Vec::new();
    let end = tokio::time::Instant::now() + LISTEN;
    let mut buffer = [0; 2048];
    while let Ok(Ok((length, from))) = tokio::time::timeout_at(end, socket.recv_from(&mut buffer)).await {
        let local = is_private_ip(from.ip()) && (!from.ip().is_loopback() || search.ip().is_loopback());
        let Some(location) = location(&String::from_utf8_lossy(&buffer[..length]), from.ip()).filter(|_| local) else { continue };
        if !found.contains(&location) && found.len() < 8 {
            found.push(location);
        }
    }
    Ok(found)
}

fn location(answer: &str, from: IpAddr) -> Option<Url> {
    let line = answer.lines().find(|l| l.get(..9).is_some_and(|name| name.eq_ignore_ascii_case("location:")))?;
    Url::parse(line[9..].trim()).ok().filter(|url| leads_to(url, from))
}

fn leads_to(url: &Url, ip: IpAddr) -> bool {
    url.scheme() == "http" && url.username().is_empty() && url.host_str().is_some_and(|host| host == ip.to_string())
}

/// What in a router's description can pass on ports.
fn services(location: &Url, description: &str) -> Vec<Router> {
    let Some(ip) = address(location).map(|a| a.ip()) else { return Vec::new() };
    let inside = |text: &str, tag: &str| {
        let start = text.find(&format!("<{tag}>"))? + tag.len() + 2;
        Some(text[start..].split('<').next()?.trim().replace("&amp;", "&"))
    };
    let mut found = Vec::new();
    for part in description.split("<service>").skip(1).take(64) {
        let part = part.split("</service>").next().unwrap_or("");
        let kind = inside(part, "serviceType").and_then(|kind| SERVICES.into_iter().find(|s| *s == kind));
        let control = inside(part, "controlURL").and_then(|path| location.join(&path).ok()).filter(|url| leads_to(url, ip));
        if let (Some(service), Some(control)) = (kind, control) {
            found.push(Router { control, service });
        }
    }
    found
}

fn address(url: &Url) -> Option<SocketAddr> {
    Some(SocketAddr::new(url.host_str()?.parse().ok()?, url.port_or_known_default()?))
}

impl Router {
    async fn pass_on(&self, port: u16) -> bool {
        let Some(me) = self.my_address().await else { return false };
        self.order("AddPortMapping", &format!(
            "<NewRemoteHost></NewRemoteHost><NewExternalPort>{port}</NewExternalPort><NewProtocol>TCP</NewProtocol><NewInternalPort>{port}</NewInternalPort>\
             <NewInternalClient>{me}</NewInternalClient><NewEnabled>1</NewEnabled><NewPortMappingDescription>ElectroMagnet</NewPortMappingDescription>\
             <NewLeaseDuration>{}</NewLeaseDuration>", LEASE.as_secs())).await
    }

    async fn stop_passing_on(&self, port: u16) -> bool {
        self.order("DeletePortMapping", &format!("<NewRemoteHost></NewRemoteHost><NewExternalPort>{port}</NewExternalPort><NewProtocol>TCP</NewProtocol>")).await
    }

    /// How the router sees this device.
    async fn my_address(&self) -> Option<IpAddr> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await.ok()?;
        socket.connect(address(&self.control)?).await.ok()?;
        Some(socket.local_addr().ok()?.ip())
    }

    async fn order(&self, action: &str, details: &str) -> bool {
        let service = self.service;
        let body = format!(
            "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\">\
             <s:Body><u:{action} xmlns:u=\"{service}\">{details}</u:{action}></s:Body></s:Envelope>");
        matches!(tokio::time::timeout(PATIENCE, ask(&self.control, Some((format!("\"{service}#{action}\""), body)))).await, Ok(Ok(_)))
    }
}

/// Never follows redirects, and only reads as much as a router has to say.
async fn ask(url: &Url, order: Option<(String, String)>) -> anyhow::Result<Bytes> {
    let to = address(url).ok_or_else(|| anyhow::anyhow!("no address"))?;
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(TcpStream::connect(to).await?)).await?;
    let connection = tokio::spawn(connection);
    let answer = async {
        let path = &url[url::Position::BeforePath..url::Position::AfterQuery];
        let request = Request::builder().uri(path).header("Host", to.to_string());
        let request: Request<Full<Bytes>> = match order {
            None => request.body(Full::default())?,
            Some((action, body)) => request.method(Method::POST).header("Content-Type", "text/xml; charset=\"utf-8\"").header("SOAPAction", action).body(Full::from(body))?,
        };
        let response = sender.send_request(request).await?;
        anyhow::ensure!(response.status() == 200, "the router said {}", response.status());
        Limited::new(response.into_body(), MAX_ANSWER).collect().await.map(|b| b.to_bytes()).map_err(|e| anyhow::anyhow!(e))
    }
    .await;
    connection.abort();
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_may_only_lead_back_to_whoever_gave_them() {
        let from: IpAddr = "192.168.1.1".parse().unwrap();
        let at = |url: &str| location(&format!("HTTP/1.1 200 OK\r\nLocation: {url}\r\n\r\n"), from).is_some();
        assert!(at("http://192.168.1.1:5000/root.xml"));
        for elsewhere in ["http://192.168.1.2/", "http://127.0.0.1:8787/", "http://example.org/", "https://192.168.1.1/", "http://me@192.168.1.1/", "file:///etc", "nonsense"] {
            assert!(!at(elsewhere), "{elsewhere}");
        }
        assert!(location("é", from).is_none() && location("LocatioñX", from).is_none());
        let base = Url::parse("http://192.168.1.1:5000/root.xml").unwrap();
        let control = |path: &str| {
            let service = |kind: &str| format!("<service><serviceType>{kind}</serviceType><controlURL>{path}</controlURL></service>");
            services(&base, &format!("<root>{}{}</root>", service("urn:other"), service(SERVICES[1]))).iter().map(|r| r.control.to_string()).collect::<Vec<_>>()
        };
        assert_eq!(control("/ctl?a=1&amp;b=2"), ["http://192.168.1.1:5000/ctl?a=1&b=2"]);
        assert!(control("http://127.0.0.1:8787/api/settings").is_empty() && control("//example.org/x").is_empty());
        assert!(services(&base, "<service><serviceType>").is_empty());
    }
}
