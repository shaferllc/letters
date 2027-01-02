//! Encrypted connections, for mail and for unsubscribing.

use std::io;
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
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

/// Opens a plain connection to a computer at home. Nothing that isn't encrypted goes out on the internet.
pub fn dial_home(host: &str, port: u16) -> io::Result<TcpStream> {
    let addrs: Vec<SocketAddr> = (host, port).to_socket_addrs().map_err(|_| io::Error::other("there’s no computer by that name on your network."))?.collect();
    if addrs.is_empty() || addrs.iter().any(|a| public(a.ip())) {
        return Err(io::Error::other("that’s on the internet, so its address has to begin with https."));
    }
    first(addrs.into_iter())
}

/// The number and the words of an answer.
pub fn answer(all: &[u8]) -> Option<(u16, Vec<u8>)> {
    let (code, heads, body) = split_answer(all)?;
    let chunked = heads.iter().any(|(n, v)| n == "transfer-encoding" && v.contains("chunked"));
    Some((code, if chunked { unchunk(body) } else { body.to_vec() }))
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

pub fn dial_bridge(port: u16) -> io::Result<TcpStream> {
    let here = SocketAddr::from(([127, 0, 0, 1], port));
    first([here].into_iter()).map_err(|_| io::Error::other("Proton Mail Bridge isn’t running. Open it and sign in there."))
}

/// The first thing Bridge says on a port that's encrypted from the start.
pub fn bridge_hello(port: u16) -> Option<String> {
    use std::io::{BufRead, BufReader, Read};
    let tcp = dial_bridge(port).ok()?;
    tcp.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let mut line = Vec::new();
    BufReader::new(secure_bridge(tcp).ok()?).take(500).read_until(b'\n', &mut line).ok()?;
    Some(String::from_utf8_lossy(&line).into_owned())
}

/// Bridge makes its own certificate, which no one vouches for. The first one seen is kept, and
/// from then on only that one will do, so nothing else on this Mac can stand in for it.
#[derive(Debug)]
struct Same {
    file: Option<PathBuf>,
    seen: Mutex<Option<Vec<u8>>>,
    provider: rustls::crypto::CryptoProvider,
}

fn bridge_file() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    crate::app::folder().map(|d| d.join("bridge.der"))
}

/// Takes whatever certificate Bridge shows next, as when someone signs in to it again.
pub fn forget_bridge() {
    if let Some(f) = bridge_file() {
        std::fs::remove_file(f).ok();
    }
}

impl rustls::client::danger::ServerCertVerifier for Same {
    fn verify_server_cert(
        &self,
        cert: &rustls::pki_types::CertificateDer<'_>,
        _: &[rustls::pki_types::CertificateDer<'_>],
        _: &rustls::pki_types::ServerName<'_>,
        _: &[u8],
        _: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        if let Some(kept) = self.file.as_ref().and_then(|f| std::fs::read(f).ok())
            && kept != cert.as_ref()
        {
            return Err(rustls::Error::General("Proton Mail Bridge has a new certificate. Sign in to this account again if you reinstalled it.".into()));
        }
        if let Ok(mut seen) = self.seen.lock() {
            *seen = Some(cert.to_vec());
        }
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// Encrypts a connection to Bridge. Only ever for this Mac's own address.
pub fn secure_bridge(tcp: TcpStream) -> io::Result<Tls> {
    if !tcp.peer_addr()?.ip().is_loopback() {
        return Err(io::Error::other("That isn’t on this Mac."));
    }
    #[allow(deprecated)] // As above.
    let provider = rustls::crypto::ring::default_provider();
    let same = Arc::new(Same { file: bridge_file(), seen: Mutex::new(None), provider: provider.clone() });
    let config = rustls::ClientConfig::builder_with_provider(provider.into())
        .with_safe_default_protocol_versions()
        .map_err(io::Error::other)?
        .dangerous()
        .with_custom_certificate_verifier(same.clone())
        .with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from("127.0.0.1").map_err(io::Error::other)?;
    let mut tls = rustls::ClientConnection::new(Arc::new(config), name).map_err(io::Error::other)?;
    let mut tcp = tcp;
    while tls.is_handshaking() {
        tls.complete_io(&mut tcp)?;
    }
    if let (Some(f), Ok(seen)) = (&same.file, same.seen.lock())
        && let Some(cert) = seen.as_ref().filter(|_| !f.exists())
    {
        std::fs::write(f, cert)?;
    }
    Ok(rustls::StreamOwned::new(tls, tcp))
}

/// Sends JSON to a web address someone put on a rule.
pub fn tell(url: &str, json: &str) -> io::Result<()> {
    use std::io::{Read, Write};
    let (host, path) = parts(url).ok_or_else(|| io::Error::other("The address isn’t one Letters can use."))?;
    let tcp = dial_public(&host, 443)?;
    tcp.set_read_timeout(Some(CONNECT))?;
    let mut s = secure(tcp, &host)?;
    write!(s, "POST {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Letters\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}", json.len())?;
    s.flush()?;
    let mut head = [0; 12];
    s.read_exact(&mut head)?;
    let said = String::from_utf8_lossy(&head);
    match said.split(' ').nth(1).and_then(|c| c.get(..1)) {
        Some("2") => Ok(()),
        _ => Err(io::Error::other(format!("It said {said}"))),
    }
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

/// Sends a form to one of the services Letters signs in to, and gives back what it says.
pub fn post(host: &str, path: &str, form: &str) -> io::Result<(u16, Vec<u8>)> {
    use std::io::{Read, Write};
    let mut s = secure(dial(host, 443)?, host)?;
    write!(
        s,
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Letters\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n{form}",
        form.len()
    )?;
    s.flush()?;
    let mut all = Vec::new();
    let read = s.take(256 << 10).read_to_end(&mut all);
    answer(&all).ok_or_else(|| read.err().unwrap_or_else(|| io::Error::other("No answer.")))
}

/// Reads something public from a website, up to `most` bytes, with nothing about the person in the
/// request. Gives where it ended up after being sent on, what kind of thing it is, and the thing.
pub fn get(url: &str, most: usize) -> io::Result<(String, String, Vec<u8>)> {
    let got = get_if(url, most, "text/html,image/png,image/*;q=0.8,*/*;q=0.1", "", "")?.ok_or_else(|| io::Error::other("The site said 304."))?;
    Ok((got.url, got.kind, got.body))
}

/// What came back for an address.
#[derive(Debug, Default)]
pub struct Got {
    /// Where it was in the end.
    pub url: String,
    pub kind: String,
    /// What the site calls this version of it, to ask later whether there's a newer one.
    pub etag: String,
    pub changed: String,
    pub body: Vec<u8>,
}

/// Fetches something, unless it's the version that's here already, which gives nothing.
pub fn get_if(url: &str, most: usize, accept: &str, etag: &str, changed: &str) -> io::Result<Option<Got>> {
    use std::io::{Read, Write};
    let mut url = url.to_string();
    // What a site sends goes back in a header, so nothing that could end the line does.
    let clean = |s: &str| s.chars().filter(|c| !c.is_control()).collect::<String>();
    let have: String = [("If-None-Match", etag), ("If-Modified-Since", changed)].iter().filter(|(_, v)| !v.is_empty()).map(|(n, v)| format!("{n}: {}\r\n", clean(v))).collect();
    for _ in 0..5 {
        let (host, path) = parts(&url).ok_or_else(|| io::Error::other("Not a link to a website."))?;
        let tcp = dial_public(&host, 443)?;
        tcp.set_read_timeout(Some(CONNECT))?;
        let mut s = secure(tcp, &host)?;
        write!(
            s,
            "GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Mozilla/5.0 (Macintosh) Letters\r\nAccept: {accept}\r\n\
             Accept-Encoding: gzip\r\n{have}Connection: close\r\n\r\n"
        )?;
        s.flush()?;
        let mut all = Vec::new();
        // Some servers hang up without saying goodbye, after everything has come.
        let read = s.take((most + (64 << 10)) as u64).read_to_end(&mut all);
        let (code, heads, body) = split_answer(&all).ok_or_else(|| read.err().unwrap_or_else(|| io::Error::other("No answer.")))?;
        let head = |name: &str| heads.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone()).unwrap_or_default();
        match code {
            200 => {
                let mut body = if head("transfer-encoding").contains("chunked") { unchunk(body) } else { body.to_vec() };
                if body.starts_with(&[0x1f, 0x8b]) {
                    body = unzip(&body, most).ok_or_else(|| io::Error::other("What came couldn’t be unpacked."))?;
                }
                body.truncate(most);
                return Ok(Some(Got { kind: head("content-type").to_lowercase(), etag: head("etag"), changed: head("last-modified"), url, body }));
            }
            304 => return Ok(None),
            301 | 302 | 303 | 307 | 308 => {
                url = join(&url, &head("location")).ok_or_else(|| io::Error::other("Sent somewhere odd."))?;
            }
            n => return Err(io::Error::other(format!("The site said {n}."))),
        }
    }
    Err(io::Error::other("Sent on too many times."))
}

/// What sites asked to have sent back, for as long as one visit lasts.
#[derive(Default)]
pub struct Jar(Vec<(String, String, String)>);

/// Opens a page of a site, or sends it a form, going on to wherever it leads. Gives where that was and what it says.
pub fn page(url: &str, form: Option<&str>, most: usize, jar: &mut Jar) -> io::Result<(String, String)> {
    use std::io::{Read, Write};
    let (mut url, mut form) = (url.to_string(), form.map(String::from));
    for _ in 0..7 {
        let (host, path) = parts(&url).ok_or_else(|| io::Error::other("Not a link to a website."))?;
        let tcp = dial_public(&host, 443)?;
        tcp.set_read_timeout(Some(CONNECT))?;
        let mut s = secure(tcp, &host)?;
        let has: Vec<String> = jar.0.iter().filter(|(h, ..)| *h == host).map(|(_, n, v)| format!("{n}={v}")).collect();
        let cookies = if has.is_empty() { String::new() } else { format!("Cookie: {}\r\n", has.join("; ")) };
        let (verb, heads, body) = match &form {
            Some(f) => ("POST", format!("Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nOrigin: https://{host}\r\n", f.len()), f.as_str()),
            None => ("GET", String::new(), ""),
        };
        write!(s, "{verb} {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Mozilla/5.0 (Macintosh) Letters\r\nAccept: text/html,*/*;q=0.1\r\nAccept-Language: en-US,en;q=0.9\r\nAccept-Encoding: gzip\r\n{cookies}{heads}Connection: close\r\n\r\n{body}")?;
        s.flush()?;
        let mut all = Vec::new();
        let read = s.take((most + (64 << 10)) as u64).read_to_end(&mut all);
        let (code, heads, body) = split_answer(&all).ok_or_else(|| read.err().unwrap_or_else(|| io::Error::other("No answer.")))?;
        for (_, v) in heads.iter().filter(|(n, _)| n == "set-cookie") {
            let Some((n, v)) = v.split(';').next().and_then(|c| c.split_once('=')) else { continue };
            // It goes back in a header, so nothing that could end the line does.
            if jar.0.len() < 40 && n.len() + v.len() < 4096 && !n.chars().chain(v.chars()).any(char::is_control) {
                jar.0.retain(|(h, m, _)| !(*h == host && m == n.trim()));
                jar.0.push((host.clone(), n.trim().into(), v.trim().into()));
            }
        }
        let head = |name: &str| heads.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone()).unwrap_or_default();
        match code {
            200..=299 => {
                let mut body = if head("transfer-encoding").contains("chunked") { unchunk(body) } else { body.to_vec() };
                if body.starts_with(&[0x1f, 0x8b]) {
                    body = unzip(&body, most).ok_or_else(|| io::Error::other("What came couldn’t be unpacked."))?;
                }
                body.truncate(most);
                return Ok((url, String::from_utf8_lossy(&body).into_owned()));
            }
            301 | 302 | 303 | 307 | 308 => {
                let to = join(&url, &head("location")).ok_or_else(|| io::Error::other("Sent somewhere odd."))?;
                // Only these two mean the form goes along, and never to another site.
                if !matches!(code, 307 | 308) || parts(&to).map(|p| p.0) != Some(host) {
                    form = None;
                }
                url = to;
            }
            n => return Err(io::Error::other(format!("The site said {n}"))),
        }
    }
    Err(io::Error::other("Sent on too many times"))
}

/// Unpacks gzip, up to a size.
fn unzip(from: &[u8], most: usize) -> Option<Vec<u8>> {
    let flags = *from.get(3)?;
    let mut at = 10;
    if flags & 4 != 0 {
        at += 2 + usize::from(*from.get(at)?) + (usize::from(*from.get(at + 1)?) << 8);
    }
    for f in [8, 16] {
        if flags & f != 0 {
            at += from.get(at..)?.iter().position(|b| *b == 0)? + 1;
        }
    }
    if flags & 2 != 0 {
        at += 2;
    }
    match miniz_oxide::inflate::decompress_to_vec_with_limit(from.get(at..)?, most) {
        Ok(v) => Some(v),
        // Cut short, or too long: what there is.
        Err(e) if !e.output.is_empty() => Some(e.output),
        Err(_) => None,
    }
}

/// Where one step of a link leads, asked for without the page itself.
pub fn leads(url: &str) -> Option<String> {
    use std::io::{Read, Write};
    let (host, path) = parts(url)?;
    let tcp = dial_public(&host, 443).ok()?;
    tcp.set_read_timeout(Some(CONNECT)).ok()?;
    let mut s = secure(tcp, &host).ok()?;
    write!(s, "HEAD {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Mozilla/5.0 (Macintosh) Letters\r\nConnection: close\r\n\r\n").ok()?;
    s.flush().ok()?;
    let mut all = Vec::new();
    s.take(64 << 10).read_to_end(&mut all).ok();
    let (code, heads, _) = split_answer(&all)?;
    let to = heads.into_iter().find(|(n, _)| n == "location").map(|(_, v)| v)?;
    ((300..400).contains(&code) && to.contains("://")).then_some(to)
}

type Answer<'a> = (u16, Vec<(String, String)>, &'a [u8]);

fn split_answer(all: &[u8]) -> Option<Answer<'_>> {
    let end = all.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&all[..end]).into_owned();
    let mut lines = head.lines();
    let code = lines.next()?.split(' ').nth(1)?.parse().ok()?;
    let heads = lines.filter_map(|l| l.split_once(':')).map(|(n, v)| (n.trim().to_lowercase(), v.trim().to_string())).collect();
    Some((code, heads, &all[end + 4..]))
}

fn unchunk(mut from: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(i) = from.windows(2).position(|w| w == b"\r\n") {
        let size = std::str::from_utf8(&from[..i]).ok().and_then(|s| usize::from_str_radix(s.split(';').next().unwrap_or_default().trim(), 16).ok());
        let Some(n) = size.filter(|n| *n > 0) else { break };
        let rest = &from[i + 2..];
        out.extend_from_slice(&rest[..n.min(rest.len())]);
        from = rest.get(n + 2..).unwrap_or_default();
    }
    out
}

/// Where a link on a page leads, if that's another https page.
pub fn join(base: &str, link: &str) -> Option<String> {
    let link = link.trim();
    let (host, path) = parts(base)?;
    let full = if link.to_lowercase().starts_with("https://") {
        link.to_string()
    } else if let Some(rest) = link.strip_prefix("//") {
        format!("https://{rest}")
    } else if let Some((scheme, _)) = link.split_once("://") {
        // Most sites that say http will take https.
        if scheme.eq_ignore_ascii_case("http") { format!("https{}", &link[4..]) } else { return None }
    } else if link.starts_with('/') {
        format!("https://{host}{link}")
    } else if link.is_empty() || link.split(['/', '?']).next().is_some_and(|s| s.contains(':')) {
        return None;
    } else {
        let folder = path.split('?').next().unwrap_or("/").rsplit_once('/').map_or("", |(f, _)| f);
        format!("https://{host}{folder}/{link}")
    };
    parts(&full).map(|_| full)
}

/// The host and path of an https link.
pub fn parts(url: &str) -> Option<(String, String)> {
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
    fn answers_and_links_are_read() {
        let (code, heads, body) = split_answer(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nWiki\r\n3;x\r\nped\r\n0\r\n\r\n").unwrap();
        assert_eq!((code, heads[0].1.as_str(), unchunk(body)), (200, "chunked", b"Wikiped".to_vec()));
        assert_eq!(unchunk(b"ff\r\nshort"), b"short");
        let j = |l: &str| join("https://a.test/x/y?z=1", l);
        assert_eq!(j("/i.png").unwrap(), "https://a.test/i.png");
        assert_eq!(j("i.png").unwrap(), "https://a.test/x/i.png");
        assert_eq!(j("//cdn.test/i.png").unwrap(), "https://cdn.test/i.png");
        assert_eq!(j("http://b.test/i").unwrap(), "https://b.test/i");
        for bad in ["data:image/png;base64,x", "javascript:x", "ftp://a.test/", "https://localhost/i", ""] {
            assert_eq!(j(bad), None, "{bad}");
        }
    }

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
