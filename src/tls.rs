//! Encrypted connections, for mail and for unsubscribing.

use std::io;
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

const CONNECT: Duration = Duration::from_secs(15);
pub const QUIET: Duration = Duration::from_secs(60);

pub type Tls = rustls::StreamOwned<rustls::ClientConnection, TcpStream>;

/// Opens a plain connection.
pub fn dial(host: &str, port: u16) -> io::Result<TcpStream> {
    let addrs = (host, port).to_socket_addrs().map_err(|_| io::Error::other("You appear to be offline."))?;
    first(addrs)
}

/// Opens a plain connection to somewhere a stranger named, so never to this Mac or its network.
pub fn dial_public(host: &str, port: u16) -> io::Result<TcpStream> {
    let addrs: Vec<SocketAddr> = (host, port).to_socket_addrs()?.collect();
    if addrs.is_empty() || !addrs.iter().all(|a| public(a.ip())) {
        return Err(io::Error::other("That address isn’t on the internet."));
    }
    first(addrs.into_iter())
}

fn first(addrs: impl Iterator<Item = SocketAddr>) -> io::Result<TcpStream> {
    let mut last = io::Error::other("Couldn’t connect. Check your internet connection.");
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, CONNECT) {
            Ok(tcp) => {
                tcp.set_read_timeout(Some(QUIET))?;
                tcp.set_write_timeout(Some(QUIET))?;
                return Ok(tcp);
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let [a, b, ..] = v.octets();
            !(v.is_private() || v.is_loopback() || v.is_link_local() || v.is_unspecified() || v.is_multicast()
                || v.is_broadcast() || a == 0 || a >= 240 || (a == 100 && (64..128).contains(&b)))
        }
        IpAddr::V6(v) => match v.to_ipv4_mapped() {
            Some(v) => public(v.into()),
            // Everything on the internet is in 2000::/3.
            None => v.segments()[0] & 0xe000 == 0x2000,
        },
    }
}

/// Encrypts a connection, checking the server is who it says.
pub fn secure(tcp: TcpStream, host: &str) -> io::Result<Tls> {
    let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    #[allow(deprecated)] // The replacement needs a larger crypto library.
    let provider = rustls::crypto::ring::default_provider();
    let config = rustls::ClientConfig::builder_with_provider(provider.into())
        .with_safe_default_protocol_versions()
        .map_err(io::Error::other)?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from(host.to_string()).map_err(io::Error::other)?;
    let tls = rustls::ClientConnection::new(Arc::new(config), name).map_err(io::Error::other)?;
    Ok(rustls::StreamOwned::new(tls, tcp))
}

/// Unsubscribes the way mail services agreed on: one POST, with nothing in it about the person
/// beyond what the sender put in the link.
pub fn unsubscribe(url: &str) -> io::Result<()> {
    use std::io::{Read, Write};
    let (host, path) = parts(url).ok_or_else(|| io::Error::other("The link isn’t one Letters can use."))?;
    let mut s = secure(dial_public(&host, 443)?, &host)?;
    let body = "List-Unsubscribe=One-Click";
    write!(
        s,
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Letters\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    s.flush()?;
    let mut head = [0; 12];
    s.read_exact(&mut head)?;
    let said = String::from_utf8_lossy(&head);
    match said.split(' ').nth(1).and_then(|c| c.get(..1)) {
        Some("2") => Ok(()),
        _ => Err(io::Error::other(format!("The sender’s site said {said}"))),
    }
}

/// The host and path of an https link.
fn parts(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("HTTPS://"))?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, path) = rest.split_at(end);
    let path = path.split('#').next().unwrap_or_default();
    let host = host.strip_suffix(":443").unwrap_or(host).to_lowercase();
    let plain = |s: &str| s.bytes().all(|b| b.is_ascii_graphic());
    let named = host.contains('.') && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'));
    (named && plain(path)).then(|| (host, if path.starts_with('/') { path.into() } else { format!("/{path}") }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_https_links_are_followed() {
        assert_eq!(parts("https://News.a.test/u?x=1#y"), Some(("news.a.test".into(), "/u?x=1".into())));
        for bad in ["http://a.test/", "https://a.test:22/", "https://me@a.test/", "https://localhost/", "https://a.test/a b\r\nX: y"] {
            assert_eq!(parts(bad), None, "{bad}");
        }
        for ip in ["127.0.0.1", "10.1.1.1", "192.168.1.1", "169.254.1.1", "100.64.0.1", "::1", "fd00::1", "fe80::1", "::ffff:10.0.0.1"] {
            assert!(!public(ip.parse().unwrap()), "{ip}");
        }
        assert!(public("93.184.216.34".parse().unwrap()) && public("2606:2800::1".parse().unwrap()));
    }
}
