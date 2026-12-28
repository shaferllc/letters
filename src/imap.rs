//! As much IMAP as talking to Gmail and iCloud takes, over any stream.
//!
//! Every reply is read whole and turned into a tree of values, so the rest of the app never sees
//! the wire. Nothing here can lose mail. The one command that removes anything, in `shift`, names
//! only messages the server has just said it copied to the archive.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

use crate::message;
use crate::provider::{self, Kind};

const CONNECT: Duration = Duration::from_secs(15);
const QUIET: Duration = Duration::from_secs(60);
/// No reply Letters asks for comes near this. It keeps a broken server from filling memory.
const LIMIT: usize = 64 << 20;

#[derive(Debug)]
pub enum Error {
    /// The connection failed or was lost.
    Lost(String),
    /// The server understood and said no.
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub uid: u32,
    pub id: i64,
    /// What names it wherever it goes: Gmail's own id, or for iCloud its Message-ID.
    pub key: String,
    /// iCloud's come from the message itself, so they are 0 until it's fetched.
    pub thread: i64,
    /// The conversation in Gmail's web addresses.
    pub link: String,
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
    pub kind: Kind,
    account: String,
    /// What the server said it can do, once asked after signing in.
    can: Option<Vec<String>>,
    /// iCloud's keys for the inbox, by UID, and the inbox's validity they hold for.
    keys: (u32, HashMap<u32, String>),
}

/// The header lines that name a message.
const NAMING: &str = "BODY.PEEK[HEADER.FIELDS (MESSAGE-ID DATE FROM SUBJECT)]";
/// How many of the archive's newest messages to look through when a search doesn't find one.
const LOOK_BACK: u32 = 500;

pub type Tls = rustls::StreamOwned<rustls::ClientConnection, TcpStream>;

/// Connects over TLS.
pub fn connect(kind: Kind, account: &str) -> Result<Imap<Tls>> {
    let mut last = Error::Lost(format!("Couldn’t find {}. Check your internet connection.", kind.name()));
    let addrs = (kind.host(), 993)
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
                let name = kind.host().try_into().expect("a fixed host name");
                let tls = rustls::ClientConnection::new(Arc::new(config), name)
                    .map_err(|e| Error::Lost(e.to_string()))?;
                return Imap::new(rustls::StreamOwned::new(tls, tcp), kind, account);
            }
            Err(e) => last = e.into(),
        }
    }
    Err(last)
}

impl<S: Read + Write> Imap<S> {
    /// Waits for the server's greeting.
    pub fn new(stream: S, kind: Kind, account: &str) -> Result<Self> {
        let mut imap = Self {
            s: BufReader::new(stream),
            tag: 0,
            kind,
            account: account.into(),
            can: None,
            keys: (0, HashMap::new()),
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
                return Err(Error::Lost(format!("{} closed the connection.", self.kind.name())));
            }
            let line = out[from..].strip_suffix(b"\n").unwrap_or(&out[from..]);
            let Some(n) = literal_len(line) else {
                return Ok(out);
            };
            if out.len() + n >= LIMIT {
                return Err(Error::Lost(format!("{} sent more than Letters can take.", self.kind.name())));
            }
            let at = out.len();
            out.resize(at + n, 0);
            self.s.read_exact(&mut out[at..])?;
        }
    }

    /// Runs a command and collects the untagged replies to it.
    fn run(&mut self, command: &str) -> Result<Vec<Vec<Value>>> {
        Ok(self.tell(command)?.0)
    }

    /// Runs a command, and returns what the server said as it finished too.
    fn tell(&mut self, command: &str) -> Result<(Vec<Vec<Value>>, String)> {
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
                    Some(("OK", said)) => Ok((out, said.to_string())),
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

    fn can(&mut self, what: &str) -> Result<bool> {
        if self.can.is_none() {
            let said = self.run("CAPABILITY")?;
            let all = said.iter().filter(|r| r.first().is_some_and(|v| v.str() == "CAPABILITY")).flatten();
            self.can = Some(all.map(|v| v.str().to_uppercase()).collect());
        }
        Ok(self.can.as_ref().is_some_and(|c| c.iter().any(|x| x == what)))
    }

    /// Where archived mail goes. Its name depends on the account's language.
    pub fn archive(&mut self) -> Result<String> {
        let folders = self.run("LIST \"\" \"*\"")?;
        let folders: Vec<&Vec<Value>> = (folders.iter())
            .filter(|f| f.len() > 3 && f[0].str().eq_ignore_ascii_case("LIST"))
            .collect();
        let marked = |mark: &str| {
            (folders.iter())
                .find(|f| f[1].list().iter().any(|a| a.str().eq_ignore_ascii_case(mark)))
                .map(|f| f[3].str().to_string())
        };
        match self.kind {
            Kind::Google => marked("\\All").ok_or_else(|| {
                Error::Refused(
                    "Gmail is hiding All Mail. In Gmail’s settings, under Labels, turn on \
                     “Show in IMAP” for All Mail."
                        .into(),
                )
            }),
            Kind::Apple => {
                let named = folders.iter().map(|f| f[3].str()).find(|n| n.eq_ignore_ascii_case("Archive"));
                if let Some(name) = marked("\\Archive").or(named.map(Into::into)) {
                    return Ok(name);
                }
                // iCloud makes this folder the first time someone archives, so it may not be there.
                self.run("CREATE \"Archive\"")?;
                Ok("Archive".into())
            }
        }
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

    /// Everything in the inbox, without contents. The inbox must be selected.
    pub fn entries(&mut self, inbox: Selected) -> Result<Vec<Entry>> {
        if inbox.exists == 0 {
            return Ok(Vec::new());
        }
        let google = self.kind == Kind::Google;
        let replies = self.run(if google {
            "UID FETCH 1:* (UID FLAGS X-GM-MSGID X-GM-THRID)"
        } else {
            "UID FETCH 1:* (UID FLAGS)"
        })?;
        let flag = |f: &Value, name: &str| {
            f.get("FLAGS").is_some_and(|l| l.list().iter().any(|f| f.str().eq_ignore_ascii_case(name)))
        };
        // One marked deleted is on its way out, and other mail apps hide it too.
        let there: Vec<&Value> = fetches(&replies).filter(|f| !flag(f, "\\Deleted")).collect();
        let uid = |f: &Value| -> Option<u32> { f.get("UID")?.str().parse().ok() };
        if !google {
            if self.keys.0 != inbox.validity {
                self.keys = (inbox.validity, HashMap::new());
            }
            let new: Vec<u32> =
                there.iter().filter_map(|f| uid(f)).filter(|u| !self.keys.1.contains_key(u)).collect();
            for some in new.chunks(200) {
                let found = self.names(&format!("UID FETCH {}", set(some)))?;
                self.keys.1.extend(found);
            }
        }
        Ok(there
            .into_iter()
            .filter_map(|f| {
                let uid = uid(f)?;
                let (key, thread) = if google {
                    (f.get("X-GM-MSGID")?.str().to_string(), f.get("X-GM-THRID")?.str())
                } else {
                    (self.keys.1.get(&uid)?.clone(), "")
                };
                Some(Entry {
                    uid,
                    id: provider::id(&self.account, &key),
                    key,
                    thread: if google { provider::id(&self.account, thread) } else { 0 },
                    link: thread.parse().map(|t: u64| format!("{t:x}")).unwrap_or_default(),
                    seen: flag(f, "\\Seen"),
                })
            })
            .collect())
    }

    /// The keys of the messages `fetch` asks for, for a server with no ids of its own.
    fn names(&mut self, fetch: &str) -> Result<Vec<(u32, String)>> {
        let replies = self.run(&format!("{fetch} (UID {NAMING})"))?;
        Ok(fetches(&replies)
            .filter_map(|f| Some((f.get("UID")?.str().parse().ok()?, message::key(body(f)?))))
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
                Some(Fetched {
                    uid: f.get("UID")?.str().parse().ok()?,
                    received: when(f.get("INTERNALDATE")?.str())?,
                    raw: body(f)?.to_vec(),
                })
            })
            .collect())
    }

    /// Takes messages out of the selected folder and leaves them in `folder`.
    pub fn shift(&mut self, uids: &[u32], folder: &str) -> Result<()> {
        if uids.is_empty() {
            return Ok(());
        }
        if self.kind == Kind::Google || self.can("MOVE")? {
            self.run(&format!("UID MOVE {} {}", set(uids), quote(folder)))?;
            return Ok(());
        }
        // iCloud can't move. It can copy and say which messages it copied, and then remove those
        // from here by number. Without both, or without its word, the messages stay where they are.
        let refuse = || Error::Refused("iCloud didn’t confirm the archive, so the mail was left alone.".into());
        if !self.can("UIDPLUS")? {
            return Err(refuse());
        }
        let (replies, said) = self.tell(&format!("UID COPY {} {}", set(uids), quote(folder)))?;
        let untagged = replies.iter().filter_map(|r| r.get(1)).map(Value::str);
        let copied = untagged.chain([said.as_str()]).find_map(copied).ok_or_else(refuse)?;
        let safe: Vec<u32> = uids.iter().copied().filter(|u| copied.contains(u)).collect();
        if safe.is_empty() {
            return Err(refuse());
        }
        self.run(&format!("UID STORE {} +FLAGS.SILENT (\\Deleted)", set(&safe)))?;
        self.run(&format!("UID EXPUNGE {}", set(&safe)))?;
        if safe.len() < uids.len() { Err(refuse()) } else { Ok(()) }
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

    /// Where a message is in the archive, which must be selected.
    pub fn find(&mut self, key: &str, archive: Selected) -> Result<Option<u32>> {
        if self.kind == Kind::Google {
            // Only a number can be one of Gmail's ids.
            let Ok(id) = key.parse::<u64>() else { return Ok(None) };
            return Ok(self.search(&format!("X-GM-MSGID {id}"))?.first().copied());
        }
        if message::searchable(key) {
            // A search matches parts of ids, so each find is checked.
            let near = self.search(&format!("HEADER Message-ID {}", quote(key)))?;
            if !near.is_empty() {
                let names = self.names(&format!("UID FETCH {}", set(&near)))?;
                if let Some((uid, _)) = names.iter().rev().find(|(_, k)| k == key) {
                    return Ok(Some(*uid));
                }
            }
        }
        if archive.exists == 0 {
            return Ok(None);
        }
        let from = archive.exists.saturating_sub(LOOK_BACK - 1).max(1);
        let names = self.names(&format!("FETCH {from}:{}", archive.exists))?;
        Ok(names.iter().rev().find(|(_, k)| k == key).map(|(uid, _)| *uid))
    }

    fn search(&mut self, what: &str) -> Result<Vec<u32>> {
        let replies = self.run(&format!("UID SEARCH {what}"))?;
        Ok((replies.iter())
            .filter(|r| r.first().is_some_and(|v| v.str() == "SEARCH"))
            .flat_map(|r| r[1..].iter().filter_map(|v| v.str().parse().ok()))
            .collect())
    }
}

/// The contents in a FETCH reply.
fn body(f: &Value) -> Option<&[u8]> {
    f.list().chunks_exact(2).find(|p| p[0].str().starts_with("BODY[")).map(|p| p[1].bytes())
}

/// The messages a server says it copied, from `[COPYUID 38505 304,319:320 3956:3958]`.
fn copied(said: &str) -> Option<Vec<u32>> {
    let rest = said.split_once("[COPYUID ")?.1.split_once(']')?.0;
    let mut parts = rest.split_whitespace().skip(1);
    let (from, to) = (numbers(parts.next()?)?, numbers(parts.next()?)?);
    (from.len() == to.len()).then_some(from)
}

/// A set such as `3:6,9` written out.
fn numbers(set: &str) -> Option<Vec<u32>> {
    let mut out = Vec::new();
    for run in set.split(',') {
        let (a, b) = run.split_once(':').unwrap_or((run, run));
        let (a, b): (u32, u32) = (a.parse().ok()?, b.parse().ok()?);
        let (a, b) = (a.min(b), a.max(b));
        if b - a > 100_000 {
            return None;
        }
        out.extend(a..=b);
    }
    Some(out)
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
        assert_eq!(copied("[COPYUID 38505 304,319:320 3956:3958] Done"), Some(vec![304, 319, 320]));
        assert_eq!(copied("[COPYUID 38505 304,319:320 3956] Done"), None, "they must pair up");
        assert_eq!(copied("Completed"), None);
    }

    #[test]
    fn a_line_break_in_a_password_is_refused_before_it_is_sent() {
        let io = std::io::Cursor::new(b"* OK hi\r\n".to_vec());
        let mut imap = Imap::new(io, Kind::Google, "a@b.c").unwrap();
        assert!(matches!(imap.login("a@b.c", "x\r\nL2 DELETE y"), Err(Error::Refused(_))));
    }
}
