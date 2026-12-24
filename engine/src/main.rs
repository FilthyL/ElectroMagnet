//! ElectroMagnet on a computer: run this, then open it on your phone.

#![cfg_attr(any(target_os = "android", target_os = "ios"), allow(unused))]

use std::net::{IpAddr, UdpSocket};
use std::sync::Arc;

use anyhow::Context;
use electromagnet::server::{App, Config};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// This computer's address on the local network. Nothing is sent.
fn network_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    Some(socket.local_addr().ok()?.ip()).filter(|ip| !ip.is_loopback() && !ip.is_unspecified())
}

fn encryption() -> anyhow::Result<Option<TlsAcceptor>> {
    let (Some(cert), Some(key)) = (setting("TLS_CERT"), setting("TLS_KEY")) else { return Ok(None) };
    let chain = CertificateDer::pem_file_iter(cert).context("TLS_CERT")?.collect::<Result<_, _>>().context("TLS_CERT")?;
    let key = PrivateKeyDer::from_pem_file(key).context("TLS_KEY")?;
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()?
        .with_no_client_auth()
        .with_single_cert(chain, key)?;
    Ok(Some(TlsAcceptor::from(Arc::new(config))))
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn show_code(_: &str) {}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn show_code(address: &str) {
    let Ok(code) = qrcode::QrCode::new(address) else { return };
    println!("  Scan this with your phone's camera to open and sign in (same Wi-Fi):\n");
    for line in code.render::<qrcode::render::unicode::Dense1x2>().build().lines() {
        println!("  {line}");
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let yes = |name| setting(name).as_deref() == Some("1");
    let folder = |name, usual: &str| std::path::absolute(setting(name).unwrap_or_else(|| usual.to_owned()));
    let hosts = setting("ALLOWED_HOSTS").unwrap_or_default();
    let app = App::start(Config {
        #[cfg(feature = "testing")]
        offline: yes("ELECTROMAGNET_OFFLINE"),
        open_port: yes("NAT_TRAVERSAL"),
        trust_proxy: yes("TRUST_PROXY"),
        extra_hosts: hosts.split(',').map(|h| h.trim().to_ascii_lowercase()).filter(|h| !h.is_empty()).collect(),
        ..Config::new(folder("DATA_DIR", "data")?, folder("DOWNLOAD_DIR", "downloads")?)
    })
    .await?;
    app.engine.vpn(false); // on a computer it can't tell, so the owner's word counts
    if std::env::args().any(|a| a == "--reset-key") {
        app.auth.new_key()?;
        println!("\n  A new access key was created and every device was signed out.");
    }

    let tls = encryption()?;
    let host = setting("HOST").unwrap_or_else(|| "0.0.0.0".to_owned());
    let port = setting("PORT").and_then(|p| p.parse().ok()).unwrap_or(8787);
    let listener = TcpListener::bind((host.as_str(), port)).await.with_context(|| format!("cannot use port {port}"))?;
    let port = listener.local_addr()?.port();

    let scheme = if tls.is_some() { "https" } else { "http" };
    let key = app.auth.key();
    let phone = if host == "0.0.0.0" || host == "::" { network_address().map(|ip| ip.to_string()) } else { Some(host) };
    println!("\n  🧲  ElectroMagnet is running\n");
    println!("  On this computer:  {scheme}://localhost:{port}");
    if let Some(ip) = &phone {
        println!("  On your phone:     {scheme}://{ip}:{port}");
    }
    println!("\n  Access key:        {key}");
    println!("  Downloads go to:   {}\n", app.engine.downloads().display());
    show_code(&format!("{scheme}://{}:{port}/#key={key}", phone.as_deref().unwrap_or("localhost")));
    println!("\n  Keep the access key private. Do not port-forward this app to the internet.\n");

    tokio::select! {
        () = app.clone().serve(listener, tls) => {}
        () = asked_to_stop() => println!("\n  Saving and shutting down…"),
    }
    app.engine.close().await;
    Ok(())
}

async fn asked_to_stop() {
    #[cfg(unix)]
    if let Ok(mut terminate) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = terminate.recv() => {}
        }
        return;
    }
    let _ = tokio::signal::ctrl_c().await;
}
