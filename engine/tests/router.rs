//! Opening a port, against a router that only exists in this test.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use electromagnet::router::Door;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UdpSocket};

/// Returns where it listens, and everything it is told.
async fn router(willing: bool, leads_to: Option<&'static str>) -> (SocketAddr, Arc<Mutex<Vec<String>>>) {
    let (search, web) = (UdpSocket::bind("127.0.0.1:0").await.unwrap(), TcpListener::bind("127.0.0.1:0").await.unwrap());
    let (at, page) = (search.local_addr().unwrap(), web.local_addr().unwrap());
    let location = leads_to.map_or(format!("http://{page}/root.xml"), str::to_owned);
    tokio::spawn(async move {
        let mut buffer = [0; 2048];
        while let Ok((length, from)) = search.recv_from(&mut buffer).await {
            assert!(buffer[..length].starts_with(b"M-SEARCH * HTTP/1.1\r\n"));
            let _ = search.send_to(format!("HTTP/1.1 200 OK\r\nLOCATION: {location}\r\n\r\n").as_bytes(), from).await;
        }
    });
    let told = Arc::new(Mutex::new(Vec::new()));
    let heard = told.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = web.accept().await {
            let mut text = String::new();
            while !text.contains("</s:Envelope>") && !(text.starts_with("GET") && text.ends_with("\r\n\r\n")) {
                let mut buffer = [0; 4096];
                match stream.read(&mut buffer).await {
                    Ok(n) if n > 0 => text.push_str(&String::from_utf8_lossy(&buffer[..n])),
                    _ => break,
                }
            }
            let body = "<root><service><serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType><controlURL>/control</controlURL></service></root>";
            let status = if text.starts_with("GET") || willing { "200 OK" } else { "500 Internal Server Error" };
            heard.lock().unwrap().push(text);
            let _ = stream.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).await;
        }
    });
    (at, told)
}

async fn until(what: impl Fn() -> bool) -> bool {
    for _ in 0..100 {
        if what() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
    false
}

#[tokio::test]
async fn a_port_is_opened_for_a_while_and_closed_again() {
    let (at, told) = router(true, None).await;
    let door = Door::open(4567, at);
    assert!(!door.is_open());
    assert!(until(|| door.is_open()).await);
    let order = told.lock().unwrap().iter().find(|t| t.contains("AddPortMapping")).unwrap().clone();
    assert!(order.starts_with("POST /control HTTP/1.1"));
    for part in ["<NewExternalPort>4567<", "<NewInternalPort>4567<", "<NewInternalClient>127.0.0.1<", "<NewProtocol>TCP<", "<NewLeaseDuration>300<"] {
        assert!(order.contains(part), "{part}");
    }
    drop(door);
    assert!(until(|| told.lock().unwrap().iter().any(|t| t.contains("DeletePortMapping") && t.contains("<NewExternalPort>4567<"))).await);
}

#[tokio::test]
async fn a_router_may_refuse() {
    let (at, told) = router(false, None).await;
    let door = Door::open(4567, at);
    assert!(until(|| told.lock().unwrap().iter().any(|t| t.contains("AddPortMapping"))).await);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!door.is_open());
}

#[tokio::test]
async fn nobody_can_send_it_somewhere_else() {
    let (at, told) = router(true, Some("http://10.0.0.1/root.xml")).await;
    let door = Door::open(4567, at);
    tokio::time::sleep(Duration::from_millis(3600)).await;
    assert!(!door.is_open() && told.lock().unwrap().is_empty());
}
