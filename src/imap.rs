//! As much IMAP as talking to Gmail takes, over any stream.
//!
//! Every reply is read whole and turned into a tree of values, so the rest of the app never sees
//! the wire. Nothing here can delete mail: there is no EXPUNGE and no Trash.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

const HOST: &str = "imap.gmail.com";
const CONNECT: Duration = Duration::from_secs(15);
const QUIET: Duration = Duration::from_secs(60);
/// No reply Letters asks for comes near this. It keeps a broken server from filling memory.
const LIMIT: usize = 64 << 20;

#[derive(Debug)]
pub enum Error {
    /// The connection failed or was lost.
    Lost(String),
    /// Gmail understood and said no.
    Refused(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Lost(e) | Self::Refused(e) => f.write_str(e),
        }
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Lost(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// One value in a reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Nil,
    Text(Vec<u8>),
    List(Vec<Value>),
}

impl Value {
    pub fn str(&self) -> &str {
        match self {
            Self::Text(b) => std::str::from_utf8(b).unwrap_or_default(),
            _ => "",
        }
    }

    pub fn bytes(&self) -> &[u8] {
        match self {
            Self::Text(b) => b,
            _ => &[],
        }
    }

    pub fn list(&self) -> &[Self] {
        match self {
            Self::List(l) => l,
            _ => &[],
        }
    }

    /// The value after `name` in a list of pairs, as FETCH sends them.
    pub fn get(&self, name: &str) -> Option<&Self> {
        self.list()
            .chunks_exact(2)
            .find(|p| p[0].str().eq_ignore_ascii_case(name))
            .map(|p| &p[1])
    }
}

/// Reads the values in one reply.
struct Parser<'a> {
    b: &'a [u8],
    at: usize,
}

impl Parser<'_> {
    fn values(&mut self, close: Option<u8>) -> Vec<Value> {
        let mut out = Vec::new();
        while let Some(&c) = self.b.get(self.at) {
            match c {
                b' ' | b'\r' | b'\n' => self.at += 1,
                b')' => {
                    self.at += 1;
                    if close.is_some() {
                        return out;
                    }
                }
                b'(' => {
                    self.at += 1;
                    out.push(Value::List(self.values(Some(b')'))));
                }
                b'"' => out.push(self.quoted()),
                b'{' => out.push(self.literal()),
                _ => out.push(self.atom()),
            }
        }
        out
    }

    fn quoted(&mut self) -> Value {
        self.at += 1;
        let mut s = Vec::new();
        while let Some(&c) = self.b.get(self.at) {
            self.at += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    s.extend(self.b.get(self.at));
                    self.at += 1;
                }
                c => s.push(c),
            }
        }
        Value::Text(s)
    }

    fn literal(&mut self) -> Value {
        let rest = &self.b[self.at..];
        let end = rest.iter().position(|c| *c == b'\n').unwrap_or(rest.len());
        let n = literal_len(&rest[..end]).unwrap_or(0);
        let from = (self.at + end + 1).min(self.b.len());
        let to = (from + n).min(self.b.len());
        self.at = to;
        Value::Text(self.b[from..to].to_vec())
    }

    fn atom(&mut self) -> Value {
        let from = self.at;
        // Brackets, as in BODY[HEADER.FIELDS (FROM)], hold spaces and parentheses.
        let mut deep = 0;
        while let Some(&c) = self.b.get(self.at) {
            match c {
                b'[' => deep += 1,
                b']' if deep > 0 => deep -= 1,
                b' ' | b'(' | b')' | b'\r' | b'\n' if deep == 0 => break,
                _ => {}
            }
            self.at += 1;
        }
        let atom = &self.b[from..self.at];
        if atom.eq_ignore_ascii_case(b"NIL") {
            Value::Nil
        } else {
            Value::Text(atom.to_vec())
        }
    }
}

fn parse(b: &[u8]) -> Vec<Value> {
    Parser { b, at: 0 }.values(None)
}

/// The length a line announces for the literal after it, as in `{42}`.
fn literal_len(line: &[u8]) -> Option<usize> {
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    let line = line.strip_suffix(b"}")?;
    let open = line.iter().rposition(|c| *c == b'{')?;
    std::str::from_utf8(&line[open + 1..]).ok()?.parse().ok()
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A mailbox's state when it was selected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selected {
    pub validity: u32,
    pub exists: u32,
}

/// What the inbox says about one message without its contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub uid: u32,
    /// Gmail's own id, which stays the same wherever the message goes.
    pub id: i64,
    pub thread: i64,
    pub seen: bool,
}

/// A message as fetched.
#[derive(Debug)]
pub struct Fetched {
    pub uid: u32,
    /// Seconds since 1970 that Gmail received it.
    pub received: i64,
    pub raw: Vec<u8>,
}

pub struct Imap<S: Read + Write> {
    s: BufReader<S>,
    tag: u32,
}

pub type Tls = rustls::StreamOwned<rustls::ClientConnection, TcpStream>;

/// Connects to Gmail over TLS.
pub fn connect() -> Result<Imap<Tls>> {
    let mut last = Error::Lost("Couldn’t find Gmail. Check your internet connection.".into());
    let addrs = (HOST, 993)
        .to_socket_addrs()
        .map_err(|_| Error::Lost("You appear to be offline.".into()))?;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, CONNECT) {
            Ok(tcp) => {
                tcp.set_read_timeout(Some(QUIET))?;
                tcp.set_write_timeout(Some(QUIET))?;
                let roots = rustls::RootCertStore {
                    roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
                };
                let config = rustls::ClientConfig::builder_with_provider(rustls::crypto::ring::default_provider().into())
                    .with_safe_default_protocol_versions()
                    .map_err(|e| Error::Lost(e.to_string()))?
                    .with_root_certificates(roots)
                    .with_no_client_auth();
                let name = HOST.try_into().expect("a fixed host name");
                let tls = rustls::ClientConnection::new(Arc::new(config), name)
                    .map_err(|e| Error::Lost(e.to_string()))?;
                return Imap::new(rustls::StreamOwned::new(tls, tcp));
            }
            Err(e) => last = e.into(),
        }
    }
    Err(last)
}

impl<S: Read + Write> Imap<S> {
    /// Waits for the server's greeting.
    pub fn new(stream: S) -> Result<Self> {
        let mut imap = Self {
            s: BufReader::new(stream),
            tag: 0,
        };
        imap.reply()?;
        Ok(imap)
    }

    /// One whole reply, with any literals in place.
    fn reply(&mut self) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        loop {
            let from = out.len();
            let room = (LIMIT - from) as u64;
            if (&mut self.s).take(room).read_until(b'\n', &mut out)? == 0 {
                return Err(Error::Lost("Gmail closed the connection.".into()));
            }
            let line = out[from..].strip_suffix(b"\n").unwrap_or(&out[from..]);
            let Some(n) = literal_len(line) else {
                return Ok(out);
            };
            if out.len() + n >= LIMIT {
                return Err(Error::Lost("Gmail sent more than Letters can take.".into()));
            }
            let at = out.len();
            out.resize(at + n, 0);
            self.s.read_exact(&mut out[at..])?;
        }
    }

    /// Runs a command and collects the untagged replies to it.
    fn run(&mut self, command: &str) -> Result<Vec<Vec<Value>>> {
        self.tag += 1;
        let tag = format!("L{}", self.tag);
        let w = self.s.get_mut();
        w.write_all(format!("{tag} {command}\r\n").as_bytes())?;
        w.flush()?;
        let mut out = Vec::new();
        loop {
            let reply = self.reply()?;
            if let Some(rest) = reply.strip_prefix(tag.as_bytes()) {
                let rest = String::from_utf8_lossy(rest).trim().to_string();
                return match rest.split_once(' ') {
                    Some(("OK", _)) => Ok(out),
                    Some((_, why)) => Err(Error::Refused(why.trim().into())),
                    None => Err(Error::Refused(rest)),
                };
            }
            if let Some(rest) = reply.strip_prefix(b"* ") {
                out.push(parse(rest));
            }
        }
    }

    pub fn login(&mut self, email: &str, password: &str) -> Result<()> {
        // A line break would start a second command.
        if [email, password].iter().any(|s| s.contains(['\r', '\n', '\0'])) {
            return Err(Error::Refused("That isn’t a valid address or password.".into()));
        }
        self.run(&format!("LOGIN {} {}", quote(email), quote(password)))?;
        Ok(())
    }

    /// The name of All Mail, which depends on the account's language.
    pub fn all_mail(&mut self) -> Result<String> {
        let folders = self.run("LIST \"\" \"*\"")?;
        folders
            .iter()
            .filter(|f| f.first().is_some_and(|v| v.str().eq_ignore_ascii_case("LIST")))
            .find(|f| (f.get(1)).is_some_and(|a| a.list().iter().any(|a| a.str() == "\\All")))
            .and_then(|f| f.get(3))
            .map(|n| n.str().to_string())
            .ok_or_else(|| {
                Error::Refused(
                    "Gmail is hiding All Mail. In Gmail’s settings, under Labels, turn on \
                     “Show in IMAP” for All Mail."
                        .into(),
                )
            })
    }

    pub fn select(&mut self, folder: &str) -> Result<Selected> {
        let mut out = Selected::default();
        for r in self.run(&format!("SELECT {}", quote(folder)))? {
            match r.as_slice() {
                [n, what, ..] if what.str() == "EXISTS" => {
                    out.exists = n.str().parse().unwrap_or(0);
                }
                [ok, code, ..] if ok.str() == "OK" => {
                    let code = code.str();
                    if let Some(v) = code.strip_prefix("[UIDVALIDITY ") {
                        out.validity = v.trim_end_matches(']').parse().unwrap_or(0);
                    }
                }
                _ => {}
            }
        }
        Ok(out)
    }

    /// Everything in the selected folder, without contents.
    pub fn entries(&mut self) -> Result<Vec<Entry>> {
        let replies = self.run("UID FETCH 1:* (UID FLAGS X-GM-MSGID X-GM-THRID)")?;
        let number = |v: &Value, name: &str| -> Option<u64> { v.get(name)?.str().parse().ok() };
        Ok(fetches(&replies)
            .filter_map(|f| {
                Some(Entry {
                    uid: number(f, "UID")? as u32,
                    id: number(f, "X-GM-MSGID")? as i64,
                    thread: number(f, "X-GM-THRID")? as i64,
                    seen: (f.get("FLAGS")?.list().iter()).any(|f| f.str() == "\\Seen"),
                })
            })
            .collect())
    }

    /// Whole messages, or their first `most` bytes, without marking them read.
    pub fn fetch(&mut self, uids: &[u32], most: usize) -> Result<Vec<Fetched>> {
        if uids.is_empty() {
            return Ok(Vec::new());
        }
        let replies = self.run(&format!(
            "UID FETCH {} (UID INTERNALDATE BODY.PEEK[]<0.{most}>)",
            set(uids)
        ))?;
        Ok(fetches(&replies)
            .filter_map(|f| {
                let body = f.list().chunks_exact(2).find(|p| p[0].str().starts_with("BODY["))?;
                Some(Fetched {
                    uid: f.get("UID")?.str().parse().ok()?,
                    received: when(f.get("INTERNALDATE")?.str())?,
                    raw: body[1].bytes().to_vec(),
                })
            })
            .collect())
    }

    /// Takes messages out of the selected folder and leaves them in `folder`.
    pub fn move_to(&mut self, uids: &[u32], folder: &str) -> Result<()> {
        if !uids.is_empty() {
            self.run(&format!("UID MOVE {} {}", set(uids), quote(folder)))?;
        }
        Ok(())
    }

    pub fn copy_to(&mut self, uids: &[u32], folder: &str) -> Result<()> {
        if !uids.is_empty() {
            self.run(&format!("UID COPY {} {}", set(uids), quote(folder)))?;
        }
        Ok(())
    }

    pub fn mark_seen(&mut self, uids: &[u32], seen: bool) -> Result<()> {
        if !uids.is_empty() {
            let sign = if seen { '+' } else { '-' };
            self.run(&format!("UID STORE {} {sign}FLAGS.SILENT (\\Seen)", set(uids)))?;
        }
        Ok(())
    }

    /// Where a message is in the selected folder.
    pub fn find(&mut self, id: i64) -> Result<Option<u32>> {
        let replies = self.run(&format!("UID SEARCH X-GM-MSGID {}", id as u64))?;
        Ok(replies
            .iter()
            .find(|r| r.first().is_some_and(|v| v.str() == "SEARCH"))
            .and_then(|r| r.get(1)?.str().parse().ok()))
    }
}

/// The lists of pairs in `* 12 FETCH (…)` replies.
fn fetches(replies: &[Vec<Value>]) -> impl Iterator<Item = &Value> {
    replies.iter().filter_map(|r| match r.as_slice() {
        [_, what, pairs] if what.str() == "FETCH" => Some(pairs),
        _ => None,
    })
}

/// Numbers as IMAP writes them, with runs shortened: `3:6,9`.
fn set(uids: &[u32]) -> String {
    let mut uids = uids.to_vec();
    uids.sort_unstable();
    uids.dedup();
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for u in uids {
        match runs.last_mut() {
            Some((_, to)) if *to + 1 == u => *to = u,
            _ => runs.push((u, u)),
        }
    }
    let runs: Vec<String> = (runs.iter())
        .map(|(a, b)| if a == b { a.to_string() } else { format!("{a}:{b}") })
        .collect();
    runs.join(",")
}

/// Days from 1970 to a date.
pub fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// The seconds since 1970 in an INTERNALDATE such as `17-Jul-2026 02:44:25 -0700`.
fn when(s: &str) -> Option<i64> {
    const MONTHS: &str = "JanFebMarAprMayJunJulAugSepOctNovDec";
    let mut parts = s.split_whitespace();
    let mut date = parts.next()?.split('-');
    let d: i64 = date.next()?.parse().ok()?;
    let m = MONTHS.find(date.next()?)? as i64 / 3 + 1;
    let y: i64 = date.next()?.parse().ok()?;
    let mut secs = days(y, m, d) * 86_400;
    for (part, unit) in parts.next()?.split(':').zip([3600, 60, 1]) {
        secs += part.parse::<i64>().ok()? * unit;
    }
    let zone: i64 = parts.next()?.parse().ok()?;
    Some(secs - (zone / 100 * 3600 + zone % 100 * 60))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies_with_brackets_literals_and_quotes_parse() {
        let raw = b"12 FETCH (UID 7 FLAGS (\\Seen \\Flagged) INTERNALDATE \"17-Jul-2026 02:44:25 -0700\" BODY[]<0> {11}\r\nhi) (there\r X-GM-MSGID 18446744073709551615 N NIL)\r\n";
        let r = parse(raw);
        let f = &r[2];
        assert_eq!(f.get("UID").unwrap().str(), "7");
        assert_eq!(f.get("FLAGS").unwrap().list().len(), 2);
        assert_eq!(f.get("BODY[]<0>").unwrap().bytes(), b"hi) (there\r");
        assert_eq!(f.get("N"), Some(&Value::Nil));
        let r = parse(b"X BODY[HEADER.FIELDS (FROM TO)] \"a \\\"b\\\"\"");
        assert_eq!(r[1].str(), "BODY[HEADER.FIELDS (FROM TO)]");
        assert_eq!(r[2].str(), "a \"b\"");
    }

    #[test]
    fn dates_and_sets_read_right() {
        assert_eq!(when("01-Jan-1970 00:00:00 +0000"), Some(0));
        assert_eq!(when("17-Jul-2026 02:44:25 -0700"), Some(1_784_281_465));
        assert_eq!(when(" 1-Mar-2024 00:00:00 +0530"), Some(1_709_231_400));
        assert_eq!(set(&[9, 3, 5, 4, 6, 3]), "3:6,9");
    }

    #[test]
    fn a_line_break_in_a_password_is_refused_before_it_is_sent() {
        let io = std::io::Cursor::new(b"* OK hi\r\n".to_vec());
        let mut imap = Imap::new(io).unwrap();
        assert!(matches!(imap.login("a@b.c", "x\r\nL2 DELETE y"), Err(Error::Refused(_))));
    }
}
