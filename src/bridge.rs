//! Finding Proton's Bridge app on this Mac: whether it runs, where it listens, and which addresses
//! have been used with it.

use std::io::{BufRead, BufReader, Read};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use rune::Tx;

use crate::app::App;
use crate::provider::is_address;

pub const IMAP: u16 = 1143;
pub const SMTP: u16 = 1025;
const APP: &str = "/Applications/Proton Mail Bridge.app";
/// The most of its log to read, from the end.
const TAIL: u64 = 8 << 20;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub installed: bool,
    pub running: bool,
    /// Addresses used with it lately, the account signed in to it first.
    pub addresses: Vec<String>,
    /// What has the port Bridge sends through, when Bridge couldn't have it.
    pub blocked: Option<String>,
}

fn lsof(args: &[&str]) -> String {
    let out = Command::new("/usr/sbin/lsof").args(["-nP", "-a"]).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

/// The ports in what `lsof -Fn` prints, as in `n127.0.0.1:1143`.
fn ports_in(said: &str) -> Vec<u16> {
    let mut out: Vec<u16> = said.lines().filter_map(|l| l.strip_prefix('n')?.rsplit_once(':')?.1.parse().ok()).collect();
    out.sort_unstable();
    out.dedup();
    out
}

fn hello(port: u16) -> Option<String> {
    let tcp = TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_secs(2)).ok()?;
    tcp.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let mut line = Vec::new();
    BufReader::new(tcp).take(500).read_until(b'\n', &mut line).ok()?;
    Some(String::from_utf8_lossy(&line).into_owned())
}

fn is_bridge(said: &str) -> bool {
    said.starts_with("* OK") && said.contains("Proton Mail Bridge")
}

/// Where Bridge hands out mail. Opens Bridge, out of sight, if it's here and isn't running.
pub fn imap_port() -> std::io::Result<u16> {
    static OPENED: Mutex<Option<Instant>> = Mutex::new(None);
    let found = listening();
    if found.is_ok() || !Path::new(APP).exists() {
        return found;
    }
    // One try in ten minutes, so it stays closed for someone who closed it.
    let due = OPENED.lock().is_ok_and(|mut o| {
        let due = o.is_none_or(|t| t.elapsed() > Duration::from_secs(600));
        if due {
            *o = Some(Instant::now());
        }
        due
    });
    if due {
        Command::new("/usr/bin/open").args(["-g", "-j", "-a", APP, "--args", "--no-window"]).stdin(Stdio::null()).stderr(Stdio::null()).status().ok();
        for _ in 0..20 {
            std::thread::sleep(Duration::from_secs(1));
            if let Ok(p) = listening() {
                return Ok(p);
            }
        }
    }
    found
}

fn listening() -> std::io::Result<u16> {
    if hello(IMAP).is_some_and(|h| is_bridge(&h)) {
        return Ok(IMAP);
    }
    let ports = ports_in(&lsof(&["-c", "bridge", "-iTCP", "-sTCP:LISTEN", "-Fn"]));
    (ports.into_iter().find(|p| hello(*p).is_some_and(|h| is_bridge(&h))))
        .ok_or_else(|| std::io::Error::other("Proton Mail Bridge isn’t running. Open it and sign in there."))
}

/// Where Bridge takes mail to send. Its usual port may be some other program's, so only one that
/// Bridge itself has open will do. Says whether it wants encryption from the first word.
pub fn smtp_port() -> std::io::Result<(u16, bool)> {
    let ports = ports_in(&lsof(&["-c", "bridge", "-iTCP", "-sTCP:LISTEN", "-Fn"]));
    for p in ports.into_iter().filter(|p| *p != IMAP) {
        if hello(p).is_some_and(|h| h.starts_with("220")) {
            return Ok((p, false));
        }
        if crate::tls::bridge_hello(p).is_some_and(|h| h.starts_with("220")) {
            return Ok((p, true));
        }
    }
    Err(std::io::Error::other(match taken_by() {
        Some(who) => format!("Bridge can’t send, because {who} is using its port, {SMTP}. In Bridge’s settings, change the SMTP port."),
        None => "Proton Mail Bridge isn’t ready to send. Open it and check that it’s signed in.".into(),
    }))
}

/// The program that has Bridge's sending port, if it isn't Bridge.
fn taken_by() -> Option<String> {
    let said = lsof(&[&format!("-iTCP:{SMTP}"), "-sTCP:LISTEN", "-Fc"]);
    said.lines().filter_map(|l| l.strip_prefix('c')).find(|c| !c.starts_with("bridge")).map(Into::into)
}

/// The addresses in Bridge's log, with whoever signed in to Bridge last at the front.
fn addresses_in(log: &str) -> Vec<String> {
    let mut account = None;
    let mut out: Vec<(String, usize)> = Vec::new();
    for line in log.lines() {
        let Some((_, rest)) = line.split_once("username=") else { continue };
        let who: String = rest.trim_start_matches(['\\', '"']).chars().take_while(|c| !c.is_whitespace() && !matches!(c, '"' | '\\')).collect::<String>().to_lowercase();
        if !is_address(&who) {
            continue;
        }
        if line.contains("grpc") && line.contains("Login") {
            account = Some(who.clone());
        }
        match out.iter_mut().find(|(a, _)| *a == who) {
            Some(o) => o.1 += 1,
            None => out.push((who, 1)),
        }
    }
    out.sort_by_key(|(a, n)| (account.as_ref() != Some(a), std::cmp::Reverse(*n)));
    out.into_iter().map(|(a, _)| a).take(8).collect()
}

fn newest_log(dir: &Path) -> Option<PathBuf> {
    let named = |p: &Path| p.file_name().is_some_and(|n| n.to_string_lossy().contains("_bri_"));
    let logs = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| named(p));
    logs.max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
}

fn tail(path: &Path) -> Option<String> {
    use std::io::{Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let long = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(long.saturating_sub(TAIL))).ok()?;
    let mut all = Vec::new();
    f.take(TAIL).read_to_end(&mut all).ok()?;
    Some(String::from_utf8_lossy(&all).into_owned())
}

pub fn find() -> Found {
    let mut out = Found { installed: Path::new(APP).exists(), ..Found::default() };
    if !out.installed {
        return out;
    }
    out.running = listening().is_ok();
    if out.running && smtp_port().is_err() {
        out.blocked = taken_by();
    }
    let logs = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/protonmail/bridge-v3/logs"));
    out.addresses = logs.and_then(|d| newest_log(&d)).and_then(|l| tail(&l)).map(|l| addresses_in(&l)).unwrap_or_default();
    out
}

impl App {
    /// Looks for Bridge without holding anything up.
    pub fn look_for_bridge(&mut self) {
        let Some(handle) = self.handle.clone().filter(|_| !cfg!(test)) else { return };
        std::thread::spawn(move || {
            let found = find();
            handle.update(move |app, _| app.setup.bridge = found);
        });
    }

    pub fn open_bridge(&mut self, _: &mut Tx) {
        Command::new("/usr/bin/open").args(["-a", "Proton Mail Bridge"]).stdin(Stdio::null()).stderr(Stdio::null()).status().ok();
        self.look_for_bridge();
    }

    /// Every account's own addresses, for going through a lot of mail.
    pub fn all_own(&self) -> Own {
        Own(self.accounts.iter().map(|a| (a.email.clone(), [a.email.clone(), a.login.clone()].into_iter().chain(self.aliases(&a.email)).collect())).collect())
    }

    /// Other addresses of an account's, which mail may come to and go from.
    pub fn aliases(&self, account: &str) -> Vec<String> {
        let kept = self.store.setting(&format!("aliases {account}")).unwrap_or_default();
        kept.split_whitespace().map(Into::into).collect()
    }
}

/// Each account's own addresses.
pub struct Own(std::collections::HashMap<String, Vec<String>>);

impl Own {
    pub fn has(&self, account: &str, address: &str) -> bool {
        self.0.get(account).is_some_and(|all| all.iter().any(|a| a.eq_ignore_ascii_case(address)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridges_ports_and_addresses_are_read() {
        assert_eq!(ports_in("p738\nf12\nn127.0.0.1:1143\nn127.0.0.1:53613\nn127.0.0.1:1143\n"), [1143, 53613]);
        assert!(is_bridge("* OK [CAPABILITY IDLE] Proton Mail Bridge 03.27.02 - gluon") && !is_bridge("220 paddock mail sink"));
        let log = "time=\"x\" msg=\"Login\" pkg=\"grpc\" username=\"me@shop.test\"\n\
            msg=\"Login\" pkg=\"grpc\" username=\"tom@proton.me\"\n\
            level=\"error\" msg=\"Incorrect login credentials.\" pkg=\"imap\" username=\"info@shop.test\"\n\
            level=\"error\" pkg=\"imap\" username=\"info@shop.test\"\nusername=\"not one\"\nno name here\n";
        assert_eq!(addresses_in(log), ["tom@proton.me", "info@shop.test", "me@shop.test"]);
    }
}
