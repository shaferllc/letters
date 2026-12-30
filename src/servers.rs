//! Mail services Letters has no name for: where their servers are, and how to find out from an address.
//! Whatever is found or typed, a password only ever goes over a connection whose certificate checks out.

use std::collections::HashMap;
use std::sync::Mutex;

use rune::{TextEdit, Tx};
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::provider::{Kind, domain};
use crate::setup::Step;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Servers {
    /// What the service calls itself, or its domain.
    pub name: String,
    pub imap: String,
    pub imap_port: u16,
    pub smtp: String,
    pub smtp_port: u16,
    /// Its mail on the web, when that's known.
    pub web: String,
    /// Where it gives out passwords for apps, when it wants one of those.
    pub password: String,
}

impl Servers {
    fn at(name: &str, imap: &str, smtp: &str, port: u16, web: &str, password: &str) -> Self {
        Self { name: name.into(), imap: imap.into(), imap_port: 993, smtp: smtp.into(), smtp_port: port, web: web.into(), password: password.into() }
    }

    /// Whether these can be signed in to. Ports that begin in the clear are encrypted before anything is said.
    pub fn is_whole(&self) -> bool {
        is_host(&self.imap) && is_host(&self.smtp) && self.imap_port > 0 && self.smtp_port > 0
    }
}

/// A name a server could have on the internet. Numbers and this Mac's own names aren't.
pub fn is_host(s: &str) -> bool {
    s.len() < 254 && s.contains('.') && !s.ends_with(".local") && !s.ends_with(".localhost")
        && s.split('.').all(|p| !p.is_empty() && p.len() < 64 && !p.starts_with('-') && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        && s.rsplit('.').next().is_some_and(|t| t.bytes().any(|b| b.is_ascii_alphabetic()))
}

static KEPT: Mutex<Option<HashMap<String, Servers>>> = Mutex::new(None);

/// The servers of an account of that kind.
pub fn of(account: &str) -> Option<Servers> {
    KEPT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref()?.get(account).cloned()
}

pub fn keep(account: &str, s: Servers) {
    KEPT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get_or_insert_default().insert(account.into(), s);
}

/// Reads what was kept for an account when it was added.
pub fn recall(store: &crate::store::Store, account: &str) {
    if let Some(s) = store.setting(&format!("servers {account}")).and_then(|s| serde_json::from_str(&s).ok()) {
        keep(account, s);
    }
}

type Known = (&'static [&'static str], &'static str, &'static str, &'static str, u16, &'static str, &'static str);

/// Services people use, by the endings of their addresses and of the servers they name for a domain.
const KNOWN: [Known; 14] = [
    (&["fastmail.com", "fastmail.fm", "messagingengine.com"], "Fastmail", "imap.fastmail.com", "smtp.fastmail.com", 465, "https://app.fastmail.com/", "https://app.fastmail.com/settings/security/devicekeys"),
    (&["yahoo.com", "ymail.com", "rocketmail.com", "yahoodns.net", "yahoo.co.uk"], "Yahoo", "imap.mail.yahoo.com", "smtp.mail.yahoo.com", 465, "https://mail.yahoo.com/", "https://login.yahoo.com/account/security"),
    (&["aol.com"], "AOL", "imap.aol.com", "smtp.aol.com", 465, "https://mail.aol.com/", "https://login.aol.com/account/security"),
    (&["zoho.com", "zohomail.com"], "Zoho", "imap.zoho.com", "smtp.zoho.com", 465, "https://mail.zoho.com/", "https://accounts.zoho.com/home#security/app_password"),
    (&["zoho.eu"], "Zoho", "imap.zoho.eu", "smtp.zoho.eu", 465, "https://mail.zoho.eu/", "https://accounts.zoho.eu/home#security/app_password"),
    (&["gmx.com", "gmx.us"], "GMX", "imap.gmx.com", "mail.gmx.com", 587, "https://www.gmx.com/", ""),
    (&["gmx.net", "gmx.de", "gmx.at", "gmx.ch"], "GMX", "imap.gmx.net", "mail.gmx.net", 587, "https://www.gmx.net/", ""),
    (&["mail.com"], "mail.com", "imap.mail.com", "smtp.mail.com", 587, "https://www.mail.com/", ""),
    (&["comcast.net"], "Xfinity", "imap.comcast.net", "smtp.comcast.net", 465, "https://connect.xfinity.com/", ""),
    (&["privateemail.com"], "Private Email", "mail.privateemail.com", "mail.privateemail.com", 465, "https://privateemail.com/", ""),
    (&["hostinger.com"], "Hostinger", "imap.hostinger.com", "smtp.hostinger.com", 465, "https://mail.hostinger.com/", ""),
    (&["migadu.com"], "Migadu", "imap.migadu.com", "smtp.migadu.com", 465, "https://webmail.migadu.com/", ""),
    (&["purelymail.com"], "Purelymail", "imap.purelymail.com", "smtp.purelymail.com", 465, "https://purelymail.com/", ""),
    (&["ionos.com", "1and1.com", "perfora.net"], "IONOS", "imap.ionos.com", "smtp.ionos.com", 465, "https://mail.ionos.com/", ""),
];

fn ends(name: &str, with: &str) -> bool {
    name.strip_suffix(with).is_some_and(|r| r.is_empty() || r.ends_with('.'))
}

pub fn known(name: &str) -> Option<Servers> {
    let name = name.trim_end_matches('.').to_lowercase();
    KNOWN.iter().find(|k| k.0.iter().any(|e| ends(&name, e))).map(|k| Servers::at(k.1, k.2, k.3, k.4, k.5, k.6))
}

/// Whether Microsoft runs it. It takes no passwords from mail apps, only its own sign-in.
pub fn is_microsoft(domain: &str, servers: &str) -> bool {
    ["outlook.com", "hotmail.com", "live.com", "msn.com"].contains(&domain) || servers.split_whitespace().any(|s| ends(s.trim_end_matches('.'), "protection.outlook.com") || ends(s.trim_end_matches('.'), "olc.protection.outlook.com"))
}

/// Reads the file mail services publish for apps like this one, the way Thunderbird does.
pub fn read(xml: &str, email: &str) -> Option<Servers> {
    fn inside<'a>(s: &'a str, tag: &str) -> Option<&'a str> {
        let from = s.find(&format!("<{tag}>"))? + tag.len() + 2;
        Some(s[from..from + s[from..].find("</")?].trim())
    }
    let (name, place) = email.split_once('@')?;
    let filled = |s: &str| s.replace("%EMAILDOMAIN%", place).replace("%EMAILLOCALPART%", name).replace("%EMAILADDRESS%", email).to_lowercase();
    let pick = |part: &str, kind: &str| -> Option<(String, u16)> {
        let mut all: Vec<(u8, String, u16)> = xml.split(&format!("<{part} ")).skip(1).filter(|s| s.trim_start().starts_with(&format!("type=\"{kind}\""))).filter_map(|s| {
            let s = &s[..s.find(&format!("</{part}>")).unwrap_or(s.len())];
            // One that never encrypts is no use.
            let rank = match inside(s, "socketType")? { "SSL" => 0, "STARTTLS" => 1, _ => return None };
            let host = filled(inside(s, "hostname")?);
            is_host(&host).then_some((rank, host, inside(s, "port")?.parse().ok()?))
        }).collect();
        all.sort();
        all.into_iter().next().map(|(_, h, p)| (h, p))
    };
    let ((imap, imap_port), (smtp, smtp_port)) = (pick("incomingServer", "imap")?, pick("outgoingServer", "smtp")?);
    let name = inside(xml, "displayName").map(|n| n.chars().filter(|c| !c.is_control() && *c != '%').take(40).collect::<String>()).filter(|n| !n.is_empty()).unwrap_or_else(|| place.into());
    Some(Servers { name, imap, imap_port, smtp, smtp_port, ..Servers::default() })
}

/// The first server a service record names: `priority weight port host`.
fn record(said: &str) -> Option<(String, u16)> {
    let mut all: Vec<(u16, u16, String)> = said.lines().filter_map(|l| {
        let mut p = l.split_whitespace();
        let (first, _, port, host) = (p.next()?.parse().ok()?, p.next()?, p.next()?.parse().ok()?, p.next()?.trim_end_matches('.').to_lowercase());
        is_host(&host).then_some((first, port, host))
    }).collect();
    all.sort();
    all.into_iter().next().map(|(_, port, host)| (host, port))
}

/// Finds an address's servers: ones Letters knows, then what its domain publishes, then Mozilla's list,
/// then the usual names, if one answers. Only the domain is ever sent, never the address.
fn find(email: &str, mx: &str) -> Option<Servers> {
    let place = domain(email).to_string();
    if let Some(s) = known(&place).or_else(|| mx.split_whitespace().find_map(known)) {
        return Some(s);
    }
    let dig = |name: String| crate::setup::output("/usr/bin/dig", &["+short", "+time=3", "+tries=1", "SRV", &name]).unwrap_or_default();
    let get = |url: String| crate::tls::get(&url, 200_000).ok().and_then(|(_, _, b)| read(&String::from_utf8_lossy(&b), email));
    // The domain its mail servers are in may be the one that's listed.
    let base = mx.split_whitespace().filter(|w| w.contains('.')).last().map(|h| {
        let h = h.trim_end_matches('.').to_lowercase();
        let parts: Vec<&str> = h.rsplitn(3, '.').collect();
        format!("{}.{}", parts.get(1).unwrap_or(&""), parts[0])
    }).filter(|b| *b != place && is_host(b));
    if let Some(s) = get(format!("https://autoconfig.{place}/mail/config-v1.1.xml")).or_else(|| get(format!("https://autoconfig.thunderbird.net/v1.1/{place}"))) {
        return Some(s);
    }
    let sends = record(&dig(format!("_submissions._tcp.{place}"))).or_else(|| record(&dig(format!("_submission._tcp.{place}"))));
    if let Some(((imap, imap_port), (smtp, smtp_port))) = record(&dig(format!("_imaps._tcp.{place}"))).zip(sends) {
        return Some(Servers { name: place, imap, imap_port, smtp, smtp_port, ..Servers::default() });
    }
    if let Some(s) = base.and_then(|b| get(format!("https://autoconfig.thunderbird.net/v1.1/{b}"))) {
        return Some(s);
    }
    let answers = |host: &str, port: u16| crate::tls::dial_public(host, port).and_then(|t| {
        t.set_read_timeout(Some(std::time::Duration::from_secs(8)))?;
        let mut s = crate::tls::secure(t, host)?;
        std::io::Read::read(&mut s, &mut [0; 1])
    }).is_ok_and(|n| n > 0);
    let imap = [format!("imap.{place}"), format!("mail.{place}")].into_iter().find(|h| answers(h, 993))?;
    let (smtp, smtp_port) = [format!("smtp.{place}"), format!("mail.{place}")].into_iter().find(|h| answers(h, 465)).map_or_else(|| (imap.clone(), 587), |h| (h, 465));
    Some(Servers { name: place, imap, imap_port: 993, smtp, smtp_port, ..Servers::default() })
}

/// The form for typing them in.
pub struct Form {
    pub imap: TextEdit,
    pub imap_port: TextEdit,
    pub smtp: TextEdit,
    pub smtp_port: TextEdit,
    pub user: TextEdit,
    /// Whether they're shown to be changed.
    pub open: bool,
    pub found: Servers,
}

impl Default for Form {
    fn default() -> Self {
        Self::of(Servers { imap_port: 993, smtp_port: 465, ..Servers::default() })
    }
}

impl Form {
    pub fn of(s: Servers) -> Self {
        Self {
            imap: TextEdit::new(s.imap.clone()), imap_port: TextEdit::new(s.imap_port.to_string()), smtp: TextEdit::new(s.smtp.clone()), smtp_port: TextEdit::new(s.smtp_port.to_string()),
            user: TextEdit::new(""), open: !s.is_whole(), found: s,
        }
    }

    pub fn typed(&self, email: &str) -> Result<Servers, String> {
        let host = |e: &TextEdit, what: &str| {
            let h = e.text.trim().trim_end_matches('.').to_lowercase();
            if is_host(&h) { Ok(h) } else { Err(format!("Enter the {what} server, such as mail.example.com.")) }
        };
        let port = |e: &TextEdit| e.text.trim().parse::<u16>().ok().filter(|p| *p > 0).ok_or("A port is a number, such as 993.".to_string());
        let (imap, smtp) = (host(&self.imap, "incoming")?, host(&self.smtp, "outgoing")?);
        let name = if self.found.name.is_empty() { domain(email).to_string() } else { self.found.name.clone() };
        Ok(Servers { name, imap, smtp, imap_port: port(&self.imap_port)?, smtp_port: port(&self.smtp_port)?, ..self.found.clone() })
    }
}

impl App {
    pub fn keep_servers(&self, email: &str) {
        if let Some(s) = of(email) {
            self.store.set_setting(&format!("servers {email}"), &serde_json::to_string(&s).unwrap_or_default()).ok();
        }
    }

    /// Looks for the servers of an address no named service runs.
    pub fn look_for_servers(&mut self, mx: &str) {
        let (email, asked) = (self.setup.address(), self.setup.ask_again());
        let Some(handle) = self.handle.clone() else { return };
        let mx = mx.to_string();
        std::thread::spawn(move || {
            let found = find(&email, &mx);
            handle.update(move |s, tx| s.found_servers(asked, found, tx));
        });
    }

    pub fn found_servers(&mut self, asked: u64, found: Option<Servers>, tx: &mut Tx) {
        if !self.setup.is_waiting(asked) {
            return;
        }
        self.setup.busy = false;
        self.setup.servers = found.map_or_else(Form::default, Form::of);
        self.setup.step = Step::Password(Kind::Other);
        tx.focus(if self.setup.servers.open { "imap" } else { "password" }, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<clientConfig version="1.1"><emailProvider id="a.test"><domain>a.test</domain><displayName>A Mail</displayName>
        <incomingServer type="pop3"><hostname>pop.a.test</hostname><port>995</port><socketType>SSL</socketType></incomingServer>
        <incomingServer type="imap"><hostname>plain.a.test</hostname><port>143</port><socketType>plain</socketType></incomingServer>
        <incomingServer type="imap"><hostname>imap.%EMAILDOMAIN%</hostname><port>993</port><socketType>SSL</socketType></incomingServer>
        <outgoingServer type="smtp"><hostname>smtp.a.test</hostname><port>587</port><socketType>STARTTLS</socketType></outgoingServer>
        </emailProvider></clientConfig>"#;

    #[test]
    fn a_published_file_is_read_and_unencrypted_servers_are_passed_over() {
        let s = read(XML, "tom@a.test").unwrap();
        assert_eq!((s.name.as_str(), s.imap.as_str(), s.imap_port, s.smtp.as_str(), s.smtp_port), ("A Mail", "imap.a.test", 993, "smtp.a.test", 587));
        assert_eq!(read(&XML.replace(">SSL<", ">plain<"), "tom@a.test"), None);
        assert_eq!(read(&XML.replace("imap.%EMAILDOMAIN%", "127.0.0.1"), "tom@a.test"), None);
        assert_eq!(read("", "tom@a.test"), None);
    }

    #[test]
    fn services_are_known_by_address_or_by_who_runs_the_domain() {
        assert_eq!(known("yahoo.com").unwrap().imap, "imap.mail.yahoo.com");
        assert_eq!(known("in1-smtp.messagingengine.com.").unwrap().name, "Fastmail");
        assert_eq!(known("notyahoo.com"), None);
        assert!(is_microsoft("hotmail.com", "") && is_microsoft("firm.test", "0 firm-test.mail.protection.outlook.com.") && !is_microsoft("a.test", "0 mx.a.test."));
        assert_eq!(record("20 0 993 b.a.test.\n10 0 993 imap.a.test.\n"), Some(("imap.a.test".into(), 993)));
        assert_eq!(record("0 0 0 ."), None);
    }

    #[test]
    fn only_names_on_the_internet_are_servers() {
        for yes in ["mail.example.com", "a-b.co"] { assert!(is_host(yes), "{yes}"); }
        for no in ["localhost", "127.0.0.1", "nas.local", "a b.com", "a..b", "-x.com", "x.com\r\nA", ""] { assert!(!is_host(no), "{no}"); }
    }
}
