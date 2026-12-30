//! As much IMAP as talking to Gmail and iCloud takes, over any stream.
//!
//! Every reply is read whole and turned into a tree of values, so the rest of the app never sees
//! the wire. Nothing here can lose mail. The one command that removes anything, in `shift`, names
//! only messages the server has just said it copied somewhere else.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::time::{Duration, Instant};

use crate::wire;
use crate::message;
use crate::provider::{self, Kind};
use crate::tls::{self, QUIET, Tls};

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

/// What to look for across a whole account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Want {
    /// Messages over this many bytes.
    Large(u64),
    /// One kind of mail from before a time, leaving out what's starred.
    Old(Kinds, i64),
    /// What's in the trash.
    Trash,
    /// The newest in one folder.
    In(String),
}

/// The kinds of old mail that can be cleaned out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kinds {
    Offers,
    Social,
    Lists,
}

/// A message found by its headers alone, and where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Light {
    pub account: String,
    pub entry: Entry,
    pub folder: String,
    /// What the folder's numbers are good for. When it changes, they mean other messages.
    pub validity: u32,
    pub at: i64,
    pub size: u64,
    pub name: String,
    pub address: String,
    pub subject: String,
    /// Whether it came from a mailing list.
    pub list: bool,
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
/// What a list shows of a message, and what names it.
const HEADING: &str = "BODY.PEEK[HEADER.FIELDS (MESSAGE-ID DATE FROM SUBJECT LIST-UNSUBSCRIBE LIST-ID PRECEDENCE)]";
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
/// How many of the archive's newest messages to look through when a search doesn't find one.
const LOOK_BACK: u32 = 500;
/// How often to look up from waiting for news.
const GLANCE: Duration = Duration::from_millis(400);

/// Connects over TLS.
pub fn connect(kind: Kind, account: &str) -> Result<Imap<Tls>> {
    let step = wire::begin(account, &format!("Connecting to {}", kind.name()), &match kind { Kind::Proton => "Proton Mail Bridge on this Mac".to_string(), Kind::Other => crate::servers::of(account).map(|s| s.imap).unwrap_or_default(), k => k.host().into() });
    let done = reach(kind, account);
    step.end(done.is_ok(), &done.as_ref().err().map_or_else(|| "Encrypted".to_string(), ToString::to_string));
    done
}

fn reach(kind: Kind, account: &str) -> Result<Imap<Tls>> {
    if kind == Kind::Proton {
        return bridge(crate::bridge::imap_port()?, account);
    }
    if kind == Kind::Other {
        let s = crate::servers::of(account).filter(crate::servers::Servers::is_whole).ok_or_else(|| Error::Lost("Letters doesn’t know this account’s servers. Sign in to it again.".into()))?;
        let tcp = tls::dial(&s.imap, s.imap_port)?;
        // The one port that begins in the clear. Everywhere else is encrypted from the start.
        return if s.imap_port == 143 { upgrade(tcp, |t| tls::secure(t, &s.imap), kind, account) } else { Imap::new(tls::secure(tcp, &s.imap)?, kind, account) };
    }
    let tcp = tls::dial(kind.host(), 993)?;
    Imap::new(tls::secure(tcp, kind.host())?, kind, account)
}

/// Signs on to Proton's Bridge, which speaks in the clear until it's asked to encrypt.
pub fn bridge(port: u16, account: &str) -> Result<Imap<Tls>> {
    upgrade(tls::dial_bridge(port)?, tls::secure_bridge, Kind::Proton, account)
}

/// Turns a connection that began in the clear into an encrypted one, before anything about the person is said.
fn upgrade(tcp: std::net::TcpStream, secure: impl FnOnce(std::net::TcpStream) -> io::Result<Tls>, kind: Kind, account: &str) -> Result<Imap<Tls>> {
    let mut plain = BufReader::new(tcp);
    let line = |plain: &mut BufReader<_>| -> Result<String> {
        let mut said = String::new();
        plain.by_ref().take(2000).read_line(&mut said)?;
        Ok(said)
    };
    let odd = || Error::Lost(if kind == Kind::Proton { "Proton Mail Bridge said something Letters didn’t expect." } else { "The server wouldn’t encrypt the connection, so nothing was sent." }.into());
    if !line(&mut plain)?.starts_with("* OK") {
        return Err(odd());
    }
    plain.get_mut().write_all(b"s STARTTLS\r\n")?;
    // Anything it sent early came unencrypted, so it's refused.
    if !line(&mut plain)?.starts_with("s OK") || !plain.buffer().is_empty() {
        return Err(odd());
    }
    Ok(Imap::over(secure(plain.into_inner())?, kind, account))
}

impl<S: Read + Write> Imap<S> {
    /// Waits for the server's greeting.
    pub fn new(stream: S, kind: Kind, account: &str) -> Result<Self> {
        let mut imap = Self::over(stream, kind, account);
        imap.reply()?;
        Ok(imap)
    }

    /// One whose greeting has been read already.
    fn over(stream: S, kind: Kind, account: &str) -> Self {
        Self {
            s: BufReader::new(stream),
            tag: 0,
            kind,
            account: account.into(),
            can: None,
            keys: (0, HashMap::new()),
        }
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
        self.tell_parts(&[Piece::Plain(command.into())])
    }

    fn tell_parts(&mut self, parts: &[Piece<'_>]) -> Result<(Vec<Vec<Value>>, String)> {
        self.tag += 1;
        let tag = format!("L{}", self.tag);
        let plain: String = parts.iter().map(|p| match p {
            Piece::Plain(s) => (*s).to_string(),
            Piece::Text(s) => quote(s),
            Piece::Bytes(b) => format!("({} bytes)", b.len()),
        }).collect();
        let (what, told) = wire::told(&plain);
        let step = wire::begin(&self.account, &what, &told);
        let done = self.speak(&tag, parts);
        match &done {
            Ok((replies, said)) => step.end(true, &if replies.is_empty() { said.clone() } else { format!("{} back. {said}", crate::app::plural(replies.len(), "line")) }),
            Err(e) => step.end(false, &e.to_string()),
        }
        done
    }

    fn speak(&mut self, tag: &str, parts: &[Piece<'_>]) -> Result<(Vec<Vec<Value>>, String)> {
        let mut line = format!("{tag} ").into_bytes();
        for p in parts {
            let bytes = match p {
                Piece::Plain(s) => {
                    line.extend_from_slice(s.as_bytes());
                    continue;
                }
                Piece::Text(s) if s.is_ascii() && !s.contains(['\r', '\n', '\0']) => {
                    line.extend_from_slice(quote(s).as_bytes());
                    continue;
                }
                Piece::Text(s) => s.as_bytes(),
                Piece::Bytes(b) => b,
            };
            // The server says when it's ready for text sent by length.
            line.extend_from_slice(format!("{{{}}}\r\n", bytes.len()).as_bytes());
            self.put(&line)?;
            let ready = self.reply()?;
            if !ready.starts_with(b"+") {
                return Err(Error::Refused(String::from_utf8_lossy(&ready).trim().into()));
            }
            line = bytes.to_vec();
        }
        line.extend_from_slice(b"\r\n");
        self.put(&line)?;
        self.finish(tag)
    }

    fn put(&mut self, bytes: &[u8]) -> Result<()> {
        let w = self.s.get_mut();
        w.write_all(bytes)?;
        w.flush()?;
        Ok(())
    }

    /// Collects replies until the command called `tag` is done.
    fn finish(&mut self, tag: &str) -> Result<(Vec<Vec<Value>>, String)> {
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
        if crate::google::is_key(password) {
            return self.login_with_key(email, password);
        }
        // Letters outside plain ASCII have to go by length.
        if password.is_ascii() && email.is_ascii() {
            self.run(&format!("LOGIN {} {}", quote(email), quote(password)))?;
        } else {
            self.tell_parts(&[Piece::Plain("LOGIN ".into()), Piece::Text(email.into()), Piece::Plain(" ".into()), Piece::Text(password.into())])?;
        }
        Ok(())
    }

    /// Signs in with a key from Google instead of a password.
    fn login_with_key(&mut self, email: &str, key: &str) -> Result<()> {
        let words = crate::google::words(email, key).map_err(|(no, why)| if no { Error::Refused(why) } else { Error::Lost(why) })?;
        self.tag += 1;
        let tag = format!("L{}", self.tag);
        let step = wire::begin(&self.account, "Signing in", "AUTHENTICATE XOAUTH2 ••••••");
        self.put(format!("{tag} AUTHENTICATE XOAUTH2 {words}\r\n").as_bytes())?;
        let done = loop {
            let said = self.reply()?;
            // It explains a refusal first, and gives it once it's been heard out.
            if said.starts_with(b"+") {
                self.put(b"\r\n")?;
            } else if let Some(rest) = said.strip_prefix(tag.as_bytes()) {
                let rest = String::from_utf8_lossy(rest).trim().to_string();
                break if rest.starts_with("OK") { Ok(()) } else { Err(rest) };
            }
        };
        step.end(done.is_ok(), if done.is_ok() { "Accepted" } else { "Refused" });
        done.map_err(|why| {
            crate::google::drop_pass(key);
            Error::Refused(why)
        })
    }

    fn can(&mut self, what: &str) -> Result<bool> {
        if self.can.is_none() {
            let said = self.run("CAPABILITY")?;
            let all = said.iter().filter(|r| r.first().is_some_and(|v| v.str() == "CAPABILITY")).flatten();
            self.can = Some(all.map(|v| v.str().to_uppercase()).collect());
        }
        Ok(self.can.as_ref().is_some_and(|c| c.iter().any(|x| x == what)))
    }

    fn folders(&mut self) -> Result<Vec<(String, Vec<String>)>> {
        let all = self.run("LIST \"\" \"*\"")?;
        Ok((all.iter())
            .filter(|f| f.len() > 3 && f[0].str().eq_ignore_ascii_case("LIST"))
            .map(|f| (f[3].str().to_string(), f[1].list().iter().map(|a| a.str().to_string()).collect()))
            .collect())
    }

    pub fn every_folder(&mut self) -> Result<Vec<crate::places::Folder>> {
        Ok(crate::places::sorted(self.folders()?))
    }

    /// Makes a folder. Its name is already the way servers write them.
    pub fn make_folder(&mut self, name: &str) -> Result<()> {
        let inside = self.kind != Kind::Google && !name.starts_with("INBOX") && self.folders()?.iter().any(|(f, _)| f.starts_with("INBOX."));
        self.run(&format!("CREATE {}", quote(&if inside { format!("INBOX.{name}") } else { name.into() })))?;
        Ok(())
    }

    /// The server's name for a folder, which is made if it isn't there.
    pub fn ready_folder(&mut self, name: &str) -> Result<String> {
        let find = |all: Vec<crate::places::Folder>| all.into_iter().find(|f| f.shown.eq_ignore_ascii_case(name)).map(|f| f.name);
        if let Some(f) = find(self.every_folder()?) {
            return Ok(f);
        }
        self.make_folder(name)?;
        find(self.every_folder()?).ok_or_else(|| Error::Refused("The mail service didn’t make the folder.".into()))
    }

    /// The folders old mail is kept from: all but junk, the trash and drafts. At Gmail one has everything.
    pub fn worth_keeping(&mut self) -> Result<Vec<String>> {
        if self.kind == Kind::Google {
            return Ok(vec![self.archive()?]);
        }
        let out: Vec<String> = [self.trash().ok(), self.junk().ok(), self.folder("\\Drafts", &["Drafts", "Draft"])?].into_iter().flatten().collect();
        Ok(self.every_folder()?.into_iter().map(|f| f.name).filter(|f| !out.contains(f)).collect())
    }

    /// What's in the selected folder from a day on.
    pub fn since(&mut self, at: i64) -> Result<Vec<u32>> {
        let d = rune::LocalTime::at(at * 1000);
        self.search(&format!("SINCE {}-{}-{}", d.day, MONTHS[(d.month as usize).clamp(1, 12) - 1], d.year))
    }

    pub fn about(&mut self, uids: &[u32]) -> Result<Vec<Entry>> {
        self.entries_of(uids)
    }

    /// Puts a message in a folder with the day it came.
    pub fn put_dated(&mut self, folder: &str, raw: &[u8], at: i64, seen: bool) -> Result<()> {
        let (y, m, d) = crate::places::date(at.div_euclid(86_400));
        let s = at.rem_euclid(86_400);
        let when = format!("{d:2}-{}-{y} {:02}:{:02}:{:02} +0000", MONTHS[m as usize - 1], s / 3600, s / 60 % 60, s % 60);
        self.tell_parts(&[Piece::Plain(format!("APPEND {} ({}) \"{when}\" ", quote(folder), if seen { "\\Seen" } else { "" })), Piece::Bytes(raw)])?;
        Ok(())
    }

    /// One whole message and when it came.
    pub fn whole_at(&mut self, key: &str, id: i64) -> Result<Option<(Vec<u8>, i64)>> {
        let Some(replies) = self.part_of(key, id, "INTERNALDATE BODY.PEEK[]")? else { return Ok(None) };
        Ok(fetches(&replies).find_map(|f| Some((body(f)?.to_vec(), when(f.get("INTERNALDATE")?.str())?))))
    }

    pub fn put_in(&mut self, folder: &str, raw: &[u8]) -> Result<()> {
        self.tell_parts(&[Piece::Plain(format!("APPEND {} (\\Seen) ", quote(folder))), Piece::Bytes(raw)])?;
        Ok(())
    }

    /// Everything in a folder, which is left selected.
    pub fn all_in(&mut self, folder: &str) -> Result<Vec<u32>> {
        if self.select(folder)?.exists == 0 {
            return Ok(Vec::new());
        }
        let mut all = self.search("ALL")?;
        all.sort_unstable();
        Ok(all)
    }

    /// Messages in the selected folder with all that's attached.
    pub fn fetch_whole(&mut self, uids: &[u32]) -> Result<Vec<Fetched>> {
        let replies = self.run(&format!("UID FETCH {} (UID INTERNALDATE BODY.PEEK[])", set(uids)))?;
        Ok(fetches(&replies).filter_map(|f| Some(Fetched { uid: uid(f)?, received: f.get("INTERNALDATE").and_then(|d| when(d.str())).unwrap_or(0), raw: body(f)?.to_vec() })).collect())
    }

    /// The name of the folder for something, which depends on the account's language. `names` are
    /// what it's called when the server doesn't mark it.
    fn folder(&mut self, mark: &str, names: &[&str]) -> Result<Option<String>> {
        let all = self.folders()?;
        let marked = all.iter().find(|(_, marks)| marks.iter().any(|m| m.eq_ignore_ascii_case(mark)));
        let named = || names.iter().find_map(|n| all.iter().find(|(f, _)| f.eq_ignore_ascii_case(n) || f.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("INBOX.") || p.eq_ignore_ascii_case("INBOX/")) && f[6..].eq_ignore_ascii_case(n)));
        Ok(marked.or_else(named).map(|(f, _)| f.clone()))
    }

    /// Where archived mail goes.
    pub fn archive(&mut self) -> Result<String> {
        match self.kind {
            Kind::Google => self.folder("\\All", &[])?.ok_or_else(|| {
                Error::Refused(
                    "Gmail is hiding All Mail. In Gmail’s settings, under Labels, turn on \
                     “Show in IMAP” for All Mail."
                        .into(),
                )
            }),
            Kind::Apple | Kind::Proton | Kind::Other => {
                if let Some(name) = self.folder("\\Archive", &["Archive"])? {
                    return Ok(name);
                }
                // iCloud makes this folder the first time someone archives, so it may not be there.
                // Some servers keep every folder inside the inbox.
                let name = if self.folders()?.iter().any(|(f, _)| f.starts_with("INBOX.")) { "INBOX.Archive" } else { "Archive" };
                self.run(&format!("CREATE {}", quote(name)))?;
                Ok(name.into())
            }
        }
    }

    pub fn trash(&mut self) -> Result<String> {
        let found = self.folder("\\Trash", &["Deleted Messages", "Trash", "[Gmail]/Trash", "Deleted Items", "Deleted"])?;
        found.ok_or_else(|| Error::Refused(format!("{} is hiding its trash from mail apps.", self.kind.name())))
    }

    pub fn junk(&mut self) -> Result<String> {
        let found = self.folder("\\Junk", &["Junk", "Spam", "[Gmail]/Spam", "Bulk Mail", "Bulk", "Junk E-mail", "Junk Mail"])?;
        found.ok_or_else(|| Error::Refused(format!("{} is hiding its spam folder from mail apps.", self.kind.name())))
    }

    /// The newest messages in the junk folder, which is left selected. None if it's hidden or empty.
    /// The newest in junk, and how many there are in all.
    pub fn junk_lately(&mut self, most: usize) -> Result<(Vec<Entry>, usize)> {
        let folder = match self.junk() {
            Err(Error::Refused(_)) => return Ok((Vec::new(), 0)),
            f => f?,
        };
        if self.select(&folder)?.exists == 0 {
            return Ok((Vec::new(), 0));
        }
        let mut uids = found(&self.run("UID SEARCH ALL")?);
        uids.sort_unstable();
        let all = uids.len();
        let newest = uids.split_off(all.saturating_sub(most));
        Ok((self.entries_of(&newest)?, all))
    }

    /// Moves everything in junk to the trash, a few hundred at a time. Returns how many.
    pub fn empty_junk(&mut self) -> Result<usize> {
        let (junk, trash) = (self.junk()?, self.trash()?);
        if self.select(&junk)?.exists == 0 {
            return Ok(0);
        }
        let all = found(&self.run("UID SEARCH ALL")?);
        for some in all.chunks(250) {
            self.shift(some, &trash)?;
        }
        Ok(all.len())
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
        let replies = self.flags("1:*")?;
        if self.kind == Kind::Google {
            return Ok(self.read(&replies, &HashMap::new()));
        }
        if self.keys.0 != inbox.validity {
            self.keys = (inbox.validity, HashMap::new());
        }
        let there = fetches(&replies).filter_map(uid).filter(|u| !self.keys.1.contains_key(u));
        let new: Vec<u32> = there.collect();
        for some in new.chunks(200) {
            let found = self.names(&format!("UID FETCH {}", set(some)))?;
            self.keys.1.extend(found);
        }
        Ok(self.read(&replies, &self.keys.1))
    }

    /// Some messages in the selected folder, without contents.
    fn entries_of(&mut self, uids: &[u32]) -> Result<Vec<Entry>> {
        if uids.is_empty() {
            return Ok(Vec::new());
        }
        let replies = self.flags(&set(uids))?;
        let keys = match self.kind {
            Kind::Google => HashMap::new(),
            Kind::Apple | Kind::Proton | Kind::Other => self.names(&format!("UID FETCH {}", set(uids)))?.into_iter().collect(),
        };
        Ok(self.read(&replies, &keys))
    }

    fn flags(&mut self, which: &str) -> Result<Vec<Vec<Value>>> {
        self.run(&match self.kind {
            Kind::Google => format!("UID FETCH {which} (UID FLAGS X-GM-MSGID X-GM-THRID)"),
            Kind::Apple | Kind::Proton | Kind::Other => format!("UID FETCH {which} (UID FLAGS)"),
        })
    }

    fn read(&self, replies: &[Vec<Value>], keys: &HashMap<u32, String>) -> Vec<Entry> {
        let google = self.kind == Kind::Google;
        let flag = |f: &Value, name: &str| {
            f.get("FLAGS").is_some_and(|l| l.list().iter().any(|f| f.str().eq_ignore_ascii_case(name)))
        };
        // One marked deleted is on its way out, and other mail apps hide it too.
        fetches(replies)
            .filter(|f| !flag(f, "\\Deleted"))
            .filter_map(|f| {
                let uid = uid(f)?;
                let (key, thread) = if google {
                    (f.get("X-GM-MSGID")?.str().to_string(), f.get("X-GM-THRID")?.str())
                } else {
                    (keys.get(&uid)?.clone(), "")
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
            .collect()
    }

    /// The newest messages matching a search in each folder outside the inbox that is worth
    /// looking in, a folder at a time. `with` gets them while their folder is selected.
    pub fn look(&mut self, query: &str, most: usize, mut with: impl FnMut(&mut Self, Vec<Entry>) -> Result<()>) -> Result<()> {
        let mut folders = vec![self.archive()?];
        if self.kind != Kind::Google {
            folders.extend(self.sent()?);
        }
        for folder in folders {
            if self.select(&folder)?.exists == 0 {
                continue;
            }
            // Text outside plain ASCII has to be sent by length, not in quotes.
            let mut parts: Vec<Piece> = vec![Piece::Plain("UID SEARCH ".into())];
            if !query.is_ascii() {
                parts.push(Piece::Plain("CHARSET UTF-8 ".into()));
            }
            if self.kind == Kind::Google {
                parts.extend([Piece::Plain("X-GM-RAW ".into()), Piece::Text(query.into())]);
            } else {
                for (i, word) in query.split_whitespace().enumerate() {
                    for (n, what) in ["OR OR FROM ", " SUBJECT ", " BODY "].into_iter().enumerate() {
                        let gap = if n == 0 && i > 0 { " " } else { "" };
                        parts.extend([Piece::Plain(format!("{gap}{what}")), Piece::Text(word.into())]);
                    }
                }
            }
            let (replies, _) = self.tell_parts(&parts)?;
            let mut uids = found(&replies);
            uids.sort_unstable();
            let newest = uids.split_off(uids.len().saturating_sub(most));
            let entries = self.entries_of(&newest)?;
            with(self, entries)?;
        }
        Ok(())
    }

    /// Goes through a whole account for `want`, by headers alone. `with` gets them a few hundred at a
    /// time.
    pub fn survey(&mut self, want: &Want, most: usize, mut with: impl FnMut(Vec<Light>)) -> Result<()> {
        let mut folders = match want {
            Want::Trash => vec![self.trash()?],
            Want::In(f) => vec![f.clone()],
            _ => vec![self.archive()?],
        };
        if self.kind != Kind::Google && !matches!(want, Want::Trash | Want::In(_)) {
            folders.insert(0, "INBOX".into());
            if matches!(want, Want::Large(_)) {
                folders.extend(self.sent()?);
            }
            folders.dedup();
        }
        let mut left = most;
        for folder in folders {
            let there = self.select(&folder)?;
            if there.exists == 0 || left == 0 {
                continue;
            }
            let mut uids = self.search(&match want {
                Want::Large(n) => format!("LARGER {n}"),
                Want::Trash | Want::In(_) => "ALL".into(),
                Want::Old(kinds, before) => {
                    let d = rune::LocalTime::at(before * 1000);
                    if self.kind == Kind::Google {
                        let what = match kinds {
                            Kinds::Offers => "promotions",
                            Kinds::Social => "social",
                            Kinds::Lists => "forums",
                        };
                        format!("X-GM-RAW {}", quote(&format!("before:{}/{:02}/{:02} -is:starred category:{what}", d.year, d.month, d.day)))
                    } else {
                        format!("BEFORE {}-{}-{} UNFLAGGED", d.day, MONTHS[(d.month as usize).clamp(1, 12) - 1], d.year)
                    }
                }
            })?;
            uids.sort_unstable();
            // The oldest go first when cleaning out, and the newest when looking for what's large.
            if !matches!(want, Want::Old(..)) {
                uids.reverse();
            }
            uids.truncate(left);
            left -= uids.len();
            for some in uids.chunks(400) {
                let google = if self.kind == Kind::Google { "X-GM-MSGID X-GM-THRID " } else { "" };
                let replies = self.run(&format!("UID FETCH {} (UID RFC822.SIZE FLAGS INTERNALDATE {google}{HEADING})", set(some)))?;
                let keys: HashMap<u32, String> = if self.kind == Kind::Google { HashMap::new() } else {
                    fetches(&replies).filter_map(|f| Some((uid(f)?, message::key(body(f)?)))).collect()
                };
                let mut entries: HashMap<u32, Entry> = self.read(&replies, &keys).into_iter().map(|e| (e.uid, e)).collect();
                let found = fetches(&replies).filter_map(|f| {
                    let entry = entries.remove(&uid(f)?)?;
                    let size: u64 = f.get("RFC822.SIZE")?.str().parse().ok()?;
                    let at = when(f.get("INTERNALDATE")?.str())?;
                    // Some servers answer a search with more than was asked for, so each is checked.
                    let starred = f.get("FLAGS").is_some_and(|l| l.list().iter().any(|f| f.str().eq_ignore_ascii_case("\\Flagged")));
                    if match want { Want::Large(n) => size <= *n, Want::Old(_, before) => starred || at >= *before, Want::Trash | Want::In(_) => false } {
                        return None;
                    }
                    let said = message::read(body(f)?).unwrap_or_default();
                    Some(Light {
                        account: self.account.clone(),
                        entry,
                        folder: folder.clone(),
                        validity: there.validity,
                        at,
                        size,
                        name: if said.name.is_empty() { said.address.clone() } else { said.name },
                        address: said.address,
                        subject: said.subject,
                        list: said.extra.leave.is_some(),
                    })
                }).collect();
                with(found);
            }
        }
        Ok(())
    }

    /// Moves messages a survey found to the trash. Refuses when a folder's numbers have changed.
    pub fn bin(&mut self, folder: &str, validity: u32, uids: &[u32], mut done: impl FnMut(&[u32])) -> Result<()> {
        let trash = self.trash()?;
        if self.select(folder)?.validity != validity {
            return Err(Error::Refused("The mailbox changed since Letters looked, so nothing more was moved. Look again first.".into()));
        }
        for some in uids.chunks(250) {
            self.shift(some, &trash)?;
            done(some);
        }
        Ok(())
    }

    /// Moves messages a survey found in the trash back out of it: to Sent, or to the archive.
    pub fn refile(&mut self, validity: u32, uids: &[u32], sent: bool, mut done: impl FnMut(&[u32])) -> Result<()> {
        let to = if self.kind == Kind::Google || !sent { self.archive()? } else {
            self.sent()?.ok_or_else(|| Error::Refused(format!("{} is hiding its Sent folder from mail apps.", self.kind.name())))?
        };
        let trash = self.trash()?;
        if self.select(&trash)?.validity != validity {
            return Err(Error::Refused("The trash changed since Letters looked, so nothing more was moved. Look again first.".into()));
        }
        for some in uids.chunks(250) {
            self.shift(some, &to)?;
            done(some);
        }
        Ok(())
    }

    /// Moves what `bin` took back to the folders it came from, and says what was still there to move.
    pub fn unbin(&mut self, some: &[Light]) -> Result<Vec<i64>> {
        let trash = self.trash()?;
        if self.select(&trash)?.exists == 0 {
            return Ok(Vec::new());
        }
        let mut uids = self.search("ALL")?;
        uids.sort_unstable();
        // They went in last, so they're among the newest there.
        let newest = uids.split_off(uids.len().saturating_sub(some.len() * 2 + 500));
        let from: HashMap<i64, &str> = some.iter().map(|l| (l.entry.id, l.folder.as_str())).collect();
        let mut to: HashMap<&str, Vec<u32>> = HashMap::new();
        let mut back = Vec::new();
        for part in newest.chunks(500) {
            for e in self.entries_of(part)? {
                if let Some(folder) = from.get(&e.id) {
                    to.entry(folder).or_default().push(e.uid);
                    back.push(e.id);
                }
            }
        }
        for (folder, uids) in to {
            for part in uids.chunks(250) {
                self.shift(part, folder)?;
            }
        }
        Ok(back)
    }

    fn sent(&mut self) -> Result<Option<String>> {
        self.folder("\\Sent", &["Sent Messages", "Sent", "Sent Items", "Sent Mail"])
    }

    /// The newest messages this person has sent, whole up to `most` bytes.
    pub fn sent_lately(&mut self, count: u32, most: usize) -> Result<Vec<Fetched>> {
        let Some(folder) = self.sent()? else { return Ok(Vec::new()) };
        let n = self.select(&folder)?.exists;
        if n == 0 {
            return Ok(Vec::new());
        }
        let replies = self.run(&format!("FETCH {}:{n} (UID)", n.saturating_sub(count - 1).max(1)))?;
        let uids: Vec<u32> = fetches(&replies).filter_map(uid).collect();
        self.fetch(&uids, most)
    }

    /// The addresses the newest sent messages went to, and the messages they answered.
    pub fn written_to(&mut self, count: u32) -> Result<(Vec<String>, Vec<String>)> {
        let Some(folder) = self.sent()? else { return Ok((Vec::new(), Vec::new())) };
        let n = self.select(&folder)?.exists;
        let (mut out, mut answers) = (Vec::new(), Vec::new());
        let mut from = n.saturating_sub(count - 1).max(1);
        while n > 0 && from <= n {
            let to = (from + 499).min(n);
            let replies = self.run(&format!("FETCH {from}:{to} (UID BODY.PEEK[HEADER.FIELDS (TO CC IN-REPLY-TO)])"))?;
            for f in fetches(&replies) {
                if let Some(p) = body(f).and_then(message::read) {
                    // What it answers is the last of what it refers to.
                    answers.extend(p.extra.references.last().cloned());
                    out.extend(p.extra.to.into_iter().chain(p.extra.cc).map(|a| a.to_lowercase()));
                }
            }
            from = to + 1;
        }
        out.sort();
        out.dedup();
        Ok((out, answers))
    }

    /// One whole message, from the inbox or failing that the archive.
    pub fn whole(&mut self, key: &str, id: i64) -> Result<Option<Vec<u8>>> {
        self.part(key, id, "BODY.PEEK[]")
    }

    /// A message's headers, as they came.
    pub fn heads(&mut self, key: &str, id: i64) -> Result<Option<Vec<u8>>> {
        self.part(key, id, "BODY.PEEK[HEADER]")
    }

    fn part(&mut self, key: &str, id: i64, what: &str) -> Result<Option<Vec<u8>>> {
        Ok(self.part_of(key, id, what)?.and_then(|replies| fetches(&replies).find_map(|f| Some(body(f)?.to_vec()))))
    }

    fn part_of(&mut self, key: &str, id: i64, what: &str) -> Result<Option<Vec<Vec<Value>>>> {
        let inbox = self.select("INBOX")?;
        let mut at = self.entries(inbox)?.into_iter().find(|e| e.id == id).map(|e| e.uid);
        if at.is_none() {
            let folder = self.archive()?;
            let there = self.select(&folder)?;
            at = self.find(key, there, &mut None)?;
        }
        if at.is_none() && let Ok(folder) = self.junk() {
            let there = self.select(&folder)?;
            at = self.find(key, there, &mut None)?;
        }
        if at.is_none() && self.kind != Kind::Google {
            // It may have been moved to a folder of someone's own.
            for f in self.every_folder()?.into_iter().filter(|f| !f.own).take(60) {
                let there = self.select(&f.name)?;
                // Only by asking: reading through every folder would take too long.
                at = self.find(key, Selected { exists: 0, ..there }, &mut None)?;
                if at.is_some() {
                    break;
                }
            }
        }
        let Some(at) = at else { return Ok(None) };
        self.run(&format!("UID FETCH {at} (UID {what})")).map(Some)
    }

    /// Files a message that was just sent.
    pub fn keep_sent(&mut self, raw: &[u8]) -> Result<()> {
        if let Some(folder) = self.sent()? {
            self.tell_parts(&[Piece::Plain(format!("APPEND {} (\\Seen) ", quote(&folder))), Piece::Bytes(raw)])?;
        }
        Ok(())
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
        let refuse = || Error::Refused("The mail service didn’t confirm the move, so the mail was left alone.".into());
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

    /// Where a message is in the archive, which must be selected. `newest` holds the names of the
    /// newest ones there once they've been needed, for finding the next.
    pub fn find(&mut self, key: &str, archive: Selected, newest: &mut Option<Vec<(u32, String)>>) -> Result<Option<u32>> {
        if self.kind == Kind::Google {
            // Only a number can be one of Gmail's ids.
            let Ok(id) = key.parse::<u64>() else { return Ok(None) };
            return Ok(self.search(&format!("X-GM-MSGID {id}"))?.first().copied());
        }
        // With many to find, the newest have been read already.
        if let Some((uid, _)) = newest.as_ref().and_then(|n| n.iter().rev().find(|(_, k)| k == key)) {
            return Ok(Some(*uid));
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
        let names = match newest {
            Some(n) => n,
            None => {
                let from = archive.exists.saturating_sub(LOOK_BACK - 1).max(1);
                newest.insert(self.names(&format!("FETCH {from}:{}", archive.exists))?)
            }
        };
        Ok(names.iter().rev().find(|(_, k)| k == key).map(|(uid, _)| *uid))
    }

    /// Reads the names of the newest in the selected folder, for finding many of them.
    pub fn newest(&mut self, there: Selected) -> Result<Option<Vec<(u32, String)>>> {
        if self.kind == Kind::Google || there.exists == 0 {
            return Ok(None);
        }
        let from = there.exists.saturating_sub(LOOK_BACK - 1).max(1);
        self.names(&format!("FETCH {from}:{}", there.exists)).map(Some)
    }

    fn search(&mut self, what: &str) -> Result<Vec<u32>> {
        Ok(found(&self.run(&format!("UID SEARCH {what}"))?))
    }
}

/// A stream whose patience can be changed, to wait for news and still notice other things to do.
pub trait Patient {
    fn wait_at_most(&self, t: Duration) -> io::Result<()>;
}

impl Patient for Tls {
    fn wait_at_most(&self, t: Duration) -> io::Result<()> {
        self.sock.set_read_timeout(Some(t))
    }
}

#[cfg(test)]
impl Patient for std::os::unix::net::UnixStream {
    fn wait_at_most(&self, t: Duration) -> io::Result<()> {
        self.set_read_timeout(Some(t))
    }
}

impl<S: Read + Write + Patient> Imap<S> {
    pub fn can_wait(&mut self) -> Result<bool> {
        self.can("IDLE")
    }

    /// Waits in the selected folder until something changes there, `stop` says to, or `most` is up.
    pub fn idle(&mut self, most: Duration, mut stop: impl FnMut() -> bool) -> Result<()> {
        self.tag += 1;
        let tag = format!("L{}", self.tag);
        let step = wire::begin(&self.account, "Waiting for new mail", "IDLE");
        self.put(format!("{tag} IDLE\r\n").as_bytes())?;
        loop {
            let said = self.reply()?;
            if said.starts_with(b"+") {
                break;
            }
            if said.starts_with(tag.as_bytes()) {
                return Err(Error::Refused("The server won’t wait.".into()));
            }
        }
        let began = Instant::now();
        self.s.get_ref().wait_at_most(GLANCE)?;
        let done = loop {
            if stop() || began.elapsed() > most {
                break Ok(());
            }
            match self.s.fill_buf() {
                Ok([]) => break Err(Error::Lost(format!("{} closed the connection.", self.kind.name()))),
                Ok(_) => {
                    self.s.get_ref().wait_at_most(QUIET)?;
                    let said = self.reply()?;
                    self.s.get_ref().wait_at_most(GLANCE)?;
                    let said = String::from_utf8_lossy(&said).to_uppercase();
                    if ["EXISTS", "EXPUNGE", "FETCH"].iter().any(|w| said.contains(w)) {
                        break Ok(());
                    }
                }
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
                Err(e) => break Err(e.into()),
            }
        };
        self.s.get_ref().wait_at_most(QUIET)?;
        done?;
        self.put(b"DONE\r\n")?;
        self.finish(&tag)?;
        step.end(true, "Woke up");
        Ok(())
    }
}

/// Part of a command.
enum Piece<'a> {
    Plain(String),
    /// Text to quote, or to send by length when it can't be quoted.
    Text(String),
    Bytes(&'a [u8]),
}

fn found(replies: &[Vec<Value>]) -> Vec<u32> {
    (replies.iter())
        .filter(|r| r.first().is_some_and(|v| v.str() == "SEARCH"))
        .flat_map(|r| r[1..].iter().filter_map(|v| v.str().parse().ok()))
        .collect()
}

fn uid(f: &Value) -> Option<u32> {
    f.get("UID")?.str().parse().ok()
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

    #[test]
    fn waiting_ends_with_news_or_when_there_is_something_to_do() {
        use std::os::unix::net::UnixStream;
        let (here, mut there) = UnixStream::pair().unwrap();
        let server = std::thread::spawn(move || {
            let mut r = BufReader::new(there.try_clone().unwrap());
            let mut hear = || {
                let mut l = String::new();
                r.read_line(&mut l).unwrap();
                l.trim().to_string()
            };
            there.write_all(b"* OK hi\r\n").unwrap();
            assert_eq!(hear(), "L1 IDLE");
            there.write_all(b"+ idling\r\n* OK still here\r\n* 5 EXI").unwrap();
            std::thread::sleep(Duration::from_millis(600));
            there.write_all(b"STS\r\n").unwrap();
            assert_eq!(hear(), "DONE");
            there.write_all(b"L1 OK done\r\n").unwrap();
            assert_eq!(hear(), "L2 IDLE");
            there.write_all(b"+ idling\r\n").unwrap();
            assert_eq!(hear(), "DONE");
            there.write_all(b"L2 OK done\r\n").unwrap();
        });
        let mut imap = Imap::new(here, Kind::Google, "a@b.c").unwrap();
        imap.idle(Duration::from_secs(20), || false).unwrap();
        let mut looks = 0;
        imap.idle(Duration::from_secs(20), || {
            looks += 1;
            looks > 1
        })
        .unwrap();
        server.join().unwrap();
    }
}
