//! Letters against a pretend Gmail and iCloud, and the window as a person uses it.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};

use rune::credentials::Credentials;
use rune::{Env, Key, KeyEvent, Mods, Runtime, Tx};
use serde_json::{Value, json};

use crate::app::{App, Status};
use crate::demo;
use crate::pick::How;
use crate::rules::Rule;
use crate::imap::Imap;
use crate::provider::{self, Kind};
use crate::setup::Step;
use crate::store::{Change, Store};
use crate::sync::{self, Job, News};

/// What Gmail holds: every message, and which are in the inbox under what UID.
#[derive(Default)]
struct Gmail {
    all: BTreeMap<i64, (String, bool)>,
    inbox: BTreeMap<u32, i64>,
    /// What's in the trash and in spam, which All Mail doesn't have.
    trash: BTreeSet<i64>,
    spam: BTreeSet<i64>,
    next: u32,
    /// Each command that changed something.
    log: Vec<String>,
}

/// What iCloud holds: folders of messages with their UIDs, whether each is read, and marked deleted.
#[derive(Default)]
struct Cloud {
    folders: BTreeMap<String, BTreeMap<u32, (String, bool, bool)>>,
    next: u32,
    log: Vec<String>,
    /// Whether it says which messages it copied, as it should.
    quiet: bool,
    /// Whether searching finds anything.
    blind: bool,
}

impl Cloud {
    fn deliver(&mut self, head: &str, from: &str, subject: &str, body: &str) {
        let raw = format!("{head}From: {from}\r\nSubject: {subject}\r\n\r\n{body}\r\n");
        self.put("INBOX", (raw, false, false));
    }

    fn put(&mut self, folder: &str, m: (String, bool, bool)) -> u32 {
        self.next += 1;
        self.folders.entry(folder.into()).or_default().insert(self.next, m);
        self.next
    }

    fn subjects(&self, folder: &str) -> Vec<&str> {
        let all = self.folders.get(folder).into_iter().flat_map(|f| f.values());
        all.map(|(raw, ..)| raw.split("Subject: ").nth(1).unwrap().lines().next().unwrap()).collect()
    }
}

impl Server for Cloud {
    fn answer(&mut self, folder: &mut String, line: &str) -> (Vec<Vec<u8>>, String) {
        let ok = "OK Completed".to_string();
        let mut out = Vec::new();
        let words: Vec<&str> = line.split(' ').collect();
        let last = line.rsplit('"').nth(1).unwrap_or_default().to_string();
        let here = self.folders.entry(folder.clone()).or_default();
        let literal = |start: String, raw: &str| [format!("{start} {{{}}}\r\n{raw}", raw.len()).as_bytes(), b")"].concat();
        let head = |raw: &str| {
            let keep = |l: &&str| ["message-id:", "date:", "from:", "subject:", "to:", "cc:", "in-reply-to:"].iter().any(|h| l.to_lowercase().starts_with(h));
            let lines: Vec<&str> = raw.split("\r\n\r\n").next().unwrap().split("\r\n").filter(keep).collect();
            format!("{}\r\n\r\n", lines.join("\r\n"))
        };
        match words.as_slice() {
            ["LOGIN", "\"tom.s\"", "\"aaaa-bbbb\""] => {}
            ["LOGIN", ..] => return (out, "NO [AUTHENTICATIONFAILED] Authentication Failed".into()),
            ["CAPABILITY"] => out.push(b"* CAPABILITY IMAP4rev1 CONDSTORE UIDPLUS UNSELECT".to_vec()),
            ["LIST", ..] => {
                for f in self.folders.keys().filter(|f| !f.is_empty()) {
                    out.push(format!("* LIST (\\HasNoChildren) \"/\" \"{f}\"").into_bytes());
                }
            }
            ["CREATE", ..] => {
                self.log.push(line.into());
                self.folders.insert(last, BTreeMap::new());
            }
            ["SELECT", ..] => {
                *folder = last;
                out.push(format!("* {} EXISTS", self.folders[folder].len()).into_bytes());
                out.push(b"* OK [UIDVALIDITY 9] UIDs valid.".to_vec());
            }
            ["UID", "FETCH", "1:*", "(UID", "FLAGS)"] => {
                for (n, (uid, (_, seen, gone))) in here.iter().enumerate() {
                    let flags = format!("{} {}", if *seen { "\\Seen" } else { "" }, if *gone { "\\Deleted" } else { "" });
                    out.push(format!("* {} FETCH (UID {uid} FLAGS ({flags}))", n + 1).into_bytes());
                }
            }
            ["UID", "FETCH", set, "(UID", "FLAGS)"] => {
                for uid in uids(set) {
                    out.push(format!("* 1 FETCH (UID {uid} FLAGS (\\Seen))").into_bytes());
                }
            }
            ["UID", "FETCH", set, "(UID", "RFC822.SIZE", ..] => {
                for uid in uids(set) {
                    let (raw, ..) = &here[&uid];
                    let top = format!("{}\r\n\r\n", raw.split("\r\n\r\n").next().unwrap());
                    out.push(literal(format!("* 1 FETCH (UID {uid} RFC822.SIZE {} FLAGS () INTERNALDATE \"01-Dec-2020 08:00:00 -0700\" BODY[HEADER.FIELDS (FROM)]", raw.len()), &top));
                }
            }
            ["UID", "FETCH", set, rest @ ..] => {
                for uid in uids(set) {
                    let Some((raw, ..)) = here.get(&uid) else { continue };
                    out.push(if rest.join(" ").contains("HEADER") {
                        literal(format!("* 1 FETCH (UID {uid} BODY[HEADER.FIELDS (MESSAGE-ID DATE FROM SUBJECT)]"), &head(raw))
                    } else {
                        literal(format!("* 1 FETCH (UID {uid} INTERNALDATE \"{:02}-Dec-2026 08:00:00 -0700\" BODY[]<0>", uid.min(28)), raw)
                    });
                }
            }
            ["FETCH", set, ..] => {
                let wanted = uids(set);
                for (n, (uid, (raw, ..))) in here.iter().enumerate().filter(|(n, _)| wanted.contains(&(*n as u32 + 1))) {
                    out.push(literal(format!("* {} FETCH (UID {uid} BODY[HEADER.FIELDS (MESSAGE-ID DATE FROM SUBJECT)]", n + 1), &head(raw)));
                }
            }
            ["UID", "SEARCH", "LARGER", n] => {
                // Real ones do this: they take the question and answer with everything.
                assert!(n.parse::<usize>().is_ok());
                let found: Vec<String> = here.keys().map(ToString::to_string).collect();
                out.push(format!("* SEARCH {}", found.join(" ")).into_bytes());
            }
            ["UID", "SEARCH", "BEFORE", _, "UNFLAGGED"] => {
                self.log.push(line.into());
                out.push(format!("* SEARCH {}", here.keys().map(ToString::to_string).collect::<Vec<_>>().join(" ")).into_bytes());
            }
            ["UID", "SEARCH", "OR", ..] | ["UID", "SEARCH", "CHARSET", ..] => {
                self.log.push(line.into());
                let word = line.rsplit(['"', ' ']).find(|w| !w.is_empty()).unwrap().to_lowercase();
                let found: Vec<String> =
                    (here.iter()).filter(|(_, (raw, ..))| raw.to_lowercase().contains(&word)).map(|(u, _)| u.to_string()).collect();
                out.push(format!("* SEARCH {}", found.join(" ")).into_bytes());
            }
            ["UID", "SEARCH", "SINCE", _] | ["UID", "SEARCH", "ALL"] => {
                assert!(!folder.is_empty());
                out.push(format!("* SEARCH {}", here.keys().map(ToString::to_string).collect::<Vec<_>>().join(" ")).into_bytes());
            }
            ["APPEND", ..] => {
                let raw = line.split_once("} ").unwrap().1.to_string();
                self.put("Sent Messages", (raw, true, false));
            }
            ["UID", "SEARCH", "HEADER", "Message-ID", ..] => {
                let found: Vec<String> = (here.iter())
                    .filter(|(_, (raw, ..))| !self.blind && head(raw).contains(&last))
                    .map(|(uid, _)| uid.to_string())
                    .collect();
                out.push(format!("* SEARCH {}", found.join(" ")).into_bytes());
            }
            ["UID", "STORE", set, sign, flag] => {
                self.log.push(line.into());
                for uid in uids(set) {
                    let m = here.get_mut(&uid).unwrap();
                    if *flag == "(\\Seen)" { m.1 = sign.starts_with('+') } else { m.2 = sign.starts_with('+') }
                }
            }
            ["UID", "COPY", set, ..] => {
                self.log.push(line.into());
                let from = uids(set);
                let copies: Vec<_> = from.iter().map(|u| here[u].clone()).collect();
                let to: Vec<String> = copies.into_iter().map(|m| self.put(&last, m).to_string()).collect();
                if !self.quiet {
                    return (out, format!("OK [COPYUID 9 {set} {}] Completed", to.join(",")));
                }
            }
            ["UID", "EXPUNGE", set] => {
                self.log.push(line.into());
                for uid in uids(set) {
                    assert!(here.remove(&uid).unwrap().2, "removed one not marked");
                }
            }
            _ => panic!("Letters sent something iCloud shouldn’t get: {line}"),
        }
        (out, ok)
    }
}

trait Server: Send + 'static {
    /// The untagged lines and the ending for a command.
    fn answer(&mut self, folder: &mut String, line: &str) -> (Vec<Vec<u8>>, String);
}

fn uids(set: &str) -> Vec<u32> {
    set.split(',')
        .flat_map(|r| {
            let (a, b) = r.split_once(':').unwrap_or((r, r));
            a.parse::<u32>().unwrap()..=b.parse::<u32>().unwrap()
        })
        .collect()
}

const PASSWORD: &str = "abcd\"efgh\\ijkl";
/// All Mail isn't in the same order as the inbox, so its UIDs are ids with this added.
const ALL: u32 = 5000;

impl Gmail {
    fn deliver(&mut self, id: i64, from: &str, subject: &str, body: &str) {
        let raw = format!("From: {from}\r\nTo: alex@example.test\r\nSubject: {subject}\r\n\r\n{body}\r\n");
        self.all.insert(id, (raw, false));
        self.next += 1;
        self.inbox.insert(self.next, id);
    }

    fn in_inbox(&self) -> BTreeSet<i64> {
        self.inbox.values().copied().collect()
    }
}

impl Server for Gmail {
    fn answer(&mut self, folder: &mut String, line: &str) -> (Vec<Vec<u8>>, String) {
        let ok = "OK done".to_string();
        let mut out = Vec::new();
        let words: Vec<&str> = line.split(' ').collect();
        match words.as_slice() {
            ["LOGIN", who, pass] => {
                let good = "\"abcd\\\"efgh\\\\ijkl\"";
                if *who == "\"alex@example.test\"" && *pass == good {
                    return (out, ok);
                }
                return (out, "NO [AUTHENTICATIONFAILED] Invalid credentials (Failure)".into());
            }
            ["LIST", ..] => {
                out.push(b"* LIST (\\HasNoChildren) \"/\" \"INBOX\"".to_vec());
                out.push(b"* LIST (\\All \\HasNoChildren) \"/\" \"[Gmail]/Alle Nachrichten\"".to_vec());
                out.push(b"* LIST (\\HasNoChildren \\Trash) \"/\" \"[Gmail]/Papierkorb\"".to_vec());
                out.push(b"* LIST (\\HasNoChildren \\Junk) \"/\" \"[Gmail]/Spam\"".to_vec());
            }
            ["SELECT", ..] => {
                *folder = line["SELECT ".len()..].trim_matches('"').into();
                out.push(format!("* {} EXISTS", self.inbox.len()).into_bytes());
                out.push(b"* OK [UIDVALIDITY 7] UIDs valid.".to_vec());
            }
            ["UID", "FETCH", "1:*", ..] => {
                for (n, (uid, id)) in self.inbox.iter().enumerate() {
                    let seen = if self.all[id].1 { "\\Seen" } else { "" };
                    out.push(format!("* {} FETCH (X-GM-THRID {id} X-GM-MSGID {id} UID {uid} FLAGS ({seen}))", n + 1).into_bytes());
                }
            }
            ["CAPABILITY"] => out.push(b"* CAPABILITY IMAP4rev1 MOVE X-GM-EXT-1".to_vec()),
            ["UID", "SEARCH", "LARGER", n] => {
                assert_eq!(folder, "[Gmail]/Alle Nachrichten");
                let n: usize = n.parse().unwrap();
                let found: Vec<String> = self.all.iter().filter(|(_, (raw, _))| raw.len() > n).map(|(id, _)| (*id as u32 + ALL).to_string()).collect();
                out.push(format!("* SEARCH {}", found.join(" ")).into_bytes());
            }
            ["UID", "FETCH", set, "(UID", "RFC822.SIZE", ..] => {
                for uid in uids(set) {
                    let id = uid - ALL;
                    let raw = &self.all[&i64::from(id)].0;
                    let top = format!("{}\r\n\r\n", raw.split("\r\n\r\n").next().unwrap());
                    out.push([format!("* 1 FETCH (X-GM-THRID {id} X-GM-MSGID {id} UID {uid} RFC822.SIZE {} FLAGS () INTERNALDATE \"01-Dec-2020 08:00:00 -0700\" BODY[HEADER.FIELDS (FROM)] {{{}}}\r\n{top}", raw.len(), top.len()).as_bytes(), b")"].concat());
                }
            }
            ["UID", "SEARCH", ..] if line.contains("X-GM-RAW") => {
                assert_eq!(folder, "[Gmail]/Alle Nachrichten");
                self.log.push(line.into());
                let word = line.rsplit(['"', ' ']).find(|w| !w.is_empty()).unwrap().to_lowercase();
                let all = self.all.iter().filter(|(_, (raw, _))| raw.to_lowercase().contains(&word));
                let found: Vec<String> = all.map(|(id, _)| (*id as u32 + ALL).to_string()).collect();
                out.push(format!("* SEARCH {}", found.join(" ")).into_bytes());
            }
            ["UID", "FETCH", uid, "(UID", "BODY.PEEK[HEADER])"] => {
                let id = if folder == "INBOX" { self.inbox[&uid.parse().unwrap()] } else { i64::from(uid.parse::<u32>().unwrap() - ALL) };
                let raw = self.all[&id].0.split_once("\r\n\r\n").unwrap().0;
                out.push([format!("* 1 FETCH (UID {uid} BODY[HEADER] {{{}}}\r\n{raw}\r\n\r\n", raw.len() + 4).as_bytes(), b")"].concat());
            }
            ["UID", "FETCH", uid, "(UID", "BODY.PEEK[])"] => {
                let uid: u32 = uid.parse().unwrap();
                let id = if folder == "INBOX" { self.inbox[&uid] } else { i64::from(uid - ALL) };
                let raw = &self.all[&id].0;
                out.push([format!("* 1 FETCH (UID {uid} BODY[] {{{}}}\r\n{raw}", raw.len()).as_bytes(), b")"].concat());
            }
            ["UID", "FETCH", set, "(UID", "FLAGS", ..] => {
                for uid in uids(set) {
                    let id = uid - ALL;
                    let seen = if self.all[&i64::from(id)].1 { "\\Seen" } else { "" };
                    out.push(format!("* 1 FETCH (X-GM-THRID {id} X-GM-MSGID {id} UID {uid} FLAGS ({seen}))").into_bytes());
                }
            }
            ["UID", "FETCH", set, ..] => {
                for uid in uids(set) {
                    let far = i64::from(uid.saturating_sub(ALL));
                    let Some(id) = self.inbox.get(&uid).or((folder != "INBOX").then_some(&far)) else { continue };
                    let raw = &self.all[id].0;
                    let mut b = format!(
                        "* 1 FETCH (UID {uid} INTERNALDATE \"{:02}-Dec-2026 08:00:00 -0700\" BODY[]<0> {{{}}}\r\n",
                        id % 28 + 1,
                        raw.len()
                    )
                    .into_bytes();
                    b.extend(raw.as_bytes());
                    b.push(b')');
                    out.push(b);
                }
            }
            ["UID", "MOVE", set, ..] => {
                self.log.push(line.into());
                let to = line.rsplit('"').nth(1).unwrap();
                for uid in uids(set) {
                    let id = if folder == "INBOX" { self.inbox.remove(&uid).unwrap() } else { i64::from(uid - ALL) };
                    self.inbox.retain(|_, i| *i != id);
                    self.trash.remove(&id);
                    self.spam.remove(&id);
                    match to {
                        "[Gmail]/Papierkorb" => drop(self.trash.insert(id)),
                        "[Gmail]/Spam" => drop(self.spam.insert(id)),
                        "INBOX" => {
                            self.next += 1;
                            self.inbox.insert(self.next, id);
                        }
                        to => assert_eq!(to, "[Gmail]/Alle Nachrichten"),
                    }
                }
            }
            ["UID", "COPY", set, "\"INBOX\""] => {
                assert_eq!(folder, "[Gmail]/Alle Nachrichten");
                self.log.push(line.into());
                for uid in uids(set) {
                    self.next += 1;
                    self.inbox.insert(self.next, i64::from(uid - ALL));
                }
            }
            ["UID", "SEARCH", "ALL"] => {
                assert_eq!(folder, "[Gmail]/Spam");
                let all: Vec<String> = self.spam.iter().map(|i| (*i as u32 + ALL).to_string()).collect();
                out.push(format!("* SEARCH {}", all.join(" ")).into_bytes());
            }
            ["UID", "SEARCH", "X-GM-MSGID", id] => {
                let id: i64 = id.parse().unwrap();
                let there = match folder.as_str() {
                    "[Gmail]/Papierkorb" => self.trash.contains(&id),
                    "[Gmail]/Spam" => self.spam.contains(&id),
                    _ => self.all.contains_key(&id) && !self.trash.contains(&id) && !self.spam.contains(&id),
                };
                let found = if there { format!(" {}", id as u32 + ALL) } else { String::new() };
                out.push(format!("* SEARCH{found}").into_bytes());
            }
            ["UID", "STORE", set, sign, "(\\Seen)"] => {
                self.log.push(line.into());
                for uid in uids(set) {
                    let id = if folder == "INBOX" { self.inbox[&uid] } else { i64::from(uid - ALL) };
                    self.all.get_mut(&id).unwrap().1 = sign.starts_with('+');
                }
            }
            _ => panic!("Letters sent something Gmail shouldn’t get: {line}"),
        }
        (out, ok)
    }
}

/// Serves one connection until it closes.
fn serve<T: Server>(server: Arc<Mutex<T>>) -> UnixStream {
    let (here, mut there) = UnixStream::pair().unwrap();
    std::thread::spawn(move || {
        there.write_all(b"* OK ready\r\n").unwrap();
        let mut folder = String::new();
        let mut from = BufReader::new(there.try_clone().unwrap());
        loop {
            let mut line = String::new();
            loop {
                if from.read_line(&mut line).unwrap_or(0) == 0 {
                    return;
                }
                line.truncate(line.trim_end().len());
                // Text sent by length comes once the server says it's ready.
                let Some(n) = line.strip_suffix('}').and_then(|l| l.rsplit_once('{')).and_then(|(_, n)| n.parse().ok()) else { break };
                there.write_all(b"+ go on\r\n").unwrap();
                let mut bytes = vec![0; n];
                std::io::Read::read_exact(&mut from, &mut bytes).unwrap();
                line = format!("{} {}", line, String::from_utf8(bytes).unwrap());
            }
            let (tag, command) = line.split_once(' ').unwrap();
            // Google's way in: a refusal is explained first, and the client has to answer that.
            if let Some(words) = command.strip_prefix("AUTHENTICATE XOAUTH2 ") {
                let good = crate::smtp::base64(format!("user={}\x01auth=Bearer good-pass\x01\x01", demo::GMAIL).as_bytes());
                if words == good {
                    there.write_all(format!("{tag} OK Success\r\n").as_bytes()).unwrap();
                } else {
                    there.write_all(b"+ eyJzdGF0dXMiOiI0MDAifQ==\r\n").unwrap();
                    let mut empty = String::new();
                    from.read_line(&mut empty).unwrap();
                    assert_eq!(empty, "\r\n");
                    there.write_all(format!("{tag} NO [AUTHENTICATIONFAILED] Invalid credentials (Failure)\r\n").as_bytes()).unwrap();
                }
                continue;
            }
            let (out, end) = server.lock().unwrap().answer(&mut folder, command);
            for l in out {
                there.write_all(&l).unwrap();
                there.write_all(b"\r\n").unwrap();
            }
            if there.write_all(format!("{tag} {end}\r\n").as_bytes()).is_err() {
                return;
            }
        }
    });
    here
}

struct Window {
    rt: Runtime<App>,
    /// Work for the next sync.
    jobs: Vec<Job>,
    clip: rune::clipboard::MemoryClipboard,
}

impl Window {
    fn copied(&self) -> Option<String> {
        self.clip.text().map(|t| t.to_string())
    }

    fn open(init: fn() -> App) -> Self {
        let mut rt = crate::build(init).headless_runtime((1200.0, 780.0), Env::new(false, 2.0));
        let clip = rune::clipboard::memory();
        rt.use_clipboard(&clip);
        let mut w = Self { rt, jobs: Vec::new(), clip };
        // Most of these are about all the mail at once.
        w.with(|s, tx| s.turn_tab(crate::tabs::Tab::All, tx));
        w.frames(3);
        w
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn click(&mut self, key: &str) {
        self.rt.click(key);
        self.frames(3);
    }

    fn keys(&mut self, text: &str) {
        for c in text.chars() {
            let key = if c == '\n' { Key::Enter } else { Key::Text(c.to_string()) };
            self.rt.key(KeyEvent::from(key));
            self.frames(2);
        }
    }

    fn cmd(&mut self, c: char) {
        let mut e = KeyEvent::from(Key::Command(c));
        e.mods = Mods::CMD;
        self.rt.key(e);
        self.frames(2);
    }

    fn with<T>(&mut self, f: impl FnOnce(&mut App, &mut Tx) -> T) -> T {
        let mut out = None;
        self.rt.update(|s, tx| out = Some(f(s, tx)));
        self.frames(2);
        out.unwrap()
    }

    /// Runs the sync thread's whole life on `gmail`: a first look, then one with what waits, as
    /// when the app starts.
    fn sync(&mut self, gmail: &Arc<Mutex<Gmail>>, password: &str) {
        self.sync_as(gmail, demo::GMAIL, Kind::Google, demo::GMAIL, password);
    }

    fn sync_cloud(&mut self, cloud: &Arc<Mutex<Cloud>>) {
        self.sync_as(cloud, demo::ICLOUD, Kind::Apple, "tom.s@icloud.com", "aaaa-bbbb");
    }

    fn sync_as<T: Server>(&mut self, server: &Arc<Mutex<T>>, email: &str, kind: Kind, login: &str, password: &str) {
        let run = match &self.rt.state.setup.trying {
            Some(t) => t.run,
            None => self.rt.state.accounts.iter().find(|a| a.email == email).unwrap().run,
        };
        let known: HashSet<i64> = self.rt.state.store.whole(email).unwrap();
        let (send, jobs) = channel();
        for job in std::mem::take(&mut self.jobs) {
            send.send(job).unwrap();
        }
        send.send(Job::Send(self.rt.state.store.waiting(email).unwrap())).unwrap();
        send.send(Job::Check).unwrap();
        drop(send);
        let news = Mutex::new(Vec::new());
        let works = std::cell::Cell::new(0);
        sync::run(&jobs, &|n| news.lock().unwrap().push(n), email, &known, || {
            sync::sign_in(&kind.users(login), password, &works, || Imap::new(serve(server.clone()), kind, email))
        });
        for n in news.into_inner().unwrap() {
            self.with(|s, tx| s.hear(run, n, tx));
        }
    }

    fn subjects(&self) -> Vec<&str> {
        self.rt.state.rows.iter().map(|r| r.subject.as_str()).collect()
    }
}

fn signed_in() -> App {
    let store = Store::memory();
    store.set_account(demo::GMAIL, Kind::Google, demo::GMAIL).unwrap();
    App::with(store, Credentials::memory())
}

/// The id Letters gives Gmail's message `n`, and its conversation.
fn id(n: i64) -> i64 {
    provider::id(demo::GMAIL, &n.to_string())
}

fn cloud() -> Arc<Mutex<Cloud>> {
    let mut c = Cloud::default();
    c.folders.insert("INBOX".into(), BTreeMap::new());
    c.deliver("Message-ID: <a1@x.test>\r\n", "Priya <priya@a.test>", "Boat", "Saturday?");
    c.deliver("Message-ID: <a2@x.test>\r\nReferences: <a1@x.test>\r\n", "Dana <dana@a.test>", "Re: Boat", "Yes");
    c.deliver("", "Deals <deals@b.test>", "No id", "Buy");
    c.deliver("Message-ID: <a11@x.test>\r\n", "Bank <bank@c.test>", "Statement", "Ready");
    Arc::new(Mutex::new(c))
}

/// Letters with iCloud added through setup, as a person would.
fn with_cloud(c: &Arc<Mutex<Cloud>>) -> Window {
    let mut w = Window::open(signed_in);
    w.with(|s, tx| s.command("add-account", tx));
    w.keys("am@morganhouse.test\n");
    assert!(w.rt.state.setup.busy, "it looks up who runs the domain's mail");
    w.with(|s, tx| s.setup_looked_up(2, Some("10 mx01.mail.icloud.com.\n"), tx));
    assert_eq!(w.rt.state.setup.step, Step::Password(Kind::Apple));
    assert!(w.rt.find("login").is_none(), "their own address is tried first");
    w.click("password");
    w.keys("aaaa-bbbb");
    w.click("sign-in");
    assert_eq!(w.rt.state.setup.trying.as_ref().unwrap().who.login, demo::ICLOUD);
    w.sync_as(c, demo::ICLOUD, Kind::Apple, demo::ICLOUD, "aaaa-bbbb");
    assert!(w.rt.state.setup.trying.is_none() && w.rt.state.setup.trouble.is_some());
    // Refused, so it asks for the other one and keeps the password.
    w.click("login");
    w.keys("tom.s@icloud.com");
    w.click("sign-in");
    assert_eq!(w.rt.state.setup.trying.as_ref().unwrap().who.password, "aaaa-bbbb");
    w.sync_cloud(c);
    assert_eq!(w.rt.state.accounts[1].email, demo::ICLOUD);
    w
}

fn gmail() -> Arc<Mutex<Gmail>> {
    let mut g = Gmail::default();
    g.deliver(1, "Priya <priya@a.test>", "Plans", "Lunch at noon?");
    g.deliver(2, "Deals <deals@b.test>", "Sale", "Buy now");
    g.deliver(3, "Deals <deals@b.test>", "Bigger sale", "Buy more");
    Arc::new(Mutex::new(g))
}

#[test]
fn mail_arrives_and_archives_reach_gmail_and_can_be_undone() {
    let g = gmail();
    let mut w = Window::open(signed_in);
    w.sync(&g, PASSWORD);
    assert_eq!(w.subjects(), ["Bigger sale", "Sale", "Plans"]);
    assert_eq!(w.rt.state.senders[0].count, 2);
    assert!(matches!(w.rt.state.status(), Status::Checked(_)));

    w.with(|s, tx| s.filter(Some("deals@b.test".into()), tx));
    w.click("archive-all");
    assert_eq!(w.subjects(), ["Plans"]);
    assert_eq!(g.lock().unwrap().in_inbox(), [1, 2, 3].into(), "nothing is sent until there's a connection");
    w.sync(&g, PASSWORD);
    assert_eq!(g.lock().unwrap().in_inbox(), [1].into());
    assert_eq!(g.lock().unwrap().all.len(), 3, "archived mail is still at Gmail");
    assert!(w.rt.state.store.waiting(demo::GMAIL).unwrap().is_empty());

    w.cmd('z');
    assert_eq!(w.subjects().len(), 3);
    w.sync(&g, PASSWORD);
    assert_eq!(g.lock().unwrap().in_inbox(), [1, 2, 3].into());
    assert_eq!(w.subjects().len(), 3, "a look at the inbox agrees");
}

#[test]
fn an_archive_undone_before_it_is_sent_never_touches_gmail() {
    let g = gmail();
    let mut w = Window::open(signed_in);
    w.sync(&g, PASSWORD);
    w.with(|s, tx| s.archive(&[id(1)], tx));
    w.with(|s, tx| s.undo(tx));
    w.sync(&g, PASSWORD);
    assert!(g.lock().unwrap().log.is_empty(), "{:?}", g.lock().unwrap().log);
    assert_eq!(w.subjects().len(), 3);
}

#[test]
fn what_gmail_says_does_not_undo_a_change_still_waiting() {
    let g = gmail();
    let mut w = Window::open(signed_in);
    w.sync(&g, PASSWORD);
    w.with(|s, tx| s.archive(&[id(1)], tx));
    // Gmail's answer from just before the archive reached it.
    let entries = (1..=3)
        .map(|n| crate::imap::Entry { uid: n as u32, id: id(n), key: n.to_string(), thread: id(n), link: String::new(), seen: false })
        .collect();
    w.with(|s, tx| s.hear(0, News::Inbox(entries), tx));
    assert_eq!(w.subjects(), ["Bigger sale", "Sale"]);
}

#[test]
fn reading_marks_read_at_gmail_and_changes_made_elsewhere_show_here() {
    let g = gmail();
    let mut w = Window::open(signed_in);
    w.sync(&g, PASSWORD);
    w.with(|s, tx| s.show(id(1), tx));
    assert_eq!(w.rt.state.letters[0].body, "Lunch at noon?");
    w.sync(&g, PASSWORD);
    assert!(g.lock().unwrap().all[&1].1);
    {
        let mut g = g.lock().unwrap();
        g.all.get_mut(&3).unwrap().1 = true;
        g.inbox.retain(|_, id| *id != 2);
    }
    w.sync(&g, PASSWORD);
    assert_eq!(w.subjects(), ["Bigger sale", "Plans"]);
    assert!(w.rt.state.rows.iter().all(|r| !r.unread));
}

#[test]
fn a_rule_archives_new_mail_from_that_sender_only() {
    let g = gmail();
    let mut w = Window::open(signed_in);
    w.sync(&g, PASSWORD);
    w.with(|s, tx| s.always_archive(&[demo::GMAIL.into()], "deals@b.test", true, tx));
    g.lock().unwrap().deliver(4, "Deals <deals@b.test>", "Again", "!");
    g.lock().unwrap().deliver(5, "Priya <priya@a.test>", "Dinner", "?");
    w.sync(&g, PASSWORD);
    assert_eq!(w.subjects(), ["Dinner", "Plans"]);
    w.sync(&g, PASSWORD);
    assert_eq!(g.lock().unwrap().in_inbox(), [1, 5].into());
}

#[test]
fn a_wrong_password_asks_again_and_keeps_the_mail() {
    let g = gmail();
    let mut w = Window::open(signed_in);
    w.sync(&g, PASSWORD);
    w.sync(&g, "wrong");
    assert_eq!(w.rt.state.status(), Status::Denied);
    assert_eq!(w.rt.state.mail.len(), 3);
    w.click("status");
    assert!(w.rt.find("sign-in").is_some());
    w.click("password");
    w.keys("wrong");
    w.click("sign-in");
    w.sync(&g, "wrong");
    assert!(w.rt.state.setup.trouble.as_ref().unwrap().contains("app password"));
    w.click("sign-in");
    w.sync(&g, PASSWORD);
    assert!(!w.rt.state.setting_up() && w.rt.state.accounts.len() == 1);
    assert_eq!(w.rt.state.mail.len(), 3);
}

#[test]
fn keys_and_clicks_read_archive_and_search() {
    let mut w = Window::open(demo::inbox);
    assert_eq!(w.rt.state.rows.len(), 12, "a reply joins its conversation");
    w.click("t3e9");
    assert_eq!(w.rt.state.letters.len(), 2);
    assert!(w.rt.state.letters[0].body.starts_with("Hi Alex"));
    w.keys("j");
    let second = w.rt.state.open;
    w.keys("e");
    assert_eq!(w.rt.state.rows.len(), 11);
    assert!(w.rt.state.open.is_some() && w.rt.state.open != second, "reading goes on");
    w.keys("z");
    assert_eq!(w.rt.state.rows.len(), 12);
    assert_eq!(w.rt.state.open, second);

    w.click("search");
    w.keys("mesa");
    assert_eq!(w.subjects(), ["Price cut in Mesa: 3 bed, 2 bath"]);
    w.keys("e");
    assert_eq!(w.rt.state.mail.len(), 13, "typing in the search never archives");
    w.click("clear-search");
    assert_eq!(w.rt.state.rows.len(), 12);
    w.with(|s, tx| s.filter(Some("deals@stackyard.test".into()), tx));
    assert_eq!(w.rt.state.rows.len(), 4);
    w.click("all-senders");
    assert_eq!(w.rt.state.rows.len(), 12);
}

#[test]
fn an_agent_can_look_and_archive_but_not_delete_or_send() {
    let mut w = Window::open(demo::inbox);
    let mut ask = |name: &str, args: Value| w.with(|s, tx| crate::agent::call(s, name, &args, tx));
    let r = ask("list_messages", json!({"sender": "deals@stackyard.test"})).unwrap();
    assert_eq!(r["total"], 4);
    let ids: Vec<&Value> = r["messages"].as_array().unwrap().iter().map(|m| &m["id"]).collect();
    assert_eq!(ask("archive", json!({"ids": ids})).unwrap()["archived"], 4);
    assert_eq!(ask("list_messages", json!({"query": "stackyard"})).unwrap()["total"], 0);
    assert_eq!(ask("unarchive", json!({"ids": [ids[0]]})).unwrap()["put_back"], 1);
    assert!(ask("read_message", json!({"id": "1"})).unwrap()["text"].as_str().unwrap().contains("templates"));
    assert!(ask("read_message", json!({"id": "99"})).is_err());
    assert!(ask("archive", json!({"ids": [1]})).is_err());
    let names: Vec<String> = crate::agent::tools().iter().map(|t| t["name"].as_str().unwrap().into()).collect();
    assert_eq!(names, ["list_senders", "list_messages", "read_message", "search_mail", "read_conversation", "list_packages", "list_bills", "mark_read", "pin", "archive", "unarchive", "draft", "list_checklists", "snooze"]);
}

#[test]
fn the_agent_server_speaks_mcp() {
    let run = |r: Value| crate::mcp::respond(&r, &|name, _| if name == "archive" { Err("no".into()) } else { Ok(json!({"n": 1})) });
    let hi = run(json!({"id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}})).unwrap();
    assert_eq!(hi["result"]["protocolVersion"], "2025-06-18");
    assert!(run(json!({"method": "notifications/initialized"})).is_none());
    let call = |name: &str| run(json!({"id": 2, "method": "tools/call", "params": {"name": name, "arguments": {}}})).unwrap();
    assert_eq!(call("list_senders")["result"]["content"][0]["text"], "{\"n\":1}");
    assert_eq!(call("archive")["result"]["isError"], true);
    assert_eq!(call("delete")["error"]["code"], -32602);
}

#[test]
fn removing_an_account_forgets_only_its_mail() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.always_archive(&[demo::ICLOUD.into()], "dana@whitlock.test", true, tx));
    w.with(|s, tx| s.remove_account(demo::ICLOUD, tx));
    let s = &w.rt.state;
    assert_eq!((s.accounts.len(), s.mail.len(), s.rules.len()), (1, 10, 0));
    assert!(s.store.known(demo::ICLOUD).unwrap().is_empty());
    w.with(|s, tx| s.remove_account(demo::GMAIL, tx));
    assert!(w.rt.state.mail.is_empty() && w.rt.state.setting_up());
    assert!(w.rt.find("next").is_some());
}

#[test]
fn icloud_mail_arrives_and_archives_reach_it_and_can_be_undone() {
    let c = cloud();
    let mut w = with_cloud(&c);
    assert!(!w.rt.state.setting_up());
    w.sync_cloud(&c);
    assert_eq!(w.subjects(), ["Statement", "No id", "Re: Boat"], "a reply joins its conversation");
    let boat = w.rt.state.rows[2].thread;
    let no_id = w.rt.state.rows[1].thread;

    w.with(|s, tx| s.archive(&[boat, no_id], tx));
    w.sync_cloud(&c);
    assert_eq!(c.lock().unwrap().subjects("INBOX"), ["Statement"]);
    assert_eq!(c.lock().unwrap().subjects("Archive"), ["Boat", "Re: Boat", "No id"], "it made the folder");

    // Two are found by their ids. The third has none, so the newest archived mail is looked through.
    w.with(|s, tx| s.undo(tx));
    w.sync_cloud(&c);
    assert_eq!(c.lock().unwrap().subjects("INBOX"), ["Statement", "Boat", "Re: Boat", "No id"]);
    assert!(c.lock().unwrap().subjects("Archive").is_empty(), "no copies are left behind");
    assert_eq!(w.subjects().len(), 3);

    c.lock().unwrap().blind = true;
    w.with(|s, tx| s.archive(&[boat], tx));
    w.sync_cloud(&c);
    w.with(|s, tx| s.undo(tx));
    w.sync_cloud(&c);
    assert_eq!(c.lock().unwrap().subjects("INBOX").len(), 4, "found without a search");
}

#[test]
fn icloud_mail_stays_put_when_a_copy_is_not_confirmed() {
    let c = cloud();
    let mut w = with_cloud(&c);
    w.sync_cloud(&c);
    c.lock().unwrap().quiet = true;
    let all: Vec<i64> = w.rt.state.rows.iter().map(|r| r.thread).collect();
    w.with(|s, tx| s.archive(&all, tx));
    w.sync_cloud(&c);
    let c = c.lock().unwrap();
    assert_eq!(c.subjects("INBOX").len(), 4);
    assert!(!c.log.iter().any(|l| l.contains("EXPUNGE") || l.contains("Deleted")), "{:?}", c.log);
    assert_eq!(w.rt.state.unsent(demo::ICLOUD), 4, "it will try again");
    assert!(matches!(w.rt.state.status(), Status::Offline(_)));
}

#[test]
fn accounts_are_kept_apart_and_listed_together() {
    let (g, c) = (gmail(), cloud());
    let mut w = with_cloud(&c);
    w.sync_cloud(&c);
    w.sync(&g, PASSWORD);
    assert_eq!(w.rt.state.accounts.len(), 2);
    assert_eq!(w.subjects().len(), 6);
    w.with(|s, tx| s.filter(Some("deals@b.test".into()), tx));
    assert_eq!(w.subjects().len(), 3, "a sender's mail from both");
    w.click("account-am@morganhouse.test");
    assert_eq!(w.subjects().len(), 3);
    w.with(|s, tx| s.filter(Some("deals@b.test".into()), tx));
    assert_eq!(w.subjects(), ["No id"]);
    let accounts = [demo::ICLOUD.to_string()];
    w.with(|s, tx| s.always_archive(&accounts, "deals@b.test", true, tx));
    w.click("all-senders");
    assert_eq!(w.subjects().len(), 5, "the rule is for the account it was made in");
    w.sync(&g, PASSWORD);
    w.sync_cloud(&c);
    assert_eq!(g.lock().unwrap().in_inbox(), [1, 2, 3].into());
    assert_eq!(c.lock().unwrap().subjects("Archive"), ["No id"]);
}

#[test]
fn an_account_without_app_passwords_signs_in_through_the_browser() {
    use std::sync::atomic::Ordering;
    let g = gmail();
    let mut w = Window::open(|| App::with(Store::memory(), Credentials::memory()));
    w.with(|s, tx| {
        s.setup.email = rune::TextEdit::new(demo::GMAIL);
        s.setup_pick(Kind::Google, tx);
    });
    assert!(w.rt.find("get-password").is_some(), "app passwords come first, with nothing set up");
    w.click("use-browser");
    // The first time, Google has to be told about the app.
    assert!(w.rt.find("choose-client").is_some() && w.rt.find("ask-google").is_none());
    w.with(|s, _| s.take_client("{}"));
    assert!(w.rt.state.setup.trouble.is_some());
    w.with(|s, _| s.take_client(r#"{"installed":{"client_id":"1.apps.googleusercontent.com","client_secret":"x"}}"#));
    assert!(w.rt.state.setup.trouble.is_none());
    w.click("ask-google");
    let first = w.rt.state.setup.asking.clone().expect("it waits for the browser");
    w.click("stop-asking");
    assert!(first.load(Ordering::Relaxed) && w.rt.state.setup.asking.is_none());
    w.with(move |s, _| s.google_said(&first, demo::GMAIL, Ok("late".into())));
    assert!(w.rt.state.setup.trying.is_none(), "an answer to a dropped question is ignored");

    let ask = |w: &mut Window, said: Result<String, String>| {
        w.click("ask-google");
        let q = w.rt.state.setup.asking.clone().unwrap();
        w.with(move |s, _| s.google_said(&q, demo::GMAIL, said));
    };
    ask(&mut w, Err("Google said no".into()));
    assert!(w.rt.state.setup.trouble.is_some() && w.rt.state.accounts.is_empty());
    // Another account was chosen in the browser.
    let bad = crate::google::made_up("r-bad", "bad-pass");
    ask(&mut w, Ok(bad.clone()));
    w.sync(&g, &bad);
    assert!(w.rt.state.setup.trouble.as_ref().unwrap().contains("that same account"));
    let good = crate::google::made_up("r-good", "good-pass");
    ask(&mut w, Ok(good.clone()));
    w.sync(&g, &good);
    assert!(!w.rt.state.setting_up() && w.rt.state.mail.len() == 3);
    let a = &w.rt.state.accounts[0];
    assert_eq!(w.rt.state.password_of(a), Some(good));

    // Signing in again starts in the browser, and so does the next account.
    w.with(|s, tx| s.sign_in_again(demo::GMAIL, tx));
    assert!(w.rt.find("ask-google").is_some() && w.rt.find("password").is_none());
    w.with(|s, tx| s.add_account(tx));
    w.with(|s, tx| s.setup_use("other@gmail.com", tx));
    assert!(w.rt.state.setup.asking.is_some(), "and goes straight there");
    w.click("use-password");
    assert!(w.rt.state.setup.asking.is_none());
    assert!(w.rt.find("password").is_some());
}

#[test]
fn setup_says_where_to_get_a_password() {
    let mut w = Window::open(|| App::with(Store::memory(), Credentials::memory()));
    w.click("email");
    w.keys("nonsense\n");
    assert!(w.rt.state.setup.trouble.is_some());
    w.with(|s, tx| s.setup_use("alex@gmail.com", tx));
    assert_eq!(w.rt.state.setup.step, Step::Password(Kind::Google));
    assert!(w.rt.find("get-password").is_some() && w.rt.find("login").is_none());
    w.click("sign-in");
    assert!(w.rt.state.setup.trouble.is_some() && w.rt.state.setup.trying.is_none());
    w.click("back");
    w.with(|s, tx| s.setup_use("alex@icloud.com", tx));
    assert!(w.rt.find("login").is_none(), "an iCloud address signs in as itself");
    w.click("back");
    w.with(|s, tx| s.setup_use("alex@work.test", tx));
    w.with(|s, tx| s.setup_looked_up(0, Some("1 aspmx.l.google.com."), tx));
    assert_eq!(w.rt.state.setup.step, Step::Address, "an old answer is ignored");
    let asked = w.rt.state.setup.asked();
    w.with(|s, tx| s.setup_looked_up(asked, Some("0 mx.elsewhere.test."), tx));
    assert!(w.rt.state.setup.busy, "it looks for that service's servers");
    let asked = w.rt.state.setup.asked();
    w.with(|s, tx| s.found_servers(asked, None, tx));
    assert_eq!(w.rt.state.setup.step, Step::Password(Kind::Other));
    assert!(w.rt.find("imap").is_some(), "it found none, so it asks");
    w.click("back");
    w.with(|s, tx| s.setup_use("alex@firm.test", tx));
    let asked = w.rt.state.setup.asked();
    w.with(|s, tx| s.setup_looked_up(asked, Some("0 firm-test.mail.protection.outlook.com."), tx));
    assert!(w.rt.state.setup.step == Step::Who { elsewhere: true } && w.rt.state.setup.microsoft);
    w.click("pick-apple");
    assert!(w.rt.find("login").is_none() && w.rt.find("password").is_some());
}

#[test]
fn spark_gives_addresses_only() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| s.add_account(tx));
    w.with(|s, _| s.setup_ask_spark());
    let asked = w.rt.state.setup.asked();
    let said = "\nEmail Account: alex@example.test (Access: read-only)\n├── Calendar: x@y.test - read-write (x@y.test:x)\n\nEmail Account: AM@morganhouse.test (Access: read-only)\n";
    w.with(|s, _| s.setup_spark_said(asked, Some(said)));
    assert_eq!(w.rt.state.setup.found.as_ref().unwrap(), &["alex@example.test", "am@morganhouse.test"]);
    w.click("found-am@morganhouse.test");
    assert_eq!(w.rt.state.setup.address(), "am@morganhouse.test");
}

#[test]
fn a_conversation_is_named_for_the_other_person_after_your_reply() {
    let w = Window::open(crate::demo::inbox);
    let row = w.rt.state.rows.iter().find(|r| r.subject.contains("Listing pages")).unwrap();
    assert_eq!((row.count, row.name.as_str()), (2, "Priya Raman"));
}

#[test]
fn tabs_part_the_inbox_and_a_sender_can_be_moved() {
    use crate::tabs::Tab;
    let mut w = Window::open(demo::inbox);
    let all = w.rt.state.rows.len();
    let mut seen = 0;
    for tab in [Tab::People, Tab::Invites, Tab::Rest] {
        w.click(tab.word());
        assert!(w.rt.state.rows.iter().all(|r| r.tab == tab));
        assert!(!w.rt.state.rows.is_empty(), "{tab:?}");
        seen += w.rt.state.rows.len();
    }
    assert_eq!((seen, w.rt.state.tab_counts[3]), (all, all), "everything is in one tab");
    let who = w.rt.state.rows[0].address.clone();
    let before = w.rt.state.rows.len();
    w.with(|s, _| s.place(&who, Tab::People));
    assert!(w.rt.state.rows.len() < before);
    w.click("tab-people");
    assert!(w.rt.state.rows.iter().any(|r| r.address == who));
    assert!(App::kept_tabs(&w.rt.state.store).contains_key(&who));
    // Something opened from elsewhere is never hidden by the tab.
    let news = w.rt.state.mail.iter().find(|m| w.rt.state.tab_of(m) == Tab::Rest).unwrap().thread;
    w.with(|s, tx| s.show(news, tx));
    assert!(w.rt.state.rows.iter().any(|r| r.thread == news));
    // Archiving what's listed leaves the other tabs alone.
    w.click("tab-rest");
    let (listed, had) = (w.rt.state.rows.len(), w.rt.state.tab_counts[3]);
    w.with(|s, tx| s.command("archive-all", tx));
    assert_eq!(w.rt.state.tab_counts[3], had - listed);
}

fn swipe(w: &mut Window, key: &str, steps: &[(f32, f32)]) {
    use rune::{GesturePhase, WheelEvent};
    let (x, y) = w.rt.find(key).unwrap();
    let mut send = |dx, dy, phase| {
        w.rt.wheel_event(WheelEvent::new(dx, dy).at(x, y).precise(true).phase(phase));
        w.frames(1);
    };
    send(0.0, 0.0, GesturePhase::Began);
    for (dx, dy) in steps {
        send(*dx, *dy, GesturePhase::Moved);
    }
    send(0.0, 0.0, GesturePhase::Ended);
    w.frames(3);
}

#[test]
fn two_fingers_across_a_row_show_or_do_things() {
    let mut w = Window::open(demo::inbox);
    let first = w.rt.state.rows[1].key.clone();
    let n = w.rt.state.rows.len();
    swipe(&mut w, &first, &[(-30.0, 2.0), (-40.0, 1.0)]);
    assert!(w.rt.find("slide-delete").is_some() && w.rt.find("slide-snooze").is_some());
    assert_eq!(w.rt.state.rows.len(), n, "a short way only shows them");
    w.click("slide-delete");
    assert_eq!(w.rt.state.rows.len(), n - 1);
    w.keys("z");
    assert_eq!(w.rt.state.rows.len(), n);
    swipe(&mut w, &first, &[(60.0, 0.0), (100.0, 0.0), (90.0, 0.0)]);
    assert_eq!(w.rt.state.rows.len(), n - 1, "a long way archives");
    w.keys("z");
    let first = w.rt.state.rows[1].key.clone();
    swipe(&mut w, &first, &[(1.0, -30.0), (60.0, -30.0), (90.0, 0.0)]);
    assert!(!w.rt.state.is_aslide(), "scrolling that drifts sideways is still scrolling");
    swipe(&mut w, &first, &[(70.0, 0.0)]);
    assert!(w.rt.state.is_aslide());
    w.keys("\u{1b}");
}

/// Right-clicks the way a Mac does, and checks the menu is one a Mac would open.
fn right_click(w: &mut Window, key: &str) -> Vec<String> {
    let (x, y) = w.rt.find(key).unwrap();
    w.rt.secondary_down(x, y);
    w.rt.secondary_up(x, y);
    w.rt.frame(1.0 / 60.0);
    // A Mac shows its own menu. Elsewhere the app draws one.
    let menu = w.rt.popup_menu().cloned().or_else(|| w.rt.state.menu.as_ref().map(|r| r.menu().clone())).expect("no menu opened");
    let mut ids = Default::default();
    assert_eq!(menu.validate(&mut ids), Ok(()));
    let ids = ids.into_iter().collect();
    if w.rt.state.menu.take().is_some() {
        w.with(|_, tx| tx.resolve_popup_menu(None::<&str>));
    } else {
        w.rt.resolve_popup(None).unwrap();
    }
    w.frames(2);
    assert!(w.rt.popup_menu().is_none());
    ids
}

#[test]
fn right_click_opens_a_menu_everywhere() {
    let mut w = Window::open(demo::two);
    for i in 0..5 {
        let key = w.rt.state.rows[i].key.clone();
        assert!(right_click(&mut w, &key).contains(&"delete".to_string()));
    }
    let key = w.rt.state.rows[0].key.clone();
    w.click(&key);
    assert!(right_click(&mut w, "subject").contains(&"reply".to_string()));
    w.with(|s, tx| s.pick_all(tx));
    w.frames(2);
    assert!(right_click(&mut w, &key).contains(&"archive".to_string()));
    w.keys("x");
}

#[test]
fn snoozed_mail_hides_comes_back_on_top_and_wakes_for_an_answer() {
    let g = gmail();
    let mut w = Window::open(signed_in);
    w.sync(&g, PASSWORD);
    let soon = crate::app::now() + 3600;
    w.with(|s, tx| s.show(id(1), tx));
    w.with(|s, tx| s.snooze(id(1), Some(soon), tx));
    assert_eq!(w.subjects(), ["Bigger sale", "Sale"]);
    assert_eq!((w.rt.state.count(None), w.rt.state.snoozed()), (2, 1));
    w.click("snoozed");
    assert_eq!(w.subjects(), ["Plans"]);
    w.with(|s, tx| s.command("inbox", tx));
    // Its time comes.
    w.with(|s, _| {
        s.asleep.insert(id(1), crate::app::now() - 1);
        s.list();
    });
    assert_eq!(w.subjects()[0], "Plans");
    assert!(w.rt.state.rows[0].back);
    assert_eq!(g.lock().unwrap().in_inbox(), [1, 2, 3].into(), "nothing changed at Gmail");
    let times = crate::tidy::later(1_798_498_579);
    assert!(times.len() >= 4 && times.windows(2).all(|t| t[0].1 < t[1].1), "{times:?}");
}

#[test]
fn rules_wait_look_for_words_and_leave_alone_what_was_put_back() {
    let g = gmail();
    let mut w = Window::open(signed_in);
    w.sync(&g, PASSWORD);
    let rule = |r: Rule| Rule { account: demo::GMAIL.into(), ..r };
    let words = rule(Rule { address: "deals@b.test".into(), unless: "buy more".into(), ..Rule::default() });
    w.with(|s, tx| s.edit_rule(words, tx));
    assert!(w.rt.find("save-rule").is_some());
    assert_eq!(w.rt.state.rule_takes(), [id(2)]);
    w.click("save-rule");
    assert_eq!(w.subjects(), ["Bigger sale", "Plans"], "it applies to what's here, except what says to keep it");
    w.keys("z");
    w.sync(&g, PASSWORD);
    assert_eq!(w.subjects().len(), 3, "put back, so left alone");
    // The pretend mail is dated this December. One that waits takes it once it's old enough.
    let old = rule(Rule { says: "noon".into(), days: 1, ..Rule::default() });
    w.with(|s, _| {
        s.store.set_rule(&old).unwrap();
        s.rules = s.store.rules().unwrap();
        let sent = s.mail.iter().find(|m| m.id == id(1)).unwrap().received;
        assert_eq!(s.apply_rules(demo::GMAIL, &[], sent + 80_000), 0);
        assert_eq!(s.apply_rules(demo::GMAIL, &[], sent + 90_000), 1);
        s.refresh();
    });
    assert_eq!(w.subjects(), ["Bigger sale", "Sale"]);
    w.with(|s, tx| s.edit_rule(Rule::default(), tx));
    w.click("save-rule");
    assert!(w.rt.state.rule.trouble.is_some(), "a rule for everything is refused");
}

#[test]
fn unsubscribing_clears_only_that_senders_lists() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| s.show(1003, tx));
    w.click("unsubscribe");
    assert!(w.rt.state.leave.has("deals@stackyard.test"));
    assert_eq!(w.rt.state.mail.len(), 9, "it's gone at once, whenever the list answers");
    w.with(|s, tx| s.left_one("deals@stackyard.test", crate::leave::Went::Done, tx));
    assert!(w.rt.state.leave.left() == 0);
    assert_eq!(w.rt.state.mail.len(), 9);
    w.click("undo");
    assert_eq!(w.rt.state.mail.len(), 13);
}

#[test]
fn a_reply_waits_can_be_called_back_and_goes_only_once() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.show(1001, tx));
    w.keys("a");
    {
        let d = &w.rt.state.writing.as_ref().unwrap().draft;
        assert_eq!((d.to.as_str(), d.from.as_str(), d.subject.as_str()), (demo::GMAIL, demo::GMAIL, "Re: Listing pages for January"));
    }
    assert!(w.rt.state.store.drafts().unwrap().is_empty(), "an empty one isn't kept");
    w.keys("Hello\nthere");
    assert_eq!(w.rt.state.store.drafts().unwrap().len(), 1);
    assert_eq!(&*w.rt.state.writing.as_ref().unwrap().body.text, "Hello\nthere", "keys type here and do nothing else");
    w.with(|s, _| s.writing.as_mut().unwrap().to = rune::TextEdit::new("nobody"));
    w.click("send");
    assert!(w.rt.state.outbox.is_empty() && w.rt.state.writing.as_ref().unwrap().trouble.is_some());
    w.with(|s, _| s.writing.as_mut().unwrap().to = rune::TextEdit::new("Priya <priya@northfork.test>"));
    w.click("send");
    assert_eq!(w.rt.state.outbox.len(), 1);
    assert!(w.rt.state.drafts.is_empty());
    w.click("undo");
    assert!(w.rt.state.outbox.is_empty());
    assert_eq!(&*w.rt.state.writing.as_ref().unwrap().body.text, "Hello\nthere");
    w.click("send");
    let (n, due) = w.rt.state.outbox[0];
    w.with(|s, _| {
        assert_eq!(s.post(due - 1), Some(due), "not before its time");
        // No password is kept in this test, so it can't go, and it comes back saying so.
        assert_eq!(s.post(due), None);
    });
    assert!(w.rt.state.outbox.is_empty());
    assert!(w.rt.state.drafts[0].trouble.contains("Sign in"));
    w.with(|s, _| s.posted(n, Err(crate::smtp::Error::Unsure), Vec::new()));
    assert!(w.rt.state.drafts[0].trouble.contains("may have been sent"));
    w.with(|s, _| s.posted(n, Ok(()), Vec::new()));
    assert!(w.rt.state.drafts.is_empty());
    // One left waiting when Letters closes is a draft again next time.
    w.with(|s, _| {
        let d = crate::compose::Draft { from: demo::GMAIL.into(), ..Default::default() };
        let id = s.store.add_draft(&d).unwrap();
        s.store.set_draft(&crate::compose::Draft { id, ..d }, Some(5)).unwrap();
        s.recover_outbox();
    });
    assert!(w.rt.state.drafts[0].trouble.contains("before this was sent"));
}

#[test]
fn an_agents_draft_waits_for_a_person() {
    let mut w = Window::open(demo::inbox);
    let args = json!({"reply_to": "1", "reply_all": true, "body": "Will do."});
    let said = w.with(|s, tx| crate::agent::call(s, "draft", &args, tx)).unwrap();
    assert_eq!((said["to"].as_str(), said["sent"].as_bool()), (Some("priya@northfork.test"), Some(false)));
    let s = &w.rt.state;
    assert!(s.outbox.is_empty() && s.writing.is_none() && s.drafts.len() == 1);
    let d = &s.drafts[0];
    assert_eq!((d.cc.as_str(), d.answers.as_str()), ("dana@whitlock.test", "1@demo.test"));
    assert!(d.quoted.contains("Priya Raman wrote:\n> Hi Alex,"));
    for bad in [json!({"to": "nobody", "body": "x"}), json!({"reply_to": "99", "body": "x"})] {
        assert!(w.with(|s, tx| crate::agent::call(s, "draft", &bad, tx)).is_err());
    }
    let at = crate::app::now() + 500;
    w.with(|s, tx| crate::agent::call(s, "snooze", &json!({"id": "1", "until": at}), tx)).unwrap();
    assert_eq!(w.rt.state.snoozed(), 1);
}

#[test]
fn an_invitation_can_be_answered_and_called_back() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| s.show(1005, tx));
    w.click("event-yes");
    assert_eq!(w.rt.state.answered("dinner@whitlock.test").as_deref(), Some("Accepted"));
    let (n, _) = w.rt.state.outbox[0];
    let d = w.rt.state.store.draft(n).unwrap();
    assert_eq!((d.to.as_str(), d.subject.as_str()), ("dana@whitlock.test", "Accepted: Dinner with the Whitlocks"));
    assert!(d.calendar.contains("METHOD:REPLY") && d.calendar.contains("PARTSTAT=ACCEPTED") && d.calendar.contains("mailto:alex@example.test"));
    w.click("undo");
    assert!(w.rt.state.outbox.is_empty() && w.rt.state.drafts.is_empty());
    assert_eq!(w.rt.state.answered("dinner@whitlock.test"), None);
}

#[test]
fn changes_to_an_invitation_are_one_conversation() {
    let g = Arc::new(Mutex::new(Gmail::default()));
    for (n, title) in [(1, "Vet at 9"), (2, "Vet at 10")] {
        let ics = format!("BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:v@x\r\nSEQUENCE:{n}\r\nDTSTART:20990101T160000Z\r\nORGANIZER:mailto:d@a.test\r\nSUMMARY:{title}\r\nEND:VEVENT\r\nEND:VCALENDAR");
        let raw = format!("From: Dana <d@a.test>\r\nTo: alex@example.test\r\nSubject: {title}\r\nMIME-Version: 1.0\r\nContent-Type: multipart/alternative; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\n{title}\r\n--b\r\nContent-Type: text/calendar; method=REQUEST\r\n\r\n{ics}\r\n--b--\r\n");
        let mut g = g.lock().unwrap();
        g.deliver(n, "x", "x", "x");
        g.all.get_mut(&n).unwrap().0 = raw;
    }
    let mut w = Window::open(signed_in);
    w.sync(&g, PASSWORD);
    assert_eq!(w.subjects(), ["Vet at 10"]);
    let thread = w.rt.state.rows[0].thread;
    w.with(|s, tx| s.show(thread, tx));
    assert_eq!(w.rt.state.letters.last().unwrap().extra.event.as_ref().unwrap().title, "Vet at 10");
    assert!(w.rt.find("event-yes").is_some());
    w.with(|s, tx| s.archive(&[thread], tx));
    w.sync(&g, PASSWORD);
    assert!(g.lock().unwrap().in_inbox().is_empty(), "both versions went");
}

#[test]
fn a_wider_search_finds_archived_mail_and_can_put_it_back() {
    let (g, c) = (gmail(), cloud());
    let mut w = with_cloud(&c);
    w.sync_cloud(&c);
    g.lock().unwrap().deliver(9, "Priya <priya@a.test>", "Old boat plans", "From last year");
    g.lock().unwrap().inbox.retain(|_, id| *id != 9);
    c.lock().unwrap().put("Archive", ("Message-ID: <z@x>\r\nFrom: Z <z@a.test>\r\nSubject: Boat café\r\n\r\nhi\r\n".into(), true, false));
    w.sync(&g, PASSWORD);
    let look = |w: &mut Window, words: &str| {
        w.with(|s, _| {
            s.search = rune::TextEdit::new(words);
            s.search_everywhere();
            s.everywhere.as_mut().unwrap().waiting = 2;
        });
        w.jobs = vec![Job::Find(words.into())];
        w.sync(&g, PASSWORD);
        w.jobs = vec![Job::Find(words.into())];
        w.sync_cloud(&c);
    };
    look(&mut w, "boat");
    assert_eq!(w.rt.state.everywhere.as_ref().unwrap().waiting, 0);
    let mut found = w.subjects();
    found.sort_unstable();
    assert_eq!(found, ["Boat café", "Old boat plans", "Re: Boat"]);
    let old = w.rt.state.rows.iter().find(|r| r.subject.starts_with("Old")).unwrap().thread;
    w.with(|s, tx| s.show(old, tx));
    assert!(w.rt.find("archive").is_none());
    w.click("to-inbox");
    w.sync(&g, PASSWORD);
    assert!(g.lock().unwrap().in_inbox().contains(&9));
    look(&mut w, "café");
    assert_eq!(w.subjects(), ["Boat café"]);
    assert!(c.lock().unwrap().log.iter().any(|l| l.contains("CHARSET UTF-8") && l.contains("{5}")));
    w.with(|s, _| {
        s.search.clear();
        s.list();
    });
    assert!(w.rt.state.everywhere.is_none());
}

#[test]
fn what_icloud_sends_is_filed_as_sent() {
    let c = cloud();
    c.lock().unwrap().folders.insert("Sent Messages".into(), BTreeMap::new());
    let mut w = with_cloud(&c);
    w.jobs = vec![Job::Keep(b"Subject: Mine\r\n\r\nhi".to_vec())];
    w.sync_cloud(&c);
    assert_eq!(c.lock().unwrap().subjects("Sent Messages"), ["Mine"]);
}

#[test]
fn a_brief_shows_claude_only_recent_mail_and_points_only_at_mail_here() {
    let mut w = Window::open(demo::inbox);
    let shown = w.rt.state.brief_mail(None, crate::app::now());
    assert!(shown.contains("The directory templates") && !shown.contains("Both are quick"), "not one's own");
    assert!(!shown.contains("Final hours"), "lists go by subject alone");
    let item = |id: &str, sender: &str| crate::brief::Item { id: id.into(), sender: sender.into(), text: "x".into() };
    let b = crate::brief::Brief {
        answer: vec![item("1", ""), item("777", "")],
        archive: vec![item("", "deals@stackyard.test"), item("", "evil@z.test")],
        ..Default::default()
    };
    w.with(|s, tx| {
        s.briefed("", Ok(b));
        s.command("brief", tx);
    });
    let b = w.rt.state.brief_of(None).unwrap();
    assert_eq!((b.answer.len(), b.archive.len()), (1, 1));
    assert_eq!(w.rt.state.page, crate::app::Page::Today);
    assert!(w.rt.state.today.waiting.iter().all(|m| m.thread != 1001), "you had the last word there");
}

#[test]
fn each_mailbox_has_its_own_day_and_brief() {
    let mut w = Window::open(demo::two);
    let (one, other) = (w.rt.state.accounts[0].email.clone(), w.rt.state.accounts[1].email.clone());
    let all = w.rt.state.brief_mail(None, crate::app::now());
    let mine = w.rt.state.brief_mail(Some(&one), crate::app::now());
    let theirs = w.rt.state.brief_mail(Some(&other), crate::app::now());
    assert!(all.contains("The directory templates") && mine.contains("The directory templates") && !theirs.contains("The directory templates"));

    w.with(|s, tx| s.command("today", tx));
    let every = w.rt.state.today.waiting.len();
    w.click(&format!("today-{one}"));
    assert_eq!(w.rt.state.today_of.as_deref(), Some(one.as_str()));
    assert!(w.rt.state.today.waiting.iter().all(|m| m.account == one));
    let first = w.rt.state.today.waiting.len();
    w.click(&format!("today-{other}"));
    assert!(w.rt.state.today.waiting.iter().all(|m| m.account == other));
    assert_eq!(first + w.rt.state.today.waiting.len(), every);

    // Clearing from here leaves the other mailbox alone.
    let total = w.rt.state.mail.iter().filter(|m| m.account == one).count();
    w.with(|s, tx| s.start_pass(tx));
    while !w.rt.state.pass_mail().is_empty() {
        assert!(w.rt.state.pass_mail().iter().all(|m| m.account == other));
        w.with(|s, tx| s.pass_does("archive", tx));
    }
    assert_eq!(w.rt.state.mail.iter().filter(|m| m.account == one).count(), total);

    let b = crate::brief::Brief { summary: "Just this one".into(), ..Default::default() };
    let key = one.clone();
    w.with(move |s, _| s.briefed(&key, Ok(b)));
    assert!(w.rt.state.brief_of(None).is_none() && w.rt.state.brief_of(Some(&other)).is_none());
    assert_eq!(w.rt.state.brief_of(Some(&one)).unwrap().summary, "Just this one");
    assert_eq!(App::kept_briefs(&w.rt.state.store).len(), 1, "it's there after a restart");

    // Each morning there's one for all, or one apiece.
    w.with(|s, _| s.store.set_setting("daily brief", "on").unwrap());
    assert_eq!(w.rt.state.morning_briefs(), [""]);
    w.with(|s, _| s.prefs.each_brief = true);
    assert_eq!(w.rt.state.morning_briefs(), [one.clone(), other]);

    // Removing the account goes back to them all.
    w.with(move |s, tx| {
        s.today_of = Some("gone@z.test".into());
        s.command("today", tx);
    });
    assert!(w.rt.state.today_of.is_none());
}

#[test]
fn a_mailbox_does_its_things_from_a_right_click() {
    let mut w = Window::open(demo::two);
    let (one, other) = (w.rt.state.accounts[0].email.clone(), w.rt.state.accounts[1].email.clone());
    let ids = right_click(&mut w, &format!("account-{one}"));
    for id in ["today", "brief", "pass", "read", "junk", "check", "write", "copy", "web", "settings", "again", "remove"] {
        assert!(ids.iter().any(|i| i == id), "{id} in {ids:?}");
    }
    let all = right_click(&mut w, "all-senders");
    assert!(all.iter().any(|i| i == "brief") && !all.iter().any(|i| i == "remove"));

    let e = other.clone();
    w.with(move |s, tx| crate::ui::pick_for_account(s, &e, Some("today"), tx));
    assert_eq!((w.rt.state.page, w.rt.state.today_of.clone()), (crate::app::Page::Today, Some(other.clone())));
    let e = one.clone();
    w.with(move |s, tx| crate::ui::pick_for_account(s, &e, Some("read"), tx));
    assert!(w.rt.state.mail.iter().filter(|m| m.account == one).all(|m| m.seen));
    let e = other.clone();
    w.with(move |s, tx| crate::ui::pick_for_account(s, &e, Some("pass"), tx));
    assert!(w.rt.state.pass_mail().iter().all(|m| m.account == other));
    let e = other.clone();
    w.with(move |s, tx| crate::ui::pick_for_account(s, &e, Some("write"), tx));
    assert_eq!(w.rt.state.page, crate::app::Page::Write);
}

#[test]
fn an_update_shows_what_it_brings_and_the_new_version_what_changed() {
    let mut w = Window::open(demo::two);
    assert!(w.rt.find("update").is_none());
    let r = crate::updates::release(r#"{"tag_name":"v9.0.0","body":"- **Pins:** new","assets":[{"name":"Letters-9.0.0.zip","size":9,"digest":"sha256:0"}]}"#);
    let old = crate::updates::release(r#"{"tag_name":"v0.1.0","body":"","assets":[{"name":"Letters-0.1.0.zip","size":9,"digest":"sha256:0"}]}"#);
    w.with(move |s, tx| s.found_update(false, Ok(old), tx));
    assert!(w.rt.state.updates.ready.is_none(), "an older one isn't an update");
    w.with(move |s, tx| s.found_update(false, Ok(r), tx));
    assert_ne!(w.rt.state.page, crate::app::Page::News, "it doesn't get in the way");
    w.click("update");
    assert_eq!(w.rt.state.page, crate::app::Page::News);
    w.click("put-in-update");
    assert!(w.rt.state.updates.trouble.is_some(), "only an app can be swapped");

    w.with(|s, tx| s.found_update(false, Ok(None), tx));
    assert!(w.rt.state.is_new_version() && w.rt.state.news().iter().any(|c| c.version == "0.19.0"));
    assert!(!w.rt.state.is_new_version(), "said once");
}

#[test]
fn the_brief_from_before_there_were_several_is_kept() {
    let s = Store::memory();
    s.set_setting("brief", r#"{"at": 5, "summary": "Old"}"#).unwrap();
    assert_eq!(App::kept_briefs(&s)[""].summary, "Old");
}

#[test]
fn what_is_pinned_stays_on_top_through_sorting_and_grouping() {
    let mut w = Window::open(demo::inbox);
    let last = w.rt.state.rows.last().unwrap().thread;
    w.with(move |s, _| s.pin(last));
    assert_eq!((w.rt.state.rows[0].thread, w.rt.state.rows[0].pinned), (last, true));
    for by in ["sender", "date", "none"] {
        w.with(move |s, tx| s.arrange_by("group", by, tx));
        assert_eq!(w.rt.state.rows[0].thread, last, "{by}");
        assert!(matches!(w.rt.state.lines[0], crate::groups::Line::Row(0)), "{by}");
        let mut all: Vec<i64> = w.rt.state.rows.iter().map(|r| r.thread).collect();
        let n = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), n, "{by}: none twice");
    }
    w.with(|s, tx| s.arrange_by("order", "oldest", tx));
    assert_eq!(w.rt.state.rows[0].thread, last);
    // Nothing tidies it away, however old it gets.
    w.with(|s, _| {
        s.tidy(crate::app::now() + 400 * 86_400);
    });
    assert!(w.rt.state.mail.iter().any(|m| m.thread == last));
    w.with(move |s, _| s.pin(last));
    assert!(w.rt.state.rows.iter().all(|r| !r.pinned));
}

#[test]
fn a_summary_shows_until_someone_writes_again() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| s.show(1001, tx));
    let n = w.rt.state.letters.len();
    let g = crate::gist::Gist { said: "In short".into(), ..Default::default() };
    w.with(move |s, _| s.got_gist(1001, n, Ok(g)));
    assert!(w.rt.find("the-gist").is_some() && w.rt.find("gist").is_none());
    w.with(|s, _| s.gists.get_mut(&1001).unwrap().messages -= 1);
    assert!(w.rt.find("the-gist").is_none(), "one that's out of date isn't shown");
}

#[test]
fn a_checklist_keeps_what_mail_asks_for_until_it_is_ticked() {
    let mut w = Window::open(demo::changes);
    w.click("list-1");
    assert_eq!(w.rt.state.tasks.len(), 4);
    let t = &w.rt.state.tasks[0];
    assert_eq!((t.title.as_str(), t.shown[0].1.as_str(), t.links.len()), ("Outbound Sedona", "City Guide", 1));
    assert!(t.more.iter().any(|(l, v)| l == "Changes asked for" && v.contains("Sedona")));
    w.click("tick-21");
    assert!(w.rt.state.mail.iter().all(|m| m.id != 21), "ticking archives the mail");
    assert_eq!(w.rt.state.left_on(1), 3);
    assert!(w.rt.state.tasks[3].done);
    w.click("tick-21");
    assert!(w.rt.state.mail.iter().any(|m| m.id == 21) && w.rt.state.left_on(1) == 4);
    // Archiving the mail some other way doesn't lose the work.
    w.with(|s, tx| s.archive(&[1022, 1023], tx));
    w.click("list-1");
    assert_eq!(w.rt.state.left_on(1), 4);
    assert_eq!(w.rt.state.tasks.iter().filter(|t| t.away).count(), 2);
    w.click("task-23");
    w.click("task-off-23");
    assert_eq!(w.rt.state.left_on(1), 3);
    // As one, both for the same listing go together.
    w.click("edit-list");
    w.click("together");
    w.click("save-list");
    let glass = w.rt.state.tasks.iter().find(|t| t.title == "Bang Auto Glass").unwrap();
    assert_eq!(glass.ids, [22, 24]);
    assert_eq!(w.rt.state.left_on(1), 2);
    w.with(|s, _| s.tick(&[22, 24], true));
    assert_eq!(w.rt.state.left_on(1), 1);
    let said = w.with(|s, tx| crate::agent::call(s, "list_checklists", &json!({}), tx)).unwrap();
    assert_eq!(said["checklists"][0]["left"], 1);
}

#[test]
fn a_checklist_is_suggested_from_a_message_and_fed_by_new_mail() {
    let mut w = Window::open(demo::changes);
    let l = w.with(|s, _| s.list_like(22));
    assert_eq!((l.address.as_str(), l.says.as_str(), l.title.as_str()), ("wp@site.test", "City Guide change request", "Listing"));
    w.with(|s, tx| s.edit_list(crate::lists::List::default(), tx));
    w.click("save-list");
    assert!(w.rt.state.list_form.trouble.is_some());

    let g = gmail();
    let mut w = Window::open(signed_in);
    w.with(|s, tx| {
        s.store.set_list(&crate::lists::List { name: "Sales".into(), address: "deals@b.test".into(), ..Default::default() }).unwrap();
        s.lists = s.store.lists().unwrap();
        s.always_archive(&[demo::GMAIL.into()], "deals@b.test", true, tx);
    });
    w.sync(&g, PASSWORD);
    assert_eq!(w.rt.state.left_on(1), 2, "a rule archived the mail, and it still got on the list");
    assert_eq!(w.subjects(), ["Plans"]);
}

#[test]
fn several_conversations_are_picked_and_dealt_with_together() {
    let mut w = Window::open(demo::inbox);
    let key = |w: &Window, i: usize| w.rt.state.rows[i].key.clone();
    let (a, c, e) = (key(&w, 1), key(&w, 3), key(&w, 5));
    w.click(&a);
    assert!(w.rt.state.picked.is_empty() && w.rt.state.open.is_some());
    // Shift takes everything from the open one, and Command adds or drops one.
    w.with(|s, tx| s.pick(&c, How::Through, tx));
    assert_eq!(w.rt.state.picked.len(), 3);
    assert!(w.rt.find("several").is_some() && w.rt.state.open.is_none());
    w.with(|s, tx| s.pick(&e, How::Also, tx));
    w.with(|s, tx| s.pick(&c, How::Also, tx));
    let mut picked: Vec<&String> = w.rt.state.picked_rows().map(|r| &r.key).collect();
    assert_eq!(picked.len(), 3);
    assert!(picked.pop() == Some(&e));
    let gone = w.rt.state.meant();
    w.keys("e");
    assert!(w.rt.state.picked.is_empty() && w.rt.state.mail.iter().all(|m| !gone.contains(&m.thread)));
    w.keys("z");
    assert_eq!(w.rt.state.mail.len(), 13, "one step back for all of them");

    // The keyboard grows and shrinks it.
    let first = key(&w, 0);
    w.click(&first);
    let shift = |w: &mut Window, k: Key| {
        let mut e = KeyEvent::from(k);
        e.mods.shift = true;
        w.rt.key(e);
        w.frames(2);
    };
    shift(&mut w, Key::Down);
    shift(&mut w, Key::Down);
    assert_eq!(w.rt.state.picked.len(), 3);
    shift(&mut w, Key::Up);
    assert_eq!(w.rt.state.picked.len(), 2);
    let threads = w.rt.state.meant();
    w.click("unread-picked");
    assert!(threads.iter().all(|t| w.rt.state.mail.iter().any(|m| m.thread == *t && !m.seen)));
    w.cmd('a');
    assert_eq!(w.rt.state.picked.len(), w.rt.state.rows.len());
    w.click("read-picked");
    assert!(w.rt.state.mail.iter().all(|m| m.seen) && w.rt.state.picked.is_empty());
    w.with(|s, tx| s.pick(&first, How::Also, tx));
    w.with(|s, tx| s.pick(&a, How::Also, tx));
    let (threads, at) = (w.rt.state.meant(), crate::app::now() + 900);
    w.with(|s, tx| s.snooze_all(&threads, Some(at), tx));
    assert_eq!(w.rt.state.snoozed(), 2);
    w.with(|s, tx| s.pick(&e, How::Also, tx));
    w.rt.key(KeyEvent::from(Key::Escape));
    w.frames(2);
    assert!(w.rt.state.picked.is_empty());
}

#[test]
fn a_new_checklist_can_take_in_archived_mail() {
    let mut w = Window::open(demo::changes);
    w.with(|s, tx| {
        s.store.drop_list(1).unwrap();
        s.archive(&[1021, 1022, 1023, 1024], tx);
        s.store.set_list(&crate::lists::List { name: "Late".into(), says: "change request".into(), title: "Listing".into(), ..Default::default() }).unwrap();
        s.lists = s.store.lists().unwrap();
        s.feed_lists();
    });
    w.click("list-1");
    assert!(w.rt.state.tasks.is_empty());
    w.click("add-older");
    assert_eq!(w.rt.state.left_on(1), 4);
    assert!(w.rt.find("add-older").is_none());
}

#[test]
fn delete_moves_to_the_trash_and_can_be_undone() {
    let (g, c) = (gmail(), cloud());
    c.lock().unwrap().folders.insert("Deleted Messages".into(), BTreeMap::new());
    let mut w = with_cloud(&c);
    w.sync_cloud(&c);
    w.sync(&g, PASSWORD);
    w.with(|s, tx| s.show(id(1), tx));
    w.rt.key(KeyEvent::from(Key::Backspace));
    w.frames(2);
    let statement = w.rt.state.rows.iter().find(|r| r.subject == "Statement").unwrap().thread;
    w.with(|s, tx| s.go(&[statement], Change::Trash, tx));
    w.sync(&g, PASSWORD);
    w.sync_cloud(&c);
    assert_eq!(g.lock().unwrap().trash, [1].into());
    assert_eq!(g.lock().unwrap().in_inbox(), [2, 3].into());
    assert_eq!(c.lock().unwrap().subjects("Deleted Messages"), ["Statement"]);
    assert!(!w.subjects().contains(&"Plans"));
    assert!(w.rt.state.store.search("noon", true).unwrap().is_empty(), "a search doesn't find what's deleted");
    w.keys("z");
    w.keys("z");
    w.sync(&g, PASSWORD);
    w.sync_cloud(&c);
    assert!(g.lock().unwrap().trash.is_empty());
    assert_eq!(g.lock().unwrap().in_inbox(), [1, 2, 3].into());
    assert!(c.lock().unwrap().subjects("Deleted Messages").is_empty());
    assert!(c.lock().unwrap().subjects("INBOX").contains(&"Statement"));

    // Archived mail goes to the trash from the archive.
    w.with(|s, tx| s.archive(&[id(2)], tx));
    w.sync(&g, PASSWORD);
    w.with(|s, _| {
        s.search = rune::TextEdit::new("sale");
        s.search_everywhere();
    });
    w.with(|s, tx| s.show(id(2), tx));
    w.click("delete");
    w.sync(&g, PASSWORD);
    assert_eq!(g.lock().unwrap().trash, [2].into());
    // One archived and then deleted before it's sent only goes to the trash.
    w.with(|s, tx| {
        s.search.clear();
        s.list();
        s.archive(&[id(3)], tx);
        s.put(vec![id(3)], Change::Trash, "You");
    });
    assert_eq!(w.rt.state.unsent(demo::GMAIL), 1);
    w.sync(&g, PASSWORD);
    assert_eq!(g.lock().unwrap().trash, [2, 3].into());
}

#[test]
fn suspected_spam_waits_in_a_place_of_its_own() {
    let g = gmail();
    g.lock().unwrap().deliver(7, "PayPal Support <x8841@gmail.com>", "Final warning", "Verify your account now");
    let mut w = Window::open(signed_in);
    w.with(|s, _| s.prefs.junk = "never".into());
    w.sync(&g, PASSWORD);
    assert_eq!(w.subjects().len(), 3);
    assert!(g.lock().unwrap().in_inbox().contains(&7), "nothing moved on the server");
    w.click("suspects");
    assert_eq!(w.subjects(), ["Final warning"]);
    w.with(|s, tx| s.show(id(7), tx));
    w.click("spam");
    w.sync(&g, PASSWORD);
    assert_eq!(g.lock().unwrap().spam, [7].into());
    assert_eq!(w.rt.state.store.seen("all mail"), (1, 0));
    w.keys("z");
    w.sync(&g, PASSWORD);
    assert!(g.lock().unwrap().spam.is_empty() && g.lock().unwrap().in_inbox().contains(&7));
    assert_eq!(w.rt.state.store.seen("all mail"), (0, 0), "and it forgets what it learned");
    g.lock().unwrap().deliver(8, "PayPal Support <x8841@gmail.com>", "Final warning", "Verify your account now");
    w.sync(&g, PASSWORD);
    w.with(|s, tx| s.command("suspects", tx));
    w.with(|s, tx| s.show(id(8), tx));
    w.click("not-spam");
    w.with(|s, tx| s.command("inbox", tx));
    assert!(w.rt.state.mail.iter().any(|m| m.id == id(8)) && w.rt.state.suspects.is_empty());
    assert!(w.rt.state.store.is_trusted("x8841@gmail.com"));
}

#[test]
fn activity_lists_every_move_and_undoes_any_of_them() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| s.archive(&[1003], tx));
    w.with(|s, tx| s.go(&[1005], Change::Trash, tx));
    w.with(|s, tx| crate::agent::call(s, "archive", &json!({"ids": ["11"]}), tx)).unwrap();
    w.with(|s, tx| s.command("activity", tx));
    let all: Vec<(String, Change)> = w.rt.state.activity.iter().map(|l| (l.who.clone(), l.change)).collect();
    assert_eq!(all, [("An agent".into(), Change::Archive), ("You".into(), Change::Trash), ("You".into(), Change::Archive)]);
    w.click("undo-1");
    assert!(w.rt.state.mail.iter().any(|m| m.id == 3) && w.rt.state.activity[2].undone);
    assert_eq!(w.rt.state.mail.len(), 11);
    w.keys("zz");
    assert_eq!(w.rt.state.mail.len(), 13, "Z takes back the other two and not that one again");
}

#[test]
fn a_forwarded_message_waits_for_its_files() {
    let g = gmail();
    let raw = "From: Priya <priya@a.test>\r\nTo: alex@example.test\r\nSubject: Plans\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nSee it\r\n--b\r\nContent-Type: text/csv; name=a.csv\r\nContent-Disposition: attachment; filename=a.csv\r\n\r\n1,2\r\n--b--\r\n";
    g.lock().unwrap().all.get_mut(&1).unwrap().0 = raw.into();
    let mut w = Window::open(signed_in);
    w.sync(&g, PASSWORD);
    w.with(|s, tx| s.show(id(1), tx));
    assert_eq!(w.rt.state.letters[0].attachments, ["a.csv"]);
    w.keys("f");
    w.with(|s, _| s.writing.as_mut().unwrap().to = rune::TextEdit::new("dana@a.test"));
    w.click("send");
    assert!(w.rt.state.outbox.is_empty(), "not before the files are here");
    w.jobs = vec![Job::Whole(id(1), "1".into())];
    w.sync(&g, PASSWORD);
    let files = w.rt.state.writing.as_ref().unwrap().files.clone();
    assert_eq!(std::fs::read(&files[0]).unwrap(), b"1,2");
    w.click("send");
    let d = w.rt.state.store.draft(w.rt.state.outbox[0].0).unwrap();
    assert!(d.subject == "Fwd: Plans" && d.quoted.contains("From: Priya <priya@a.test>") && d.files == files);
    w.with(|s, tx| {
        s.unsend(tx);
        let n = s.writing.as_ref().unwrap().draft.id;
        s.discard(n, tx);
    });
    assert!(!files[0].exists(), "the copy goes when the draft does");
}

#[test]
fn an_answer_in_time_is_not_chased_and_silence_is() {
    let g = gmail();
    let mut w = Window::open(signed_in);
    w.sync(&g, PASSWORD);
    let sent = |n: &str| crate::compose::Draft { from: demo::GMAIL.into(), to: "dana@a.test".into(), subject: "Boat".into(), body: "Coming?".into(), remind: 2, message: n.into(), ..Default::default() };
    let soon = crate::app::now() + 1000;
    w.with(|s, _| {
        s.store.follow("m1@me", &sent("m1@me"), soon).unwrap();
        s.store.follow("m2@me", &sent("m2@me"), crate::app::now() - 5).unwrap();
        s.look_for_unanswered();
    });
    assert_eq!((w.rt.state.unanswered.len(), w.rt.state.next_unanswered), (1, Some(soon)));
    g.lock().unwrap().deliver(9, "Dana <dana@a.test>", "Re: Boat", "Yes");
    let raw = "From: Dana <dana@a.test>\r\nIn-Reply-To: <m1@me>\r\nSubject: Re: Boat\r\n\r\nYes\r\n";
    g.lock().unwrap().all.get_mut(&9).unwrap().0 = raw.into();
    w.sync(&g, PASSWORD);
    assert_eq!(w.rt.state.next_unanswered, None, "she answered the first");
    w.with(|s, tx| s.command("today", tx));
    w.click("again-0");
    let d = &w.rt.state.writing.as_ref().unwrap().draft;
    assert_eq!((d.to.as_str(), d.subject.as_str(), d.answers.as_str()), ("dana@a.test", "Re: Boat", "m2@me"));
    assert!(w.rt.state.unanswered.is_empty());
}

#[test]
fn the_bar_finds_commands_people_and_lists() {
    let mut w = Window::open(demo::changes);
    w.cmd('k');
    w.with(|s, tx| s.open_bar(tx));
    w.keys("list");
    let told: Vec<String> = w.rt.state.hits().iter().map(|h| h.told().0).collect();
    assert!(told.contains(&"Listing changes".to_string()), "{told:?}");
    let at = told.iter().position(|t| t == "Listing changes").unwrap();
    for _ in 0..at {
        w.rt.key(KeyEvent::from(Key::Down));
    }
    w.frames(2);
    w.keys("\n");
    assert_eq!((w.rt.state.page, w.rt.state.list_open), (crate::app::Page::Tasks, 1));
    assert!(w.rt.state.bar.is_none());
    w.with(|s, tx| s.open_bar(tx));
    w.keys("dana");
    let hits = w.rt.state.hits();
    assert!(hits.iter().any(|h| matches!(h, crate::bar::Hit::From(n, _) if n == "Dana Whitlock")));
    let to = hits.iter().position(|h| matches!(h, crate::bar::Hit::To(..))).unwrap();
    w.with(|s, tx| s.take_hit(to, tx));
    assert!(w.rt.state.writing.as_ref().unwrap().to.text.contains("dana@whitlock.test"));
}

#[test]
fn claude_writes_only_into_a_draft_nobody_changed() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| s.show(1001, tx));
    w.keys("r");
    w.keys("say yes");
    w.with(|s, _| {
        s.ghost = true;
        s.written("say yes", Ok("Yes, both by Thursday.\n\nAlex".into()));
    });
    assert_eq!(&*w.rt.state.writing.as_ref().unwrap().body.text, "Yes, both by Thursday.\n\nAlex");
    assert!(w.rt.state.outbox.is_empty(), "it's never sent by itself");
    w.with(|s, _| s.written("say yes", Ok("Late".into())));
    assert!(w.rt.state.writing.as_ref().unwrap().body.text.starts_with("Yes, both"));
    w.with(|s, _| s.got_samples(demo::GMAIL, &["Short one".into(), "Sounds good, see you at noon then.\n\nOn Dec 1, X wrote:\n> hi".into()]));
    assert!(w.rt.state.store.setting("voice alex@example.test").unwrap().contains("see you at noon then."));
}

#[test]
fn errors_from_several_places_are_one_list_that_counts_repeats() {
    let mut w = Window::open(demo::changes);
    w.with(|s, tx| {
        for (n, from, subject) in [(41, "a@look.test", "[Ferry] Exception: Timeout 12"), (42, "a@look.test", "[Ferry] Exception: Timeout 98"), (43, "cron@w.test", "Cron failed on web1")] {
            let m = crate::message::Parsed { name: from.into(), address: from.into(), subject: subject.into(), bulk: true, ..Default::default() };
            let e = crate::imap::Entry { uid: 0, id: n, key: n.to_string(), thread: n, link: String::new(), seen: false };
            s.store.add(demo::GMAIL, &e, crate::app::now() - n, &m, true).unwrap();
        }
        s.refresh();
        s.edit_list(crate::lists::List::default(), tx);
    });
    w.click("alerts");
    w.click("save-list");
    let tasks = &w.rt.state.tasks;
    assert_eq!(tasks.iter().map(|t| t.ids.len()).collect::<Vec<_>>(), [2, 1]);
}

/// A Mac won't open a menu that has two items with one id.
#[test]
fn every_menu_opens_at_any_hour() {
    let start = crate::app::now();
    for hour in 0..24 * 8 {
        for all in [crate::tidy::later(start + hour * 3600), crate::tidy::days_ahead(start + hour * 3600)] {
            let mut times = std::collections::HashSet::new();
            assert!(all.iter().all(|(_, at)| times.insert(*at)), "{hour} hours on");
        }
    }
    assert_eq!(crate::pages::snooze_menu().validate(&mut Default::default()), Ok(()));
    assert_eq!((crate::pages::time_picked("day 86400"), crate::pages::time_picked("86400"), crate::pages::time_picked("all")), (Some(86400), Some(86400), None));
}

/// Puts an invitation in the inbox: its number, what kind it is, its event, and hours until it begins.
fn invited(s: &mut App, id: i64, method: &str, uid: &str, hours: i64, more: &str) {
    let t = rune::LocalTime::at_offset((crate::app::now() + hours * 3600) * 1000, 0);
    let at = format!("{}{:02}{:02}T{:02}{:02}00Z", t.year, t.month, t.day, t.hour, t.minute);
    let ics = format!("BEGIN:VCALENDAR\nMETHOD:{method}\nBEGIN:VEVENT\nUID:{uid}\nDTSTART:{at}\nSUMMARY:{uid}\nORGANIZER:mailto:d@a.test\n{more}END:VEVENT\nEND:VCALENDAR");
    let mut m = crate::message::Parsed { name: "Dana".into(), address: "d@a.test".into(), subject: format!("Invitation: {uid}"), ..Default::default() };
    m.extra.event = crate::event::read(&ics);
    assert!(m.extra.event.is_some());
    let e = crate::imap::Entry { uid: 0, id, key: id.to_string(), thread: id, link: String::new(), seen: false };
    s.store.add(demo::GMAIL, &e, crate::app::now() - 1000 + id, &m, true).unwrap();
}

#[test]
fn old_invitations_clear_out_and_live_ones_stay() {
    let mut w = Window::open(signed_in);
    w.with(|s, _| {
        invited(s, 51, "REQUEST", "past", -72, "");
        invited(s, 52, "REQUEST", "today", -3, "");
        invited(s, 53, "REQUEST", "weekly", -720, "RRULE:FREQ=WEEKLY\n");
        invited(s, 54, "REQUEST", "off", 48, "");
        invited(s, 55, "CANCEL", "off", 48, "");
        // One week called off leaves the rest of the series.
        invited(s, 56, "CANCEL", "weekly", 48, "RECURRENCE-ID:20990101T000000Z\n");
        s.refresh();
        assert_eq!(s.clear_invites(crate::app::now()), 1);
    });
    let here = |w: &Window| {
        let mut ids: Vec<i64> = w.rt.state.mail.iter().map(|m| m.id).collect();
        ids.sort_unstable();
        ids
    };
    assert_eq!(here(&w), [52, 53, 54, 55, 56], "a cancellation nobody has read stays");
    w.with(|s, _| {
        s.mark(&[55, 56], true);
        s.clear_invites(crate::app::now());
    });
    assert_eq!(here(&w), [52, 53]);
    w.with(|s, _| {
        s.activity = s.store.logged().unwrap();
        let n = s.activity.iter().find(|l| l.ids == [51]).unwrap().n;
        s.undo_logged(n);
        s.clear_invites(crate::app::now());
    });
    assert_eq!(here(&w), [51, 52, 53], "what's put back stays");
}

#[test]
fn appointments_are_a_list_with_the_soonest_first() {
    let mut w = Window::open(signed_in);
    w.with(|s, tx| {
        let l = crate::lists::List { name: "Appointments".into(), says: "appointment".into(), invites: true, ..Default::default() };
        s.store.set_list(&l).unwrap();
        s.lists = s.store.lists().unwrap();
        invited(s, 61, "REQUEST", "later", 90, "");
        invited(s, 62, "REQUEST", "sooner", 40, "");
        invited(s, 63, "REQUEST", "sooner", 30, "");
        invited(s, 64, "REQUEST", "gone", -80, "");
        invited(s, 65, "REQUEST", "called off", 60, "");
        invited(s, 66, "CANCEL", "called off", 60, "");
        s.refresh();
        s.feed_lists();
        let n = s.lists[0].n;
        s.open_list(n, tx);
    });
    let told: Vec<(&str, usize)> = w.rt.state.tasks.iter().map(|t| (t.title.as_str(), t.ids.len())).collect();
    assert_eq!(told, [("sooner", 2), ("later", 1)]);
    assert_eq!(w.rt.state.left_on(w.rt.state.lists[0].n), 2);
}

#[test]
fn notifications_are_for_people_trouble_and_bills() {
    let mut w = Window::open(signed_in);
    let now = crate::app::now();
    let mail = |id: i64, address: &str, subject: &str, bulk: bool| crate::store::Mail { id, account: demo::GMAIL.into(), thread: id, name: "N".into(), address: address.into(), to: String::new(), subject: subject.into(), snippet: String::new(), received: now, seen: false, bulk, link: String::new() };
    w.with(|s, _| {
        assert!(s.is_news(&mail(1, "dana@a.test", "Lunch?", false), now));
        assert!(!s.is_news(&mail(2, "shop@a.test", "70% off", true), now));
        assert!(!s.is_news(&mail(3, demo::GMAIL, "Note to self", false), now));
        assert!(s.is_news(&mail(4, "ops@a.test", "Timeout exception 12", true), now));
        assert!(!s.is_news(&mail(5, "ops@a.test", "Timeout exception 98", true), now + 60), "the same trouble again");
        assert!(s.is_news(&mail(6, "ops@a.test", "Timeout exception 99", true), now + 7200));
        s.set_told("people", false);
        assert!(!s.is_news(&mail(7, "dana@a.test", "Lunch?", false), now));
        s.store.set_watched("dana@a.test", true).unwrap();
        s.watched = s.store.watched().unwrap();
        assert!(s.is_news(&mail(8, "dana@a.test", "Lunch?", false), now));
        for (id, days) in [(71, 2), (72, 9)] {
            let d = rune::LocalTime::at((now + days * 86_400) * 1000);
            let body = format!("Amount due: $40.00. Payment due {}/{}/{}.", d.month, d.day, d.year);
            let m = crate::message::Parsed { name: format!("Power {id}"), address: format!("{id}@p.test"), subject: "Your bill is ready".into(), body, bulk: true, ..Default::default() };
            let e = crate::imap::Entry { uid: 0, id, key: id.to_string(), thread: id, link: String::new(), seen: false };
            s.store.add(demo::GMAIL, &e, now, &m, true).unwrap();
        }
        assert_eq!(s.bills_due(now), [(71, "Power 71".into(), "$40.00. Due in 2 days".into())]);
        assert!(s.bills_due(now).is_empty(), "once is enough");
    });
    w.with(|s, tx| s.command("settings", tx));
    w.with(|s, _| s.pane = crate::settings::Pane::Notices);
    w.click("notify-errors");
    assert!(!w.rt.state.is_told("errors"));
}

/// A pretend Bridge: takes one connection in the clear, encrypts it when asked, and then says
/// what it's told to for each line. Returns its port and what it heard.
fn bridge(hello: &'static str, start: &'static str, go: &'static str, says: fn(&str) -> String) -> (u16, std::thread::JoinHandle<Vec<String>>) {
    use std::net::TcpListener;
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = door.local_addr().unwrap().port();
    let heard = std::thread::spawn(move || {
        let (tcp, _) = door.accept().unwrap();
        let mut plain = BufReader::new(tcp);
        write!(plain.get_mut(), "{hello}\r\n").unwrap();
        loop {
            let mut line = String::new();
            plain.read_line(&mut line).unwrap();
            if line.trim_end() == start {
                break;
            }
            write!(plain.get_mut(), "{}", says(line.trim_end())).unwrap();
        }
        write!(plain.get_mut(), "{go}\r\n").unwrap();
        #[allow(deprecated)]
        let provider = rustls::crypto::ring::default_provider();
        let cert = rustls::pki_types::CertificateDer::from(include_bytes!("../assets/test/c.der").to_vec());
        let key = rustls::pki_types::PrivatePkcs8KeyDer::from(include_bytes!("../assets/test/k.der").to_vec());
        let config = rustls::ServerConfig::builder_with_provider(provider.into()).with_safe_default_protocol_versions().unwrap()
            .with_no_client_auth().with_single_cert(vec![cert], key.into()).unwrap();
        let tls = rustls::ServerConnection::new(config.into()).unwrap();
        let mut s = BufReader::new(rustls::StreamOwned::new(tls, plain.into_inner()));
        let mut heard = Vec::new();
        let mut line = String::new();
        while s.read_line(&mut line).unwrap_or(0) > 0 {
            let said = line.trim_end().to_string();
            line.clear();
            let answer = says(&said);
            heard.push(said);
            if !answer.is_empty() {
                s.get_mut().write_all(answer.as_bytes()).unwrap();
                s.get_mut().flush().unwrap();
            }
        }
        heard
    });
    (port, heard)
}

#[test]
fn proton_is_read_and_sent_through_its_bridge() {
    let (port, heard) = bridge("* OK Proton Mail Bridge", "s STARTTLS", "s OK go", |l| {
        let (tag, rest) = l.split_once(' ').unwrap();
        let more = match rest {
            r if r.starts_with("LIST") => "* LIST () \"/\" \"INBOX\"\r\n* LIST (\\Archive) \"/\" \"Archive\"\r\n* LIST (\\Trash) \"/\" \"Trash\"\r\n* LIST (\\Junk) \"/\" \"Spam\"\r\n",
            r if r.starts_with("SELECT") => "* 1 EXISTS\r\n* OK [UIDVALIDITY 7] ok\r\n",
            r if r.contains("X-GM") => return format!("{tag} BAD what\r\n"),
            _ => "",
        };
        format!("{more}{tag} OK done\r\n")
    });
    let mut imap = crate::imap::bridge(port, "alex@pm.me").unwrap();
    imap.login("alex@pm.me", "from bridge").unwrap();
    assert_eq!((imap.archive().unwrap(), imap.trash().unwrap(), imap.junk().unwrap()), ("Archive".into(), "Trash".into(), "Spam".into()));
    assert_eq!(imap.select("INBOX").unwrap().exists, 1);
    drop(imap);
    assert!(heard.join().unwrap()[0].contains("LOGIN \"alex@pm.me\" \"from bridge\""));

    let (port, heard) = bridge("220 hi", "STARTTLS", "220 go", |l| match l {
        l if l.starts_with("EHLO") => "250-here\r\n250 AUTH PLAIN\r\n".into(),
        l if l.starts_with("AUTH") => "235 in\r\n".into(),
        "DATA" => "354 go on\r\n".into(),
        l if l.starts_with("MAIL") || l.starts_with("RCPT") || l == "." => "250 ok\r\n".into(),
        _ => String::new(),
    });
    let letter = crate::smtp::Letter { account: String::new(), from: "alex@pm.me".into(), to: vec!["dana@a.test".into()], raw: b"Subject: Hi\r\n\r\nHello\r\n".to_vec() };
    crate::smtp::bridge(port, "alex@pm.me", "from bridge", &letter).unwrap();
    assert!(heard.join().unwrap().contains(&"Hello".to_string()));
}

#[test]
fn a_proton_address_is_told_about_bridge() {
    let mut w = Window::open(signed_in);
    w.with(|s, tx| s.command("add-account", tx));
    w.keys("alex@proton.me\n");
    assert_eq!(w.rt.state.setup.step, Step::Password(Kind::Proton));
    w.click("password");
    w.keys("from-bridge");
    w.click("sign-in");
    assert_eq!(w.rt.state.setup.trying.as_ref().unwrap().who.login, "alex@proton.me");
}

#[test]
fn a_whole_tab_or_one_sender_is_cleared_at_once() {
    let mut w = Window::open(demo::inbox);
    assert_eq!(crate::ui::clearing(&w.rt.state).validate(&mut Default::default()), Ok(()));
    let n = w.rt.state.rows.len();
    w.click("clear");
    let pick = |w: &mut Window, id: &str| {
        if w.rt.state.menu.take().is_some() {
            let id = id.to_string();
            w.with(move |_, tx| tx.resolve_popup_menu(Some(id.as_str())));
        } else {
            w.rt.resolve_popup(Some(id)).unwrap();
        }
        w.frames(3);
    };
    pick(&mut w, "delete deals@stackyard.test");
    assert_eq!(w.rt.state.rows.len(), n - 4);
    assert!(w.rt.state.rows.iter().all(|r| r.address != "deals@stackyard.test"));
    w.keys("z");
    assert_eq!(w.rt.state.rows.len(), n);
    w.click("tab-rest");
    w.click("clear");
    pick(&mut w, "archive");
    assert!(w.rt.state.rows.is_empty() && w.rt.state.tab_counts[0] > 0, "only this tab");
}

#[test]
fn a_signature_goes_under_the_message_and_can_be_left_out() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| s.command("settings", tx));
    w.with(|s, _| s.pane = crate::settings::Pane::Accounts);
    w.click(&format!("edit-signature {}", demo::GMAIL));
    w.keys("Alex Morgan");
    w.click("save-editing");
    w.with(|s, _| s.peek = false);
    assert_eq!(w.rt.state.signature(demo::GMAIL), "Alex Morgan");
    w.with(|s, tx| s.show(1001, tx));
    w.keys("r");
    w.keys("Done");
    w.with(|s, _| s.save_writing());
    let raw = |w: &Window| {
        let d = crate::compose::Draft { message: "m@x".into(), to: "dana@a.test".into(), ..w.rt.state.writing.as_ref().unwrap().draft.clone() };
        let m = crate::message::read(&w.rt.state.sealed_raw(&d)).unwrap();
        m.body
    };
    let body = raw(&w);
    assert!(body.starts_with("Done\n\nAlex Morgan\n\nOn "), "{body}");
    w.click("unsign");
    assert!(raw(&w).starts_with("Done\n\nOn "));
}

#[test]
fn a_message_set_for_later_waits_survives_and_can_be_stopped() {
    let mut w = Window::open(demo::inbox);
    let at = crate::app::now() + 86_400;
    w.with(|s, tx| s.show(1001, tx));
    w.keys("r");
    w.keys("Later then");
    w.with(|s, tx| s.send_at(Some(at), tx));
    assert_eq!((w.rt.state.scheduled.len(), w.rt.state.drafts.len()), (1, 0));
    // Closing and opening again keeps it waiting, where one mid-send would become a draft.
    w.with(|s, _| {
        s.outbox.clear();
        s.recover_outbox();
        s.notice = None;
    });
    assert_eq!(w.rt.state.outbox, [(w.rt.state.scheduled[0].0.id, at)]);
    w.with(|s, tx| s.archive(&[1005], tx));
    let n = w.rt.state.mail.len();
    w.keys("z");
    assert!(w.rt.state.mail.len() > n && w.rt.state.scheduled.len() == 1, "undo is for the archiving, not for this");
    w.with(|s, _| {
        s.post(at - 10);
    });
    assert_eq!(w.rt.state.outbox.len(), 1);
    let id = w.rt.state.scheduled[0].0.id;
    w.with(|s, tx| s.unschedule(id, tx));
    assert!(w.rt.state.outbox.is_empty() && w.rt.state.scheduled.is_empty());
    assert_eq!(&*w.rt.state.writing.as_ref().unwrap().body.text, "Later then");
}

#[test]
fn a_code_is_shown_copied_and_put_away() {
    let mut w = Window::open(demo::inbox);
    let add = |s: &mut App, id: i64, ago: i64| {
        let m = crate::message::Parsed { name: "Proton".into(), address: "no-reply@p.test".into(), subject: "Verification Code".into(), body: format!("Your code is:\n\n48291{id}"), bulk: true, ..Default::default() };
        let e = crate::imap::Entry { uid: 0, id, key: id.to_string(), thread: id, link: String::new(), seen: false };
        s.store.add(demo::GMAIL, &e, crate::app::now() - ago, &m, true).unwrap();
        s.refresh();
    };
    w.with(|s, _| add(s, 1, 4000));
    assert!(w.rt.find("copy-fresh").is_none(), "an old one isn't offered");
    w.with(|s, _| add(s, 3, 20));
    w.click("copy-fresh");
    assert_eq!(w.copied().as_deref(), Some("482913"));
    assert!(w.rt.find("copy-fresh").is_none(), "and it's put away once used");
    w.with(|s, tx| s.show(1, tx));
    w.click("copy-this-code");
    assert_eq!(w.copied().as_deref(), Some("482911"));
}

#[test]
fn text_is_copied_from_messages_and_from_drawn_pages() {
    use crate::web::{Page, Web, Word};
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| s.show(1001, tx));
    assert!(right_click(&mut w, "subject").contains(&"copy-all".to_string()));
    let id = w.rt.state.letters.last().unwrap().mail.id;
    let word = |x: f32, t: &str| Word(x, 10.0, 60.0, 20.0, t.into(), 1, false);
    w.with(|s, _| {
        let blank = rune::Pixels::from_rgba(680, 100, vec![255; 680 * 100 * 4]);
        s.webs.insert(id, Web::Drawn(Page { dark: false, tiles: vec![(blank, 100.0)], links: Vec::new(), words: vec![word(10.0, "Room"), word(80.0, "4B,"), word(150.0, "noon")], cut: false }));
        s.mark = Some(crate::web::Mark { id, from: 1, to: 0 });
    });
    w.frames(3);
    w.cmd('c');
    assert_eq!(w.copied().as_deref(), Some("Room 4B,"));
    assert!(right_click(&mut w, "subject").contains(&"copy-text".to_string()));
    w.keys("\u{1b}");
}

#[test]
fn an_answer_goes_from_the_address_it_came_to() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| {
        s.show(1001, tx);
        s.store.set_setting(&format!("aliases {}", demo::GMAIL), "info@shop.test me@shop.test").unwrap();
        s.letters.last_mut().unwrap().extra.to = vec!["info@shop.test".into(), "dana@a.test".into()];
        s.reply(true, tx);
    });
    let d = w.rt.state.writing.as_ref().unwrap().draft.clone();
    assert_eq!((d.from.as_str(), d.sender()), (demo::GMAIL, "info@shop.test"));
    assert!(!d.to.contains("info@shop.test") && !d.cc.contains("info@shop.test"));
    w.with(|s, _| s.write_from("me@shop.test"));
    assert_eq!(w.rt.state.writing.as_ref().unwrap().draft.sender(), "me@shop.test");
    w.with(|s, _| s.write_from(demo::GMAIL));
    assert_eq!(w.rt.state.writing.as_ref().unwrap().draft.sender(), demo::GMAIL);
}

#[test]
fn sure_junk_moves_itself_and_can_be_brought_back() {
    let g = gmail();
    g.lock().unwrap().deliver(7, "PayPal Support <x8841@gmail.com>", "Final warning", "Verify your account now");
    g.lock().unwrap().deliver(8, "Netflix <news@odd.test>", "Hello", "Something new");
    let mut w = Window::open(signed_in);
    w.sync(&g, PASSWORD);
    w.sync(&g, PASSWORD);
    assert_eq!(g.lock().unwrap().spam, [7].into(), "only what it's sure of");
    assert_eq!(w.rt.state.junk_count, 1);
    // The service's own filter put one there, which Letters has never seen.
    g.lock().unwrap().deliver(9, "Winner <w@odd.test>", "You won", "Claim it");
    g.lock().unwrap().inbox.retain(|_, i| *i != 9);
    g.lock().unwrap().spam.insert(9);
    w.jobs.push(Job::Junk);
    w.sync(&g, PASSWORD);
    w.click("junk");
    assert_eq!(w.subjects().len(), 2);
    assert!(w.rt.state.mail.iter().all(|m| m.id != id(9)), "it stays out of the inbox");
    // Opening one reads it, here and there, though it's not in the inbox.
    let unread = |w: &Window| w.rt.state.junk.iter().filter(|m| !m.seen).map(|m| m.id).collect::<Vec<_>>();
    assert_eq!(unread(&w).len(), 2);
    w.with(|s, tx| s.show(id(9), tx));
    assert_eq!(unread(&w), [id(7)]);
    w.jobs.push(Job::Junk);
    w.sync(&g, PASSWORD);
    assert!(g.lock().unwrap().all[&9].1 && !g.lock().unwrap().all[&7].1);
    assert_eq!(unread(&w), [id(7)], "and it stays read after the junk folder is looked at again");
    // Read on a phone, it's read here.
    g.lock().unwrap().all.get_mut(&7).unwrap().1 = true;
    w.jobs.push(Job::Junk);
    w.sync(&g, PASSWORD);
    assert!(unread(&w).is_empty());
    w.with(|s, tx| s.show(id(7), tx));
    w.click("not-spam");
    w.sync(&g, PASSWORD);
    assert!(g.lock().unwrap().in_inbox().contains(&7) && g.lock().unwrap().spam == [9].into());
    assert!(w.rt.state.mail.iter().any(|m| m.id == id(7)) && !w.rt.state.suspects.contains_key(&id(7)));
    w.click("empty-junk");
    w.sync(&g, PASSWORD);
    assert_eq!((g.lock().unwrap().trash.clone(), w.rt.state.junk_count), ([9].into(), 0));
    // Emptied elsewhere, it empties here.
    g.lock().unwrap().deliver(10, "PayPal Support <x9@gmail.com>", "Final warning", "Verify your account now");
    w.sync(&g, PASSWORD);
    w.sync(&g, PASSWORD);
    assert_eq!(w.rt.state.junk_count, 1);
    g.lock().unwrap().spam.clear();
    w.jobs.push(Job::Junk);
    w.sync(&g, PASSWORD);
    assert_eq!(w.rt.state.junk_count, 0);
}

#[test]
fn a_sender_called_junk_goes_straight_there_until_allowed() {
    let g = gmail();
    g.lock().unwrap().deliver(7, "Pushy <hi@pushy.test>", "One", "Buy");
    let mut w = Window::open(signed_in);
    w.sync(&g, PASSWORD);
    w.with(|s, tx| s.report_spam(&[id(7)], tx));
    w.sync(&g, PASSWORD);
    g.lock().unwrap().deliver(8, "Pushy <hi@pushy.test>", "Two", "Buy more");
    w.sync(&g, PASSWORD);
    w.sync(&g, PASSWORD);
    assert_eq!(g.lock().unwrap().spam, [7, 8].into());
    // Undoing the filter's move from the activity trusts the sender again.
    w.with(|s, tx| s.command("activity", tx));
    let n = w.rt.state.activity.iter().find(|l| l.who == crate::junk::FILTER).unwrap().n;
    w.with(|s, _| s.undo_logged(n));
    assert!(w.rt.state.blocked.is_empty());
    w.sync(&g, PASSWORD);
    g.lock().unwrap().deliver(9, "Pushy <hi@pushy.test>", "Three", "Buy more");
    w.sync(&g, PASSWORD);
    assert!(g.lock().unwrap().in_inbox().contains(&9) && g.lock().unwrap().in_inbox().contains(&8));
}

fn put(s: &mut App, id: i64, from: &str, subject: &str, ago: i64, bulk: bool) {
    let m = crate::message::Parsed { name: from.into(), address: from.into(), subject: subject.into(), body: "x".into(), bulk, ..Default::default() };
    let e = crate::imap::Entry { uid: 0, id, key: id.to_string(), thread: id, link: String::new(), seen: true };
    s.store.add(demo::GMAIL, &e, crate::app::now() - ago, &m, true).unwrap();
}

#[test]
fn categories_fill_move_and_tidy_themselves() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, _| {
        put(s, 81, "track@ups.com", "Out for delivery", 9 * 86_400, true);
        put(s, 82, "track@ups.com", "Out for delivery", 3600, true);
        put(s, 83, "dana@old.test", "Your package", 90 * 86_400, false);
        put(s, 84, "billing@power.test", "Your bill is ready", 90 * 86_400, true);
        s.refresh();
    });
    use crate::sorts::Sort;
    w.with(|s, tx| s.show_sort(Sort::Deliveries, tx));
    assert_eq!(w.rt.state.rows.len(), 2);
    w.with(|s, _| assert_eq!(s.tidy(crate::app::now()), 1));
    let here = |w: &Window, id: i64| w.rt.state.mail.iter().any(|m| m.id == id);
    assert!(!here(&w, 81) && here(&w, 82) && here(&w, 83) && here(&w, 84), "people's mail and what's kept stay");
    // What's put back isn't tidied twice.
    w.with(|s, _| {
        s.unarchive(&[81]);
        assert_eq!(s.tidy(crate::app::now()), 0);
        s.sort_sender("billing@power.test", Some(Sort::Orders));
    });
    assert!(w.rt.state.mail.iter().all(|m| m.address != "billing@power.test" || w.rt.state.sort_of(m) == Some(Sort::Orders)));
    assert_eq!(w.rt.state.store.misses().unwrap()[0]["is"], "Orders");
    let menu = crate::ui::thread_menu(&w.rt.state, 84, demo::GMAIL, "billing@power.test", "Power", rune::PopupMenu::new());
    menu.validate(&mut Default::default()).unwrap();
    w.with(|s, tx| s.command("settings", tx));
    w.with(|s, _| s.pane = crate::settings::Pane::Sorting);
    choose(&mut w, "stays-orders", "30");
    w.with(|s, _| assert_eq!(s.tidy(crate::app::now()), 1));
}

#[test]
fn a_used_code_archives_its_email_and_old_ones_can_go_too() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| {
        put(s, 91, "no-reply@site.test", "482913 is your verification code", 60, true);
        put(s, 92, "no-reply@site.test", "482914 is your verification code", 2 * 86_400, true);
        s.refresh();
        s.copy_code(91, "482913", tx);
        assert!(s.mail.iter().all(|m| m.id != 91) && s.mail.iter().any(|m| m.id == 92));
        assert_eq!(s.clear_codes(crate::app::now()), 0);
        s.prefer(|p| p.codes = "day".into(), tx);
        assert_eq!(s.clear_codes(crate::app::now()), 1);
        s.prefer(|p| p.codes = "never".into(), tx);
        put(s, 93, "no-reply@site.test", "482915 is your verification code", 60, true);
        s.refresh();
        s.copy_code(93, "482915", tx);
        assert!(s.mail.iter().any(|m| m.id == 93));
    });
}

/// Picks from a setting that opens as a list.
fn choose(w: &mut Window, key: &str, value: &str) {
    let k = key.to_string();
    w.with(move |_, tx| tx.scroll_into_view(k));
    w.frames(40);
    w.click(key);
    let id = format!("={value}");
    if w.rt.state.menu.take().is_some() {
        w.with(move |_, tx| tx.resolve_popup_menu(Some(id.as_str())));
    } else {
        w.rt.resolve_popup(Some(&id)).unwrap();
    }
    w.frames(3);
}

#[test]
fn a_setting_is_found_and_changed_where_its_found() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| {
        s.command("settings", tx);
        s.setting_find = rune::TextEdit::new("designed darken");
    });
    let was = w.rt.state.prefs.dark_mail;
    w.click("dark-mail");
    assert_ne!(w.rt.state.prefs.dark_mail, was);
    assert!(w.rt.find("folds").is_none());
    w.with(|s, _| s.setting_find = rune::TextEdit::new("xyzzy"));
    assert!(w.rt.find("setting-none").is_some());
    w.click("pane-junk");
    assert!(w.rt.state.setting_find.text.is_empty() && w.rt.find("gate").is_some());
}

#[test]
fn the_wheel_does_what_the_pointer_goes_toward() {
    let mut w = Window::open(demo::inbox);
    let row = w.rt.state.rows[1].clone();
    let there = |w: &Window, t: i64| w.rt.state.rows.iter().any(|r| r.thread == t);
    let (x, y) = w.rt.find(&row.key).unwrap();
    // W opens it on what's pointed at, and W again picks.
    w.rt.pointer_move(x, y);
    w.frames(2);
    w.keys("w");
    let at = w.rt.state.wheel.as_ref().expect("it opened").at;
    assert!(w.rt.find("wheel").is_some());
    w.rt.pointer_move(at.0 + 90.0, at.1 + 5.0);
    w.frames(2);
    assert_eq!(w.rt.state.wheel.as_ref().unwrap().hot, Some(2));
    w.keys("w");
    assert!(w.rt.state.wheel.is_none() && !there(&w, row.thread), "to the right archives");
    w.with(|s, tx| s.undo(tx));
    assert!(there(&w, row.thread));
    // Held down, moved and let go.
    let (x, y) = w.rt.find(&row.key).unwrap();
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    w.frames(30);
    let at = w.rt.state.wheel.as_ref().expect("holding opens it").at;
    let _ = at;
    w.rt.pointer_move(x - 90.0, y);
    w.frames(2);
    assert_eq!(w.rt.state.wheel.as_ref().unwrap().hot, Some(6));
    w.rt.pointer_up(x - 90.0, y);
    w.frames(3);
    assert!(w.rt.state.wheel.is_none() && !there(&w, row.thread), "to the left deletes");
    assert_ne!(w.rt.state.open, Some(row.thread), "holding isn't a click");
    // Nothing happens from the middle, or on Esc.
    let row = w.rt.state.rows[0].clone();
    w.with(|s, tx| s.open_wheel(row.thread, (500.0, 400.0), false, tx));
    w.rt.pointer_move(505.0, 402.0);
    w.with(|s, tx| s.wheel_does(tx));
    assert!(there(&w, row.thread));
    w.with(|s, tx| s.open_wheel(row.thread, (500.0, 400.0), false, tx));
    w.rt.key(KeyEvent::from(Key::Escape));
    w.frames(2);
    assert!(w.rt.state.wheel.is_none() && there(&w, row.thread));
}

#[test]
fn everything_new_can_be_tried_and_nothing_is_lost_by_it() {
    let all = crate::updates::changes(include_str!("../CHANGELOG.md"));
    for id in all.iter().flat_map(|c| &c.items).filter_map(|i| i.2.clone()) {
        let mut w = Window::open(demo::newsletters);
        let was: Vec<(i64, bool)> = w.rt.state.mail.iter().map(|m| (m.id, m.seen)).collect();
        w.with(|s, tx| s.try_out(&id, tx));
        w.frames(3);
        assert_eq!(was, w.rt.state.mail.iter().map(|m| (m.id, m.seen)).collect::<Vec<_>>(), "{id}");
    }
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| s.open_news(tx));
    w.click(&format!("try-{}-0", crate::updates::VERSION));
    assert!(w.rt.state.page != crate::app::Page::News);
}

#[test]
fn settings_are_kept_and_do_what_they_say() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| s.command("settings", tx));
    for pane in ["general", "look", "accounts", "reading", "writing", "notices", "sorting", "junk", "tidying", "privacy", "claude", "keys"] {
        w.click(&format!("pane-{pane}"));
    }
    w.click("pane-look");
    w.click("theme-dark");
    w.click("pane-general");
    w.click("counts-all");
    w.click("pane-reading");
    choose(&mut w, "after", "list");
    choose(&mut w, "right", "snooze");
    choose(&mut w, "left", "nothing");
    w.click("pane-writing");
    choose(&mut w, "wait", "30");
    choose(&mut w, "remind", "4");
    let p = crate::prefs::Prefs::read(&w.rt.state.store);
    assert_eq!((p.theme.as_str(), p.right.as_str(), p.wait, p.remind), ("dark", "snooze", 30, 4));
    assert_eq!(p, w.rt.state.prefs);
    let s = &w.rt.state;
    assert_eq!((s.slides(true), s.slides(false)), (("snooze", "archive"), ("delete", "snooze")));
    assert_eq!((s.long_swipe(true).as_deref(), s.long_swipe(false)), (Some("snooze"), None));
    let all = s.shown_in_menu_bar();
    assert!(all.count > 0 && all.newest.len() <= 6);
    let quiet = crate::prefs::Prefs { quiet: true, ..Default::default() };
    assert!(quiet.hushed(23) && quiet.hushed(3) && !quiet.hushed(7));
    // Settings kept by an older or newer Letters still read.
    let kept: crate::prefs::Prefs = serde_json::from_str(r#"{"wait":20,"unheard_of":1}"#).unwrap();
    assert_eq!((kept.wait, kept.right.as_str()), (20, "archive"));
    w.with(|s, tx| {
        s.peek = false;
        s.show(1001, tx);
        s.command("archive", tx);
        assert!(s.open.is_none(), "it goes back to the list");
    });
}

#[test]
fn keys_act_on_the_conversation_being_pointed_at() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| s.turn_tab(crate::tabs::Tab::All, tx));
    w.with(|s, tx| s.show(1001, tx));
    let to = |w: &mut Window, i: usize| {
        let key = w.rt.state.rows[i].key.clone();
        // The middle of the row, going by where a click on it lands.
        let (x, y) = w.rt.find(&key).unwrap();
        w.rt.pointer_move(x, y);
        w.frames(3);
        w.rt.state.rows[i].thread
    };
    let (t, next) = (w.rt.state.rows[1].thread, w.rt.state.rows[2].thread);
    assert_eq!(to(&mut w, 1), t);
    assert!(w.rt.state.aims_at(&crate::aim::Target::Row(t)) && w.rt.find("offer-delete").is_none());
    w.with(|s, _| s.rest_now());
    w.frames(1);
    assert!(w.rt.find("offer-delete").is_some());
    w.rt.key(KeyEvent::from(Key::Backspace));
    w.frames(3);
    assert!(w.rt.state.mail.iter().all(|m| m.thread != t));
    assert_eq!(w.rt.state.open, Some(1001), "what's open stays open");
    // The next one slides under a mouse at rest, ready for the same key.
    assert!(w.rt.state.aims_at(&crate::aim::Target::Row(next)));
    w.keys("e");
    assert!(w.rt.state.mail.iter().all(|m| m.thread != next));
    // Going through the list by keys hands the keys back to the open one.
    w.keys("j");
    let open = w.rt.state.open.unwrap();
    assert!(w.rt.find("offer-delete").is_none());
    w.keys("e");
    assert!(w.rt.state.mail.iter().all(|m| m.thread != open));
    let t = to(&mut w, 1);
    let was = w.rt.state.rows[1].unread;
    w.keys("u");
    assert_ne!(w.rt.state.rows.iter().find(|r| r.thread == t).unwrap().unread, was);
    w.with(|s, tx| s.prefer(|p| p.points = false, tx));
    assert!(w.rt.find("offer-delete").is_none());
}

#[test]
fn the_list_is_grouped_and_sorted_inside_and_groups_are_dealt_with_whole() {
    use crate::groups::Line;
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| {
        s.turn_tab(crate::tabs::Tab::All, tx);
        for (id, from, subject, ago) in [(301, "a@shop.test", "Zebra sale 20% off", 60), (302, "a@shop.test", "Your order has shipped", 120), (303, "a@shop.test", "Apple sale 10% off", 180), (304, "b@bank.test", "Your statement", 90)] {
            put(s, id, from, subject, ago, true);
        }
        s.refresh();
    });
    let n = w.rt.state.rows.len();
    w.keys("g");
    let heads = |w: &Window| -> Vec<(String, usize)> {
        w.rt.state.lines.iter().filter_map(|l| if let Line::Group(g) = l { Some((g.key.clone(), g.threads.len())) } else { None }).collect()
    };
    assert_eq!(heads(&w)[0], ("g:a@shop.test".to_string(), 3), "the newest group is first");
    assert_eq!(w.rt.state.rows.len(), n);
    assert_eq!(w.rt.state.lines.len(), n + heads(&w).len());
    let first = |w: &Window, n: usize| -> Vec<String> { w.rt.state.rows[..n].iter().map(|r| r.subject.clone()).collect() };
    w.with(|s, tx| s.arrange_by("order", "subject", tx));
    assert_eq!(first(&w, 3), ["Apple sale 10% off", "Your order has shipped", "Zebra sale 20% off"]);
    w.with(|s, tx| s.arrange_by("inner", "category", tx));
    let inside: Vec<_> = heads(&w).into_iter().filter(|(k, _)| k.starts_with("g:a@shop.test/")).collect();
    assert_eq!(inside, [("g:a@shop.test/Updates".to_string(), 2)], "the one delivery needs no heading");
    for (by, order) in [("company", "most"), ("category", "name"), ("day", "newest"), ("account", "newest"), ("sender", "name")] {
        w.with(|s, tx| {
            s.arrange_by("group", by, tx);
            s.arrange_by("groups", order, tx);
        });
        assert_eq!(w.rt.state.rows.len(), n, "{by}");
        crate::groups::menu(w.rt.state.layout()).validate(&mut Default::default()).unwrap();
    }
    // A shut group is stepped over, and still dealt with whole.
    w.with(|s, tx| s.arrange_by("groups", "newest", tx));
    w.click("g:a@shop.test");
    assert_eq!(w.rt.state.hidden.len(), 3);
    w.keys("j");
    assert!(!w.rt.state.hidden.contains(&w.rt.state.open.unwrap()));
    let (x, y) = w.rt.find("g:a@shop.test").unwrap();
    w.rt.pointer_move(x, y);
    w.frames(3);
    w.keys("e");
    assert_eq!(w.rt.state.rows.len(), n - 3);
    w.keys("z");
    assert_eq!(w.rt.state.rows.len(), n);
    w.with(|s, tx| s.fold_all(true, tx));
    assert!(w.rt.state.lines.iter().all(|l| match l { Line::Group(_) | Line::More(..) => true, Line::Row(i) => !w.rt.state.rows[*i].under.sender }), "only senders with one message show");
    w.with(|s, tx| s.command("group", tx));
    assert_eq!(w.rt.state.lines.len(), n);
}

#[test]
fn the_inbox_is_in_sections_and_junk_in_folders() {
    use crate::{groups::Line, mess::{Kind, Mess}, sorts::Sort};
    let mut w = Window::open(demo::inbox);
    let heads = |w: &Window| -> Vec<Kind> { w.rt.state.lines.iter().filter_map(|l| if let Line::Group(g) = l { g.kind } else { None }).collect() };
    w.with(|s, tx| {
        crate::mess::begin(&s.store);
        s.read_choices();
        for i in 0..7 {
            put(s, 400 + i, &format!("no-reply@shop{i}.test"), "Your bill is ready", 60 + i, false);
        }
        s.refresh();
        s.turn_tab(crate::tabs::Tab::All, tx);
    });
    let n = w.rt.state.rows.len();
    let all = heads(&w);
    assert_eq!(all[0], Kind::People);
    assert!(all.windows(2).all(|k| k[0].rank() < k[1].rank()), "{all:?}");
    // What's only selling begins shut. A long section shows a few, and the rest when asked.
    let of = |w: &Window, key: &str| w.rt.state.group_of(key).cloned().unwrap();
    assert!(of(&w, "g:Offers").folded && !of(&w, "g:Bills").folded);
    let more = |w: &Window| w.rt.state.lines.iter().find_map(|l| if let Line::More(k, n) = l { (k == "g:Bills").then_some(*n) } else { None });
    let extra = of(&w, "g:Bills").threads.len() - Kind::Sort(Sort::Bills).most();
    assert_eq!(more(&w), Some(extra));
    w.with(|s, _| s.show_more("g:Bills"));
    assert_eq!((more(&w), w.rt.state.rows.len()), (Some(0), n), "every one is still there");
    // How they were left is kept.
    w.with(|s, _| s.fold("g:Offers"));
    assert!(!of(&w, "g:Offers").folded && App::kept_folds(&w.rt.state.store).contains("g:Offers"));
    w.with(|s, tx| s.fold_all(false, tx));
    assert!(w.rt.state.lines.iter().all(|l| !matches!(l, Line::Group(g) if g.folded && !g.inside)));
    // People alone are by day, and a search is in the order that fits best.
    w.with(|s, tx| s.turn_tab(crate::tabs::Tab::People, tx));
    assert!(heads(&w).is_empty() && w.rt.state.lines.iter().any(|l| matches!(l, Line::Group(_))));
    // Doing it again changes nothing that's been chosen since.
    w.with(|s, tx| {
        s.turn_tab(crate::tabs::Tab::All, tx);
        s.arrange_by("group", "none", tx);
        crate::mess::begin(&s.store);
        s.read_choices();
        assert_eq!(s.prefs.layout.group, "none");
        s.arrange_by("group", "sections", tx);
    });
    // Junk has folders. Deleting all of one leaves the others.
    w.with(|s, tx| {
        for (id, from, subject) in [(501, "a@x.test", "Final warning"), (502, "b@x.test", "You have won"), (503, "c@x.test", "First page of search"), (504, "d@x.test", "Hello")] {
            put(s, id, from, subject, 60, false);
        }
        s.change(&[501, 502, 503, 504], crate::store::Change::Junk);
        s.refresh();
        s.open_junk(tx);
    });
    assert_eq!((w.rt.state.mess_counts, heads(&w)), ([2, 0, 0, 0, 1, 0, 0, 1], vec![Kind::Mess(Mess::Scams), Kind::Mess(Mess::Selling), Kind::Mess(Mess::Rest)]));
    w.with(|s, tx| s.open_mess(Some(Mess::Scams), tx));
    assert_eq!(w.rt.state.rows.len(), 2);
    w.with(|s, tx| s.ask_to_empty(tx));
    assert_eq!((w.rt.state.mess_counts, w.rt.state.junk.len()), ([0, 0, 0, 0, 1, 0, 0, 1], 2));
    w.with(|s, tx| {
        s.open_mess(None, tx);
        let t = s.junk.iter().find(|m| m.address == "d@x.test").unwrap().thread;
        s.put_mess(&[t], Mess::Dating);
    });
    assert_eq!(w.rt.state.mess_counts, [0, 1, 0, 0, 1, 0, 0, 0]);
}

#[test]
fn everything_else_groups_itself_and_one_message_needs_no_heading() {
    use crate::groups::Line;
    let mut w = Window::open(demo::inbox);
    w.with(|s, _| {
        put(s, 301, "a@shop.test", "Zebra sale 20% off", 60, true);
        put(s, 302, "a@shop.test", "Apple sale 20% off", 70, true);
        put(s, 303, "no-reply@one.test", "Your itinerary to Denver", 80, false);
        s.refresh();
    });
    w.click("tab-rest");
    let s = &w.rt.state;
    let head = |k: &str| s.lines.iter().any(|l| matches!(l, Line::Group(g) if g.key == k));
    assert!(head("g:Newsletters") || head("g:Offers") || head("g:Updates"));
    assert!(!head("g:Travel") && s.rows.iter().any(|r| r.thread == 303 && !r.under.category), "a machine's mail isn't a person's, and one alone has no heading");
    // Its arrangement is its own.
    w.keys("g");
    assert_eq!((w.rt.state.prefs.rest.group.as_str(), w.rt.state.prefs.layout.group.as_str()), ("sender", "none"));
    // What 0.15 kept still counts.
    w.with(|s, _| s.store.set_setting("prefs", r#"{"group":"company","order":"oldest"}"#).unwrap());
    let p = crate::prefs::Prefs::read(&w.rt.state.store);
    assert_eq!((p.layout.group.as_str(), p.layout.order.as_str(), p.rest.group.as_str()), ("company", "oldest", "category"));
}

#[test]
fn today_gathers_what_needs_someone() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| {
        put(s, 600, "sam@people.test", "Saturday", 120, false);
        put(s, 599, "office@water.test", "Your December bill is ready", 120, false);
        let d = rune::LocalTime::at((crate::app::now() + 2 * 86_400) * 1000);
        let m = crate::message::Parsed { name: "Power".into(), address: "billing@power.test".into(), subject: "Your bill is ready".into(), body: format!("Amount due: $40.00. Payment due {}/{}/{}.", d.month, d.day, d.year), bulk: true, ..Default::default() };
        let e = crate::imap::Entry { uid: 0, id: 601, key: "601".into(), thread: 601, link: String::new(), seen: true };
        s.store.add(demo::GMAIL, &e, crate::app::now(), &m, true).unwrap();
        put(s, 602, "alerts@flare.test", "[a] QueryException 1", 60, true);
        put(s, 603, "alerts@flare.test", "[a] QueryException 2", 90, true);
        s.refresh();
        s.command("today", tx);
    });
    let d = w.rt.state.today.clone();
    assert!(d.waiting.iter().all(|m| !m.bulk && !m.subject.contains("bill")) && !d.waiting.is_empty());
    let bill = d.soon.iter().find(|s| s.bill).unwrap();
    assert_eq!((bill.title.as_str(), bill.about.as_str(), bill.days), ("Power", "$40.00", 2));
    assert_eq!((d.trouble.len(), d.trouble[0].1), (1, 2), "the same error is one line");
    // Answering takes someone off it.
    let n = d.waiting.len();
    let first = d.waiting[0].id;
    w.with(|s, _| {
        let id = s.store.extra(first).message_id;
        if id.is_empty() {
            let m = crate::message::Parsed { address: "x@people.test".into(), extra: crate::message::Extra { message_id: "q@x".into(), ..Default::default() }, ..Default::default() };
            let e = crate::imap::Entry { uid: 0, id: 604, key: "604".into(), thread: 604, link: String::new(), seen: false };
            s.store.add(demo::GMAIL, &e, crate::app::now(), &m, true).unwrap();
            s.refresh();
            assert_eq!(s.today.waiting.len() + s.today.more, n + d.more + 1);
            s.store.set_answered("q@x").unwrap();
        } else {
            s.store.set_answered(&id).unwrap();
        }
        s.refresh();
        assert!(s.today.waiting.len() + s.today.more <= n + d.more);
    });
    w.click("waiting-0");
    assert_eq!(w.rt.state.page, crate::app::Page::Read);
    assert!(w.rt.state.open.is_some());
    w.keys("t");
    assert_eq!(w.rt.state.page, crate::app::Page::Today);
}

#[test]
fn the_inbox_is_cleared_a_sender_at_a_time_and_any_step_goes_back() {
    let mut w = Window::open(demo::inbox);
    let all = w.rt.state.mail.len();
    w.keys("p");
    let who = w.rt.state.pass.who.clone();
    assert_eq!(who[0], "deals@stackyard.test", "whoever has the most goes first");
    let of = |w: &Window, a: &str| w.rt.state.mail.iter().filter(|m| m.address == a).count();
    let had = of(&w, &who[0]);
    w.keys("\n");
    assert!(w.rt.state.pass.peek);
    w.keys("a");
    assert_eq!((of(&w, &who[0]), w.rt.state.pass.at), (0, 1));
    assert!(w.rt.state.is_ruled(demo::GMAIL, &who[0]));
    w.keys("z");
    assert_eq!((of(&w, &who[0]), w.rt.state.pass.at), (had, 0));
    assert!(!w.rt.state.is_ruled(demo::GMAIL, &who[0]), "the rule goes too");
    w.keys("d");
    w.keys("k");
    w.keys("n");
    assert_eq!(w.rt.state.pass.at, 3);
    w.keys("zzz");
    assert_eq!((w.rt.state.pass.at, w.rt.state.mail.len()), (0, all));
    w.keys("k");
    w.keys("n");
    let skipped = who[1].clone();
    w.rt.key(KeyEvent::from(Key::Escape));
    w.frames(2);
    assert_eq!(w.rt.state.page, crate::app::Page::Today);
    w.keys("p");
    assert!(!w.rt.state.pass.who.contains(&skipped) && w.rt.state.pass.who.contains(&who[0]));
    for _ in 0..w.rt.state.pass.who.len() {
        w.click("way-archive");
    }
    assert!(w.rt.find("pass-over").is_some());
    w.click("pass-done");
}

#[test]
fn headers_come_from_the_server_and_are_kept() {
    let g = gmail();
    let mut w = Window::open(signed_in);
    w.sync(&g, PASSWORD);
    w.with(|s, tx| s.show(id(1), tx));
    w.keys("h");
    assert!(w.rt.state.heads.as_ref().is_some_and(|h| h.raw.is_none()));
    w.jobs = vec![Job::Head(id(1), "1".into())];
    w.sync(&g, PASSWORD);
    let raw = w.rt.state.heads.as_ref().unwrap().raw.clone().unwrap();
    assert!(raw.starts_with("From:") && !raw.contains("\r\n\r\n"), "{raw}");
    assert_eq!(w.rt.state.store.heads(id(1)), Some(raw));
    w.click("close-headers");
    assert!(w.rt.state.heads.is_none());
    let all = crate::wire::all();
    assert!(all.iter().any(|e| e.account == demo::GMAIL && e.what == "Signing in" && !e.line.contains(PASSWORD)));
    assert!(all.iter().any(|e| e.what == "Getting headers"));
}

#[test]
fn a_backup_holds_what_someone_chose_and_brings_it_back() {
    let mut w = Window::open(demo::inbox);
    let dir = std::env::temp_dir().join(format!("letters-backup-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    w.with(|s, tx| {
        s.always_archive(&[demo::GMAIL.into()], "deals@stackyard.test", true, tx);
        s.prefer(|p| p.wait = 30, tx);
        let day = |n: i64| 1_798_000_000 + n * 86_400;
        let first = s.back_up(&dir, day(0)).unwrap();
        for n in 1..20 {
            s.back_up(&dir, day(n)).unwrap();
        }
        let kept = crate::backup::list(&dir);
        assert!(kept.len() == 14 && !kept.contains(&first));
        let text = std::fs::read_to_string(&kept[0]).unwrap();
        assert!(text.contains("deals@stackyard.test") && !text.contains("Final hours"), "no mail in it");
        s.always_archive(&[demo::GMAIL.into()], "deals@stackyard.test", false, tx);
        s.prefer(|p| p.wait = 5, tx);
        let mail = s.mail.len();
        s.restore(&kept[0]).unwrap();
        assert_eq!((s.rules.len(), s.prefs.wait, s.mail.len()), (1, 30, mail));
        assert!(dir.join("before-restore.json").exists());
        std::fs::write(&kept[1], "{}").unwrap();
        assert!(s.restore(&kept[1]).is_err() && s.rules.len() == 1, "a bad one changes nothing");
    });
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn what_was_put_right_is_noted_and_learned_from() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, _| {
        put(s, 81, "track@ups.com", "Out for delivery", 9 * 86_400, true);
        s.refresh();
        assert_eq!(s.tidy(crate::app::now()), 1);
        s.unarchive(&[81]);
        put(s, 82, "track@ups.com", "Out for delivery", 9 * 86_400, true);
        s.refresh();
        assert_eq!(s.tidy(crate::app::now()), 0, "that sender's mail stays from now on");
        let m = &s.store.misses().unwrap()[0];
        assert_eq!((m["kind"].as_str(), m["was"].as_str()), (Some("moved"), Some("Tidying up")));
    });
}

/// Run by hand: `cargo test --release -- --ignored huge --nocapture`.
#[test]
#[ignore = "takes a while"]
fn a_huge_mailbox_stays_quick() {
    let mut s = demo::inbox();
    s.store.together(|st| {
        for i in 0..50_000_i64 {
            let bulk = i % 4 != 0;
            let m = crate::message::Parsed { name: format!("Sender {}", i % 900), address: format!("s{}@d{}.test", i % 900, i % 300), subject: format!("Subject {i} order shipped"), body: "Words that go on for a while. ".repeat(40), bulk, ..Default::default() };
            let e = crate::imap::Entry { uid: 0, id: 10_000 + i, key: i.to_string(), thread: 10_000 + i, link: String::new(), seen: i % 3 == 0 };
            st.add(demo::GMAIL, &e, crate::app::now() - i * 600, &m, i < 5000)?;
        }
        Ok(())
    }).unwrap();
    let mut time = |what: &str, f: &mut dyn FnMut(&mut App)| {
        let t = std::time::Instant::now();
        f(&mut s);
        println!("{what}: {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    };
    time("refresh, 5,000 in the inbox", &mut |s| s.refresh());
    time("list again", &mut |s| s.list());
    time("group by sender", &mut |s| { s.prefs.layout.group = "sender".into(); s.list(); });
    time("today", &mut |s| s.look_at_today());
    time("search everything", &mut |s| { s.store.search("order 4321", true).unwrap(); });
    time("archive one", &mut |s| { s.change(&[10_001], Change::Archive); s.refresh(); });
    time("menu bar", &mut |s| { s.shown_in_menu_bar(); });
}

#[test]
fn alerts_that_fixed_themselves_are_put_away() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, _| {
        s.handle = None;
        put(s, 701, "status@site.test", "Ferry queue is down", 3600, true);
        put(s, 702, "status@site.test", "Ferry queue is back up", 60, true);
        put(s, 703, "status@site.test", "Web is down", 30, true);
        put(s, 704, "status@site.test", "Web is back up", 900, true);
        put(s, 705, "other@site.test", "Mail is back up", 60, true);
        s.store.set_list(&crate::lists::List { name: "Errors".into(), says: "is down".into(), ..Default::default() }).unwrap();
        s.lists = s.store.lists().unwrap();
        s.refresh();
        s.feed_lists();
        let n = s.lists[0].n;
        assert_eq!(s.left_on(n), 2);
        assert_eq!(s.close_fixed(crate::app::now()), 2);
        let here = |s: &App, id: i64| s.mail.iter().any(|m| m.id == id);
        assert!(!here(s, 701) && !here(s, 702) && here(s, 703) && here(s, 704) && here(s, 705), "only what's fixed, and what answers nothing stays");
        assert_eq!(s.left_on(n), 1, "and it's ticked off its checklist");
        s.look_at_today();
        assert_eq!(s.today.fixed, 2);
        // Brought back, it stays.
        s.unarchive(&[701, 702]);
        assert_eq!(s.close_fixed(crate::app::now()), 0);
    });
}

#[test]
fn someone_waiting_is_answered_without_leaving_today() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| {
        let m = crate::message::Parsed { name: "Sam Ito".into(), address: "sam@people.test".into(), subject: "Saturday".into(), body: "Are you coming?".into(), extra: crate::message::Extra { message_id: "q@people.test".into(), ..Default::default() }, ..Default::default() };
        let e = crate::imap::Entry { uid: 0, id: 710, key: "710".into(), thread: 710, link: String::new(), seen: false };
        s.store.add(demo::GMAIL, &e, crate::app::now(), &m, true).unwrap();
        s.store.set_setting("reply 0001", "Coming\nCount me in, {name}!").unwrap();
        s.refresh();
        s.command("today", tx);
    });
    let i = w.rt.state.today.waiting.iter().position(|m| m.id == 710).unwrap();
    w.click(&format!("quick-{i}"));
    w.keys("Yes. /com");
    assert_eq!(w.rt.state.offers().len(), 1);
    w.keys("\n");
    assert_eq!(w.rt.state.quick.as_ref().unwrap().1.text, "Yes. Count me in, Sam!");
    w.click("send-quick");
    assert_eq!((w.rt.state.outbox.len(), w.rt.state.page), (1, crate::app::Page::Today));
    assert!(w.rt.state.today.waiting.iter().all(|m| m.id != 710), "it's off the list while it goes");
    let d = w.rt.state.store.draft(w.rt.state.outbox[0].0).unwrap();
    assert_eq!((d.to.as_str(), d.answers.as_str(), d.subject.as_str()), ("sam@people.test", "q@people.test", "Re: Saturday"));
    w.click("undo");
    assert!(w.rt.state.outbox.is_empty() && w.rt.state.writing.is_some(), "called back, it opens to change");
}

#[test]
fn a_slash_puts_in_a_saved_reply_or_saves_one() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| s.show(1001, tx));
    w.keys("r");
    w.keys("Thanks for the update on this /sa");
    assert_eq!(w.rt.state.offers(), [crate::snips::Offer::Keep]);
    w.keys("\n");
    assert_eq!(w.rt.state.snips()[0].text, "Thanks for the update on this");
    assert_eq!(w.rt.state.writing.as_ref().unwrap().body.text, "Thanks for the update on this ");
    w.keys("/th");
    w.rt.key(KeyEvent::from(Key::Escape));
    w.frames(2);
    assert!(w.rt.state.offers().is_empty() && w.rt.state.writing.is_some(), "Escape closes only the menu");
    w.with(|s, tx| s.command("settings", tx));
    w.with(|s, _| s.pane = crate::settings::Pane::Writing);
    w.click("new-reply");
    w.keys("Late\nRunning ten minutes late.");
    w.click("save-editing");
    assert_eq!(w.rt.state.snips().iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Thanks for the update on", "Late"]);
}

#[test]
fn a_promise_is_offered_kept_and_brought_up() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| {
        let d = crate::compose::Draft { from: demo::GMAIL.into(), to: "sam@people.test".into(), subject: "Re: Plans".into(), body: "Sure. I’ll send it tomorrow.".into(), ..Default::default() };
        let id = s.store.add_draft(&d).unwrap();
        s.posted(id, Ok(()), Vec::new());
        assert!(s.notice.as_ref().is_some_and(|n| n.text.contains("I’ll send it tomorrow")));
        s.command("today", tx);
    });
    w.click("undo");
    assert_eq!(w.rt.state.promises.len(), 1);
    let (n, due) = (w.rt.state.promises[0].n, w.rt.state.promises[0].due);
    w.with(|s, _| {
        s.tell_promises(due - 1);
        assert_eq!(s.store.setting("promises told"), None);
        s.tell_promises(due);
        assert_eq!(s.store.setting("promises told"), Some(format!("[{n}]")));
    });
    w.click(&format!("promise-done-{n}"));
    assert!(w.rt.state.promises.is_empty());
}

#[test]
fn receipts_are_saved_by_month_with_a_list() {
    let mut w = Window::open(demo::inbox);
    let dir = std::env::temp_dir().join(format!("letters-receipts-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    w.with(|s, tx| {
        let at = dir.to_string_lossy().into_owned();
        s.prefer(|p| p.receipts_dir = at, tx);
        let m = crate::message::Parsed { name: "Acme/Co".into(), address: "billing@acme.test".into(), subject: "Your receipt from Acme".into(), body: "Total $20.00".into(), attachments: vec!["Receipt.pdf".into()], bulk: true, ..Default::default() };
        let e = crate::imap::Entry { uid: 0, id: 720, key: "720".into(), thread: 720, link: String::new(), seen: true };
        s.store.add(demo::GMAIL, &e, 1_798_506_000, &m, true).unwrap();
        s.refresh();
        s.add_older_receipts();
        assert_eq!(s.store.receipts().unwrap().iter().filter(|r| r.id == 720).count(), 1);
        let raw = b"MIME-Version: 1.0\r\nSubject: x\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nHi\r\n--b\r\nContent-Type: application/pdf; name=Receipt.pdf\r\nContent-Disposition: attachment; filename=Receipt.pdf\r\n\r\n%PDF-1.4 x\r\n--b--\r\n";
        s.wanted.push((720, crate::files::Want::Receipt));
        s.got_files(720, Some(raw.to_vec()));
        let r = s.store.receipts().unwrap().into_iter().find(|r| r.id == 720).unwrap();
        assert_eq!((r.state, r.files.len()), (crate::receipts::SAVED, 1));
        assert!(r.files[0].starts_with("2026/12 December/2026-12-2") && r.files[0].ends_with("Acme-Co $20.00.pdf"), "{:?}", r.files);
        assert!(dir.join(&r.files[0]).exists());
        let list = std::fs::read_to_string(dir.join("2026/Receipts 2026.csv")).unwrap();
        assert!(list.contains("\"Acme/Co\",\"20.00\",\"Your receipt from Acme\""));
    });
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn files_are_found_by_name_sender_and_kind() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, _| {
        for (id, name, bulk) in [(731, "Lease 2027.pdf", false), (732, "logo.png", true), (733, "budget.xlsx", false)] {
            let m = crate::message::Parsed { name: "Nora".into(), address: "nora@a.test".into(), subject: "Papers".into(), attachments: vec![name.into()], bulk, ..Default::default() };
            let e = crate::imap::Entry { uid: 0, id, key: id.to_string(), thread: id, link: String::new(), seen: true };
            s.store.add(demo::GMAIL, &e, crate::app::now() - id, &m, false).unwrap();
        }
    });
    w.click("files");
    w.keys("nora");
    assert_eq!(w.rt.state.found_files().iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Lease 2027.pdf", "budget.xlsx"]);
    w.click("files-pdfs");
    assert_eq!(w.rt.state.found_files().len(), 1);
    w.click("filed-0");
    assert_eq!(w.rt.state.wanted, [(731, crate::files::Want::Open("Lease 2027.pdf".into()))]);
    w.click("filed-mail-0");
    assert_eq!(w.rt.state.page, crate::app::Page::Read);
}

#[test]
fn someone_new_waits_to_be_let_in() {
    let mut w = Window::open(demo::door);
    let names = |w: &Window| w.rt.state.callers(None).iter().map(|c| c.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&w), ["Elena Marsh", "Trailhead Outfitters", "Growth Desk"]);
    assert_eq!(w.rt.state.callers(Some(demo::ICLOUD)).len(), 1);
    assert!(w.rt.state.rows.iter().all(|r| !r.address.contains("marshstudio")), "not in the inbox");
    let before = w.rt.state.count(None);

    w.with(|s, tx| s.command("today", tx));
    assert!(w.rt.state.today.waiting.iter().all(|m| m.name != "Elena Marsh"));
    w.click("in-0");
    assert_eq!(w.rt.state.count(None), before + 1);
    assert!(w.rt.state.today.waiting.iter().any(|m| m.name == "Elena Marsh"), "she asked something, and now she's in");
    w.click("away-1");
    assert_eq!(names(&w), ["Trailhead Outfitters"]);
    assert!(crate::junk::blocked(&w.rt.state.store).contains("kev@growthdesk.test"));

    // Letting in the last one leaves nothing at the door.
    w.with(|s, tx| s.command("door", tx));
    assert_eq!(w.rt.state.rows.len(), 1);
    w.click("all-in");
    assert_eq!((w.rt.state.shelf, w.rt.state.held.len()), (crate::app::Shelf::Inbox, 0));
}

#[test]
fn the_door_lets_through_what_cannot_wait() {
    let mut w = Window::open(demo::door);
    w.with(|s, tx| {
        let now = crate::app::now();
        let add = |id: i64, address: &str, subject: &str, body: &str, extra: crate::message::Extra| {
            let m = crate::message::Parsed { name: "X".into(), address: address.into(), subject: subject.into(), body: body.into(), extra, ..Default::default() };
            let e = crate::imap::Entry { uid: 0, id, key: id.to_string(), thread: 7000 + id, link: String::new(), seen: false };
            s.store.add(demo::GMAIL, &e, now, &m, true).unwrap();
        };
        add(1, "no-reply@bank.test", "Your verification code is 482913", "Your verification code is 482913", Default::default());
        add(2, "new@northfork.test", "Hello from Priya's desk", "Hi", Default::default());
        add(3, "stranger@far.test", "Hello", "Hi", Default::default());
        s.refresh();
        let _ = tx;
    });
    let held = |w: &Window, a: &str| w.rt.state.callers(None).iter().any(|c| c.address == a);
    assert!(!held(&w, "no-reply@bank.test"), "a code is wanted now");
    assert!(held(&w, "stranger@far.test"));
    // Someone at a place that's known is known once anyone there has been let in.
    w.with(|s, _| {
        s.store.meet("priya@northfork.test").unwrap();
        s.refresh();
    });
    assert!(!held(&w, "new@northfork.test"));
    w.with(|s, tx| s.prefer(|p| p.door = false, tx));
    assert!(w.rt.state.held.is_empty() && w.rt.state.mail.iter().any(|m| m.address == "stranger@far.test"));
}

#[test]
fn a_message_is_looked_over_once_before_it_goes() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.write_new_from(demo::ICLOUD, tx));
    w.with(|s, _| {
        let x = s.writing.as_mut().unwrap();
        x.to = rune::TextEdit::new("priya@northfork.test");
        x.subject = rune::TextEdit::new("Templates");
        x.body = rune::TextEdit::new("Hi Prya,\nI’ve attached the new version.");
    });
    w.with(|s, tx| s.command("send", tx));
    let notes = w.rt.state.writing.as_ref().expect("it hasn't gone").notes.clone();
    assert_eq!(notes.len(), 3, "{notes:?}");
    assert!(w.rt.state.outbox.is_empty());
    let at = notes.iter().position(|n| n.text.contains("Prya")).unwrap();
    w.click(&format!("fix-{at}"));
    assert!(w.rt.state.writing.as_ref().unwrap().body.text.starts_with("Hi Priya,"));
    let at = w.rt.state.writing.as_ref().unwrap().notes.iter().position(|n| n.text.contains("knows you at")).unwrap();
    w.click(&format!("fix-{at}"));
    assert_eq!(w.rt.state.writing.as_ref().unwrap().draft.from, demo::GMAIL);
    // The file is still missing, which has been said.
    w.with(|s, tx| s.command("send", tx));
    assert!(w.rt.state.writing.is_none() && w.rt.state.outbox.len() == 1);
}

#[test]
fn everything_with_someone_is_in_one_place() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.show(1001, tx));
    w.keys("i");
    assert_eq!(w.rt.state.page, crate::app::Page::Person);
    let p = w.rt.state.person.clone();
    assert_eq!((p.address.as_str(), p.name.as_str()), ("priya@northfork.test", "Priya Raman"));
    assert!(p.theirs >= 1 && p.files.iter().any(|f| f.name == "dining-page.png") && !p.talks.is_empty());
    w.click("person-write");
    let d = w.rt.state.writing.as_ref().unwrap();
    assert!(d.to.text.contains("priya@northfork.test") && d.draft.from == demo::GMAIL, "from the account she knows");
}

#[test]
fn subscriptions_are_found_in_receipts() {
    let mut w = Window::open(demo::subs);
    // Receipts that are thrown away still count.
    w.with(|s, tx| {
        let threads: Vec<i64> = s.mail.iter().filter(|m| m.address == "billing@northwind.test").map(|m| m.thread).collect();
        s.go(&threads, Change::Trash, tx);
        s.command("subs", tx);
    });
    let all = w.rt.state.subs.clone();
    let of = |n: &str| all.iter().find(|s| s.name == n);
    assert_eq!(of("Northwind Hosting").map(|s| (s.cents, s.every, s.charges)), Some((2400, crate::subs::Every::Month, 3)));
    assert_eq!(of("Fieldnotes").and_then(|s| s.was), Some(600));
    assert_eq!(of("Sketchpad").map(crate::subs::Sub::a_year), Some(9900));
    assert!(of("Cloudline").unwrap().stopped && of("Desert Hardware").is_none());
    assert_eq!(w.rt.state.subs_a_year(), 24 * 12 * 100 + 9900 + 8 * 12 * 100);
    let i = all.iter().position(|s| s.name == "Fieldnotes").unwrap();
    w.click(&format!("not-sub-{i}"));
    assert!(w.rt.state.subs.iter().all(|s| s.name != "Fieldnotes"));
}

#[test]
fn an_alert_knows_its_board() {
    let mut w = Window::open(demo::two);
    w.with(|s, _| s.boards = vec!["Ferry".into(), "Relay Edge".into()]);
    let m = |subject: &str, name: &str| crate::store::Mail { subject: subject.into(), name: name.into(), address: "a@alerts.test".into(), ..w.rt.state.mail[0].clone() };
    let s = &w.rt.state;
    assert_eq!(s.board_for(&m("Ferry queue is down", "Relay Edge")).as_deref(), Some("Ferry"));
    assert_eq!(s.board_for(&m("Something is down", "Relay Edge")).as_deref(), Some("Relay Edge"));
    assert_eq!(s.board_for(&m("Something is down", "Alerts")), None);
    s.store.set_setting("boards by sender", r#"{"a@alerts.test":"Ferry"}"#).unwrap();
    assert_eq!(s.board_for(&m("Something is down", "Alerts")).as_deref(), Some("Ferry"), "where the last one went");
}

#[test]
fn a_muted_conversation_stays_away_unless_someone_names_you() {
    let mut w = Window::open(demo::two);
    let first = w.rt.state.mail[0].clone();
    w.with(|s, tx| s.mute(&[first.thread], tx));
    assert!(w.rt.state.is_muted(first.thread) && w.rt.state.mail.iter().all(|m| m.thread != first.thread));
    // What comes next to it goes the same way.
    for (id, body, here) in [(9001, "Fine by me", false), (9002, "Alex, what do you think?", true)] {
        let p = crate::message::Parsed { name: "Dana".into(), address: "dana@x.test".into(), subject: "Re: it".into(), body: body.into(), ..Default::default() };
        let e = crate::imap::Entry { uid: 0, id, key: id.to_string(), thread: first.thread, link: String::new(), seen: false };
        w.with(|s, _| {
            s.store.add(demo::GMAIL, &e, crate::app::now(), &p, true).unwrap();
            s.hush(&[id], crate::app::now());
            s.refresh();
        });
        assert_eq!(w.rt.state.mail.iter().any(|m| m.id == id), here, "{body}");
    }
    w.with(|s, tx| s.mute(&[first.thread], tx));
    assert!(!w.rt.state.is_muted(first.thread));
}

#[test]
fn a_noisy_sender_comes_once_a_day() {
    let mut w = Window::open(demo::apps);
    let before = w.rt.state.count(None);
    let theirs = w.rt.state.mail.iter().filter(|m| m.address == "deals@stackyard.test").count();
    w.with(|s, tx| {
        s.set_digest("deals@stackyard.test", true);
        s.command("today", tx);
    });
    assert_eq!(w.rt.state.count(None), before - theirs, "out of the inbox");
    let until = w.rt.state.digest_at(crate::app::now());
    let b = w.rt.state.bundles(None);
    assert!(b.len() == 1 && !b[0].mail.is_empty() && b[0].mail.iter().all(|m| m.received < until), "what came since waits");
    let n = b[0].mail.len();
    w.click("bundle-done-0");
    assert!(w.rt.state.bundles(None).is_empty());
    assert_eq!(w.rt.state.mail.iter().filter(|m| m.address == "deals@stackyard.test").count(), theirs - n);
    w.with(|s, _| s.set_digest("deals@stackyard.test", false));
    assert!(w.rt.state.digest.is_empty());
}

#[test]
fn today_says_which_apps_are_down() {
    let mut w = Window::open(demo::apps);
    w.with(|s, tx| s.command("today", tx));
    let h = w.rt.state.today.health.clone();
    assert_eq!(h.iter().map(|h| (h.name.as_str(), h.is_up())).collect::<Vec<_>>(), [("Relay Edge", false), ("Ferry", true)], "a sale isn't an outage");
    assert!(w.rt.state.today.told().contains("1 thing down"));
    assert!(w.rt.state.today.trouble.iter().all(|(m, _)| !m.subject.contains("scheduler")), "said once");
    w.click("fixed-0");
    assert!(w.rt.state.today.health.iter().all(crate::health::Health::is_up));
    // It breaks again.
    w.with(|s, _| {
        put(s, 990, "support@alerts.test", "Relay Edge scheduler is down", -5, true);
        s.refresh();
        s.look_at_today();
    });
    assert!(!w.rt.state.today.health[0].is_up());
}

#[test]
fn someone_with_a_familiar_name_and_a_new_address_is_pointed_out() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| {
        s.store.trust("priya@northfork.test", true).unwrap();
        for (id, name, address) in [(970, "Priya Raman", "priya.raman@mailbox.test"), (971, "Sam Ito", "sam@northf0rk.test"), (972, "Sam Ito", "sam@other.test")] {
            let m = crate::message::Parsed { name: name.into(), address: address.into(), subject: "Invoice".into(), body: "New bank details".into(), ..Default::default() };
            let e = crate::imap::Entry { uid: 0, id, key: id.to_string(), thread: id, link: String::new(), seen: false };
            s.store.add(demo::GMAIL, &e, crate::app::now() - 60, &m, true).unwrap();
        }
        s.refresh();
        s.show(970, tx);
    });
    assert!(w.rt.state.strange[&970].contains("usually writes from priya@northfork.test"));
    w.with(|s, tx| s.show(971, tx));
    assert!(w.rt.state.strange[&971].contains("easily taken for northfork.test"));
    w.with(|s, tx| s.show(972, tx));
    assert!(w.rt.state.strange.is_empty());
    w.with(|s, tx| s.show(970, tx));
    w.click("its-them");
    w.with(|s, tx| s.show(970, tx));
    assert!(w.rt.state.strange.is_empty());
}

#[test]
fn mail_goes_in_categories_someone_makes() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.show(1001, tx));
    let m = w.rt.state.letters.iter().find(|l| l.mail.address == "priya@northfork.test").unwrap().mail.clone();
    // A new one, for everything from her.
    let who = m.clone();
    w.with(move |s, tx| {
        assert!(crate::sorts::picked(s, &who, "sort new", tx));
    });
    w.keys("client work\n");
    assert_eq!(w.rt.state.own_sorts, ["Client work"]);
    assert_eq!(w.rt.state.sort_of(&m).map(crate::sorts::Sort::name), Some("Client work"));
    // It keeps what's archived.
    w.with(|s, tx| {
        s.archive(&[1001], tx);
        s.show_sort(crate::sorts::Sort::of("Client work").unwrap(), tx);
    });
    assert!(w.rt.state.rows.iter().any(|r| r.thread == 1001));
    // One message can go somewhere the rest of its sender's mail doesn't.
    let other = w.rt.state.mail.iter().filter(|m| m.address == "deals@stackyard.test").cloned().collect::<Vec<_>>();
    let one = other[0].clone();
    w.with(move |s, tx| {
        crate::sorts::picked(s, &one, "sort-one Client work", tx);
    });
    assert_eq!(w.rt.state.sort_of(&other[0]).map(crate::sorts::Sort::name), Some("Client work"));
    assert_ne!(w.rt.state.sort_of(&other[1]).map(crate::sorts::Sort::name), Some("Client work"));
    // It's all there the next time, and gone once it's removed.
    w.with(|s, _| {
        s.own_sorts.clear();
        s.read_sorts();
        assert_eq!(s.own_sorts, ["Client work"]);
        s.drop_sort("Client work");
    });
    assert!(w.rt.state.own_sorts.is_empty() && w.rt.state.sorted_one.is_empty());
    assert_ne!(w.rt.state.sort_of(&m).map(crate::sorts::Sort::name), Some("Client work"));
}

#[test]
fn what_an_early_version_kept_part_of_is_read_again() {
    let s = Store::memory();
    let m = crate::message::Parsed { name: "Shop".into(), address: "a@shop.test".into(), subject: "Receipt".into(), body: "Old".into(), ..Default::default() };
    let e = crate::imap::Entry { uid: 0, id: 5, key: "5".into(), thread: 5, link: String::new(), seen: true };
    s.add(demo::GMAIL, &e, 100, &m, false).unwrap();
    assert!(s.is_read_whole(5));
    let raw = b"From: Shop <a@shop.test>\r\nSubject: Receipt\r\nContent-Type: text/html\r\n\r\n<html><table><tr><td><table><tr><td><table><tr><td>Paid $5</td></tr></table></td></tr></table></td></tr></table></html>";
    s.reread(5, &crate::message::read(raw).unwrap()).unwrap();
    assert!(s.body(5).unwrap().unwrap().0.contains("Paid $5"));
    assert!(crate::web::is_made(&s.html(5).unwrap()), "it's shown as it was made");
    let kept = s.get(5).unwrap().unwrap();
    assert_eq!((kept.received, kept.seen), (100, true));
}

#[test]
fn everything_ai_does_is_written_down() {
    let mut w = Window::open(demo::inbox);
    let id = w.rt.state.mail[0].id;
    let subject = w.rt.state.mail[0].subject.clone();
    // An agent's calls, with who asked and about what.
    let read = json!({"id": id.to_string()});
    w.with(move |s, tx| s.agent_asks("Claude Code\n", "read_message", &read, tx)).unwrap();
    assert!(w.with(|s, tx| s.agent_asks("", "read_message", &json!({"id": "nope"}), tx)).is_err());
    w.with(|s, tx| s.command("ai", tx));
    assert_eq!(w.rt.state.page, crate::app::Page::Ai);
    let u = &w.rt.state.uses;
    assert!(u.len() == 2 && u[0].failed && u[0].agent == "An agent");
    assert!(u[1].agent == "Claude Code" && u[1].about.contains(&subject) && !u[1].failed);

    // A question to Claude, while it's going and after.
    let n = w.with(|s, _| s.began(crate::ai::Use { what: "Made a brief".into(), sent: "the mail".into(), ..Default::default() }));
    assert!(w.rt.state.thinking == [n] && w.rt.state.uses[0].took == 0);
    assert!(w.rt.state.uses[0].sent.is_empty(), "the list doesn't hold the texts");
    let done = w.with(move |s, _| s.ended(n, 2500, Ok(r#"{"structured_output":{"a":1},"total_cost_usd":0.02,"usage":{"output_tokens":7}}"#.into())));
    assert_eq!(done.unwrap()["a"], 1);
    w.click(&format!("use-{n}"));
    let o = w.rt.state.use_open.clone().unwrap();
    assert!(o.sent == "the mail" && o.got.contains("\"a\": 1") && o.wrote == 7 && !o.failed);
    w.click("copy-use");
    assert!(w.copied().unwrap().contains("the mail"));
    w.click(&format!("use-{n}"));
    assert!(w.rt.state.use_open.is_none());
    w.click("uses-agents");
    assert!(w.rt.find(&format!("use-{n}")).is_none());

    // The texts go after a month, and what happened stays.
    w.with(|s, _| s.store.trim_uses(crate::app::now() + 40 * 86_400).unwrap());
    assert!(w.rt.state.store.one_use(n).unwrap().sent.is_empty() && w.rt.state.store.uses().unwrap().len() == 3);
    w.click("forget-uses");
    assert!(w.rt.state.uses.is_empty());
}

#[test]
fn many_deletions_read_the_archive_once() {
    let c = cloud();
    let mut imap = Imap::new(serve(c.clone()), Kind::Apple, demo::ICLOUD).unwrap();
    imap.login("tom.s", "aaaa-bbbb").unwrap();
    let there = imap.select("INBOX").unwrap();
    assert_eq!(there.exists, 4);
    let mut newest = None;
    assert_eq!(imap.find("no-such@id", there, &mut newest).unwrap(), None);
    let names = newest.clone().expect("it read what's there");
    newest.as_mut().unwrap().push((999, "made-up@id".into()));
    assert_eq!(imap.find("made-up@id", there, &mut newest).unwrap(), Some(999), "and it's used again");
    assert_eq!(names.len(), there.exists as usize);
}

#[test]
fn formatting_is_marked_shown_and_sent_both_ways() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.write_to("Priya", "priya@a.test", tx));
    w.click("body");
    w.keys("It is done");
    w.with(|s, _| s.writing.as_mut().unwrap().body.set_selection(6, 10));
    // The menus' keys for the open conversation format while writing.
    w.with(|s, tx| s.command("to-board", tx));
    let body = |w: &Window| w.rt.state.writing.as_ref().unwrap().body.text.to_string();
    assert_eq!(body(&w), "It is **done**");
    w.with(|s, _| s.writing.as_mut().unwrap().body.set_selection(14, 14));
    w.keys("\n- one\ntwo\n\nend");
    assert_eq!(body(&w), "It is **done**\n- one\n- two\nend", "a list goes on until an empty line");
    w.click("looks");
    assert!(w.rt.find("looks-like").is_some() && w.rt.find("body").is_none());
    w.click("looks");
    assert!(w.rt.find("body").is_some());
    let d = w.with(|s, _| { s.save_writing(); s.writing.as_ref().unwrap().draft.clone() });
    let raw = String::from_utf8(w.rt.state.sealed_raw(&d)).unwrap();
    assert!(raw.contains("multipart/alternative") && raw.contains("<b>done</b>") && raw.contains("It is done"), "{raw}");
    // One with no formatting is plain, and so is any with formatting off.
    let plain = crate::compose::Draft { body: "It is done".into(), ..d.clone() };
    assert!(!String::from_utf8(w.rt.state.sealed_raw(&plain)).unwrap().contains("text/html"));
    w.with(|s, _| s.prefs.rich = false);
    let raw = String::from_utf8(w.rt.state.sealed_raw(&d)).unwrap();
    assert!(!raw.contains("text/html") && raw.contains("**done**"));
    assert!(w.rt.find("md-bold").is_none());
}

#[test]
fn a_small_window_writes_without_touching_the_big_one() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.write_to("Priya", "priya@a.test", tx));
    w.click("body");
    w.keys("Big one");
    w.with(|s, tx| s.command("jot", tx));
    w.click("jot-to");
    w.keys("dana@a.test");
    w.click("jot-send");
    let trouble = |w: &Window| w.rt.state.jot.writing.as_ref().and_then(|j| j.trouble.clone());
    assert!(trouble(&w).unwrap().contains("subject"), "it asks about a missing subject here too");
    w.click("jot-subject");
    w.keys("Hi");
    w.click("jot-body");
    w.keys("Small one\nmore");
    assert_eq!(w.rt.state.writing.as_ref().unwrap().body.text.to_string(), "Big one");
    w.click("jot-send");
    assert!(w.rt.state.jot.writing.is_none() && w.rt.state.outbox.len() == 1);
    assert!(w.rt.state.writing.is_some() && w.rt.state.page == crate::app::Page::Write, "the big window stays as it was");
    // Called back into the same window.
    w.click("jot-undo");
    assert!(w.rt.state.outbox.is_empty());
    assert_eq!(w.rt.state.jot.writing.as_ref().unwrap().body.text.to_string(), "Small one\nmore");
    // And moved to the big one, where what was there is kept as a draft.
    w.click("jot-grow");
    assert!(w.rt.state.jot.writing.is_none());
    assert_eq!(w.rt.state.writing.as_ref().unwrap().subject.text.to_string(), "Hi");
    assert!(w.rt.state.store.drafts().unwrap().iter().any(|d| d.body == "Big one"));
}

#[test]
fn a_long_conversation_shows_what_is_new() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| {
        demo::long(s);
        s.close_reader();
        s.show(900, tx);
    });
    assert_eq!(w.rt.state.letters.len(), 6);
    assert!(w.rt.find("new-from-here").is_some());
    let folded = |w: &Window| (900..906).filter(|i| w.rt.find(&format!("fold-{i:x}")).is_some()).collect::<Vec<_>>();
    assert_eq!(folded(&w), [900, 901, 902, 903], "what was read, and not what's new or last");
    assert!(w.rt.state.mail.iter().filter(|m| m.thread == 900).all(|m| m.seen), "opening it reads it");
    w.with(|s, _| s.refresh());
    assert!(w.rt.find("new-from-here").is_some(), "and what was new stays marked while it's open");
    // What it answers is put away, and comes back.
    let quoted = format!("quoted-{:x}", 905);
    w.click(&quoted);
    assert!(w.rt.find(&quoted).is_none());
    w.click(&format!("fold-{:x}", 901));
    assert_eq!(folded(&w), [900, 902, 903]);
    // Looked at again later, nothing is new.
    w.with(|s, tx| {
        s.close_reader();
        s.show(900, tx);
    });
    assert!(w.rt.find("new-from-here").is_none() && folded(&w).len() == 5);
    w.with(|s, tx| s.prefer(|p| p.folds = false, tx));
    assert!(folded(&w).is_empty());
}

#[test]
fn a_search_finds_words_inside_attachments() {
    let mut w = Window::open(demo::two);
    let id = w.rt.state.mail[0].id;
    w.with(move |s, _| s.store.set_files(id, "Scan 004.pdf"));
    let find = |w: &Window, q: &str| w.rt.state.store.search(q, false).unwrap().contains(&id);
    assert!(find(&w, "scan 004") && !find(&w, "zebrafish"));
    let left = |w: &Window| w.rt.state.store.unread_inside(0).unwrap().iter().filter(|(i, _)| *i == id).count();
    assert_eq!(left(&w), 1);
    w.with(move |s, _| s.store.set_inside(id, "Total for the zebrafish tank 100%").unwrap());
    assert!(find(&w, "zebrafish") && find(&w, "tank 100%") && !find(&w, "zebrafish 200"));
    assert_eq!(left(&w), 0, "each is read once");
    // The message says where it was found.
    w.with(|s, _| s.search = rune::TextEdit::new("zebrafish"));
    w.with(move |s, tx| {
        s.list();
        let t = s.rows[0].thread;
        s.show(t, tx);
    });
    assert!(w.rt.find(&format!("within-{id:x}")).is_some());
}

#[test]
fn an_invitation_shows_its_day_once_allowed() {
    let mut w = Window::open(demo::two);
    w.with(|s, _| (demo::SCENES.iter().find(|(n, _)| *n == "day").unwrap().1)(s));
    assert!(w.rt.find("your-day").is_some() && w.rt.find("see-day").is_none());
    w.with(|s, _| s.use_calendar(false));
    assert!(w.rt.find("your-day").is_none() && w.rt.find("see-day").is_some());
}

#[test]
fn emptying_junk_reaches_what_is_not_listed() {
    let c = cloud();
    let mut w = with_cloud(&c);
    c.lock().unwrap().folders.insert("Deleted Messages".into(), BTreeMap::new());
    for i in 0..160 {
        c.lock().unwrap().put("Junk", (format!("Message-ID: <j{i}@x.test>\r\nFrom: Sale <s{i}@odd.test>\r\nSubject: Offer {i}\r\n\r\nBuy\r\n"), false, false));
    }
    w.jobs.push(Job::Junk);
    w.sync_cloud(&c);
    w.click("junk");
    assert_eq!((w.rt.state.junk.len(), w.rt.state.all_junk()), (150, 160));
    // With more than is listed, it asks which.
    let deleted = |c: &Arc<Mutex<Cloud>>| c.lock().unwrap().subjects("Deleted Messages").len();
    w.with(|s, tx| s.empty_all_junk(tx));
    assert!(w.rt.state.junk.is_empty(), "it's gone from here straight away");
    w.jobs.push(Job::EmptyJunk);
    w.sync_cloud(&c);
    assert_eq!((deleted(&c), c.lock().unwrap().subjects("Junk").len()), (160, 0));
    assert!(w.rt.state.junk.is_empty() && w.rt.state.all_junk() == 0, "and nothing takes its place");
}

#[test]
fn everyone_waits_until_they_are_allowed() {
    let mut w = Window::open(demo::door);
    let waiting = |w: &Window| w.rt.state.callers(None).iter().map(|c| c.address.clone()).collect::<Vec<_>>();
    assert_eq!(waiting(&w).len(), 3, "until who's been written to is known, only first messages wait");
    let regular = w.rt.state.mail.iter().find(|m| !m.bulk && !w.rt.state.is_mine(&m.account, &m.address) && !w.rt.state.held.contains(&m.id) && !w.rt.state.store.is_trusted(&m.address)).map(|m| m.address.clone());
    // What was sent says who's known.
    w.with(|s, _| {
        s.learned_sent(demo::GMAIL, &["priya@northfork.test".into()]);
        s.learned_sent(demo::ICLOUD, &[]);
    });
    assert!(!waiting(&w).contains(&"priya@northfork.test".to_string()));
    if let Some(r) = regular.filter(|r| r != "priya@northfork.test") {
        assert!(waiting(&w).contains(&r), "someone who only ever wrote in waits now");
    }
    // A card at a time.
    w.with(|s, tx| s.command("gate", tx));
    let first = w.rt.state.waiting_cards()[0].address.clone();
    let n = w.rt.state.waiting_cards().len();
    w.click("deck-later");
    assert_ne!(w.rt.state.waiting_cards()[0].address, first);
    assert_eq!(w.rt.state.waiting_cards().len(), n);
    let first = w.rt.state.waiting_cards()[0].clone();
    w.keys("{Right}");
    if w.rt.state.deck.inside.is_empty() {
        w.click("deck-allow");
    }
    assert_eq!(w.rt.state.deck.inside[0].0, first.address);
    assert!(!waiting(&w).contains(&first.address) && w.rt.state.mail.iter().any(|m| m.address == first.address));
    let next = w.rt.state.waiting_cards()[0].clone();
    w.click("deck-block");
    assert!(w.rt.state.is_blocked(&next.address) && w.rt.state.mail.iter().all(|m| m.address != next.address), "blocked mail goes to junk");
    // The lists, by hand, and by place.
    w.click("gate-find");
    w.keys("aol.com");
    assert!(w.rt.find("gate-add-allow").is_none(), "anyone can be at aol.com");
    w.click("gate-add-block");
    assert!(w.rt.state.is_blocked("bob@aol.com") && w.rt.state.is_blocked("x@mail.aol.com") && !w.rt.state.is_blocked("bob@notaol.com"));
    let p = crate::message::Parsed { address: "bob@aol.com".into(), subject: "Hi".into(), body: "Hello there".into(), ..Default::default() };
    assert!(crate::spam::judge(&w.rt.state.store, 1, &p).is_some());
    // Writing to someone allows them, and they can be taken off again.
    w.with(|s, _| {
        s.store.trust("kev@growthdesk.test", true).unwrap();
        s.refresh();
    });
    let kev = |w: &Window| crate::gate::says(&w.rt.state.lists_say, "kev@growthdesk.test");
    if kev(&w).is_none() {
        assert!(!w.rt.state.mail.iter().any(|m| m.address == "kev@growthdesk.test"));
    }
    w.with(|s, _| s.switch_gate("kev@growthdesk.test", true));
    assert_eq!(kev(&w), Some(true));
    w.with(|s, _| s.off_the_lists("kev@growthdesk.test"));
    assert_eq!(kev(&w), None);
}

#[test]
fn a_rule_can_be_a_block_for_a_whole_place() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.edit_rule(Rule::default(), tx));
    w.click("rule-address");
    w.keys("aol.com");
    w.click("rule-block");
    assert_eq!(w.rt.state.page, crate::app::Page::Gate);
    assert!(w.rt.state.is_blocked("anyone@aol.com") && w.rt.state.deck.blocked);
}

#[test]
fn who_was_written_to_comes_from_sent_mail() {
    let c = cloud();
    c.lock().unwrap().put("Sent Messages", ("Message-ID: <s1@x.test>\r\nTo: Dana <Dana@A.test>, sam@b.test\r\nIn-Reply-To: <q9@a.test>\r\nCc: kim@c.test\r\nSubject: Hi\r\n\r\nHello\r\n".into(), true, false));
    let mut imap = Imap::new(serve(c), Kind::Apple, demo::ICLOUD).unwrap();
    imap.login("tom.s", "aaaa-bbbb").unwrap();
    let (to, answers) = imap.written_to(10).unwrap();
    assert_eq!(to, ["dana@a.test", "kim@c.test", "sam@b.test"]);
    assert_eq!(answers, ["q9@a.test"]);
}

#[test]
fn people_still_waiting_come_back_to_today() {
    let mut w = Window::open(demo::slow);
    w.with(|s, tx| s.command("today", tx));
    let names = |w: &Window| w.rt.state.today.slow.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&w), ["Marlo Finch", "Ines Okafor"], "longest first, and only who asked something");
    w.click("slow-done-0");
    assert_eq!(names(&w), ["Ines Okafor"]);
    // An answer sent from the phone takes someone off too.
    w.with(|s, _| {
        s.store.set_answered("961@people.test").unwrap();
        s.look_at_today();
    });
    assert!(names(&w).is_empty());
}

#[test]
fn an_offer_is_put_away_once_it_ends() {
    let mut w = Window::open(demo::two);
    let now = crate::app::now();
    let there = |w: &Window, id: i64| w.rt.state.mail.iter().any(|m| m.id == id);
    w.with(|s, _| {
        put(s, 971, "deals@shoes.test", "40% off sale ends tonight", 3 * 86_400, true);
        put(s, 972, "deals@hats.test", "40% off sale ends tonight", 0, true);
        put(s, 973, "deals@coats.test", "Big sale: 20% off everything", 3 * 86_400, true);
        put(s, 974, "dana@people.test", "The sale ends tonight, 40% off", 3 * 86_400, false);
        for shop in ["shoes", "hats", "coats"] {
            s.sorted.insert(format!("deals@{shop}.test"), "offers".into());
        }
        s.refresh();
        s.prefs.expires = false;
        assert_eq!(s.clear_expired(now), 0);
        s.prefs.expires = true;
        assert_eq!(s.clear_expired(now), 1);
        s.refresh();
    });
    assert!(!there(&w, 971) && there(&w, 972) && there(&w, 973) && there(&w, 974));
}

#[test]
fn a_draft_can_go_back() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.command("write", tx));
    w.with(|_, tx| tx.focus("body", false));
    let long = "A first version that says quite a lot about the plan for the spring.";
    w.keys(long);
    w.with(|s, _| {
        s.save_writing();
        s.writing.as_mut().unwrap().body = rune::TextEdit::new("Short.");
        s.save_writing();
    });
    let id = w.rt.state.writing.as_ref().unwrap().draft.id;
    let all = w.rt.state.store.earlier(id).unwrap();
    assert_eq!((all.len(), all[0].2.as_str()), (1, long), "what a big cut took is kept");
    w.with(|s, tx| s.go_back_to(all[0].0, tx));
    assert_eq!(&*w.rt.state.writing.as_ref().unwrap().body.text, long);
    assert_eq!(w.rt.state.store.earlier(id).unwrap()[0].2, "Short.", "so it can be undone");
    w.with(|s, _| s.store.drop_draft(id).unwrap());
    assert!(w.rt.state.store.earlier(id).unwrap().is_empty());
}

#[test]
fn a_picture_is_pasted_as_an_attachment_and_words_as_words() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.command("write", tx));
    w.with(|s, _| {
        let words = rune::ClipboardContent::new("hello");
        assert!(!s.paste_in(&words));
        let shot = rune::ClipboardImage::from_rgba(2, 1, &[255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
        assert!(s.paste_in(&rune::ClipboardContent::default().with_image(shot)));
        s.save_writing();
    });
    let d = &w.rt.state.writing.as_ref().unwrap().draft;
    assert_eq!(d.files.len(), 1);
    let name = d.files[0].file_name().unwrap().to_string_lossy();
    assert!(name.starts_with("Screenshot 20") && name.ends_with(".png"), "{name}");
    assert!(std::fs::read(&d.files[0]).unwrap().starts_with(b"\x89PNG"), "the message keeps its own copy");
}

#[test]
fn locked_it_shows_and_does_nothing() {
    let mut w = Window::open(demo::two);
    w.with(|s, _| {
        s.prefs.lock = "5".into();
        s.watch_focus_at(false, 1000);
        s.watch_focus_at(true, 1000 + 299);
        assert!(!s.lock.on, "not away long enough");
        s.watch_focus_at(false, 2000);
        s.watch_focus_at(true, 2000 + 300);
        assert!(s.lock.on);
    });
    let n = w.rt.state.mail.len();
    w.keys("e");
    w.with(|s, tx| s.command("archive", tx));
    assert_eq!((w.rt.state.mail.len(), w.rt.state.shown_in_menu_bar().count), (n, 0));
    assert!(w.rt.find("unlock").is_some() && w.rt.find("sidebar").is_none());
    w.with(|s, _| s.asked_to_unlock(false));
    assert!(w.rt.state.lock.on);
    w.with(|s, _| s.asked_to_unlock(true));
    assert!(!w.rt.state.lock.on);
}

#[test]
fn what_comes_next_on_the_roadmap_can_be_picked() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.command("road", tx));
    let (_, first) = w.rt.state.road.next().unwrap();
    assert!(!w.rt.state.road.is_done(first));
    // Something further on that hasn't been done.
    let stages = w.rt.state.road.stages.clone();
    let later = stages[4..].iter().flat_map(|s| &s.items).map(|i| i.0.clone()).find(|i| !w.rt.state.road.is_done(i)).unwrap();
    w.with(|s, _| s.want_next(&later));
    w.with(|s, tx| s.command("today", tx));
    w.with(|s, tx| s.command("road", tx));
    assert_eq!(w.rt.state.road.next().unwrap().1, later);
}

#[test]
fn a_message_leaves_in_an_envelope_and_the_view_can_be_only_the_message() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, _| s.fly());
    w.frames(2);
    assert!(w.rt.find("envelope-1").is_some());
    w.frames(120);
    assert!(w.rt.state.flying.is_none() && w.rt.find("envelope-1").is_none());
    w.with(|s, tx| s.show(1001, tx));
    w.with(|s, tx| s.command("focus", tx));
    w.frames(60);
    assert!(w.rt.find("all-senders").is_none() && w.rt.find("reply").is_some());
    w.with(|s, tx| s.command("focus", tx));
    w.frames(60);
    assert!(w.rt.find("all-senders").is_some());
}

#[test]
fn a_right_click_blocks_someone_or_everyone_there_and_undo_brings_it_back() {
    let mut w = Window::open(demo::two);
    w.with(|s, _| {
        put(s, 981, "ann@pushy.test", "Quick question", 60, false);
        put(s, 982, "bob@pushy.test", "Following up", 90, false);
        s.refresh();
    });
    let here = |w: &Window, id: i64| w.rt.state.mail.iter().any(|m| m.id == id);
    w.with(|s, tx| crate::ui::pick_for_row(s, &[981], demo::GMAIL, "ann@pushy.test", Some("block"), tx));
    assert!(w.rt.state.is_blocked("ann@pushy.test") && !w.rt.state.is_blocked("bob@pushy.test"));
    assert!(!here(&w, 981) && here(&w, 982));
    w.with(|s, tx| s.undo(tx));
    assert!(here(&w, 981) && !w.rt.state.is_blocked("ann@pushy.test"));
    w.with(|s, tx| crate::ui::pick_for_row(s, &[981], demo::GMAIL, "ann@pushy.test", Some("block-place-gone"), tx));
    assert!(w.rt.state.is_blocked("anyone@pushy.test") && !here(&w, 981) && !here(&w, 982));
    w.with(|s, tx| s.block_now(&["@gmail.com".into()], false, tx));
    assert!(!w.rt.state.is_blocked("friend@gmail.com"), "a place anyone can have an address at");
}

#[test]
fn checklists_make_themselves_and_stay_gone_once_removed() {
    let mut w = Window::open(demo::two);
    let now = crate::app::now();
    w.with(|s, tx| {
        s.lists.clear();
        s.prefs.finds_lists = true;
        for (i, name) in ["Outbound Sedona", "The Vig", "Hotel San Carlos"].iter().enumerate() {
            let i = i as i64;
            let m = crate::message::Parsed { name: "Site".into(), address: "wp@guide.test".into(), subject: format!("City Guide Change Request: {name}"), body: format!("Listing: {name}\nCity: Phoenix\nPhone: 555-010{i}\n"), ..Default::default() };
            let e = crate::imap::Entry { uid: 0, id: 990 + i, key: (990 + i).to_string(), thread: 990 + i, link: String::new(), seen: true };
            s.store.add(demo::GMAIL, &e, now - i * 86_400, &m, true).unwrap();
            put(s, 1990 + i, "alerts@apps.test", "Exception: Timeout", i * 3600, true);
            put(s, 2990 + i, "billing@power.test", "Your bill is ready", i * 86_400 * 9, true);
            // People answering a form quote it, and aren't one.
            let m = crate::message::Parsed { name: "Mel".into(), address: "mel@guide.test".into(), subject: format!("Fw: Doctor Directory change: {name}"), body: format!("Listing: {name}\nCity: Mesa\nPhone: 555-010{i}\n"), ..Default::default() };
            let e = crate::imap::Entry { uid: 0, id: 890 + i, key: (890 + i).to_string(), thread: 890 + i, link: String::new(), seen: true };
            s.store.add(demo::GMAIL, &e, now - i * 86_400, &m, true).unwrap();
            // The same person writing often isn't a form.
            put(s, 3990 + i, "jo@people.test", "Question: about lunch", i * 86_400, false);
        }
        s.refresh();
        let made = s.find_lists(now);
        for name in ["Errors", "Bills to Pay", "City Guide Change Request"] {
            assert!(made.iter().any(|m| m == name) || s.find_lists(now).iter().any(|m| m == name), "{name}: {made:?}");
        }
        assert!(!s.lists.iter().any(|l| l.address.contains("jo@people.test") || l.address.contains("mel@")));
        let l = s.lists.iter().find(|l| l.name == "City Guide Change Request").cloned().unwrap();
        assert_eq!((l.title.as_str(), s.left_on(l.n)), ("Listing", 3));
        let n = s.lists.len();
        assert!(s.find_lists(now).is_empty(), "each is made once");
        s.drop_list(l.n, tx);
        assert!(s.find_lists(now).is_empty() && s.lists.len() == n - 1);
        let bills = s.lists.iter().find(|l| l.auto == "bills").unwrap().n;
        s.add_to_list(bills, &[3990]);
        assert_eq!(s.left_on(bills), 4);
    });
}

#[test]
fn menus_offer_only_what_can_be_done() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| s.command("today", tx));
    for id in ["reply", "archive", "delete", "headers", "send", "archive-all", "spam"] {
        assert!(!w.rt.state.can(id), "{id}");
    }
    assert!(w.rt.state.can("write") && w.rt.state.can("today"));
    w.with(|s, tx| s.show(1001, tx));
    for id in ["reply", "archive", "delete", "headers", "archive-all", "spam", "look"] {
        assert!(w.rt.state.can(id), "{id}");
    }
    assert!(!w.rt.state.can("not-spam") && !w.rt.state.can("send"));
    w.keys("r");
    assert!(w.rt.state.can("send") && !w.rt.state.can("archive"));
}

#[test]
fn deleting_and_blocking_is_one_key_and_can_be_undone() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, _| {
        put(s, 985, "spam@loud.test", "Buy now", 60, false);
        put(s, 986, "spam@loud.test", "Last call", 90, false);
        s.refresh();
    });
    w.with(|s, tx| s.show(985, tx));
    w.keys("D");
    let here = |w: &Window, id: i64| w.rt.state.mail.iter().any(|m| m.id == id);
    assert!(!here(&w, 985) && !here(&w, 986) && w.rt.state.is_blocked("spam@loud.test"));
    w.with(|s, tx| s.undo(tx));
    assert!(here(&w, 985) && here(&w, 986) && !w.rt.state.is_blocked("spam@loud.test"));
    w.with(|s, tx| s.block_and_forget("spam@loud.test", tx));
    assert!(w.rt.state.store.ids_from("spam@loud.test").unwrap().is_empty());
}

#[test]
fn pulling_the_list_down_looks_for_mail() {
    let mut w = Window::open(demo::inbox);
    let pull = |w: &mut Window, dy: f32, phase: rune::GesturePhase| {
        w.with(|s, tx| {
            let key = s.rows[0].key.clone();
            s.slide_row(&key, rune::WheelEvent::new(0.0, dy).precise(true).phase(phase), tx)
        })
    };
    use rune::GesturePhase::{Ended, Moved};
    assert!(!pull(&mut w, -20.0, Moved), "scrolling down is the list's");
    assert!(pull(&mut w, 60.0, Moved) && pull(&mut w, 100.0, Moved));
    assert!(w.rt.state.pull >= crate::slide::PULL);
    assert!(pull(&mut w, 0.0, Ended));
    assert_eq!(w.rt.state.pull, 0.0);
}

#[test]
fn blocking_from_a_conversation_blocks_only_who_wrote_last() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, _| {
        for (id, from, ago) in [(1701, "friend@people.test", 90), (1702, "pushy@people.test", 60)] {
            let m = crate::message::Parsed { name: from.into(), address: from.into(), subject: "Plans".into(), body: "x".into(), ..Default::default() };
            let e = crate::imap::Entry { uid: 0, id, key: id.to_string(), thread: 1701, link: String::new(), seen: true };
            s.store.add(demo::GMAIL, &e, crate::app::now() - ago, &m, true).unwrap();
        }
        s.refresh();
    });
    w.with(|s, tx| s.block_senders(&[1701], tx));
    assert!(w.rt.state.is_blocked("pushy@people.test") && !w.rt.state.is_blocked("friend@people.test"));
}

#[test]
fn help_opens_finds_and_leads_to_things() {
    let mut w = Window::open(demo::two);
    w.keys("?");
    assert!(w.rt.state.page == crate::app::Page::Help && w.rt.find("all-senders").is_some() && w.rt.find("search").is_none());
    w.with(|_, tx| tx.focus("help-find", false));
    w.keys("fold what you’ve read");
    assert!(!w.rt.state.help.found().is_empty() && w.rt.find("topic-found-0").is_some());
    w.with(|s, _| s.help.find = rune::TextEdit::new("daily digest hour noisy"));
    w.click("show-found-0");
    assert!(w.rt.state.peek && w.rt.state.pane == crate::settings::Pane::Tidying);
    w.with(|s, tx| {
        s.peek = false;
        s.command("tutorials", tx);
    });
    assert!(w.rt.find("tour-0").is_some());
}

#[test]
fn a_tutorial_goes_on_when_its_step_is_done() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.command("help", tx));
    assert!(w.rt.find("tour-offer").is_some(), "offered once");
    w.click("offer-yes");
    let at = |w: &Window| w.rt.state.tour.going.as_ref().map(|g| (g.tour, g.step));
    w.frames(90);
    assert_eq!(at(&w), Some((0, 0)), "it waits");
    w.with(|_, tx| tx.blur());
    w.keys("t");
    assert!(w.rt.find("tour-ticked").is_some());
    w.frames(90);
    assert_eq!(at(&w), Some((0, 1)));
    w.with(|s, tx| s.command("tab-all", tx));
    w.frames(90);
    assert_eq!(at(&w), Some((0, 2)));
    // Closed and opened again, it goes on from there, and it isn't offered twice.
    w.click("tour-close");
    assert!(w.rt.find("tour").is_none());
    w.with(|s, tx| s.command("help", tx));
    assert!(w.rt.find("tour-offer").is_none());
    w.click("tour-0");
    assert_eq!(at(&w), Some((0, 2)));
    // A step that's done as it begins waits to be passed, or done again.
    w.with(|s, tx| s.command("today", tx));
    w.with(|s, _| s.go_to_step(0, 0));
    w.frames(90);
    assert_eq!(at(&w), Some((0, 0)));
}

#[test]
fn tutorials_never_touch_the_mail() {
    let mut w = Window::open(demo::two);
    let how = |w: &Window| {
        let s = &w.rt.state;
        let mut settings = s.store.settings_like("");
        settings.retain(|(k, _)| !k.starts_with("tutorial"));
        (s.mail.clone(), s.store.logged().unwrap(), s.store.rules().unwrap(), s.drafts.clone(), s.outbox.clone(), s.page, settings)
    };
    let before = how(&w);
    for (i, t) in crate::tour::TOURS.iter().enumerate() {
        w.with(|s, _| s.start_tour(i));
        for _ in t.steps {
            w.frames(3);
            w.click("tour-next");
        }
        assert!(w.rt.find("tour-over").is_some(), "{}", t.name);
    }
    w.click("tour-done");
    assert_eq!(how(&w), before);
    assert!(w.rt.state.tour.far.len() == crate::tour::TOURS.len() && w.rt.state.tour.going.is_none());
}

#[test]
fn a_locked_window_shows_no_help() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.command("help", tx));
    w.with(|s, _| s.start_tour(0));
    assert!(w.rt.find("tour").is_some() && w.rt.find("help-find").is_some());
    w.with(|s, _| s.lock_now());
    w.keys("?");
    w.with(|s, tx| s.command("tutorials", tx));
    w.frames(90);
    assert!(w.rt.find("unlock").is_some());
    for key in ["tour", "help-find", "tour-0", "tour-next"] {
        assert!(w.rt.find(key).is_none(), "{key}");
    }
    assert_eq!(w.rt.state.tour.going.as_ref().unwrap().step, 0);
}

#[test]
fn the_bar_shows_on_a_page_without_the_list() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.command("today", tx));
    w.with(|s, tx| s.command("bar", tx));
    w.keys("letters help");
    w.click("hit-0");
    assert!(w.rt.state.page == crate::app::Page::Help && w.rt.state.bar.is_none());
}

#[test]
fn snoozed_mail_leaves_with_a_clock() {
    let mut w = Window::open(demo::inbox);
    let t = w.rt.state.rows[1].thread;
    w.with(|s, tx| s.snooze(t, Some(crate::app::now() + 3600), tx));
    w.frames(2);
    assert!(w.rt.find("asleep-1").is_some() && !w.rt.state.rows.iter().any(|r| r.thread == t));
    w.frames(120);
    assert!(w.rt.find("asleep-1").is_none());
    // The next message sent has its envelope back.
    w.with(|s, _| s.fly());
    w.frames(2);
    assert!(w.rt.find("envelope-2").is_some());
}

#[test]
fn the_weeks_newsletters_make_an_issue_that_opens_as_clean_text() {
    let mut w = Window::open(demo::newsletters);
    w.with(|s, tx| s.command("issue", tx));
    let names: Vec<String> = w.rt.state.reading_in.issue.iter().map(|s| s.subject.clone()).collect();
    assert_eq!(names[0], "What the monsoon left behind", "the longest unread one leads");
    assert_eq!(names.len(), 4);
    w.click("story-0");
    assert!(w.rt.state.open == Some(1801) && w.rt.find("clean").is_some());
    w.keys("v");
    assert!(w.rt.find("clean").is_none());
}

#[test]
fn notes_and_names_are_only_ones_own() {
    let mut w = Window::open(demo::newsletters);
    w.with(|s, tx| s.show(1802, tx));
    w.keys("y");
    w.keys("Try the leek one");
    w.click("note-save");
    assert_eq!(w.rt.state.store.note(1802).as_deref(), Some("Try the leek one"));
    assert!(w.rt.find("note-shown").is_some());
    // One that was being written is kept when another conversation is opened.
    w.with(|s, tx| {
        s.edit_note(tx);
        s.reading_in.noting.as_mut().unwrap().1 = rune::TextEdit::new("Leeks on Sunday");
        s.show(1803, tx);
    });
    assert_eq!(w.rt.state.store.note(1802).as_deref(), Some("Leeks on Sunday"));
    w.with(|s, tx| {
        s.show(1802, tx);
        s.edit_name(tx);
        s.reading_in.renaming.as_mut().unwrap().1 = rune::TextEdit::new("Soup");
        s.save_name();
    });
    let row = |w: &Window| w.rt.state.called.get(&1802).cloned();
    assert_eq!(row(&w).as_deref(), Some("Soup"));
    // Answers still go under the real subject.
    assert!(w.rt.state.mail.iter().any(|m| m.thread == 1802 && m.subject.starts_with("Nine soups")));
    w.with(|s, tx| {
        s.edit_name(tx);
        s.reading_in.renaming.as_mut().unwrap().1 = rune::TextEdit::new("");
        s.save_name();
    });
    assert_eq!(row(&w), None);
}

#[test]
fn clips_are_kept_with_a_way_back() {
    let mut w = Window::open(demo::newsletters);
    w.with(|s, tx| {
        s.show(1801, tx);
        s.keep_clip("Desert marigold will grow in a parking lot.");
        s.command("clips", tx);
    });
    let n = w.rt.state.reading_in.clips[0].n;
    w.click(&format!("clip-open-{n}"));
    assert_eq!(w.rt.state.open, Some(1801));
    w.with(|s, tx| s.command("clips", tx));
    w.click(&format!("clip-drop-{n}"));
    assert!(w.rt.state.store.clips().unwrap().is_empty());
}

#[test]
fn several_newsletters_read_on_one_page() {
    let mut w = Window::open(demo::newsletters);
    w.with(|s, tx| s.command("issue", tx));
    w.click("issue-all");
    let ids: Vec<i64> = w.rt.state.reading_in.together.iter().map(|(m, _)| m.id).collect();
    assert_eq!(ids, [1804, 1803, 1802, 1801], "oldest first");
    assert!(w.rt.state.mail.iter().filter(|m| m.id > 1800 && m.id < 1805).all(|m| m.seen));
    w.click(&format!("part-{:x}", 1804));
    assert_eq!(w.rt.state.open, Some(1804));
}

#[test]
fn an_issue_tells_a_story_once_and_skips_a_line_or_two() {
    let mut s = demo::newsletters();
    let body = s.store.body(1801).unwrap().unwrap().0;
    for (id, subject, body) in [(1901, "What the monsoon left behind", body.as_str()), (1902, "Eight dollars", "Subscribe by January to start with our next issue, and it is only eight dollars for the year.")] {
        let m = crate::message::Parsed { name: "The Desert Dispatch".into(), address: "hello@thedesertdispatch.test".into(), subject: subject.into(), body: body.into(), bulk: true, ..Default::default() };
        let e = crate::imap::Entry { uid: 0, id, key: id.to_string(), thread: id, link: String::new(), seen: false };
        s.store.add("am@morganhouse.test", &e, crate::app::now() - 60, &m, true).unwrap();
    }
    s.refresh();
    s.make_issue(crate::app::now());
    assert_eq!(s.reading_in.issue.len(), 4);
}

#[test]
fn merged_conversations_stay_merged_until_separated() {
    let mut w = Window::open(demo::newsletters);
    w.with(|s, tx| s.merge(&[1802, 1801, 1803], tx));
    assert_eq!(w.rt.state.open, Some(1801), "the newest takes the others in");
    assert_eq!(w.rt.state.letters.len(), 3);
    // Something new in one of them, and one that's read again from the server, both go along.
    w.with(|s, tx| {
        for (id, thread) in [(1950, 1802), (1803, 1803)] {
            let m = crate::message::Parsed { name: "Small Kitchens".into(), address: "hello@smallkitchens.test".into(), subject: "Re: Nine soups".into(), body: "One more".into(), ..Default::default() };
            let e = crate::imap::Entry { uid: 0, id, key: id.to_string(), thread, link: String::new(), seen: true };
            s.store.add(s.mail.iter().find(|m| m.id == 1801).unwrap().account.clone().as_str(), &e, crate::app::now(), &m, true).unwrap();
        }
        s.refresh();
        s.show(1801, tx);
    });
    assert_eq!(w.rt.state.letters.len(), 4);
    // Merging the whole into another, and then separating, gives back every one.
    w.with(|s, tx| {
        s.merge(&[1801, 1804], tx);
        let whole = s.open.unwrap();
        assert_eq!(s.letters.len(), 5);
        s.part(whole, tx);
    });
    let of = |id: i64| w.rt.state.mail.iter().find(|m| m.id == id).unwrap().thread;
    assert_eq!([1801, 1802, 1803, 1804, 1950].map(of), [1801, 1802, 1803, 1804, 1802]);
    assert!([1801, 1802, 1803, 1804].iter().all(|t| !w.rt.state.store.is_whole(*t)));
}

#[test]
fn two_conversations_read_side_by_side() {
    let mut w = Window::open(demo::newsletters);
    w.with(|s, tx| s.show(1801, tx));
    w.with(|s, tx| s.open_beside(&[1802], tx));
    assert!(w.rt.find("beside").is_some() && w.rt.state.open == Some(1801));
    w.click("beside-swap");
    assert_eq!((w.rt.state.open, w.rt.state.beside().map(|b| b.0)), (Some(1802), Some(1801)));
    w.click("beside-close");
    assert!(w.rt.find("beside").is_none() && !w.rt.state.alone);
}

#[test]
fn a_long_conversation_has_a_line_of_who_wrote() {
    let mut w = Window::open(|| {
        let s = demo::newsletters();
        s.store.merge(1801, &[1802, 1803]).unwrap();
        s
    });
    w.with(|s, tx| {
        s.refresh();
        s.show(1801, tx);
    });
    assert!(w.rt.find("timeline").is_none(), "three need no line");
    w.with(|s, tx| {
        for (i, at) in [(1961, 9), (1962, 8), (1963, 7)] {
            let m = crate::message::Parsed { name: "Small Kitchens".into(), address: "hello@smallkitchens.test".into(), subject: "Soup".into(), body: "One more".into(), ..Default::default() };
            let e = crate::imap::Entry { uid: 0, id: i, key: i.to_string(), thread: 1801, link: String::new(), seen: true };
            s.store.add(demo::GMAIL, &e, crate::app::now() - at * 86_400, &m, true).unwrap();
        }
        s.refresh();
        s.show(1801, tx);
    });
    assert!(w.rt.find("timeline").is_some());
    w.click(&format!("time-{:x}", 1961));
    assert!(w.rt.state.unrolled.contains(&1961));
}

#[test]
fn other_languages_are_told_from_english() {
    use crate::reading::is_foreign;
    assert!(is_foreign("Buenos días, le enviamos la factura de este mes. El pago vence el viernes y puede hacerlo con su tarjeta en la página de la empresa."));
    assert!(is_foreign("Guten Tag, wir haben Ihre Bestellung erhalten und die Lieferung ist für Freitag geplant. Sie können das Paket mit der App verfolgen."));
    assert!(is_foreign("ご注文ありがとうございます。商品は金曜日に発送される予定です。配送状況はアプリで確認できます。またのご利用をお待ちしております。"));
    assert!(!is_foreign("Hi Alex, the invoice for La Casa de las Flores in El Paso is due on Friday and you can pay it from the page."));
    assert!(!is_foreign("Gracias!"));
}

#[test]
fn the_reply_later_pile_is_answered_one_after_another() {
    let mut w = Window::open(demo::inbox);
    let two: Vec<i64> = w.rt.state.rows.iter().filter(|r| r.tab == crate::tabs::Tab::People).take(2).map(|r| r.thread).collect();
    w.with(|s, tx| s.to_pile(&two, crate::piles::Pile::Later, tx));
    let listed = |w: &Window, t: i64| w.rt.state.rows.iter().any(|r| r.thread == t);
    assert!(two.iter().all(|t| !listed(&w, *t)), "they leave the inbox");
    w.click("show-later");
    assert_eq!(w.rt.state.rows.len(), 2);
    w.click("answer-all");
    for left in [1, 0] {
        assert!(w.rt.state.writing.is_some());
        w.with(|s, tx| {
            s.writing.as_mut().unwrap().body = rune::TextEdit::new("Yes, that works.");
            s.send(tx);
            // Said once, and sent the second time.
            if s.in_pile(crate::piles::Pile::Later) > left {
                s.send(tx);
            }
        });
        assert_eq!(w.rt.state.in_pile(crate::piles::Pile::Later), left);
    }
    assert!(w.rt.state.answering.is_none() && w.rt.state.writing.is_none());
    assert!(two.iter().all(|t| w.rt.state.mail.iter().any(|m| m.thread == *t)), "nothing was archived by it");
}

#[test]
fn what_is_set_aside_comes_back_with_new_mail_or_on_its_own_key() {
    let mut w = Window::open(demo::inbox);
    let t = w.rt.state.rows[0].thread;
    w.with(|s, tx| s.show(t, tx));
    w.keys("d");
    let listed = |w: &Window| w.rt.state.rows.iter().any(|r| r.thread == t);
    assert!(!listed(&w) && w.rt.state.in_pile(crate::piles::Pile::Aside) == 1);
    let account = w.rt.state.mail.iter().find(|m| m.thread == t).unwrap().account.clone();
    w.with(|s, tx| {
        s.to_pile(&[t], crate::piles::Pile::Aside, tx);
        assert!(s.rows.iter().any(|r| r.thread == t));
        s.to_pile(&[t], crate::piles::Pile::Aside, tx);
        let m = crate::message::Parsed { name: "Priya".into(), address: "priya@x.test".into(), subject: "One more".into(), body: "Hi".into(), ..Default::default() };
        let e = crate::imap::Entry { uid: 0, id: 7001, key: "7001".into(), thread: t, link: String::new(), seen: false };
        s.store.add(&account, &e, crate::app::now() + 60, &m, true).unwrap();
        s.refresh();
    });
    assert!(listed(&w));
}

#[test]
fn a_whole_day_is_taken_back() {
    let mut w = Window::open(demo::inbox);
    let was = w.rt.state.mail.len();
    let threads: Vec<i64> = w.rt.state.rows.iter().take(4).map(|r| r.thread).collect();
    w.with(|s, tx| {
        s.archive(&threads[..2], tx);
        s.go(&threads[2..], crate::store::Change::Trash, tx);
        assert!(s.mail.len() < was);
        s.undo_today(true);
    });
    assert_eq!(w.rt.state.mail.len(), was);
}

#[test]
fn the_week_says_what_came_and_which_lists_kept_on() {
    let mut s = demo::newsletters();
    let now = crate::app::now();
    let send = |s: &App, id: i64, from: &str, at: i64, seen: bool| {
        let m = crate::message::Parsed { name: from.into(), address: from.into(), subject: "Sale".into(), body: "Hi".into(), bulk: true, ..Default::default() };
        let e = crate::imap::Entry { uid: 0, id, key: id.to_string(), thread: id, link: String::new(), seen };
        s.store.add(demo::GMAIL, &e, at, &m, true).unwrap();
    };
    for i in 0..4 {
        send(&s, 2100 + i, "never@shop.test", now - i * 86_400, false);
        send(&s, 2200 + i, "some@shop.test", now - i * 86_400, i == 2);
        send(&s, 2300 + i, "left@list.test", now - i * 86_400, true);
    }
    s.store.set_left("left@list.test", now - 14 * 86_400).unwrap();
    s.store.set_left("gone@list.test", now - 14 * 86_400).unwrap();
    s.refresh();
    s.look_back(now);
    let never: Vec<&str> = s.week.never.iter().map(|n| n.address.as_str()).collect();
    assert!(never.contains(&"never@shop.test") && !never.contains(&"some@shop.test"));
    let since = |a: &str| s.week.left.iter().find(|l| l.address == a).unwrap().since;
    assert_eq!((since("left@list.test"), since("gone@list.test")), (4, 0));
    assert!(s.week.days.iter().sum::<usize>() >= 12);
}

#[test]
fn a_category_can_wait_for_its_hour() {
    let mut w = Window::open(demo::newsletters);
    let now = crate::app::now();
    let here = |w: &Window, id: i64| w.rt.state.mail.iter().any(|m| m.id == id && !w.rt.state.is_aside(m, now));
    assert!(here(&w, 1801));
    // One that came just now waits, and one from days ago has had its hour.
    w.with(|s, tx| {
        let body = s.store.body(1801).unwrap().unwrap().0;
        let m = crate::message::Parsed { name: "The Desert Dispatch".into(), address: "hello@thedesertdispatch.test".into(), subject: "Tonight".into(), body, bulk: true, ..Default::default() };
        let e = crate::imap::Entry { uid: 0, id: 1899, key: "1899".into(), thread: 1899, link: String::new(), seen: false };
        s.store.add(demo::GMAIL, &e, now + 1, &m, true).unwrap();
        s.prefer(|p| { p.arrives.insert("newsletters".into(), 17); }, tx);
        s.refresh();
    });
    assert!(!here(&w, 1899) && here(&w, 1804));
    assert!(w.rt.state.coming(now).is_some_and(|(n, next)| n >= 1 && next > now));
    w.with(|s, tx| s.command("coming", tx));
    assert!(w.rt.state.rows.iter().any(|r| r.thread == 1899));
    // Its hour comes around.
    let m = w.rt.state.mail.iter().find(|m| m.id == 1899).unwrap().clone();
    assert!(!w.rt.state.is_coming(&m, now + 86_400 + 60) && w.rt.state.is_delivered(now, now + 86_400));
}

#[test]
fn codes_senders_leave_in_are_taken_out_and_typed_ones_stay() {
    use crate::message::uncoded;
    assert_eq!(uncoded("Proxibid &zwnj; &zwnj; Land for sale"), "Proxibid   Land for sale");
    assert_eq!(uncoded("We&rsquo;re open &ldquo;late&rdquo;"), "We’re open “late”");
    assert_eq!(uncoded("Write &nbsp; for a space"), "Write &nbsp; for a space");
    assert_eq!(uncoded("Q&A; and more"), "Q&A; and more");
}

#[test]
fn a_sweep_goes_one_at_a_time_until_the_clock_runs_out() {
    let mut w = Window::open(demo::inbox);
    let was = w.rt.state.mail.len();
    w.with(|s, tx| s.command("sweep", tx));
    let n = w.rt.state.sweep.threads.len();
    assert!(n > 5 && w.rt.find("sweep-subject").is_some());
    let first = w.rt.state.sweep_mail().unwrap().thread;
    w.keys("e");
    assert!(w.rt.state.mail.iter().all(|m| m.thread != first));
    w.keys("z");
    assert_eq!((w.rt.state.mail.len(), w.rt.state.sweep_mail().unwrap().thread), (was, first), "and back");
    w.keys("kq");
    assert_eq!(w.rt.state.in_pile(crate::piles::Pile::Later), 1);
    w.with(|s, tx| {
        s.poll_sweep(1000.0, tx);
        s.sweep.ends = Some(1000.5);
        s.poll_sweep(1001.0, tx);
    });
    assert!(w.rt.state.sweep.over && w.rt.find("sweep-more").is_some());
    assert_eq!(w.rt.state.sweep_told(), "1 to answer later, 1 kept");
    w.click("sweep-more");
    assert!(!w.rt.state.sweep.over && w.rt.state.sweep.at == 2);
}

#[test]
fn going_through_new_mail_only_brings_up_what_is_unread() {
    let mut w = Window::open(demo::inbox);
    let new: std::collections::HashSet<i64> = w.rt.state.mail.iter().filter(|m| !m.seen).map(|m| m.thread).collect();
    w.with(|s, tx| s.command("power", tx));
    assert!(!w.rt.state.sweep.timed && w.rt.state.sweep.threads.iter().all(|t| new.contains(t)));
    for _ in 0..w.rt.state.sweep.threads.len() {
        w.keys("k");
    }
    assert!(w.rt.state.sweep.over);
    w.with(|s, tx| s.command("power", tx));
    assert_eq!(w.rt.state.notice.as_ref().unwrap().text, "Nothing new to go through");
}

#[test]
fn the_cover_hides_what_was_read_and_lifts() {
    let mut w = Window::open(demo::inbox);
    let all = w.rt.state.rows.len();
    let seen = w.rt.state.rows.iter().filter(|r| !r.unread && !r.pinned).count();
    assert!(seen > 0);
    w.with(|s, tx| s.command("cover", tx));
    assert_eq!((w.rt.state.covered, w.rt.state.rows.len()), (seen, all - seen));
    w.click("cover");
    assert_eq!(w.rt.state.rows.len(), all);
}

/// How long things take on a real mailbox: LETTERS_DB=<a copy> cargo test --release --lib measure -- --ignored --nocapture
#[test]
#[ignore]
fn measure() {
    let path = std::env::var("LETTERS_DB").expect("LETTERS_DB says which copy to open");
    let clock = |name: &str, times: u32, f: &mut dyn FnMut()| {
        let mut all: Vec<f64> = (0..times).map(|_| { let t = std::time::Instant::now(); f(); t.elapsed().as_secs_f64() * 1000.0 }).collect();
        all.sort_by(f64::total_cmp);
        println!("{name:<28}{:>9.2} ms", all[all.len() / 2]);
    };
    let open = || App::with(Store::open(std::path::Path::new(&path)).unwrap(), Credentials::memory());
    open();
    clock("open", 5, &mut || drop(open()));
    let mut s = open();
    // A full inbox, whatever is in it now: everything kept, put back.
    let everything = std::env::var("LETTERS_FULL").is_ok();
    if everything {
        s.store.put_all_back();
    }
    clock("refresh", 9, &mut || s.refresh());
    clock("  the inbox", 9, &mut || drop(s.store.inbox()));
    clock("  who can be left", 9, &mut || drop(s.store.leavable()));
    clock("  junk", 9, &mut || drop(s.store.junk()));
    clock("  invitations", 9, &mut || s.read_invites());
    clock("  the door", 9, &mut || s.answer_door());
    clock("  a code", 9, &mut || s.look_for_code());
    println!("{:<28}{:>9}", "messages in the inbox", s.mail.len());
    clock("list", 9, &mut || s.list());
    clock("today", 9, &mut || s.look_at_today());
    clock("look back", 5, &mut || s.look_back(crate::app::now()));
    let threads: Vec<i64> = s.rows.iter().take(40).map(|r| r.thread).collect();
    let mut i = 0;
    clock("open a conversation", 40, &mut || {
        if let Some(t) = threads.get(i % threads.len().max(1)) {
            s.open = Some(*t);
            s.load();
        }
        i += 1;
    });
    clock("people", 5, &mut || {
        s.look_for_days();
        s.look_for_lost(crate::app::now());
    });
    println!("{:<28}{:>9}", "days found, people lost", format!("{}, {}", s.people.found.len(), s.people.lost.len()));
    clock("money, the first time", 1, &mut || s.read_purse());
    clock("money, after that", 5, &mut || s.read_purse());
    clock("developer page", 3, &mut || s.read_dev());
    if std::env::var("LETTERS_SAY").is_ok() {
        s.find_money();
        s.purse.all.iter().for_each(|t| println!("{:?} | {} | {} | {} | {:?}", t.said.kind, t.mail.name, t.mail.subject.chars().take(70).collect::<String>(), t.said.sum, t.said.by.map(|d| d - crate::app::now() / 86_400)));
        s.read_dev();
        s.dev.errors.iter().take(40).for_each(|e| println!("Broke | {} | {} | {} | {} | {:?}", e.app, e.what.chars().take(90).collect::<String>(), e.place, e.mail.len(), std::env::var_os("HOME").map(|h| crate::dev::find_repos(std::path::Path::new(&h), &e.app))));
        s.dev.history.iter().for_each(|(n, d)| println!("App | {n} | {}", d.iter().map(|x| match x { Some(true) => '+', Some(false) => 'x', None => '.' }).collect::<String>()));
        s.ideas().iter().for_each(|i| println!("Idea | {} | {}", i.what, i.why));
        s.bills.iter().for_each(|b| println!("Bill | {} | {:?}", b.name, b.amount));
    }
    clock("search", 5, &mut || drop(s.store.search("invoice december", true)));
    clock("search, the old way", 5, &mut || drop(s.store.search_by_reading("invoice december")));
    for q in ["i", "in", "inv", "invoice", "invoice over $50 last month", "pdf this year"] {
        clock(&format!("typing {q:?}"), 5, &mut || {
            s.search = rune::TextEdit::new(q);
            s.list();
        });
        println!("{:<28}{:>9}", "  conversations", s.rows.len());
    }
}

#[test]
fn pages_are_kept_packed_and_older_ones_are_packed_once() {
    let path = std::env::temp_dir().join(format!("letters-packed-{}.db", std::process::id()));
    std::fs::remove_file(&path).ok();
    let page = format!("<p>{}</p>", "Grüße, hello again. ".repeat(500));
    drop(Store::open(&path).unwrap());
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute("INSERT INTO html VALUES (7, ?)", [&page]).unwrap();
    db.execute("DELETE FROM setting WHERE name = 'pages packed'", []).unwrap();
    drop(db);
    let s = Store::open(&path).unwrap();
    assert_eq!(s.html(7).as_deref(), Some(page.as_str()));
    assert!(s.has_html(7) && !s.has_html(8) && s.html(8).is_none());
    let db = rusqlite::Connection::open(&path).unwrap();
    let (kind, size): (String, usize) = db.query_row("SELECT typeof(html), length(html) FROM html", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert!(kind == "blob" && size * 5 < page.len(), "{kind} {size}");
    std::fs::remove_file(&path).ok();
}

#[test]
fn what_a_message_answers_is_found_with_an_index() {
    let s = Store::memory();
    assert!(s.plan_of_by_message().contains("mail_message"), "{}", s.plan_of_by_message());
    assert!(s.plan_of_leavable().contains("mail_leave"), "{}", s.plan_of_leavable());
}

/// Puts a survey in and gives the page its question back, the way the page's own button does.
fn look_for_old(w: &mut Window, kinds: crate::imap::Kinds) -> crate::imap::Want {
    w.with(|s, tx| s.open_room(tx));
    w.click("room-tab-1");
    w.with(|s, _| {
        s.room.kinds = kinds;
        s.look_for_old();
    });
    crate::imap::Want::Old(kinds, crate::app::now() - 365 * 86_400)
}

#[test]
fn old_offers_are_listed_first_and_go_only_after_a_second_yes() {
    let g = gmail();
    for i in 10..15 {
        g.lock().unwrap().deliver(i, "Deals <deals@b.test>", "Old sale", "category:promotions");
    }
    g.lock().unwrap().deliver(20, "Shop <shop@c.test>", "Your order has shipped", "category:promotions");
    g.lock().unwrap().deliver(21, "Priya <priya@a.test>", "A sale I liked", "category:promotions");
    let mut w = Window::open(signed_in);
    w.sync(&g, PASSWORD);
    w.with(|s, _| s.store.trust("priya@a.test", true).unwrap());
    let want = look_for_old(&mut w, crate::imap::Kinds::Offers);
    w.with(|s, _| s.room.expect(want.clone()));
    w.jobs.push(Job::Survey(want));
    w.sync(&g, PASSWORD);
    let asked = g.lock().unwrap().log.iter().find(|l| l.contains("category:promotions")).cloned().unwrap();
    assert!(asked.contains("before:") && asked.contains("-is:starred"), "{asked}");
    let r = &w.rt.state.room;
    assert_eq!((r.found.len(), r.picked.len(), r.spared), (5, 5, 2), "an order and someone they write to are left out");
    assert!(r.found.iter().all(|l| l.address == "deals@b.test" && l.size > 0 && l.subject == "Old sale"));

    let some: Vec<_> = r.found.clone();
    w.with(|s, _| s.bin_picked());
    assert_eq!(w.rt.state.room.moving, 0, "nothing goes without a yes");
    w.with(|s, _| {
        // One stays.
        s.room.picked.remove(&s.room.found[0].entry.id);
        s.room.sure = true;
        s.bin_picked();
    });
    w.jobs.push(Job::Bin(some[1..].to_vec()));
    w.sync(&g, PASSWORD);
    assert_eq!(g.lock().unwrap().trash.len(), 4);
    assert_eq!(w.rt.state.room.found.len(), 1);
    assert!(w.subjects().iter().filter(|s| **s == "Old sale").count() == 1, "they're gone from here too: {:?}", w.subjects());
}

#[test]
fn large_mail_is_found_and_numbers_from_another_time_move_nothing() {
    let c = cloud();
    c.lock().unwrap().folders.insert("Deleted Messages".into(), BTreeMap::new());
    c.lock().unwrap().deliver("Message-ID: <big@x.test>\r\n", "Dana <dana@a.test>", "Photos", &"x".repeat(1_200_000));
    let mut w = with_cloud(&c);
    w.sync_cloud(&c);
    w.with(|s, tx| s.open_room(tx));
    let want = crate::imap::Want::Large(1_000_000);
    w.with(|s, _| s.room.expect(want.clone()));
    w.jobs.push(Job::Survey(want));
    w.sync_cloud(&c);
    let found = w.rt.state.room.found.clone();
    assert_eq!(found.iter().map(|l| l.subject.as_str()).collect::<Vec<_>>(), ["Photos"]);
    assert!(w.rt.state.room.picked.is_empty(), "nothing is picked for them");
    let mut stale = found.clone();
    stale[0].validity += 1;
    w.jobs.push(Job::Bin(stale));
    w.sync_cloud(&c);
    assert!(c.lock().unwrap().subjects("Deleted Messages").is_empty(), "the numbers mean something else by now");
    w.jobs.push(Job::Bin(found));
    w.sync_cloud(&c);
    assert_eq!(c.lock().unwrap().subjects("Deleted Messages"), ["Photos"]);
    let went = w.rt.state.room.went.clone();
    assert_eq!(went.len(), 1);
    w.jobs.push(Job::Unbin(went));
    w.sync_cloud(&c);
    assert!(c.lock().unwrap().subjects("Deleted Messages").is_empty());
    assert!(c.lock().unwrap().subjects("INBOX").contains(&"Photos"));
    assert!(w.rt.state.room.went.is_empty() && !w.rt.state.room.coming_back);
}

#[test]
fn a_message_that_came_twice_keeps_one() {
    let mut w = Window::open(signed_in);
    let body = "The same words, long enough to be told from a short thank-you note.";
    w.with(|s, _| {
        for (id, at) in [(901, 1_000), (902, 1_060), (903, 90_000)] {
            demo::put_body(s, id, "Harbor News", "news@harbor.test", "This week", body, at);
        }
        s.refresh();
    });
    w.with(|s, tx| s.open_room(tx));
    w.click("room-tab-2");
    let ids: Vec<Vec<i64>> = w.rt.state.room.twice.iter().map(|a| a.iter().map(|m| m.id).collect()).collect();
    assert_eq!(ids, [[901, 902]], "one a day later with the same words is another message");
    w.click("copies-0");
    assert!(w.rt.state.room.twice.is_empty());
    assert!(w.rt.state.store.get(901).unwrap().is_some_and(|m| w.rt.state.mail.iter().any(|x| x.id == m.id)));
    assert!(w.rt.state.mail.iter().all(|m| m.id != 902));
}

#[test]
fn mail_comes_back_out_of_the_trash_to_where_it_belongs() {
    let c = cloud();
    {
        let mut c = c.lock().unwrap();
        for f in ["Deleted Messages", "Sent Messages", "Archive"] {
            c.folders.insert(f.into(), BTreeMap::new());
        }
        let raw = |id: &str, from: &str, subject: &str| (format!("Message-ID: <{id}@x.test>\r\nFrom: {from}\r\nSubject: {subject}\r\n\r\nHi\r\n"), true, false);
        c.put("Deleted Messages", raw("m1", "Alex <am@morganhouse.test>", "My invoice"));
        c.put("Deleted Messages", raw("m2", "Dana <dana@a.test>", "Hers"));
        c.put("Deleted Messages", raw("m3", "Deals <deals@b.test>", "Rubbish"));
    }
    let mut w = with_cloud(&c);
    w.sync_cloud(&c);
    w.with(|s, tx| s.open_room(tx));
    w.click("room-tab-3");
    w.jobs.push(Job::Survey(crate::imap::Want::Trash));
    w.sync_cloud(&c);
    let found = w.rt.state.room.found.clone();
    assert_eq!(found.len(), 3);
    w.with(|s, _| {
        s.room.picked = s.room.found.iter().filter(|l| l.subject != "Rubbish").map(|l| l.entry.id).collect();
        // The other button's job does nothing here.
        s.room.sure = true;
        s.bin_picked();
        assert_eq!(s.room.moving, 0);
        s.refile_picked();
    });
    let of = |s: &str| found.iter().filter(|l| l.subject == s).cloned().collect::<Vec<_>>();
    w.jobs.push(Job::Refile(of("My invoice"), of("Hers")));
    w.sync_cloud(&c);
    let c = c.lock().unwrap();
    assert_eq!((c.subjects("Sent Messages"), c.subjects("Archive"), c.subjects("Deleted Messages")), (vec!["My invoice"], vec!["Hers"], vec!["Rubbish"]));
    assert_eq!(w.rt.state.room.found.len(), 1);
}

#[test]
fn what_they_asked_is_answered_one_by_one() {
    let mut w = Window::open(signed_in);
    w.with(|s, tx| {
        let m = crate::message::Parsed {
            name: "Priya".into(), address: "priya@a.test".into(), subject: "Launch".into(), body: "Can you send the logo files? Also, when does the launch start?".into(),
            extra: crate::message::Extra { message_id: "q1@a.test".into(), ..Default::default() }, ..Default::default()
        };
        let e = crate::imap::Entry { uid: 0, id: 950, key: "950".into(), thread: 950, link: String::new(), seen: false };
        s.store.add(demo::GMAIL, &e, crate::app::now(), &m, true).unwrap();
        s.refresh();
        s.show(950, tx);
        s.command("reply", tx);
    });
    w.click("blanks");
    w.keys("They’re on their way\n");
    w.keys("Thursday\n");
    let body = w.rt.state.writing.as_ref().unwrap().body.text.to_string();
    assert_eq!(body, "> Can you send the logo files?\n\nThey’re on their way\n\n> Also, when does the launch start?\n\nThursday");
    assert!(w.rt.find("blanks").is_none());
}

#[test]
fn one_message_goes_to_each_alone_and_all_come_back_at_once() {
    let mut w = Window::open(signed_in);
    w.with(|s, tx| s.command("write", tx));
    w.with(|s, _| {
        let d = s.writing.as_mut().unwrap();
        d.to = rune::TextEdit::new("\"Ann Lee\" <ann@a.test>, bo@b.test, \"Cy Roe\" <cy@c.test>");
        d.subject = rune::TextEdit::new("Hello {name}");
        d.body = rune::TextEdit::new("Hi {name}, are you in?");
    });
    w.frames(2);
    w.click("apart");
    w.with(|s, _| s.writing.as_mut().unwrap().cc = rune::TextEdit::new("dee@d.test"));
    w.with(|s, tx| s.send(tx));
    assert!(w.rt.state.writing.as_ref().unwrap().trouble.as_ref().unwrap().contains("no one to copy"));
    w.with(|s, _| s.writing.as_mut().unwrap().cc = rune::TextEdit::new(""));
    w.with(|s, tx| s.send(tx));
    let s = &w.rt.state;
    assert!(s.writing.is_none(), "{:?}", s.writing.as_ref().map(|w| (&w.trouble, &w.notes)));
    let went: Vec<_> = s.outbox.iter().map(|(id, _)| s.store.draft(*id).unwrap()).collect();
    assert_eq!(went.iter().map(|d| d.body.as_str()).collect::<Vec<_>>(), ["Hi Ann, are you in?", "Hi there, are you in?", "Hi Cy, are you in?"]);
    assert!(went.iter().all(|d| crate::compose::people(&d.to).unwrap().len() == 1 && !d.apart && d.cc.is_empty()));
    assert!(s.outbox[2].1 > s.outbox[1].1 && s.outbox[1].1 > s.outbox[0].1, "a few seconds apart");

    // The first has gone when it's called back, so only the others are left on it.
    let first = went[0].id;
    w.with(|s, tx| {
        s.outbox.retain(|(id, _)| *id != first);
        s.store.drop_draft(first).unwrap();
        s.unsend(tx);
    });
    let s = &w.rt.state;
    assert!(s.outbox.is_empty());
    let d = &s.writing.as_ref().unwrap().draft;
    assert_eq!((d.to.as_str(), d.body.as_str(), d.apart), ("bo@b.test, \"Cy Roe\" <cy@c.test>", "Hi {name}, are you in?", true));
    assert_eq!(s.store.drafts().unwrap().len(), 1);
}

#[test]
fn a_person_can_have_a_signature_of_their_own_and_a_template_starts_a_message() {
    let mut w = Window::open(signed_in);
    w.with(|s, tx| {
        s.store.set_setting(&format!("signature {}", demo::GMAIL), "Alex Morgan\nStudio").unwrap();
        s.command("write", tx);
        let d = s.writing.as_mut().unwrap();
        d.to = rune::TextEdit::new("ann@a.test");
        d.subject = rune::TextEdit::new("Weekly update");
        d.body = rune::TextEdit::new("Here’s where we are.");
    });
    w.frames(2);
    w.click("sign-for");
    w.with(|s, _| s.writing.as_mut().unwrap().signing = Some(rune::TextEdit::new("T.")));
    w.frames(1);
    w.click("keep-signing");
    let of = |s: &App, to: &str| s.signed(&crate::compose::Draft { from: demo::GMAIL.into(), to: to.into(), ..Default::default() });
    assert_eq!((of(&w.rt.state, "ann@a.test"), of(&w.rt.state, "bo@b.test")), ("T.".into(), "Alex Morgan\nStudio".into()));
    assert_eq!(of(&w.rt.state, "ann@a.test, bo@b.test"), "Alex Morgan\nStudio", "two people get the usual one");
    w.with(|s, tx| {
        s.command("keep-template", tx);
        s.stop_writing(tx);
        s.use_template("template 0001", tx);
    });
    let d = w.rt.state.writing.as_ref().unwrap();
    assert_eq!((d.to.text.as_ref(), d.subject.text.as_ref(), d.body.text.as_ref()), ("ann@a.test", "Weekly update", "Here’s where we are."));
}

#[test]
fn pins_sent_and_the_archive_have_places_of_their_own() {
    let mut w = Window::open(signed_in);
    let now = crate::app::now();
    w.with(|s, _| {
        for (id, thread, from, to, subject, inbox) in [
            (960, 960, "ann@a.test", demo::GMAIL, "Lease", false),
            (961, 961, demo::GMAIL, "\"Bo Li\" <bo@b.test>", "Quote", false),
            (962, 962, "cy@c.test", demo::GMAIL, "Today", true),
        ] {
            let m = crate::message::Parsed { name: from.into(), address: from.into(), to: to.into(), subject: subject.into(), body: "Hi".into(), ..Default::default() };
            let e = crate::imap::Entry { uid: 0, id, key: id.to_string(), thread, link: String::new(), seen: true };
            s.store.add(demo::GMAIL, &e, now - id, &m, inbox).unwrap();
        }
        s.pin(960);
        s.refresh();
    });
    let listed = |w: &Window| w.rt.state.rows.iter().map(|r| (r.name.clone(), r.subject.clone())).collect::<Vec<_>>();
    w.click("pins");
    assert_eq!(listed(&w), [("ann@a.test".into(), "Lease".into())], "pinned, and archived");
    w.with(|s, tx| s.show(960, tx));
    assert_eq!(w.rt.state.letters.len(), 1, "it opens from there");
    w.click("sent");
    assert_eq!(listed(&w), [("Bo Li".into(), "Quote".into())], "it says who it went to");
    w.click("kept");
    assert_eq!(listed(&w).iter().map(|r| r.1.as_str()).collect::<Vec<_>>(), ["Lease", "Quote"]);
    w.click("trash");
    assert!(w.rt.state.page == crate::app::Page::Room && w.rt.state.room.tab == crate::room::Tab::Trash);

    // Shutting a part hides what's in it, and stays that way.
    assert!(w.rt.find("files").is_some());
    w.click("fold-tools");
    w.frames(2);
    assert!(w.rt.find("files").is_none() && w.rt.state.prefs.shut == ["tools"]);
    let a = w.rt.state.color_of(demo::GMAIL);
    w.with(|s, _| s.set_color(demo::GMAIL, 5));
    assert!(w.rt.state.color_of(demo::GMAIL) != a);
}

#[test]
fn a_picture_is_marked_up_in_place_of_the_message_and_goes_back_to_it() {
    let dir = std::env::temp_dir().join(format!("letters-ink-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Shot.png");
    std::fs::write(&file, crate::ink::Picture { w: 300, h: 200, rgba: [250, 250, 250, 255].repeat(300 * 200) }.png()).unwrap();
    let mut w = Window::open(signed_in);
    w.with(|s, tx| s.command("write", tx));
    w.with(|s, _| {
        let d = s.writing.as_mut().unwrap();
        d.files.push(file.clone());
        d.body = rune::TextEdit::new("Look:");
        d.body.set_selection(5, 5);
        s.read_shots();
    });
    w.frames(2);
    w.click("inline-0");
    assert_eq!(w.rt.state.writing.as_ref().unwrap().body.text.to_string(), "Look:\n\n![Shot.png]\n\n");
    w.click("ink-0");
    w.frames(2);
    assert!(w.rt.find("search").is_none() && w.rt.find("ink").is_some(), "it has the window to itself");
    w.click("ink-hide");
    w.with(|s, _| {
        let i = s.ink.as_mut().unwrap();
        i.drag = Some(((10.0, 10.0), (100.0, 60.0)));
        i.finish();
        i.tool = crate::ink::Tool::Crop;
        i.drag = Some(((0.0, 0.0), (150.0, 100.0)));
        i.finish();
    });
    w.frames(2);
    w.click("ink-done");
    assert!(w.rt.state.ink.is_none() && w.rt.state.writing.is_some());
    assert_eq!(crate::ink::Picture::read(&file).map(|p| (p.w, p.h)), Some((150, 100)));
    w.click("inline-0");
    assert_eq!(w.rt.state.writing.as_ref().unwrap().body.text.trim(), "Look:");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn messages_in_windows_of_their_own_dont_mix() {
    let mut w = Window::open(signed_in);
    let start = |w: &mut Window, subject: &str| {
        w.with(|s, tx| s.command("write", tx));
        w.with(|s, _| s.writing.as_mut().unwrap().subject = rune::TextEdit::new(subject));
    };
    let subject = |s: &App| s.writing.as_ref().map(|w| w.subject.text.to_string());
    start(&mut w, "One");
    w.with(|s, tx| s.command("own-window", tx));
    assert!(w.rt.state.writing.is_none() && w.rt.state.page == crate::app::Page::Read, "the main window is back to the mail");
    start(&mut w, "Two");
    w.with(|s, tx| s.command("own-window", tx));
    start(&mut w, "Three");
    w.with(|s, tx| {
        for (key, is) in [("desk 1", "One"), ("desk 2", "Two")] {
            s.enter_window(Some(key));
            assert_eq!(subject(s).as_deref(), Some(is));
            assert!(s.at_desk());
            s.writing.as_mut().unwrap().body = rune::TextEdit::new(format!("Body of {is}"));
            s.save_writing();
            s.leave_window(Some(key));
        }
        assert_eq!(subject(s).as_deref(), Some("Three"));
        s.enter_window(Some("main"));
        s.leave_window(Some("main"));
        assert_eq!(subject(s).as_deref(), Some("Three"), "the main window is itself");
        // Closing one keeps it as a draft and leaves the others be.
        s.enter_window(Some("desk 1"));
        s.shut_desk(tx);
        s.leave_window(Some("desk 1"));
        assert_eq!(subject(s).as_deref(), Some("Three"));
    });
    let s = &w.rt.state;
    assert_eq!(s.desks.all.len(), 1);
    let one = s.store.drafts().unwrap().into_iter().find(|d| d.subject == "One").unwrap();
    assert_eq!(one.body, "Body of One");
    let two = s.store.drafts().unwrap().into_iter().find(|d| d.subject == "Two").unwrap().id;
    assert_eq!(s.desk_of(two).as_deref(), Some("desk 2"));
    w.with(|s, tx| s.discard(two, tx));
    assert!(w.rt.state.desks.all["desk 2"].writing.is_none(), "thrown away, so its window closes");
}

#[test]
fn a_pass_phrase_lets_a_stranger_in_but_never_someone_blocked() {
    let mut w = Window::open(demo::door);
    let put = |w: &mut Window, id: i64, address: &str, body: &str| w.with(|s, _| {
        let m = crate::message::Parsed { name: "X".into(), address: address.into(), subject: "Hello".into(), body: body.into(), ..Default::default() };
        s.store.add(demo::GMAIL, &crate::imap::Entry { uid: 0, id, key: id.to_string(), thread: 7000 + id, link: String::new(), seen: false }, crate::app::now(), &m, true).unwrap();
        s.refresh();
    });
    put(&mut w, 1, "stranger@far.test", "Alex said to say Blue-Heron, so here it is.");
    let held = |w: &Window, a: &str| w.rt.state.callers(None).iter().any(|c| c.address == a);
    assert!(held(&w, "stranger@far.test"));
    // One that's set later is looked for in what already waits.
    w.with(|s, _| {
        s.store.set_setting("pass phrase", "blue heron").unwrap();
        s.refresh();
    });
    assert!(!held(&w, "stranger@far.test"));
    assert_eq!(w.rt.state.store.gate_says("stranger@far.test"), Some(true));
    w.with(|s, _| s.set_gate("bad@far.test", false, "test"));
    put(&mut w, 2, "bad@far.test", "blue heron");
    assert_ne!(w.rt.state.lists_say.get("bad@far.test"), Some(&true));
    // Something short would let anyone in, so it does nothing.
    w.with(|s, _| s.store.set_setting("pass phrase", "hi").unwrap());
    put(&mut w, 3, "third@far.test", "hi");
    assert!(held(&w, "third@far.test"));
}

#[test]
fn people_have_notes_groups_days_and_a_way_through_the_night() {
    let mut w = Window::open(demo::people);
    w.with(|s, tx| {
        assert!(s.is_important("PRIYA@northfork.test") && s.is_important("uncle@halefamily.test") && !s.is_important("x@else.test"));
        assert_eq!(s.sound_for("dana@whitlock.test"), Some("Glass"));
        s.open_folk(tx);
        assert_eq!(s.people.found.iter().map(|f| (f.address.as_str(), f.day.month, f.day.day)).collect::<Vec<_>>(), [("dana@whitlock.test", 1, 6)]);
        assert_eq!(s.people.lost.iter().map(|l| l.address.as_str()).collect::<Vec<_>>(), ["marcus@halefamily.test"]);
        assert!(s.days_soon(crate::app::now()).iter().any(|d| d.title.contains("Priya") && d.days == 3));
        s.take_day(0, false);
        s.look_for_days();
        assert!(s.people.found.is_empty(), "one that's wrong isn't brought up again");
        s.open_circle(1, tx);
        assert!(s.shelf == crate::app::Shelf::Group);
    });
    w.frames(3);
    let app = &w.rt.state;
    let shown = app.store.from_any(&app.people.circles[1].who, 50).unwrap();
    assert!(!shown.is_empty() && shown.iter().all(|t| app.mail.iter().any(|m| m.thread == *t && m.address.ends_with("@northfork.test"))));
    // A note, a new group, and someone in it.
    w.with(|s, tx| {
        s.open_person("dana@whitlock.test", tx);
        s.note_on("dana@whitlock.test", tx);
        s.people.noting.as_mut().unwrap().1 = rune::TextEdit::new("Allergic to dogs");
        s.keep_person_note();
        s.people.naming = rune::TextEdit::new("Neighbors");
        s.new_circle();
        s.in_circle(2, "Dana@Whitlock.test");
        s.read_people();
        assert_eq!(s.folk("dana@whitlock.test").note, "Allergic to dogs");
        assert_eq!(s.people.circles[2].who, ["dana@whitlock.test"]);
        s.in_circle(2, "dana@whitlock.test");
        assert!(s.people.circles[2].who.is_empty());
        s.open_person("priya@northfork.test", tx);
        assert_eq!((s.person.card.title.as_str(), s.person.card.phone.as_str()), ("Creative Director", "(480) 555-0118"));
    });
    w.click("person-important");
    assert!(!w.rt.state.folk("priya@northfork.test").important && !w.rt.state.folk("priya@northfork.test").note.is_empty());
}

#[test]
fn contacts_and_the_people_in_the_mail_are_one_list() {
    use crate::book::{Row, Which};
    let mut w = Window::open(demo::contacts);
    w.with(|s, tx| s.command("folk", tx));
    let names = |w: &Window| w.rt.state.book.people.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
    let all = names(&w);
    // Someone in both is there once, by the name on their card, and nobody's own address is listed.
    assert_eq!(all.iter().filter(|n| *n == "Priya Raman").count(), 1);
    assert!(all.contains(&"Marcus Hale".to_string()) && all.contains(&"Aunt Rosa".to_string()) && !all.iter().any(|n| n.contains("Alex Morgan")), "{all:?}");
    assert!(matches!(w.rt.state.book.rows[0], Row::Letter('A')));
    let find = |w: &mut Window, words: &str| {
        let words = words.to_string();
        w.with(move |s, _| {
            s.book.query = rune::TextEdit::new(words.clone());
            s.list_book();
        });
        names(w)
    };
    assert_eq!(find(&mut w, "roof"), ["Ines Okafor"]);
    assert_eq!(find(&mut w, "555-0177"), ["Dana Whitlock"]);
    assert!(find(&mut w, "nobody at all").is_empty());
    find(&mut w, "");
    w.with(|s, _| {
        s.book.which = Which::Mail;
        s.list_book();
        assert!(s.book.people.iter().all(|e| !e.card) && !s.book.people.is_empty());
        s.book.which = Which::Everyone;
        s.list_book();
    });
    // A card says how to reach someone, and the keys go through the list.
    w.frames(4);
    w.click("who-ben@citymagazine.test");
    assert_eq!(w.rt.state.person.name, "Ben Castellano");
    w.with(|s, tx| s.pick_person("priya@northfork.test", tx));
    w.frames(3);
    assert!(w.rt.find("person-call").is_some() && w.rt.find("card-phone-0").is_some() && w.rt.find("card-add-found").is_some() && w.rt.find("person-date-0").is_some());
    assert_eq!(w.rt.state.person.addresses, ["priya@northfork.test", "priya.raman@example.test"]);
    w.keys("k");
    assert_ne!(w.rt.state.book.picked.as_deref(), Some("priya@northfork.test"));
    w.with(|s, tx| s.pick_person("card 6", tx));
    w.frames(3);
    assert!(w.rt.find("person-call").is_some() && w.rt.find("person-write").is_none(), "there's no address to write to");
    // Changing one: what can't be saved says so, and nothing leaves until it can.
    w.click("person-contacts");
    w.with(|s, _| {
        s.book.edit.as_mut().unwrap().birthday = rune::TextEdit::new("soon");
        s.save_card();
        assert!(s.book.edit.as_ref().unwrap().trouble.as_ref().unwrap().contains("birthday"));
        s.book.edit.as_mut().unwrap().emails[0].1 = rune::TextEdit::new("not an address");
        s.save_card();
        assert!(s.book.edit.as_ref().unwrap().trouble.as_ref().unwrap().contains("isn’t an email"));
    });
    w.rt.key(KeyEvent::from(Key::Escape));
    w.frames(2);
    if w.rt.state.book.edit.is_some() {
        w.click("card-cancel");
    }
    // Someone who only writes here starts with what their mail says.
    w.with(|s, tx| s.pick_person("marcus@halefamily.test", tx));
    w.frames(3);
    w.click("person-contacts");
    let e = w.rt.state.book.edit.as_ref().unwrap();
    assert_eq!((e.id.as_str(), &*e.given.text, &*e.family.text, &*e.emails[0].1.text), ("", "Marcus", "Hale", "marcus@halefamily.test"));
    // Birthdays in Contacts are on the list of days, and lists there can be groups.
    w.with(|s, tx| {
        assert!(s.all_days().iter().any(|(k, d)| k == "dana@whitlock.test" && (d.month, d.day) == (1, 6)));
        assert!(s.all_days().iter().filter(|(k, d)| k == "priya@northfork.test" && d.what == "Birthday").all(|(_, d)| (d.month, d.day) == (3, 3)));
        s.bring_lists();
        assert!(s.people.circles.iter().any(|c| c.name == "Neighbors" && c.who == ["theo@lindqvist.test"]) && s.lists_left().is_empty());
        s.book.edit = None;
        // And a message can be addressed to someone who's never written.
        s.write_new(tx);
        s.writing.as_mut().unwrap().to = rune::TextEdit::new("lena");
        assert_eq!(s.suggested(), [("Lena Hartmann".to_string(), "lena@hartmannvale.test".to_string())]);
    });
}

#[test]
fn projects_hold_conversations_at_their_steps() {
    let mut w = Window::open(demo::projects);
    w.with(|s, tx| {
        s.open_projects(tx);
        assert_eq!((s.plans.shown.talks.len(), s.plans.shown.files.len()), (3, 3));
        let tile = s.plans.shown.talks.iter().find(|t| t.newest.subject.contains("Tile")).unwrap().clone();
        assert!(tile.yours && tile.step == 0);
        s.step_to(tile.newest.thread, Some(3));
        s.step_to(tile.newest.thread, Some(99));
        assert_eq!(s.plans.shown.talks.iter().find(|t| t.newest.id == tile.newest.id).unwrap().step, 3);
        s.step_to(tile.newest.thread, None);
        assert_eq!(s.plans.shown.talks.len(), 2);
        // A new one, kept, with a conversation that can only be in it once.
        s.plans.naming = rune::TextEdit::new("Job hunt");
        s.new_project("jobs");
        s.plans.naming = rune::TextEdit::new("job hunt");
        s.new_project("work");
        assert_eq!(s.plans.all.len(), 3);
        s.picked_project("to-project 2", &[tile.newest.thread], tx);
        s.picked_project("to-project 2", &[tile.newest.thread], tx);
        s.read_projects();
        assert_eq!((s.plans.all[2].talks.len(), s.plans.all[2].steps.len()), (1, 5));
        s.drop_project();
        assert_eq!(s.plans.all.len(), 2);
        assert!(s.store.get(501).unwrap().is_some(), "its mail stays");
        s.show(5030, tx);
    });
    w.frames(2);
    w.click("off-0");
    assert_eq!(w.rt.state.person.address, "lee@medinacabinets.test");
}

#[test]
fn the_calendar_adds_moves_and_offers_times() {
    let mut w = Window::open(demo::week_ahead);
    w.with(|s, tx| s.command("agenda", tx));
    w.frames(3);
    // Pressing an empty hour starts an event there.
    w.click("col-0");
    let draft = w.rt.state.drafted().expect("a time was pressed");
    let slot = draft.starts;
    assert_eq!((slot % 1800, draft.ends - slot, draft.title.as_str()), (0, 3600, "New event"));
    w.keys("Picnic");
    assert_eq!(w.rt.state.drafted().unwrap().title, "Picnic", "the cursor is in its name");
    // Pressing another day moves it, and keeps its name.
    w.click("col-1");
    let moved = w.rt.state.drafted().unwrap();
    assert_eq!((moved.title.as_str(), moved.starts), ("Picnic", slot + 86_400));
    w.with(|s, _| {
        s.agenda.edit.as_mut().unwrap().when = rune::TextEdit::new("3pm");
        assert_eq!(s.drafted().unwrap().starts, crate::cal::midnight(moved.starts) + 15 * 3600);
        s.stretch_event(&moved, 1800);
        assert_eq!(s.drafted().unwrap().ends, moved.ends + 1800);
    });
    w.rt.key(KeyEvent::from(Key::Escape));
    w.frames(2);
    assert!(w.rt.state.agenda.open.is_none() && w.rt.state.agenda.edit.is_none());
    // All day, from the top of a day or from the month. Adding it leaves it there.
    w.click("all-1");
    assert!(w.rt.state.drafted().unwrap().whole);
    w.with(|s, _| {
        s.agenda.edit.as_mut().unwrap().when = rune::TextEdit::new("1pm");
        let d = s.drafted().unwrap();
        assert_eq!((d.whole, d.starts), (false, crate::cal::midnight(moved.starts) + 13 * 3600), "a time keeps the day");
    });
    w.click("date-cancel");
    w.with(|s, _| s.turn_agenda(crate::agenda::View::Month, slot));
    w.frames(2);
    w.click("month-2-3");
    w.keys("Fair");
    let n = w.rt.state.agenda.all.len();
    w.click("date-save");
    assert!(w.rt.state.agenda.open.is_none() && w.rt.state.agenda.all.len() == n + 1 && w.rt.state.agenda.all[n].title == "Fair");
    w.click("month-2-3-day");
    assert_eq!(w.rt.state.agenda.view, crate::agenda::View::Day);
    w.with(|s, tx| {
        s.turn_agenda(crate::agenda::View::Week, slot);
        s.new_event("Picnic", Some(slot), tx);
    });
    w.frames(3);
    assert_eq!(crate::agenda::read(&w.rt.state.agenda.adding.as_ref().unwrap().0.text, Some(slot), crate::app::now()).unwrap().1, slot);
    w.click("event-drop");
    assert!(w.rt.state.agenda.adding.is_none());
    w.with(|s, _| {
        let find = |s: &App, t: &str| s.agenda.all.iter().find(|b| b.title == t).cloned().unwrap();
        let dentist = find(s, "Dentist");
        s.move_event(&dentist, 3600);
        assert_eq!(find(s, "Dentist").starts, dentist.starts + 3600);
        // One that other people are on is left to the Calendar app.
        let review = find(s, "Design review");
        s.move_event(&review, 3600);
        assert_eq!(find(s, "Design review").starts, review.starts);
        s.agenda.coming = vec![review.clone()];
        assert!(s.next_meeting(review.starts - 600).unwrap().1.contains("meet.google.com"));
        assert!(s.next_meeting(review.starts - 3600).is_none() && s.next_meeting(review.ends).is_none());
    });
    for id in ["agenda-month", "agenda-next", "agenda-back", "agenda-now", "agenda-day", "agenda-week"] {
        w.click(id);
    }
    assert_eq!(w.rt.state.agenda.view, crate::agenda::View::Week);
    w.with(|s, tx| {
        s.command("write", tx);
        s.put_times(&[slot, slot + 86_400]);
        let body = s.writing.as_ref().unwrap().body.text.to_string();
        assert!(body.starts_with("Would one of these work?") && body.matches("\n- ").count() == 2, "{body}");
    });
}

#[test]
fn an_event_is_read_and_changed_in_its_panel() {
    let mut w = Window::open(demo::week_ahead);
    w.with(|s, tx| {
        s.command("agenda", tx);
        let b = s.agenda.all.iter().find(|b| b.title == "Lunch with Priya").cloned().unwrap();
        s.look_at_event(&b);
    });
    w.frames(3);
    assert!(w.rt.find("date-name").is_some() && w.rt.find("date-place").is_some());
    w.click("date-edit");
    w.with(|s, tx| {
        let e = s.agenda.edit.as_mut().unwrap();
        (e.title, e.when) = (rune::TextEdit::new("Dinner"), rune::TextEdit::new("no idea"));
        s.save_event(false, tx);
        assert!(s.agenda.edit.as_ref().unwrap().trouble.is_some(), "a time it can't read isn't saved");
        s.agenda.edit.as_mut().unwrap().when = rune::TextEdit::new("7pm");
        let was = s.agenda.open.clone().unwrap();
        s.save_event(false, tx);
        let b = s.agenda.open.as_ref().unwrap();
        assert_eq!((b.title.as_str(), b.starts, b.ends - b.starts), ("Dinner", crate::cal::midnight(was.starts) + 19 * 3600, was.ends - was.starts));
    });
    // One that repeats asks which are meant.
    w.click("date-edit");
    w.click("date-save");
    assert!(w.rt.popup_menu().is_some() || w.rt.state.menu.is_some());
    if w.rt.state.menu.take().is_some() {
        w.with(|_, tx| tx.resolve_popup_menu(None::<&str>));
    } else {
        w.rt.resolve_popup(None).unwrap();
    }
    w.frames(2);
    // Esc leaves the changes, then the event.
    w.rt.key(KeyEvent::from(Key::Escape));
    w.frames(2);
    assert_eq!((w.rt.state.agenda.edit.is_none(), w.rt.state.agenda.open.is_some()), (true, true));
    w.rt.key(KeyEvent::from(Key::Escape));
    w.frames(2);
    assert!(w.rt.state.agenda.open.is_none());
    // Someone else's meeting is only looked at.
    w.with(|s, _| {
        let b = s.agenda.all.iter().find(|b| b.title == "Design review").cloned().unwrap();
        s.look_at_event(&b);
    });
    w.frames(3);
    assert!(w.rt.find("date-edit").is_none() && w.rt.find("date-who-0").is_some() && w.rt.find("date-join").is_some());
    w.click("date-close");
    // A calendar that's hidden takes its events with it, and brings them back.
    let n = w.rt.state.agenda.all.len();
    w.click("calendar-1");
    assert!(w.rt.state.agenda.all.len() < n && w.rt.state.agenda.all.iter().all(|b| b.list != "w"));
    w.click("calendar-1");
    assert_eq!(w.rt.state.agenda.all.len(), n);
    w.click("agenda-list");
    assert_eq!(w.rt.state.agenda.view, crate::agenda::View::List);
}

#[test]
fn what_is_read_in_mail_is_kept_and_people_are_found_by_who_it_went_to() {
    let mut w = Window::open(demo::purse);
    w.with(|s, tx| {
        s.command("money", tx);
        while s.read_later(tx) || !s.purse.later.is_empty() {}
        let all = s.purse.all.clone();
        // Another start takes up what was read, without reading it again.
        s.purse = Default::default();
        s.store.keep_purse(&[(711, String::new())]).unwrap();
        s.read_purse();
        assert_eq!(s.purse.all.len(), all.len() - all.iter().filter(|t| t.mail.id == 711).count(), "711 was kept as saying nothing");
        // Someone in Cc, and where answers go, count as being in it. Trash doesn't.
        let add = |id: i64, from: &str, extra: crate::message::Extra| {
            let m = crate::message::Parsed { name: "X".into(), address: from.into(), subject: "Hi".into(), extra, ..Default::default() };
            s.store.add(demo::GMAIL, &crate::imap::Entry { uid: 0, id, key: id.to_string(), thread: id, link: String::new(), seen: true }, 1000 + id, &m, false).unwrap();
        };
        add(9001, demo::GMAIL, crate::message::Extra { to: vec!["a@b.test".into()], cc: vec!["Zed@Far.test".into()], ..Default::default() });
        add(9002, "z2@far.test", crate::message::Extra { reply_to: "zed@far.test".into(), ..Default::default() });
        add(9003, "zed@far.test", Default::default());
        add(9004, demo::GMAIL, crate::message::Extra { to: vec!["zedd@far.test".into()], ..Default::default() });
        let with = |s: &App| s.store.mail_with("zed@far.test", 10).unwrap().iter().map(|m| m.id).collect::<Vec<_>>();
        assert_eq!(with(s), [9003, 9002, 9001]);
        assert_eq!(s.store.last_to("zed@far.test"), Some(1000 + 9001));
        s.change(&[9003], Change::Trash);
        assert_eq!(with(s), [9002, 9001]);
    });
}

#[test]
fn time_is_found_and_what_was_offered_is_held() {
    let mut w = Window::open(demo::week_ahead);
    w.with(|s, tx| s.command("find-time", tx));
    w.frames(3);
    w.keys("2 hours for taxes next week");
    w.frames(2);
    w.click("spot-0");
    let d = w.rt.state.drafted().expect("a draft there");
    assert_eq!((d.title.as_str(), d.ends - d.starts, w.rt.state.agenda.finding.is_none()), ("Taxes", 7200, true));
    w.rt.key(KeyEvent::from(Key::Escape));
    w.frames(2);
    // Offered in a message, hours are held until it's settled.
    let day = crate::agenda::plus(crate::cal::midnight(crate::app::now()), 2);
    let times = [day + 10 * 3600, crate::agenda::plus(day, 1) + 14 * 3600];
    w.with(|s, tx| {
        s.command("write", tx);
        let w = s.writing.as_mut().unwrap();
        (w.to, w.subject) = (rune::TextEdit::new("Priya Raman <priya@northfork.test>"), rune::TextEdit::new("Re: Listing pages for January"));
        s.put_times(&times);
        assert_eq!(s.held_hours().iter().map(|b| (b.title.as_str(), b.starts)).collect::<Vec<_>>(), [("Maybe: Priya Raman", times[0]), ("Maybe: Priya Raman", times[1])]);
        // It went, and an answer picks one.
        s.holds[0].draft = 0;
        s.keep_holds();
        s.read_holds();
        let day = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"][crate::agenda::weekday(times[1]) as usize];
        s.command("inbox", tx);
        let m = crate::message::Parsed { name: "Priya Raman".into(), address: "priya@northfork.test".into(), subject: "Re: Listing pages for January".into(), body: format!("{day} works for me."), ..Default::default() };
        s.store.add(demo::GMAIL, &crate::imap::Entry { uid: 0, id: 990, key: "990".into(), thread: 990, link: String::new(), seen: false }, crate::app::now(), &m, true).unwrap();
        s.refresh();
        s.show(990, tx);
        assert_eq!(s.offer_taken(), Some((0, times[1])));
    });
    w.frames(3);
    w.click("picked-add");
    let s = &w.rt.state;
    assert!(s.holds.is_empty() && s.held_hours().is_empty(), "the other one is free again");
    assert_eq!((s.drafted().unwrap().starts, s.agenda.edit.as_ref().unwrap().about.as_slice()), (times[1], &["priya@northfork.test".to_string()][..]));
}

#[test]
fn a_conversation_is_dragged_to_a_time() {
    let mut w = Window::open(demo::week_ahead);
    w.with(|s, tx| s.command("agenda", tx));
    w.frames(4);
    let (x, y) = w.rt.find("wait-0").expect("something to make time for");
    let (to_x, to_y) = w.rt.find("col-5").unwrap();
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    for i in 1..=10 {
        let f = i as f32 / 10.0;
        w.rt.pointer_move(x + (to_x - x) * f, y + (to_y - y) * f);
        w.frames(1);
    }
    assert!(w.rt.state.agenda.drawing.is_some(), "it shows where it would go");
    w.rt.pointer_up(to_x, to_y);
    w.frames(3);
    let d = w.rt.state.drafted().expect("an event there");
    assert!(d.title.starts_with("Listing pages") && w.rt.state.agenda.drawing.is_none() && !d.whole);
}

#[test]
fn mail_and_the_calendar_work_together() {
    use crate::diary::Kind;
    let mut w = Window::open(demo::week_ahead);
    w.with(|s, tx| s.command("agenda", tx));
    w.frames(3);
    let day = crate::cal::midnight(crate::app::now());
    // Bills, parcels, reminders on their days, each of which can be left out.
    let kinds = |s: &App| s.marks(day - 86_400 * 3, day + 86_400 * 4).iter().map(|m| m.kind).collect::<Vec<_>>();
    let all = kinds(&w.rt.state);
    assert!([Kind::Bills, Kind::Boxes, Kind::Todo].iter().all(|k| all.contains(k)), "{all:?}");
    w.with(|s, _| s.flip_marks(Kind::Bills));
    assert!(!kinds(&w.rt.state).contains(&Kind::Bills));
    w.with(|s, _| {
        s.agenda.todo = vec![crate::diary::Todo { id: "r1".into(), title: "Water".into(), due: day, done: false }];
        s.check_todo("r1");
        assert!(s.agenda.todo[0].done);
        s.flip_marks(Kind::Todo);
        assert!(s.agenda.todo.is_empty());
    });
    // A conversation dropped on a time becomes an event there, with the way back to it.
    let thread = w.rt.state.mail.iter().find(|m| m.address == "priya@northfork.test").unwrap().thread;
    let at = day + 14 * 3600;
    w.with(|s, tx| s.plan_mail(thread, Some((at, false)), tx));
    let (b, e) = (w.rt.state.agenda.open.clone().unwrap(), w.rt.state.agenda.edit.as_ref().unwrap());
    assert_eq!((b.id.as_str(), b.starts, e.title.text.as_str()), ("", at, "Listing pages for January"));
    assert!(e.link.starts_with("letters://message/") && e.about.contains(&"priya@northfork.test".to_string()));
    w.frames(3);
    w.click("guest-0");
    assert_eq!(crate::date::invited(&w.rt.state.agenda.edit.as_ref().unwrap().guests.text).len(), 1);
    // Kept as a template, it fills in another.
    w.with(|s, tx| {
        s.redraft(at, at + 5400);
        s.save_template();
        s.leave_event();
        s.draft_event(day + 86_400, day + 2 * 86_400, true, tx);
        s.use_event(0);
        let d = s.drafted().unwrap();
        assert_eq!((d.title.as_str(), d.whole, d.starts, d.ends - d.starts), ("Listing pages for January", false, day + 86_400 + 9 * 3600, 5400));
        s.leave_event();
    });
    // What's known about the people on a meeting is in its panel.
    w.with(|s, _| {
        let b = s.agenda.all.iter().find(|b| b.title == "Design review").cloned().unwrap();
        s.look_at_event(&crate::cal::Busy { starts: crate::app::now() + 3600, ends: crate::app::now() + 7200, ..b });
        assert!(s.agenda.prep.talks.iter().any(|t| t.newest.thread == thread));
    });
    w.frames(3);
    assert!(w.rt.find("event-prep").is_some());
}

#[test]
fn focus_hours_hold_mail_except_from_people_who_matter() {
    let mut w = Window::open(demo::two);
    w.with(|s, _| {
        let now = crate::app::now();
        s.set_folk("priya@northfork.test", crate::folk::Folk { important: true, ..Default::default() });
        s.focus_until(now - 5);
        assert!(!s.is_focused(now));
        s.focus_until(now + 3600);
        let add = |s: &mut App, id: i64, address: &str| {
            let m = crate::message::Parsed { name: "X".into(), address: address.into(), subject: "Hello".into(), body: "Hi".into(), ..Default::default() };
            s.store.add(demo::GMAIL, &crate::imap::Entry { uid: 0, id, key: id.to_string(), thread: 7000 + id, link: String::new(), seen: false }, now + 5, &m, true).unwrap();
        };
        add(s, 1, "someone@else.test");
        add(s, 2, "priya@northfork.test");
        s.refresh();
        let m = |s: &App, id: i64| s.mail.iter().find(|m| m.id == id).cloned().unwrap();
        assert!(s.is_aside(&m(s, 1), now) && !s.is_aside(&m(s, 2), now));
        // It lasts through a restart, and longer keeps what waits.
        s.read_hours();
        s.focus_until(now + 7200);
        assert!(s.is_after_hours(&m(s, 1), now + 5000) && !s.focus_if_over(now + 5000));
        assert!(s.focus_if_over(now + 7200));
        assert!(!s.is_aside(&m(s, 1), now) && s.store.setting("focus hours").unwrap_or_default().is_empty());
    });
}

#[test]
fn tomorrow_holds_three_things() {
    let mut w = Window::open(demo::two);
    w.with(|s, _| {
        let day = crate::agenda::plus(crate::cal::midnight(crate::app::now()), 1);
        for (t, n) in [("One", 0), ("Two", 1001), ("Three", 0), ("Four", 0)] {
            s.plan_pick(day, t, n);
        }
        assert_eq!(s.plan_of(day).iter().map(|p| p.text.as_str()).collect::<Vec<_>>(), ["One", "Two", "Three"]);
        s.plan_pick(day, "Two, said another way", 1001);
        assert_eq!(s.plan_of(day).len(), 2, "the same conversation comes off");
        s.plan_done(day, 0);
        s.plan_done(day, 9);
        assert!(s.plan_of(day)[0].done && s.plan_of(day - 86_400 * 5).is_empty());
    });
}

#[test]
fn trips_and_events_come_from_mail() {
    let mut w = Window::open(demo::trips);
    w.with(|s, tx| {
        s.command("trips", tx);
        assert_eq!((s.trips.len(), s.trips[0].len(), s.travel.iter().map(|m| m.id).collect::<Vec<_>>()), (1, 3, vec![603]));
        // An event from a message has its people on it, and an invitation only when asked.
        s.store.set_setting("calendar", "on").unwrap();
        s.show(1001, tx);
        s.command("to-event", tx);
        let e = s.agenda.edit.as_mut().unwrap();
        assert_eq!((e.about.as_slice(), e.guests.text.as_str()), (&["priya@northfork.test".to_string(), "dana@whitlock.test".into()][..], ""), "nobody's invited until someone says so");
        assert!(e.title.text.starts_with("Listing") && e.link.starts_with("letters://message/"));
        (e.title, e.when, e.guests) = (rune::TextEdit::new("Review"), rune::TextEdit::new("tomorrow 2pm"), rune::TextEdit::new("priya@northfork.test, dana@whitlock.test"));
        s.save_event(false, tx);
        let w = s.writing.as_ref().expect("an invitation to look over");
        assert_eq!((w.to.text.as_str(), w.subject.text.as_str()), ("priya@northfork.test, dana@whitlock.test", "Invitation: Review"));
        assert!(s.outbox.is_empty(), "nothing goes by itself");
        // Snoozed until there's an answer.
        s.snooze(1001, Some(crate::tidy::ANSWER), tx);
        assert!(s.is_asleep(1001, crate::app::now() + 400 * 86_400));
    });
}

#[test]
fn a_reply_that_does_not_say_who_it_was_to_leaves_nobody_off() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.show(1001, tx));
    w.frames(2);
    assert!(w.rt.state.letters.len() > 1 && w.rt.find("off-0").is_none());
}

/// How long drawing takes: `cargo test --profile ship --lib frame_cost -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn frame_cost() {
    let mut w = Window::open(demo::inbox);
    for (name, page) in [("inbox", "inbox"), ("today", "today"), ("calendar", "agenda"), ("help", "help")] {
        w.with(|s, tx| s.command(page, tx));
        w.frames(60);
        // Each one builds the whole window again and lays it out, as pressing something does.
        let mut all: Vec<f64> = (0..400).map(|i| {
            let t = std::time::Instant::now();
            w.with(|s, _| s.say(&format!("Notice {i}")));
            w.rt.frame(1.0 / 60.0);
            t.elapsed().as_secs_f64() * 1000.0
        }).collect();
        all.sort_by(f64::total_cmp);
        println!("{name:<12}{:>8.3} ms, slowest 5% {:>8.3} ms", all[200], all[380]);
    }
}

#[test]
fn money_and_home_come_from_mail_and_stay_dealt_with() {
    use crate::purse::{Kind, Tab};
    let mut w = Window::open(demo::purse);
    w.with(|s, tx| {
        s.command("money", tx);
        let of = |s: &App, k: Kind| s.purse.all.iter().filter(|t| t.said.kind == k).map(|t| t.mail.id).collect::<Vec<_>>();
        assert_eq!(s.bills.iter().map(|b| b.id).filter(|i| *i >= 700).collect::<Vec<_>>(), [700]);
        assert_eq!(crate::purse::usual(&s.purse.history["Mesa Water"]), Some(11_930));
        assert_eq!((of(s, Kind::Refund), of(s, Kind::Return), of(s, Kind::Trial)), (vec![711, 710], vec![712], vec![713]));
        assert_eq!((of(s, Kind::Card), of(s, Kind::Warranty), of(s, Kind::House), of(s, Kind::Car)), (vec![714], vec![715], vec![716], vec![717]));
        let gift = s.store.get(719).unwrap().unwrap();
        assert_eq!(s.tax_of(719), Some(crate::purse::tax_year(gift.received)));
        // The trial is on Today, since it's two days off, and the return isn't yet.
        assert_eq!(s.ends_soon().iter().map(|x| x.id).collect::<Vec<_>>(), [713]);
        for (what, id) in [("Refund", 710), ("Bill", 700)] {
            s.done_with(what, id);
        }
        assert!(of(s, Kind::Refund) == [711] && s.bills.iter().all(|b| b.id != 700), "the bill before it doesn't come back either");
        // Word that a payment came settles a bill too.
        s.open_purse(Tab::Owed, tx);
    });
    w.click("refund-0-do");
    assert!(!w.rt.state.purse.all.iter().any(|t| t.said.kind == Kind::Refund));
    for i in 0..9 {
        if w.rt.find(&format!("purse-{i}")).is_some() {
            w.click(&format!("purse-{i}"));
        } else {
            // The rest are behind More, and the one picked there joins the line.
            w.click("purse-more");
            let id = i.to_string();
            if w.rt.state.menu.take().is_some() {
                w.with(move |_, tx| tx.resolve_popup_menu(Some(id.as_str())));
            } else {
                w.rt.resolve_popup(Some(&id)).unwrap();
            }
            w.frames(3);
            assert!(w.rt.find(&format!("purse-{i}")).is_some());
        }
    }
    w.click("purse-subs");
    assert!(w.rt.state.page == crate::app::Page::Subs && w.rt.find("purse-0").is_some());
}

#[test]
fn what_claude_gives_back_waits_to_be_looked_over() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| {
        // Facts are told on Today and kept, once each.
        s.asking.question = rune::TextEdit::new("Remember that my assistant is Dana.");
        s.ask_mail();
        s.learn_fact("My Assistant is Dana");
        assert_eq!(s.facts(), ["my assistant is Dana"]);
        assert!(!s.asking.busy && s.asking.question.text.is_empty());
        s.forget_fact(7);
        s.forget_fact(0);
        assert!(s.facts().is_empty());

        // A rule fills the form in and isn't saved.
        let rules = s.rules.len();
        s.got_rule(Ok(serde_json::json!({"can": true, "why": "", "address": "@github.com", "says": "", "unless": "tom, shaferllc", "days": 0})));
        assert_eq!((s.rule.address.text.as_str(), s.rule.unless.text.as_str(), s.rules.len()), ("@github.com", "tom, shaferllc", rules));
        // One that would archive everything isn't made, and neither is one that can't be.
        s.page = crate::app::Page::Read;
        s.got_rule(Ok(serde_json::json!({"can": true, "why": "", "address": "", "says": "", "unless": "", "days": 0})));
        s.got_rule(Ok(serde_json::json!({"can": false, "why": "Rules can’t forward mail.", "address": "a@b.test", "says": "", "unless": "", "days": 0})));
        s.got_rule(Err("No".into()));
        assert!(s.page == crate::app::Page::Read && s.rules.len() == rules);

        // Only senders that were asked about can be put in a category.
        s.new_sort("House");
        s.describe_group("House");
        s.got_group(&[("billing@citywater.test".into(), "City Water".into())], &serde_json::json!({"addresses": ["Billing@CityWater.test", "made@up.test"]}));
        assert_eq!(s.mind.found.len(), 1);
        assert!(!s.sorted.contains_key("billing@citywater.test"), "not until it's pressed");
        s.put_in_group();
        assert!(s.sorted.contains_key("billing@citywater.test") && !s.sorted.contains_key("made@up.test"));

        // A follow-up is a draft, and nothing goes.
        let d = crate::compose::Draft { from: demo::GMAIL.into(), to: "ann@a.test".into(), subject: "Plans".into(), body: "Any word?".into(), ..Default::default() };
        let had = s.drafts.len();
        s.got_follow_up("m1@x", &d, "  ");
        s.got_follow_up("m1@x", &d, "Hi Ann, just checking on this.");
        assert_eq!((s.drafts.len(), s.outbox.len()), (had + 1, 0));
        let new = s.drafts.iter().find(|x| x.to == "ann@a.test").unwrap();
        assert!(new.subject == "Re: Plans" && new.answers == "m1@x" && new.quoted.contains("> Any word?"));
        s.compare(&[1001], tx);
        assert!(!s.mind.comparing, "one isn't a comparison");
        s.command("facts", tx);
    });
    for i in 0..4 {
        w.click(&format!("mind-{i}"));
    }
}

#[test]
fn errors_gather_and_corrections_only_change_things_on_a_press() {
    let mut w = Window::open(demo::dev);
    w.with(|s, tx| {
        s.command("dev", tx);
        assert_eq!(s.dev.errors.len(), 3, "{:?}", s.dev.errors);
        assert_eq!((s.dev.errors[0].mail.len(), s.dev.errors[0].place.as_str(), s.dev.errors[0].app.as_str()), (4, "app/Jobs/DispatchDueDrips.php:42", "Almanac"));
        assert_eq!(s.dev.history.len(), 1);
        assert!(s.dev.history[0].1.contains(&Some(false)) && s.dev.history[0].1[29] == Some(true));
    });
    w.frames(3);
    w.click("dev-3");
    w.frames(3);
    w.with(|s, _| assert_eq!(s.dev.tab, crate::dev::Tab::Terminal));

    w.with(|s, tx| {
        let m = crate::store::Mail { address: "homes@listings.test".into(), subject: "New homes".into(), ..s.mail[0].clone() };
        s.missed("junk not caught", &m, "inbox", "junk");
        assert!(s.ideas().is_empty(), "once is no pattern");
        s.missed("junk not caught", &m, "inbox", "junk");
        let trusted = crate::store::Mail { address: "support@flagpole.test".into(), ..m };
        s.missed("not junk", &trusted, "The mail service", "inbox");
        s.missed("not junk", &trusted, "The mail service", "inbox");
        assert_eq!(s.ideas().len(), 2);
        assert!(!s.is_blocked("homes@listings.test"), "nothing changes by itself");
        s.command("tune", tx);
    });
    w.frames(3);
    w.click("idea-0-yes");
    w.frames(3);
    w.with(|s, _| {
        assert!(s.is_blocked("homes@listings.test"));
        assert_eq!(s.ideas().len(), 1);
    });
    w.click("idea-0-no");
    w.with(|s, _| assert!(s.ideas().is_empty() && s.lists_say.get("support@flagpole.test") != Some(&true), "turned down for good"));
}

#[test]
fn a_rule_can_tell_a_web_address_and_leave_the_mail() {
    let r = Rule { account: demo::GMAIL.into(), says: "failed".into(), stay: true, hook: "https://hooks.example.test/services/secret".into(), ..Rule::default() };
    assert_eq!(r.told(), "Watch for mail that says failed and tell hooks.example.test");
    assert!(!r.is_plain());
    let old: Rule = serde_json::from_str(r#"{"account":"a","address":"b@c.test","says":"","unless":"","days":0}"#).unwrap();
    assert!(old.is_plain() && !serde_json::to_string(&old).unwrap().contains("hook"));
    let mut w = Window::open(demo::dev);
    w.with(|s, tx| {
        let before = s.mail.len();
        let ids: Vec<i64> = s.mail.iter().map(|m| m.id).collect();
        s.edit_rule(Rule { hook: String::new(), ..r.clone() }, tx);
        s.save_rule(tx);
        assert!(s.rule.trouble.is_some() && s.rules.is_empty(), "it would do nothing");
        s.edit_rule(Rule { hook: "http://plain.test/x".into(), ..r.clone() }, tx);
        s.save_rule(tx);
        assert!(s.rule.trouble.as_ref().is_some_and(|t| t.contains("https")));
        s.edit_rule(r.clone(), tx);
        assert!(s.rule_takes().is_empty());
        s.save_rule(tx);
        assert_eq!(s.rules.len(), 1);
        assert_eq!(s.apply_rules(demo::GMAIL, &ids, crate::app::now()), 0);
        assert_eq!(s.mail.len(), before);
        let v = crate::tidy::told_hook(&s.mail[0]);
        assert!(v.get("body").is_none() && v["text"].as_str().unwrap().contains(&s.mail[0].subject));
    });
}

#[test]
fn what_is_said_goes_into_the_message_and_typing_takes_over() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| {
        s.dictate();
        assert!(s.ear.is_none(), "there's no message to say it into");
        s.command("write", tx);
        let b = &mut s.writing.as_mut().unwrap().body;
        *b = rune::TextEdit::new("Hi Ann,\nBye");
        b.set_selection(8, 8);
        s.dictate();
        // Another ear's words aren't this one's.
        s.heard(0, "no");
        assert_eq!(&*s.writing.as_ref().unwrap().body.text, "Hi Ann,\nBye");
    });
    let n = w.with(|s, _| s.ear.as_ref().unwrap().number());
    w.with(|s, tx| {
        s.heard(n, "see you");
        s.heard(n, "See you Friday.");
        assert_eq!(&*s.writing.as_ref().unwrap().body.text, "Hi Ann,\nSee you Friday. Bye");
        s.writing.as_mut().unwrap().body.insert("x");
        s.heard(n, "See you Friday. And");
        assert!(s.ear.is_none(), "someone is typing");
        assert!(s.writing.as_ref().unwrap().body.text.contains("Friday.x"));
        s.dictate();
        s.done_listening(Some(7), tx);
        assert!(s.ear.is_none() && s.notice.as_ref().unwrap().text.contains("System Settings"));
    });
}

#[test]
fn talking_opens_finds_and_never_sends() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| {
        s.talk(tx);
        assert!(s.bar.is_some());
        let n = s.ear.as_ref().unwrap().number();
        s.heard(n, "Go to my calendar.");
        s.done_listening(Some(0), tx);
        assert!(s.bar.is_none() && s.page == crate::app::Page::Agenda);
        let (mail, out) = (s.mail.len(), s.outbox.len());
        for no in ["Send it.", "Delete everything.", "Delete this."] {
            s.talk(tx);
            let n = s.ear.as_ref().unwrap().number();
            s.heard(n, no);
            s.done_listening(Some(0), tx);
            assert!(s.bar.is_some(), "{no} is left to be picked");
            s.close_bar(tx);
        }
        assert_eq!((s.mail.len(), s.outbox.len()), (mail, out));
        s.talk(tx);
        let n = s.ear.as_ref().unwrap().number();
        s.heard(n, "Search for listing pages");
        s.done_listening(Some(0), tx);
        assert_eq!(&*s.search.text, "listing pages");
        s.talk(tx);
        s.close_bar(tx);
        assert!(s.ear.is_none(), "closing the box stops listening");
    });
}

#[test]
fn links_open_messages_and_drafts_and_every_page_is_real() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| {
        let m = s.mail[0].clone();
        s.follow_link(&format!("letters://message/{}", m.id), tx).unwrap();
        assert_eq!(s.open, Some(m.thread));
        assert!(s.follow_link("letters://message/999999", tx).is_err());
        s.follow_link("mailto:ann@example.test?subject=Lunch&body=Friday%3F", tx).unwrap();
        let d = s.writing.as_ref().unwrap();
        assert_eq!((&*d.to.text, &*d.subject.text, &*d.body.text, s.outbox.len()), ("ann@example.test", "Lunch", "Friday?", 0));
        for (p, _) in crate::reach::PAGES {
            s.follow_link("letters://write", tx).unwrap();
            s.follow_link(&format!("letters://{p}"), tx).unwrap();
            // The inbox stands beside what's being written.
            assert!(p == "inbox" || s.page != crate::app::Page::Write, "{p} opens nothing");
        }
        s.lock.on = true;
        assert!(s.follow_link("letters://today", tx).is_err(), "it's locked");
    });
}

#[test]
fn spotlight_is_never_told_codes_or_junk() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, _| {
        let said: Vec<_> = s.mail.iter().map(|m| (m.id, s.spotlight_line(m))).collect();
        assert!(said.iter().any(|(_, l)| l.is_some()));
        for (id, l) in &said {
            if s.suspects.contains_key(id) {
                assert!(l.is_none());
            }
        }
        let mut m = s.mail[0].clone();
        m.subject = "Your verification code is 482913".into();
        assert!(s.spotlight_line(&m).is_none());
    });
}

#[test]
fn a_script_leaves_a_draft_and_archives_but_cannot_send() {
    let dir = std::env::temp_dir().join(format!("letters-scripts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("File It.sh"), "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(dir.join("File It.sh"), std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    std::fs::write(dir.join("notes.txt"), "not one").unwrap();
    let mut w = Window::open(demo::two);
    w.with(|s, _| {
        s.test_scripts = Some(dir.clone());
        assert_eq!(s.scripts().iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["File It"]);
        let (id, n) = (s.mail[0].id, s.mail.len());
        assert!(s.script_input(id).unwrap().contains("\"subject\""));
        s.got_script("File It", id, Ok(r#"{"say":"Filed","reply":"On it","archive":true,"send":true}"#.into()));
        assert_eq!((s.mail.len(), s.drafts.len(), s.outbox.len()), (n - 1, 1, 0));
        assert_eq!(s.notice.as_ref().unwrap().text, "Filed");
    });
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn any_imap_service_signs_in_and_is_remembered() {
    let c = cloud();
    let mut w = Window::open(signed_in);
    let me = "tom.s@mail.example.com";
    w.with(|s, tx| s.setup_use(me, tx));
    let asked = w.rt.state.setup.asked();
    w.with(|s, tx| s.setup_looked_up(asked, Some("0 mx.example.com."), tx));
    let asked = w.rt.state.setup.asked();
    let found = crate::servers::Servers { name: "Example".into(), imap: "imap.example.com".into(), imap_port: 993, smtp: "smtp.example.com".into(), smtp_port: 465, ..Default::default() };
    w.with(|s, tx| {
        s.adding = true;
        s.found_servers(asked, Some(found.clone()), tx);
    });
    assert!(w.rt.find("imap").is_none(), "nothing more to ask");
    w.click("password");
    w.keys("aaaa-bbbb");
    w.click("sign-in");
    w.sync_as(&c, me, Kind::Other, me, "aaaa-bbbb");
    let s = &w.rt.state;
    assert_eq!((s.accounts[1].kind, s.accounts[1].email.as_str()), (Kind::Other, me));
    assert_eq!(s.store.setting(&format!("servers {me}")).and_then(|v| serde_json::from_str::<crate::servers::Servers>(&v).ok()), Some(found.clone()));
    assert_eq!(crate::servers::of(me), Some(found));
    assert_eq!(s.mail.iter().filter(|m| m.account == me).count(), 4);
    let d = crate::compose::Draft { from: me.into(), to: "ann@a.test".into(), body: "Hi".into(), ..Default::default() };
    let (kind, _, password, l) = s.sealed(&d, 1).unwrap();
    assert_eq!((kind, password.as_str(), l.account.as_str()), (Kind::Other, "aaaa-bbbb", me));
}

#[test]
fn mail_moves_to_a_folder_and_back() {
    let c = cloud();
    let mut w = with_cloud(&c);
    w.jobs = vec![Job::NewFolder("House".into())];
    w.sync_cloud(&c);
    let all = &w.rt.state.places.folders[demo::ICLOUD];
    assert!(all.iter().any(|f| f.shown == "House" && !f.own), "{all:?}");
    let m = w.rt.state.mail.iter().find(|m| m.subject == "Statement").unwrap().clone();
    let key = w.rt.state.store.place(m.id).unwrap().unwrap().1;
    w.jobs = vec![Job::Put(vec![(m.id, key.clone())], "House".into()), Job::Folder("House".into())];
    w.with(|s, tx| {
        s.places.account = demo::ICLOUD.into();
        s.open_places(None, tx);
        s.places.open = Some(crate::places::Folder { name: "House".into(), shown: "House".into(), own: false });
    });
    w.sync_cloud(&c);
    assert_eq!(c.lock().unwrap().subjects("House"), ["Statement"]);
    assert!(!w.subjects().contains(&"Statement"));
    assert_eq!(w.rt.state.places.mail.iter().map(|l| l.subject.as_str()).collect::<Vec<_>>(), ["Statement"]);
    w.frames(3);
    // What's in a folder can still be fetched whole.
    w.jobs = vec![Job::Whole(m.id, key.clone())];
    w.with(|s, _| s.wanted.push((m.id, crate::files::Want::Report)));
    w.sync_cloud(&c);
    assert!(w.rt.state.wanted.is_empty());
    w.jobs = vec![Job::Unput(vec![key], "House".into())];
    w.sync_cloud(&c);
    assert!(c.lock().unwrap().subjects("House").is_empty() && c.lock().unwrap().subjects("INBOX").contains(&"Statement"));
    // A folder the server doesn't have leaves the mail where it is.
    assert!(w.rt.state.mail.iter().any(|x| x.id == m.id));
}

#[test]
fn a_whole_account_is_copied_out_without_junk() {
    let c = cloud();
    c.lock().unwrap().put("Junk", ("Message-ID: <j@x.test>\r\nSubject: Win\r\n\r\nx\r\n".into(), false, false));
    c.lock().unwrap().put("House", ("Message-ID: <h@x.test>\r\nSubject: Fence\r\n\r\nFrom us\r\n".into(), false, false));
    c.lock().unwrap().folders.insert("Deleted Messages".into(), BTreeMap::new());
    let dir = std::env::temp_dir().join(format!("letters-export-{}", std::process::id()));
    let mut imap = Imap::new(serve(c.clone()), Kind::Apple, demo::ICLOUD).unwrap();
    imap.login("tom.s", "aaaa-bbbb").unwrap();
    let stop = std::sync::atomic::AtomicBool::new(false);
    assert_eq!(crate::places::export(&mut imap, &dir, &stop, &|_, _| {}).unwrap(), 5);
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into()).collect();
    names.sort();
    assert_eq!(names, ["House.mbox", "INBOX.mbox"]);
    let mut n = 0;
    crate::places::each(&dir.join("INBOX.mbox"), |_| { n += 1; true }).unwrap();
    assert_eq!(n, 4);
    assert!(c.lock().unwrap().log.is_empty(), "it only reads");
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(crate::places::export(&mut imap, &dir, &stop, &|_, _| {}).is_err());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "the copy from before stays");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_profile_shows_only_its_accounts_and_keeps_its_hours() {
    let mut w = Window::open(demo::two);
    let all = w.rt.state.rows.len();
    w.with(|s, tx| {
        s.profiles.new = rune::TextEdit::new("Work");
        s.add_profile();
        s.add_profile();
        assert_eq!(s.profiles.all.len(), 1, "no two by one name");
        s.pick_profile(Some(0), tx);
        assert!(s.profile().is_none(), "with no accounts it hides nothing");
        s.profiles.all[0].accounts = vec![demo::ICLOUD.into()];
        s.pick_profile(Some(0), tx);
    });
    let s = &w.rt.state;
    assert!(!s.rows.is_empty() && s.rows.len() < all);
    assert!(s.count(None) == s.count(Some(demo::ICLOUD)) && s.senders.len() < s.everyone().len());
    assert!(w.rt.find(&format!("account-{}", demo::ICLOUD)).is_some() && w.rt.find(&format!("account-{}", demo::GMAIL)).is_none());
    w.with(|s, tx| {
        s.command("write", tx);
        assert_eq!(s.writing.as_ref().unwrap().draft.from, demo::ICLOUD);
        s.stop_writing(tx);
        s.profiles.all[0].sound = "Glass".into();
        assert_eq!((s.profile_sound(demo::ICLOUD), s.profile_sound(demo::GMAIL)), (Some("Glass"), None));
        s.profiles.all[0].weekdays = true;
        // Sunday, December 27, 2026, about noon in Arizona.
        assert!(s.is_off_hours(demo::ICLOUD, 1_798_398_000) && !s.is_off_hours(demo::GMAIL, 1_798_398_000));
        s.store.set_setting("profiles", &serde_json::to_string(&s.profiles.all).unwrap()).unwrap();
        s.read_profiles();
        assert_eq!(s.profile().unwrap().name, "Work", "it's there after a restart");
        s.command("next-profile", tx);
        assert!(s.profile().is_none());
        s.drop_profile(0, tx);
    });
    assert_eq!(w.rt.state.rows.len(), all);
}

#[test]
fn old_mail_is_kept_newest_first_and_picks_up_where_it_stopped() {
    let c = cloud();
    for n in 0..20 {
        c.lock().unwrap().put("Archive", (format!("Message-ID: <old{n}@x.test>\r\nFrom: a@old.test\r\nSubject: Old {n}\r\n\r\nx\r\n"), true, false));
    }
    let mut w = with_cloud(&c);
    let mut imap = Imap::new(serve(c.clone()), Kind::Apple, demo::ICLOUD).unwrap();
    imap.login("tom.s", "aaaa-bbbb").unwrap();
    let stop = std::sync::atomic::AtomicBool::new(false);
    let mut place = crate::offline::Place::default();
    let mut known: HashSet<i64> = w.rt.state.store.known(demo::ICLOUD).unwrap().into_keys().collect();
    let mut came = Vec::new();
    // Stopped after one batch, it knows where it was.
    let whole = crate::offline::go_through(&mut imap, demo::ICLOUD, "Archive", 0, &mut place, &mut known, &stop, &mut |a, _| { came.push(a); false }).unwrap();
    assert!(!whole && came[0].len() == 15 && place.low > 0);
    assert!(crate::offline::go_through(&mut imap, demo::ICLOUD, "Archive", 0, &mut place, &mut known, &stop, &mut |a, _| { came.push(a); true }).unwrap());
    assert_eq!(came.iter().map(Vec::len).collect::<Vec<_>>(), [15, 5]);
    assert!(came[0].iter().any(|a| a.parsed.subject == "Old 19") && came[1].iter().any(|a| a.parsed.subject == "Old 0"));
    let inbox = w.rt.state.mail.len();
    w.with(|s, _| {
        for a in came {
            s.got_old(demo::ICLOUD, "Archive", a, place.clone(), &stop);
        }
        assert_eq!((s.mail.len(), s.offline.came), (inbox, 20), "none of it is new mail");
        assert!(s.store.how_many().unwrap() >= inbox + 20 && !s.offline.full);
        s.prefs.offline_most = 0;
        assert!(s.store.size() > 0);
    });
    assert!(c.lock().unwrap().log.is_empty(), "it only reads");
}

#[test]
fn too_much_kept_loses_its_pages_and_not_its_words() {
    let mut w = Window::open(demo::two);
    w.with(|s, _| {
        let m = s.mail[0].clone();
        let page = crate::message::read(b"Subject: x\r\nContent-Type: text/html\r\n\r\n<p>Hello <b>there</b></p>\r\n").unwrap();
        s.store.reread(m.id, &page).unwrap();
        assert!(s.store.has_html(m.id));
        assert_eq!(s.store.drop_pages(100).unwrap(), 0, "what's in the inbox stays whole");
        s.store.set_inbox(m.id, false).unwrap();
        assert_eq!(s.store.drop_pages(100).unwrap(), 1);
        assert!(!s.store.has_html(m.id) && s.store.is_lean(m.id) && !s.store.body(m.id).unwrap().unwrap().0.is_empty());
    });
}

#[test]
fn mail_goes_to_another_account_before_it_leaves_this_one() {
    let (from, to) = (cloud(), Arc::new(Mutex::new(Cloud::default())));
    to.lock().unwrap().folders.insert("INBOX".into(), BTreeMap::new());
    let w = with_cloud(&from);
    let mail: Vec<(i64, String, bool)> = w.rt.state.mail.iter().filter(|m| m.account == demo::ICLOUD && m.subject == "Statement").map(|m| (m.id, w.rt.state.store.place(m.id).unwrap().unwrap().1, true)).collect();
    let open = |c: &Arc<Mutex<Cloud>>| {
        let mut i = Imap::new(serve(c.clone()), Kind::Apple, demo::ICLOUD).unwrap();
        i.login("tom.s", "aaaa-bbbb").unwrap();
        i
    };
    let mut moved = Vec::new();
    crate::offline::hand(&mut open(&from), &mut open(&to), &mail, &mut moved).unwrap();
    assert_eq!(moved, [mail[0].0]);
    // The pretend server files whatever it's given in one place.
    assert_eq!(to.lock().unwrap().subjects("Sent Messages"), ["Statement"]);
    assert!(from.lock().unwrap().subjects("INBOX").contains(&"Statement"), "it leaves only once Letters says so");
    let mut w = w;
    w.with(|s, _| s.handed_over(demo::GMAIL, moved, None));
    assert!(!w.subjects().contains(&"Statement"));
}

#[test]
fn a_search_goes_through_all_that_is_kept_as_it_is_typed() {
    let mut w = Window::open(demo::two);
    let m = w.rt.state.mail[0].clone();
    let far = |w: &Window, q: &str| w.rt.state.store.search(q, true).unwrap().contains(&m.id);
    let word = m.subject.split_whitespace().find(|w| w.len() > 4 && w.chars().all(char::is_alphabetic)).unwrap().to_string();
    let start = word[..4].to_lowercase();
    w.with(|s, _| {
        s.store.set_inbox(m.id, false).unwrap();
        s.refresh();
        s.search = rune::TextEdit::new(start.clone());
        s.list();
    });
    assert!(w.rt.state.rows.iter().any(|r| r.thread == m.thread), "it's archived and still found");
    assert!(!w.rt.state.listed_in_inbox().contains(&m.thread) || w.rt.state.mail.iter().any(|x| x.thread == m.thread));
    // Every part of a request counts.
    let day = rune::LocalTime::at(m.received * 1000);
    let on = format!("{}-{}-{}", day.year, day.month, day.day);
    assert!(far(&w, &format!("{start} from:{} after:{on}", m.address)) && !far(&w, &format!("{start} before:{on}")) && !far(&w, &format!("{start} from:nobody@z.test")));
    w.with(|s, _| {
        s.store.set_files(m.id, "Quote.PDF\nroof.jpg");
        s.store.set_inside(m.id, "Tear off the old shingles, roofing felt").unwrap();
    });
    assert!(far(&w, "file:pdf shingl") && far(&w, "pictures from the roofer") && !far(&w, "file:spreadsheet"));
    // The index follows what changes, and what goes.
    w.with(|s, _| {
        let page = crate::message::read("Subject: Zanzibar café\r\nFrom: Pat <pat@a.test>\r\n\r\nDue $1,274.40 now\r\n".as_bytes()).unwrap();
        s.store.reread(m.id, &page).unwrap();
    });
    assert!(far(&w, "1,274.40") && far(&w, "over:1000 due") && !far(&w, "under:1000 due"));
    w.with(|s, _| {
        s.store.set_gone(m.id, true).unwrap();
    });
    assert!(!far(&w, "zanzibar"), "what's in the trash isn't found");
}

#[test]
fn filters_write_in_the_box_and_a_search_can_be_kept() {
    let mut w = Window::open(demo::two);
    assert!(w.rt.find("seek").is_none());
    w.with(|s, _| {
        s.search = rune::TextEdit::new("the from last year");
        s.list();
    });
    assert!(w.rt.find("seek-who").is_some());
    w.click("seek-keep");
    assert_eq!(w.rt.state.searches, ["the from last year"]);
    w.with(|s, tx| {
        s.read_searches();
        s.search.clear();
        s.list();
        assert_eq!(s.searches.len(), 1, "it's there after a restart");
        s.open_search("the from last year", tx);
    });
    assert!(w.rt.find("search-0").is_some() && w.rt.state.is_kept_search());
    w.click("seek-keep");
    assert!(w.rt.state.searches.is_empty() && w.rt.find("search-0").is_none());
}

/// How long a key takes in years of mail, the old way and with the index.
#[test]
#[ignore = "a measurement"]
fn searching_years_of_mail() {
    let s = Store::memory();
    let words: Vec<String> = (0..4000).map(|i| format!("w{:x}rd{i}", i * 7919 % 4001)).collect();
    let mut m = crate::message::read(b"Subject: x\r\nFrom: Pat <pat@a.test>\r\n\r\nx\r\n").unwrap();
    let mut n = 1_usize;
    let mut next = || { n = n.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407); (n >> 33) % words.len() };
    s.set_setting("x", "y").unwrap();
    let t = std::time::Instant::now();
    for i in 0..50_000_i64 {
        m.subject = format!("{} {}", words[next()], words[next()]);
        m.body = (0..180).map(|_| words[next()].as_str()).collect::<Vec<_>>().join(" ");
        let e = crate::imap::Entry { uid: 0, id: i, key: String::new(), thread: i, link: String::new(), seen: false };
        s.add("a@a.test", &e, i, &m, false).unwrap();
    }
    println!("filled in {:?}", t.elapsed());
    for q in ["w", "w1", "w1f", &words[77], &format!("{} {}", words[5], words[6]), "from:pat w1f after:2020-01-01"] {
        let t = std::time::Instant::now();
        let found = s.search_at(q, true, 400, 0).unwrap().len();
        let new = t.elapsed();
        let t = std::time::Instant::now();
        let old = s.search_by_reading(q).unwrap();
        println!("{q}: {found} in {new:?}, before {old} in {:?}", t.elapsed());
    }
}

#[test]
fn a_search_by_meaning_goes_by_related_words_and_puts_the_best_first() {
    let mut w = Window::open(demo::two);
    let lone: Vec<(i64, i64)> = w.rt.state.mail.iter().filter(|m| w.rt.state.mail.iter().filter(|x| x.thread == m.thread).count() == 1).take(3).map(|m| (m.id, m.thread)).collect();
    let ids: Vec<i64> = lone.iter().map(|m| m.0).collect();
    let set = |s: &App, id: i64, subject: &str, body: &str| {
        let raw = format!("Subject: {subject}\r\nFrom: Pat <pat@a.test>\r\n\r\n{body}\r\n");
        s.store.reread(id, &crate::message::read(raw.as_bytes()).unwrap()).unwrap();
    };
    w.with(|s, _| {
        set(s, ids[0], "Hello", "you may ask for a refundable ticket");
        set(s, ids[1], "Your refund and credit", "We sent the refund as a credit");
        set(s, ids[2], "Hello", "nothing of the kind");
        s.refresh();
        s.search = rune::TextEdit::new("money back");
        s.list();
        assert!(!s.rows.iter().any(|r| r.subject.contains("refund")), "it isn't said that way");
        s.look_related();
        s.got_near("money back", vec![vec!["cash".into()], vec![]]);
        s.kin.as_mut().unwrap().more = vec!["refund".into(), "credit".into()];
        s.list();
        assert_eq!(s.rows[0].thread, lone[1].1);
        assert!(s.rows.iter().all(|r| r.thread != lone[2].1));
    });
    assert!(w.rt.find("kin").is_some());
    w.click("kin-back");
    assert!(w.rt.state.kin.is_none() && w.rt.find("related").is_some());
    w.with(|s, _| {
        s.look_related();
        s.search = rune::TextEdit::new("money");
        s.list();
        assert!(s.kin.is_none(), "it's for what was typed then");
    });
}

#[test]
fn files_read_before_pages_were_kept_are_read_again() {
    let path = std::env::temp_dir().join(format!("letters-inside-{}.db", std::process::id()));
    std::fs::remove_file(&path).ok();
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch("CREATE TABLE inside (id INTEGER PRIMARY KEY, words TEXT NOT NULL); INSERT INTO inside VALUES (7, 'old words');").unwrap();
    drop(db);
    let s = Store::open(&path).unwrap();
    let m = crate::message::read(b"Subject: x\r\nFrom: Pat <pat@a.test>\r\n\r\nx\r\n").unwrap();
    s.add("a@a.test", &crate::imap::Entry { uid: 0, id: 7, key: String::new(), thread: 7, link: String::new(), seen: false }, 10, &m, true).unwrap();
    s.set_files(7, "a.pdf");
    assert!(s.search("old words", true).unwrap() == [7], "what was read stays until then");
    assert_eq!(s.unread_inside(0).unwrap().len(), 1);
    s.set_inside(7, "new words").unwrap();
    assert!(s.unread_inside(0).unwrap().is_empty() && s.search("old words", true).unwrap().is_empty());
    std::fs::remove_file(&path).ok();
}

#[test]
fn links_share_a_page_with_files() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.command("links", tx));
    assert!(w.rt.state.trove.on && w.rt.find("links-find").is_some());
    w.click("show-files");
    assert!(w.rt.find("files-find").is_some());
    w.with(|s, tx| s.command("files", tx));
    assert!(!w.rt.state.trove.on);
}

/// What a search by meaning finds in real mail: LETTERS_DB=<a copy> LETTERS_KIN=<a file of {query, near, more} a line>
#[test]
#[ignore = "needs a database"]
fn meaning_in_real_mail() {
    let s = App::with(Store::open(std::path::Path::new(&std::env::var("LETTERS_DB").unwrap())).unwrap(), Credentials::memory());
    for line in std::fs::read_to_string(std::env::var("LETTERS_KIN").unwrap()).unwrap().lines() {
        let v: serde_json::Value = serde_json::from_str(line).unwrap();
        let list = |v: &serde_json::Value| -> Vec<String> { v.as_array().into_iter().flatten().filter_map(|w| w.as_str().map(Into::into)).collect() };
        let query = v["query"].as_str().unwrap().to_string();
        let near: Vec<Vec<String>> = query.split(' ').zip(v["near"].as_array().unwrap()).map(|(q, n)| [vec![q.to_string()], list(n)].concat()).collect();
        let typed: Vec<String> = query.split(' ').map(Into::into).collect();
        let k = crate::kin::Kin { near, more: crate::kin::useful(&serde_json::json!({"words": v["more"]}), &typed), query, thinking: false };
        let t = std::time::Instant::now();
        let found = s.related(&k);
        println!("{} ({}) {:?}", k.query, k.told(), t.elapsed());
        found.iter().take(5).filter_map(|id| s.store.get(*id).unwrap()).for_each(|m| println!("    {} | {}", m.name, m.subject.chars().take(70).collect::<String>()));
    }
    let all: Vec<_> = s.store.with_links().unwrap().into_iter().filter(|(m, _)| !s.is_me(&m.address) && s.tab_of(m) == crate::tabs::Tab::People).collect();
    let links = crate::trove::gather(&all);
    println!("{} links in {} messages", links.len(), all.len());
    links.iter().take(12).for_each(|l| println!("    {} | {} | {}", l.site, l.name, l.who));
}

#[test]
fn a_hidden_account_is_nowhere_until_someone_shows_who_they_are() {
    let mut w = Window::open(demo::two);
    let theirs = w.rt.state.mail.iter().find(|m| m.account == demo::ICLOUD).unwrap().clone();
    let word = theirs.subject.split_whitespace().find(|x| x.len() > 3).unwrap().to_string();
    let finds = |w: &Window| w.rt.state.store.search(&word, true).unwrap().contains(&theirs.id);
    let all = w.rt.state.count(None);
    assert!(finds(&w));
    w.with(|s, tx| {
        s.only = Some(demo::ICLOUD.into());
        s.hide_account(demo::ICLOUD, tx);
    });
    let s = &w.rt.state;
    assert!(s.only.is_none() && s.mail.iter().all(|m| m.account != demo::ICLOUD) && s.count(None) < all && !finds(&w));
    assert!(w.rt.find(&format!("account-{}", demo::ICLOUD)).is_none());
    assert!(s.store.lately(500).unwrap().iter().all(|m| m.account != demo::ICLOUD), "Spotlight doesn't get it");
    assert!(s.store.whole_inbox().unwrap().iter().any(|m| m.account == demo::ICLOUD), "its rules still run");
    let v = w.with(|s, tx| crate::agent::call(s, "accounts", &serde_json::json!({}), tx).unwrap_or_default().to_string());
    assert!(!v.contains(demo::ICLOUD), "agents don't see it");
    w.with(|s, tx| {
        s.hide_account(demo::GMAIL, tx);
        assert!(!s.is_shut(demo::GMAIL), "one stays in sight");
        s.show_shut(tx);
        assert_eq!(s.count(None), all);
        s.shut_after(false, 100, tx);
        s.shut_after(true, 200, tx);
        assert!(s.shut.open, "a short while is fine");
        s.shut_after(false, 300, tx);
        s.shut_after(true, 900, tx);
        assert!(s.is_shut(demo::ICLOUD));
        s.show_shut(tx);
        s.lock_now();
        assert!(s.is_shut(demo::ICLOUD));
        s.show_shut(tx);
        s.stop_hiding(demo::ICLOUD);
        s.read_shut();
        assert!(!s.is_shut(demo::ICLOUD) && s.shut.hidden.is_empty());
    });
}

#[test]
fn odd_links_wait_and_ordinary_ones_dont() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.follow("https://a.test/x", "Read more", tx));
    assert!(w.rt.state.wary.is_none());
    w.with(|s, tx| s.follow("https://evil.test/x", "https://bank.test/x", tx));
    assert!(w.rt.find("wary").is_some() && w.rt.find("wary-ask").is_none());
    w.click("wary-always");
    assert!(w.rt.state.wary.is_none());
    w.with(|s, tx| s.follow("https://evil.test/y", "bank.test", tx));
    assert!(w.rt.state.wary.is_none(), "it was told to leave that site be");
    w.with(|s, tx| s.follow("https://bit.ly/abc", "", tx));
    assert!(w.rt.find("wary-ask").is_some());
    w.with(|s, _| s.unshortened("https://bit.ly/abc", "https://93.184.216.34/pay".into()));
    assert!(w.rt.state.wary.as_ref().unwrap().why.len() == 2 && w.rt.find("leads").is_some());
    w.click("wary-back");
    w.with(|s, tx| {
        s.prefs.wary = false;
        s.follow("https://bit.ly/abc", "", tx);
    });
    assert!(w.rt.state.wary.is_none());
}

#[test]
fn a_new_place_to_pay_is_pointed_out() {
    let mut w = Window::open(demo::two);
    let put = |s: &App, id: i64, body: &str, at: i64| {
        let raw = format!("Message-ID: <p{id}@x.test>\r\nFrom: Hal Osborne <hal@tile.test>\r\nTo: {}\r\nSubject: Invoice {id}\r\n\r\n{body}\r\n", demo::GMAIL);
        s.store.add(demo::GMAIL, &crate::imap::Entry { uid: 0, id, key: format!("p{id}"), thread: id, link: String::new(), seen: true }, at, &crate::message::read(raw.as_bytes()).unwrap(), true).unwrap();
    };
    w.with(|s, tx| {
        put(s, 71, "Pay to account number 1234567890, routing 122100024.", 1000);
        put(s, 72, "Pay to account number 1234567890 as before.", 2000);
        put(s, 73, "Pay to account number 9988776655.", 3000);
        put(s, 74, "We have changed our bank. Details to follow.", 4000);
        s.refresh();
        for (id, odd) in [(71, false), (72, false), (73, true), (74, true)] {
            s.show(id, tx);
            assert_eq!(s.pay_care.contains_key(&id), odd, "{id}");
        }
        s.checked_payment(74);
        s.reload();
        assert!(s.pay_care.is_empty());
    });
}

#[test]
fn a_companys_address_shows_who_passed_it_on_and_can_be_turned_off() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| {
        s.open_guard(crate::guard::Tab::Addresses, tx);
        s.guard.company = rune::TextEdit::new("Boat Show");
        s.make_address(tx);
    });
    let made = w.rt.state.guard.made[0].address.clone();
    assert!(made.starts_with(&format!("{}+boatshow-", demo::GMAIL.split('@').next().unwrap())), "{made}");
    w.with(|s, _| {
        for (id, from) in [(81, "hi@boatshow.test"), (82, "win@loans.test")] {
            let raw = format!("Message-ID: <a{id}@x.test>\r\nFrom: X <{from}>\r\nTo: {made}\r\nSubject: S\r\n\r\nhi\r\n");
            s.store.add(demo::GMAIL, &crate::imap::Entry { uid: 0, id, key: format!("a{id}"), thread: id, link: String::new(), seen: true }, 1000 + id, &crate::message::read(raw.as_bytes()).unwrap(), true).unwrap();
        }
        s.refresh();
        s.read_guard();
        assert_eq!(s.guard.used[0].leaks().iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), ["loans.test"]);
    });
    w.click("company-turn-0");
    assert!(w.rt.state.mail.iter().all(|m| m.id != 81 && m.id != 82) && w.rt.state.guard.used[0].made.off);
}

#[test]
fn trackers_are_counted_by_sender() {
    let mut w = Window::open(demo::two);
    let m = w.rt.state.mail[0].clone();
    w.with(|s, tx| {
        let raw = b"Subject: x\r\nContent-Type: text/html\r\n\r\n<p>Hi</p><img src=\"https://t.test/o.gif\" width=\"1\" height=\"1\"><img src=\"https://t.test/b.png\" width=\"100\"><img width=0 height=0 src='http://u.test/x'><img width=1 height=1 src='https://t.test/spacer.gif'><img width=600 height=1 src='https://t.test/line.png'><img width=1 height=1 src='https://t.test/o.gif'>\r\n";
        s.store.reread(m.id, &crate::message::read(raw).unwrap()).unwrap();
        s.command("privacy", tx);
        assert!(s.guard.trackers.iter().any(|t| t.0 == s.store.get(m.id).unwrap().unwrap().address && t.2 == 2), "{:?}", s.guard.trackers);
    });
    assert!(w.rt.find("tracker-0").is_some());
}

/// What the privacy checks say about real mail: LETTERS_DB=<a copy>
#[test]
#[ignore = "needs a database"]
fn care_in_real_mail() {
    let path = std::env::var("LETTERS_DB").unwrap();
    let t = std::time::Instant::now();
    let s = App::with(Store::open(std::path::Path::new(&path)).unwrap(), Credentials::memory());
    println!("opened in {:?}", t.elapsed());
    let t = std::time::Instant::now();
    let mut steps = 1;
    while s.store.count_trackers(120).unwrap() { steps += 1; }
    println!("counted in {:?}, {steps} steps", t.elapsed());
    s.store.trackers().unwrap().iter().take(8).for_each(|x| println!("  {} | {} in {}", x.1, x.2, x.3));
    let known = s.known_sites();
    let all = s.store.lately(5000).unwrap();
    let (mut links, mut odd, mut seen) = (0, 0, HashSet::new());
    for m in &all {
        let Ok(Some((body, _))) = s.store.body(m.id) else { continue };
        for (url, label) in crate::trove::inside(&body) {
            links += 1;
            let why = crate::wary::odd(&url, &label, &known);
            if let Some(w) = why.first() {
                odd += 1;
                if seen.insert((m.address.clone(), w.clone())) && seen.len() < 40 {
                    println!("  {} | {w}", m.name);
                }
            }
        }
    }
    println!("{odd} odd of {links} links in {} messages", all.len());
    for m in &all {
        if let Some(l) = s.letter_of(m.clone()) && let Some(why) = s.paying(&l) {
            println!("  pay: {} | {} | {why}", m.name, m.subject);
        }
    }
}

#[test]
fn a_change_can_be_asked_for_from_any_screen() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.command("folk", tx));
    w.click("suggest");
    assert_eq!(w.rt.state.wish.as_ref().unwrap().screen, "People");
    w.click("wish-send");
    assert!(w.rt.find("wish").is_some(), "it needs a few words");
    w.with(|s, _| s.wish.as_mut().unwrap().title = rune::TextEdit::new("Bigger faces"));
    w.click("wish-problem");
    assert!(w.rt.state.wish.as_ref().unwrap().foot().contains("Kind: Something’s Wrong"));
    w.click("wish-send");
    assert!(w.rt.state.wish.is_none());
}

#[test]
fn a_request_can_have_a_picture() {
    let mut w = Window::open(demo::two);
    w.click("suggest");
    w.with(|s, _| {
        let wish = s.wish.as_mut().unwrap();
        wish.title = rune::TextEdit::new("Wider");
        wish.shot = Some(crate::wish::Shot::new(crate::ink::Picture { w: 600, h: 400, rgba: vec![255; 600 * 400 * 4] }));
    });
    let before = w.rt.state.wish.as_ref().unwrap().shot.as_ref().unwrap().now.clone();
    let (x, y) = w.rt.find("wish-picture").unwrap();
    w.rt.pointer_down(x + 20.0, y + 20.0);
    w.rt.pointer_move(x + 120.0, y + 60.0);
    w.rt.pointer_up(x + 120.0, y + 60.0);
    w.frames(2);
    assert!(w.rt.state.wish.as_ref().unwrap().shot.as_ref().unwrap().now != before, "it's marked where it was dragged");
    w.click("wish-over");
    assert!(w.rt.state.wish.as_ref().unwrap().shot.as_ref().unwrap().now == before);
    assert!(w.rt.state.wish.as_ref().unwrap().link("macOS").contains("paste%20your%20picture"));
    w.click("wish-no-picture");
    assert!(!w.rt.state.wish.as_ref().unwrap().link("macOS").contains("paste%20your%20picture"));
    // The card gets out of the way while the picture's taken.
    w.rt.click("wish-shoot");
    assert!(w.rt.state.wish.as_ref().unwrap().away);
    w.frames(4);
    println!("away {} shot {}", w.rt.state.wish.as_ref().unwrap().away, w.rt.state.wish.as_ref().unwrap().shot.is_some());
}

/// Whether releases can be read and fetched without the GitHub tool, from a project that has some.
#[test]
#[ignore = "uses the internet"]
fn a_public_release_downloads_without_a_tool() {
    let (_, _, said) = crate::tls::get("https://api.github.com/repos/cli/cli/releases/latest", 4 << 20).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&said).unwrap();
    let a = v["assets"].as_array().unwrap().iter().find(|a| a["name"].as_str().unwrap().ends_with("macOS_arm64.zip")).unwrap();
    let (_, _, file) = crate::tls::get(a["browser_download_url"].as_str().unwrap(), 300 << 20).unwrap();
    assert_eq!(file.len() as u64, a["size"].as_u64().unwrap());
    println!("{} came whole, {} bytes", a["name"], file.len());
}

/// Prints the words that would be covered in a request's picture, and on how many screens each is, to see
/// which are Letters' own and belong in words.txt.
#[test]
#[ignore = "a look at what's covered"]
fn what_a_picture_covers() {
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (_, set) in crate::demo::SCENES {
        let mut w = Window::open(crate::demo::two);
        w.with(|s, _| set(s));
        w.frames(3);
        let here: std::collections::HashSet<String> = w.rt.elements().iter().filter_map(|e| e.text.clone()).filter(|t| !crate::shy::is_ours(t)).collect();
        here.into_iter().for_each(|t| *seen.entry(t).or_default() += 1);
    }
    let mut all: Vec<_> = seen.into_iter().collect();
    all.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    all.iter().for_each(|(t, n)| println!("{n}\t{}", t.replace('\n', "⏎").chars().take(90).collect::<String>()));
}

/// Covers the pictures of every scene in LETTERS_RAW (made with --snap at 1200 by 780), to read them over.
#[test]
#[ignore = "needs pictures of the scenes"]
fn every_scene_is_covered() {
    let from = std::path::PathBuf::from(std::env::var("LETTERS_RAW").unwrap());
    for (name, set) in crate::demo::SCENES {
        let mut w = Window::open(crate::demo::two);
        w.with(|s, _| set(s));
        w.frames(90);
        let parts = crate::shy::parts(&w.rt.elements());
        let Some(p) = crate::ink::Picture::read(&from.join(format!("{name}-light.png"))) else { continue };
        let shot = rune::FramePixels { width: p.w as u32, height: p.h as u32, scale: 2.0, rgba: p.rgba.into() };
        std::fs::write(from.join(format!("covered/{name}.png")), crate::shy::covered(&shot, &parts).unwrap().png()).unwrap();
    }
}

#[test]
fn what_needs_an_app_that_is_not_here_is_not_shown() {
    // Claude has a page of its own in Settings, which says what it takes.
    let named = ["Manifest", "Claude", "Raycast", "Brief Me", "Sum Up", "To Board"];
    let said = |w: &Window| w.rt.elements().iter().filter_map(|e| e.text.clone().or(e.label.clone())).filter(|t| t != "Claude" && named.iter().any(|n| t.contains(n))).collect::<Vec<_>>();
    let mut w = Window::open(demo::two);
    let mut had = 0;
    let mut left = Vec::new();
    for bare in [false, true] {
        for (name, set) in demo::SCENES {
            // These show what Claude did before, or are the words of the help and the changelog.
            if name.starts_with("mind") || ["ai", "ai-claude", "ai-none", "ai-own", "brief", "brief-one", "ask", "gist", "help", "help-find", "road", "news", "update", "rule", "tune", "slow", "covered", "find-setting"].contains(name) {
                continue;
            }
            w.with(|s, _| {
                set(s);
                s.here = if bare { crate::here::Here::NONE } else { crate::here::Here::ALL };
                s.ink = None;
            });
            w.frames(2);
            let all = said(&w);
            if bare { left.extend(all.into_iter().map(|t| format!("{name}: {t}"))) } else { had += all.len() }
        }
    }
    assert!(left.is_empty(), "{left:#?}");
    assert!(had > 20, "they're there with the apps: {had}");
    w.with(|s, tx| {
        *s = demo::two();
        s.here = crate::here::Here::NONE;
        s.command("folk", tx);
        s.open_help(tx);
        let help: String = s.help.areas.iter().flat_map(|a| &a.topics).map(|t| format!("{} {:?}", t.name, t.lines)).collect();
        assert!(!help.contains("Manifest") && !help.contains("Raycast") && help.contains("Archive"));
        assert!(!s.can("to-board") && !s.can("fix") && !s.can("gist") && s.can("today"));
        s.prefs.gist_here = true;
        assert!(s.fits("gist"), "this Mac can sum up by itself");
    });
}

#[test]
fn an_appointment_goes_on_the_calendar_with_one_press() {
    let mut w = Window::open(demo::two);
    w.with(|s, _| (demo::SCENES.iter().find(|(n, _)| *n == "visit").unwrap().1)(s));
    let v = w.rt.state.visit.clone().expect("it's read from the message");
    assert_eq!((v.title.as_str(), v.place.as_str()), ("Appointment with Desert Dental", "12 Main St, Mesa"));
    w.click("visit-add");
    assert!(w.rt.find("visit-add").is_none() && w.rt.find("visit-show").is_some(), "it isn't offered twice");
    w.with(|s, tx| s.show(1001, tx));
    assert!(w.rt.state.visit.is_none() && w.rt.find("visit").is_none());
}

/// How often an appointment would have been read from kept mail, as each message came. Only counts.
#[test]
#[ignore = "needs a copy of real mail"]
fn sections_of_real_mail() {
    let mut s = App::with(Store::open(std::path::Path::new(&std::env::var("LETTERS_DB").unwrap())).unwrap(), Credentials::memory());
    crate::mess::begin(&s.store);
    s.read_choices();
    let t = std::time::Instant::now();
    s.refresh();
    println!("{:.0} ms the first time", t.elapsed().as_secs_f64() * 1000.0);
    let t = std::time::Instant::now();
    s.refresh();
    println!("{:.0} ms after that", t.elapsed().as_secs_f64() * 1000.0);
    let told = |s: &App| {
        for l in &s.lines {
            if let crate::groups::Line::Group(g) = l {
                if let Some(k) = g.kind {
                    println!("  {} {}{}", k.name(), g.threads.len(), if g.folded { ", shut" } else { "" });
                }
            }
        }
        println!("{} conversations on {} lines", s.rows.len(), s.lines.len());
    };
    s.tab = crate::tabs::Tab::All;
    s.list();
    told(&s);
    s.shelf = crate::app::Shelf::Junk;
    s.list();
    told(&s);
}

#[test]
#[ignore = "needs a copy of real mail"]
fn appointments_in_kept_mail() {
    let s = App::with(Store::open(std::path::Path::new(&std::env::var("LETTERS_DB").unwrap())).unwrap(), Credentials::memory());
    let started = std::time::Instant::now();
    let (mut n, mut offered, mut far) = (0, 0, 0);
    let (mut kinds, mut hours) = (std::collections::BTreeMap::<String, usize>::new(), std::collections::BTreeMap::<u32, usize>::new());
    for m in s.store.lately(20_000).unwrap() {
        let Some((body, _)) = s.store.body(m.id).ok().flatten() else { continue };
        n += 1;
        if let Some(v) = crate::visit::read(&m, &body, true, m.received) {
            let sort = s.sort_of(&m).map_or("a person", |s| s.name()).to_string();
            offered += usize::from(!["Offers", "Newsletters", "Social"].contains(&sort.as_str()));
            *kinds.entry(sort).or_default() += 1;
            far += usize::from(v.starts - m.received > 200 * 86_400);
            *hours.entry(rune::LocalTime::at(v.starts * 1000).hour as u32).or_default() += 1;
        }
    }
    println!("{n} read in {:?}: {offered} offered, {kinds:?}, {far} over 200 days ahead, hours {hours:?}", started.elapsed());
}

#[test]
fn a_package_is_followed_through_the_mail_about_it() {
    let mut s = demo::two();
    let day = 86_400;
    let add = |id: i64, ago: i64, name: &str, subject: &str, body: &str| {
        let m = crate::message::Parsed { name: name.into(), address: format!("no-reply@{}.test", name.to_lowercase().replace(' ', "")), subject: subject.into(), body: body.into(), bulk: true, ..Default::default() };
        s.store.add(demo::GMAIL, &crate::imap::Entry { uid: 0, id, key: id.to_string(), thread: id, link: String::new(), seen: true }, crate::app::now() - ago, &m, true).unwrap();
    };
    add(9001, 3 * day, "Boot Shop", "Your order has shipped", "It is on its way with UPS. Tracking 1Z999AA10123456784. Estimated delivery: tomorrow");
    add(9002, 60, "UPS", "UPS Update: Out for Delivery", "Package 1Z999AA10123456784 is out for delivery.");
    s.find_money();
    let b = s.boxes.iter().find(|b| b.tracking.as_ref().is_some_and(|t| t.0.starts_with("1Z999AA1"))).unwrap();
    assert_eq!((b.id, b.name.as_str(), b.state), (9002, "Boot Shop", "Out for delivery"));
    assert_eq!(b.steps.iter().map(|s| s.1).collect::<Vec<_>>(), ["On its way", "Out for delivery"]);
    assert!(b.arrives.is_some() && b.going(crate::app::now()) == "Out for delivery");
}

#[test]
fn the_api_reads_only_until_it_is_let_and_not_what_is_hidden_or_locked() {
    let mut w = Window::open(demo::two);
    let call = |how: &str, path: &str, body: &str| crate::api::read(&mut format!("{how} {path} HTTP/1.1\r\nUser-Agent: curl/8\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).unwrap();
    w.with(|s, tx| {
        s.turn_api(true);
        assert!(s.api.on && s.store.setting("api").as_deref() == Some("on"));
        let (code, v) = s.api_asks(&call("GET", "/v1/messages?unread=1", ""), tx);
        assert!(code == 200 && v["total"].as_u64().unwrap() > 0);
        let id = v["messages"][0]["id"].as_str().unwrap().to_string();
        assert_eq!(s.api_asks(&call("GET", &format!("/v1/messages/{id}"), ""), tx).0, 200);
        assert_eq!(s.api_asks(&call("GET", "/v1/messages/987654321", ""), tx).0, 404);
        let had = s.mail.len();
        let go = call("POST", "/v1/messages/archive", &format!("{{\"ids\": [\"{id}\"]}}"));
        assert_eq!((s.api_asks(&go, tx).0, s.mail.len()), (403, had), "it only reads until it's let do more");
        s.let_api_act(true);
        assert_eq!((s.api_asks(&go, tx).0, s.mail.len()), (200, had - 1));
        assert_eq!(s.api_asks(&call("POST", "/v1/drafts", "{\"to\": \"ann@example.test\", \"subject\": \"Hi\", \"body\": \"Hello\"}"), tx).0, 201);
        assert!(s.outbox.is_empty() && s.drafts.iter().any(|d| d.subject == "Hi"));
        for p in ["/v1", "/v1/packages", "/v1/bills", "/v1/checklists", "/v1/accounts", "/v1/search?query=listing"] {
            assert_eq!(s.api_asks(&call("GET", p, ""), tx).0, 200, "{p}");
        }
        let found = s.api_asks(&call("GET", "/v1/search?query=listing", ""), tx).1;
        assert!(found["total"].as_u64().unwrap() > 0 && found["messages"][0]["in_inbox"].is_boolean(), "{found}");
        let one = s.mail.iter().find(|m| m.thread == 1001).unwrap().id;
        let talk = s.api_asks(&call("GET", &format!("/v1/messages/{one}/conversation"), ""), tx).1;
        assert!(talk["messages"].as_array().unwrap().len() > 1 && talk["messages"][0]["received"].as_i64() <= talk["messages"][1]["received"].as_i64());
        let m = s.mail[0].clone();
        assert_eq!(s.api_asks(&call("POST", &format!("/v1/messages/{}/pin", m.id), "{}"), tx).0, 200);
        assert_eq!(s.api_asks(&call("POST", &format!("/v1/messages/{}/pin", m.id), "{}"), tx).0, 200);
        assert!(s.pins.contains(&m.thread), "asking twice doesn't undo it");
        assert_eq!(s.api_asks(&call("POST", "/v1/messages/read", &format!("{{\"ids\": [\"{}\"], \"read\": false}}", m.id)), tx).0, 200);
        assert!(s.mail.iter().any(|x| x.thread == m.thread && !x.seen));
        // The same question again isn't written down again.
        let n = s.store.uses().unwrap().len();
        s.api_asks(&call("GET", "/v1/messages?unread=1", ""), tx);
        assert_eq!(s.store.uses().unwrap().len(), n);
        s.lock.on = true;
        assert_eq!(s.api_asks(&call("GET", "/v1/messages", ""), tx).0, 423);
        s.lock.on = false;
    });
    w.with(|s, tx| {
        s.turn_api(false);
        assert_eq!(s.store.setting("api").as_deref(), Some("off"));
        let m = s.mail.iter().find(|m| m.account == demo::ICLOUD).unwrap().clone();
        assert!(crate::agent::call(s, "read_message", &serde_json::json!({"id": m.id.to_string()}), tx).is_ok());
        s.shut.hidden.insert(demo::ICLOUD.into());
        s.tell_shut();
        assert!(crate::agent::call(s, "read_message", &serde_json::json!({"id": m.id.to_string()}), tx).is_err(), "nor by its number");
    });
}

#[test]
fn a_file_too_large_to_attach_goes_as_a_link_only_when_told_to() {
    let dir = std::env::temp_dir().join(format!("letters-large-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("web")).unwrap();
    let f = dir.join("video.mov");
    std::fs::File::create(&f).unwrap().set_len(19 << 20).unwrap();
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.command("write", tx));
    w.with(|s, _| s.attach_files(std::slice::from_ref(&f)));
    assert!(w.rt.find("bulky-set").is_some() && w.rt.find("bulky-link").is_none(), "there's nowhere to put it yet");
    w.with(|s, _| {
        s.store.set_setting(crate::bulky::FOLDER, &dir.join("web").to_string_lossy()).unwrap();
        s.store.set_setting(crate::bulky::ADDRESS, "https://f.test/").unwrap();
    });
    assert_eq!(std::fs::read_dir(dir.join("web")).unwrap().count(), 0, "nothing is put on the web by itself");
    w.click("bulky-link");
    let s = &w.rt.state;
    assert!(s.writing.as_ref().unwrap().body.text.contains("](https://f.test/") && s.writing.as_ref().unwrap().files.is_empty() && s.bulky.waiting.is_empty());
    assert_eq!(std::fs::read_dir(dir.join("web")).unwrap().count(), 1);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn breaches_are_found_among_who_has_written_and_new_ones_are_said() {
    let mut w = Window::open(demo::two);
    w.with(|s, _| {
        let who = crate::wary::owner(crate::provider::domain(&s.mail.iter().find(|m| m.bulk).unwrap().address));
        let b = |name: &str, domain: &str| crate::breach::Breach { name: name.into(), title: name.into(), domain: domain.into(), breach_date: "2026-01-02".into(), ..Default::default() };
        s.took_breaches(Ok(vec![b("Else", "nobody.test")]));
        assert!(s.breaches.found.is_empty() && s.breaches.checked.is_some());
        s.took_breaches(Ok(vec![b("Else", "nobody.test"), b("Theirs", &who)]));
        assert_eq!(s.breaches.found.len(), 1);
        assert!(s.notice.as_ref().is_some_and(|n| n.text.contains("Theirs had a breach")));
        s.took_breaches(Err("No".into()));
        assert_eq!(s.breaches.found.len(), 1, "what was found stays when it can't be reached");
    });
}

#[test]
fn a_shortcut_passes_on_the_macs_focus() {
    let mut w = Window::open(demo::two);
    let ask = |on: &str| crate::dev::typed(&["focus".to_string(), on.to_string()], String::new);
    assert!(ask("maybe").is_err() && crate::agent::tools().iter().all(|t| t["name"] != "focus"));
    w.with(|s, tx| {
        let (n, a) = ask("on").unwrap();
        s.agent_asks("Terminal", n, &a, tx).unwrap();
        assert!(s.is_focused(crate::app::now()));
        let (n, a) = ask("off").unwrap();
        s.agent_asks("Terminal", n, &a, tx).unwrap();
        assert!(!s.is_focused(crate::app::now()));
    });
}

#[test]
fn the_keychain_is_asked_for_each_password_once() {
    let mut w = Window::open(demo::two);
    w.with(|s, _| {
        let a = (s.accounts[0].kind, s.accounts[0].email.clone());
        s.creds.write_account(a.0.service(), &a.1, b"first").unwrap();
        assert_eq!(s.password_of(&s.accounts[0]).as_deref(), Some("first"));
        // It isn't there to be read a second time.
        s.creds.delete_account(a.0.service(), &a.1).unwrap();
        assert_eq!(s.password_of(&s.accounts[0]).as_deref(), Some("first"));
    });
}

/// A large mailbox on disk, encrypted, in the folder `LETTERS_BIG`.
mod big {
    use super::*;

    fn creds() -> Credentials {
        let c = Credentials::memory();
        c.write_account("app.letters.mail", "key", "5".repeat(64).as_bytes()).unwrap();
        c
    }

    pub fn path() -> std::path::PathBuf {
        std::path::Path::new(&std::env::var("LETTERS_BIG").unwrap()).join("mail.db")
    }

    pub fn open() -> App {
        let mut s = App::with(crate::seal::open_mail(&path(), &creds()).unwrap(), creds());
        s.called = s.store.all_called().unwrap_or_default();
        s
    }

    /// Makes it, if it isn't there.
    pub fn fill(many: i64) {
        if !path().exists() {
            let mut s = crate::seal::open_mail(&path(), &creds()).unwrap();
            let words: Vec<String> = (0..6000).map(|i| format!("{}{}", ["ka", "ro", "mi", "tel", "san", "ver", "lo", "dun"][i % 8], ["ner", "da", "vik", "po", "stam", "e", "ling", "os", "rit"][i / 8 % 9]) + &format!("{:x}", i / 72)).collect();
            let mut n = 1_usize;
            let mut next = || { n = n.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407); (n >> 33) % words.len() };
            s.set_account("a@big.test", crate::provider::Kind::Google, "a@big.test").unwrap();
            s.set_account("b@big.test", crate::provider::Kind::Apple, "b@big.test").unwrap();
            for part in 0..many / 5000 {
                s.together(|st| {
                    for i in part * 5000..(part + 1) * 5000 {
                        let who = next() % 3000;
                        let m = crate::message::Parsed {
                            name: format!("Sender {who}"), address: format!("s{who}@d{}.test", who % 700), subject: format!("{} {} {}", words[next()], words[next()], words[next()]),
                            body: (0..90).map(|_| words[next()].as_str()).collect::<Vec<_>>().join(" "), bulk: who % 4 != 0, ..Default::default()
                        };
                        let e = crate::imap::Entry { uid: 0, id: i + 1, key: i.to_string(), thread: i + 1 - i % 3 % 2, link: String::new(), seen: i > 400 };
                        st.add(if i % 3 == 0 { "b@big.test" } else { "a@big.test" }, &e, crate::app::now() - i * 300, &m, i < 5000)?;
                    }
                    Ok(())
                }).unwrap();
            }
        }
    }
}

/// What every release has to keep to, with 50,000 messages: each key, what's done every half minute at rest, and
/// memory. `scripts/release.sh` runs it by itself, since memory is the whole process's.
#[test]
#[ignore = "run alone, by release.sh"]
fn limits() {
    big::fill(50_000);
    let ms = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1000.0;
    let t = std::time::Instant::now();
    let mut w = Window::open(big::open);
    let opened = ms(t);
    w.with(|s, tx| s.command("today", tx));
    while !w.rt.state.purse.later.is_empty() {
        w.with(|s, tx| { s.read_later(tx); });
    }
    w.with(|s, tx| s.command("inbox", tx));
    let mut keys: Vec<(f64, String)> = Vec::new();
    for k in ["j", "j", "k", "j", "u", ".", "e", "z", "j", "t", "g", "g"] {
        // The middle one of three, so something else busy on the Mac doesn't fail a release.
        let mut each: Vec<f64> = (0..3).map(|_| {
            let t = std::time::Instant::now();
            w.rt.key(KeyEvent::from(Key::Text(k.into())));
            w.frames(1);
            ms(t)
        }).collect();
        each.sort_by(f64::total_cmp);
        keys.push((each[1], k.into()));
        w.frames(2);
        if k == "t" {
            w.with(|s, tx| s.command("inbox", tx));
        }
    }
    w.keys("/");
    for c in "tel stam".chars() {
        let t = std::time::Instant::now();
        w.rt.key(KeyEvent::from(Key::Text(c.to_string())));
        w.frames(1);
        keys.push((ms(t), format!("search {c:?}")));
        w.frames(20);
    }
    w.with(|s, tx| { s.search = Default::default(); s.command("inbox", tx); });
    // What reads from everything that's kept, which has to go by an index.
    for what in ["bar", "write", "folk", "gate", "quit", "a person"] {
        let mut each: Vec<f64> = (0..3).map(|_| {
            let t = std::time::Instant::now();
            w.with(|s, tx| if what == "a person" { s.open_person("s3@d3.test", tx) } else { s.command(what, tx) });
            let took = ms(t);
            w.with(|s, tx| { s.bar = None; s.command("inbox", tx); });
            took
        }).collect();
        each.sort_by(f64::total_cmp);
        keys.push((each[1], what.into()));
    }
    for page in ["today", "agenda", "money", "trips", "folk", "files", "privacy", "week", "feeds", "sent", "all", "inbox"] {
        w.with(|s, tx| s.command(page, tx));
        w.frames(4);
    }
    for _ in 0..200 {
        w.with(|s, tx| s.step(1, tx));
        w.frames(1);
    }
    let mut rest: Vec<f64> = (0..9).map(|_| {
        w.rt.state.looked -= 30;
        let t = std::time::Instant::now();
        w.with(|s, tx| { s.poll_time(tx); });
        ms(t)
    }).collect();
    rest.sort_by(f64::total_cmp);
    let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().unwrap();
    let mb = String::from_utf8_lossy(&out.stdout).trim().parse::<f64>().unwrap() / 1024.0;
    keys.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("opens in {opened:.0} ms. Slowest keys: {:?}. Every half minute at rest: {:.1} ms. Memory: {mb:.0} MB", keys.iter().take(4).map(|(t, k)| format!("{k} {t:.0} ms")).collect::<Vec<_>>(), rest[4]);
    assert!(opened < 500.0, "opening took {opened:.0} ms");
    assert!(keys[0].0 < 50.0, "{} took {:.0} ms", keys[0].1, keys[0].0);
    assert!(rest[4] < 25.0, "resting costs {:.1} ms every half minute", rest[4]);
    assert!(mb < 400.0, "it takes {mb:.0} MB");
}

/// Half a million messages on disk, encrypted, in the real window: how long it takes to open, and what each
/// key costs. `LETTERS_BIG` is a folder to keep them in, so they're made once.
/// `LETTERS_BIG=/tmp/big cargo test --profile ship --lib half_a_million -- --ignored --nocapture`
#[test]
#[ignore = "a measurement"]
fn half_a_million_messages() {
    use big::{open, path};
    let many: i64 = std::env::var("LETTERS_MANY").ok().and_then(|n| n.parse().ok()).unwrap_or(500_000);
    big::fill(many);
    println!("{many} messages, 5,000 in the inbox, {} MB on disk", path().metadata().unwrap().len() >> 20);
    let ms = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1000.0;
    let t = std::time::Instant::now();
    drop(open());
    println!("{:>8.1} ms  open the mail and list the inbox", ms(t));
    let t = std::time::Instant::now();
    let mut w = Window::open(open);
    println!("{:>8.1} ms  and draw it", ms(t));
    let first = w.rt.state.rows[3].thread;
    w.with(|s, tx| s.show(first, tx));
    let mut all: Vec<(f64, String)> = Vec::new();
    for k in ["j", "k", "j", "u", "e", "z", ".", "g", "g", "i", "t", "s"] {
        let t = std::time::Instant::now();
        w.rt.key(KeyEvent::from(Key::Text(k.into())));
        w.frames(1);
        all.push((ms(t), format!("key {k}")));
        w.frames(2);
        if ["i", "t", "s"].contains(&k) {
            w.with(|s, tx| { s.menu = None; s.command("inbox", tx); s.show(first, tx) });
        }
    }
    let t = std::time::Instant::now();
    let (mut n, mut most) = (0, 0.0_f64);
    while !w.rt.state.purse.later.is_empty() {
        let one = std::time::Instant::now();
        w.rt.update(|s, tx| { s.read_later(tx); });
        (n, most) = (n + 1, most.max(ms(one)));
    }
    println!("older mail read for Today in {n} short goes, {:.0} ms in all, {most:.0} ms the longest", ms(t));
    w.keys("/");
    for c in "tel stam".chars() {
        let t = std::time::Instant::now();
        w.rt.key(KeyEvent::from(Key::Text(c.to_string())));
        w.frames(1);
        all.push((ms(t), format!("search, typing {c:?}")));
    }
    let t = std::time::Instant::now();
    w.frames(20);
    all.push((ms(t), "search, once typing stops".into()));
    assert_eq!(w.rt.state.listed, "tel stam");
    w.with(|s, tx| s.command("inbox", tx));
    for what in ["today", "agenda", "money", "trips", "folk", "files", "links", "privacy", "week", "subs", "snoozed", "sent", "drafts", "trash", "all", "inbox", "folders", "company-addresses", "breaches", "activity"] {
        let t = std::time::Instant::now();
        w.with(|s, tx| s.command(what, tx));
        all.push((ms(t), format!("open {what}")));
    }
    let mut job = |what: &str, f: &mut dyn FnMut(&mut App, &mut Tx)| {
        let t = std::time::Instant::now();
        w.with(|s, tx| f(s, tx));
        all.push((ms(t), what.into()));
    };
    job("refresh", &mut |s, _| s.refresh());
    job("after each check: rules", &mut |s, _| { s.apply_rules("a@big.test", &[], crate::app::now()); });
    job("after each check: clear invites", &mut |s, _| { s.clear_invites(crate::app::now()); });
    job("after each check: clear codes", &mut |s, _| { s.clear_codes(crate::app::now()); });
    job("after each check: tidy", &mut |s, _| { s.tidy(crate::app::now()); });
    job("after each check: fixed alerts", &mut |s, _| { s.close_fixed(crate::app::now()); });
    job("after each check: receipts", &mut |s, _| s.look_for_receipts());
    job("after each check: suspects", &mut |s, _| s.sweep_suspects());
    job("after each check: junk", &mut |s, _| s.junk_if_due("a@big.test", crate::app::now()));
    job("after each check: lists", &mut |s, _| s.find_lists_if_due());
    job("what's known of an account", &mut |s, _| { s.store.known("a@big.test").unwrap(); });
    job("the menu bar", &mut |s, _| { s.shown_in_menu_bar(); });
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (t, what) in &all {
        println!("{t:>8.1} ms  {what}{}", if *t > 50.0 { "   <-- slow" } else { "" });
    }
}

#[test]
fn a_great_deal_of_mail_is_read_for_money_a_little_at_a_time() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, _| {
        s.handle = None;
        let now = crate::app::now();
        for i in 0..1300_i64 {
            let last = i == 1299;
            let m = crate::message::Parsed { name: "Shop".into(), address: format!("s{i}@shop.test"), subject: if last { "Your refund has been issued".into() } else { format!("Hello {i}") }, body: if last { "We’ve issued your refund of $18.40.".into() } else { "Nothing much.".into() }, ..Default::default() };
            s.store.add(demo::GMAIL, &crate::imap::Entry { uid: 0, id: 50_000 + i, key: i.to_string(), thread: 50_000 + i, link: String::new(), seen: true }, now - 600 - i * 60, &m, false).unwrap();
        }
        s.purse = Default::default();
        s.read_purse();
        assert!(!s.purse.later.is_empty() && s.purse.all.iter().all(|t| t.mail.id != 51_299));
    });
    for _ in 0..400 {
        w.with(|s, tx| { s.read_later(tx); });
    }
    assert!(w.rt.state.purse.later.is_empty() && w.rt.state.purse.all.iter().any(|t| t.mail.id == 51_299), "the oldest is found in the end");
}

#[test]
fn what_needs_a_look_is_said_and_can_be_put_right() {
    let mut w = Window::open(demo::two);
    w.with(|s, _| {
        let now = crate::app::now();
        for a in &mut s.accounts {
            a.status = Status::Checked(now - 90);
        }
        let facts = s.how_it_goes(now);
        assert!(facts.iter().all(|f| !f.bad), "{facts:?}");
        assert!(facts[0].about == "Checked 1 minute ago" && facts[2].about.contains("messages"));
        s.accounts[0].status = Status::Offline("The server didn’t answer.".into());
        s.accounts[1].status = Status::Checked(now - 7200);
        s.outbox.push((1, now - 900));
        let bad: Vec<_> = s.how_it_goes(now).into_iter().filter(|f| f.bad).collect();
        assert_eq!(bad.len(), 3, "{bad:?}");
        assert!(bad[1].about.contains("2 hours ago") && bad[2].fix == crate::well::Fix::Outbox);
        s.outbox.clear();
        s.accounts[1].status = Status::Denied;
        assert!(matches!(&s.how_it_goes(now)[1].fix, crate::well::Fix::SignIn(a) if *a == s.accounts[1].email));
    });
}

#[test]
fn what_is_done_offline_reaches_the_server_later_and_in_order() {
    let g = gmail();
    let mut w = Window::open(signed_in);
    w.sync(&g, PASSWORD);
    let (a, b) = (w.rt.state.rows[0].thread, w.rt.state.rows[1].thread);
    let (ma, mb) = (w.rt.state.mail.iter().find(|m| m.thread == a).unwrap().id, w.rt.state.mail.iter().find(|m| m.thread == b).unwrap().id);
    // Nothing is connected now.
    w.with(|s, tx| {
        s.archive(&[a], tx);
        s.archive(&[b], tx);
        s.unarchive(&[mb]);
    });
    assert!(w.rt.state.mail.iter().all(|m| m.id != ma) && w.rt.state.mail.iter().any(|m| m.id == mb));
    let left = w.rt.state.store.waiting(&w.rt.state.accounts[0].email).unwrap();
    assert!(!left.is_empty());
    w.sync(&g, PASSWORD);
    assert_eq!(w.rt.state.unsent(&w.rt.state.accounts[0].email), 0, "all of it went");
    w.sync(&g, PASSWORD);
    assert!(w.rt.state.mail.iter().all(|m| m.id != ma), "archived there too");
    assert!(w.rt.state.mail.iter().any(|m| m.id == mb), "and the one that was brought back stayed");
}

#[test]
fn stories_are_read_saved_and_stay_read() {
    let mut w = Window::open(demo::two);
    w.with(|s, _| demo::feeds(s));
    assert!(w.rt.find("feeds-which").is_some());
    let first = w.rt.state.feeds.stories[0].id;
    assert_eq!(w.rt.state.feeds.new, 6);
    w.keys("j");
    assert!(w.rt.state.feeds.open == Some(first) && w.rt.state.feeds.new == 5 && w.rt.find("story-open").is_some());
    w.keys("j");
    w.keys("s");
    w.keys("k");
    assert_eq!(w.rt.state.feeds.open, Some(first));
    w.keys("u");
    assert_eq!(w.rt.state.feeds.new, 5, "one was marked unread again");
    w.click("feeds-new");
    assert_eq!(w.rt.state.feeds.stories.len(), 5);
    w.click("feeds-saved");
    assert_eq!(w.rt.state.feeds.stories.len(), 1);
    // The site changes one story and adds another. What was read stays read.
    w.with(|s, _| {
        let url = "https://notes.test/feed";
        let now = crate::app::now();
        let item = |t: &str, h: &str| crate::rss::Item { key: t.into(), title: t.into(), html: h.into(), at: Some(now - 60), ..Default::default() };
        let doc = crate::rss::Doc { title: "x".into(), site: String::new(), items: vec![item("The canyon before anyone is up", "<p>Put right</p>"), item("New", "<p>n</p>"), crate::rss::Item { at: Some(now - 200 * 86_400), ..item("Ancient", "") }, crate::rss::Item { at: Some(now + 900_000), ..item("From tomorrow", "") }] };
        assert_eq!(s.store.take_feed(url, &doc, &Default::default(), now).unwrap(), 2);
        assert_eq!(s.store.take_feed(url, &doc, &Default::default(), now).unwrap(), 0);
        assert!(s.store.story_page(first).contains("Put right"));
        s.took_whole(first, Some("<p>Whole</p>".into()));
        s.store.take_feed(url, &doc, &Default::default(), now).unwrap();
        assert!(s.store.story_page(first).contains("Whole"), "the whole story isn't put back to its first lines");
        assert!(s.store.stories(crate::feeds::Tab::All, None, None).unwrap().iter().all(|x| x.at <= now));
        assert_eq!(s.store.stories(crate::feeds::Tab::All, None, Some("Work")).unwrap().len(), 2);
    });
    w.keys("A");
    w.with(|s, tx| { s.feeds.tab = crate::feeds::Tab::New; s.list_stories(); s.story_key(&KeyEvent::from(Key::Text("A".into())), tx); });
    assert_eq!(w.rt.state.feeds.new, 0);
    // A copy of the settings has the sites, and none of the stories.
    let kept = w.rt.state.store.export().unwrap();
    assert!(kept.contains("https://radar.test/feed") && !kept.contains("Sharpening"));
    let id = w.rt.state.feeds.all[0].id;
    w.with(|s, _| s.stop_following(id));
    assert_eq!(w.rt.state.feeds.all.len(), 2);
}

#[test]
fn a_site_is_followed_from_what_was_found() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.command("feeds", tx));
    assert!(w.rt.find("feed-find").is_some() && !w.rt.find("feeds-which").is_some(), "with nothing followed, there's only the box");
    w.with(|s, _| s.found_feeds(Err("No".into())));
    w.with(|s, _| s.found_feeds(Ok(vec![("https://a.test/1".into(), "One".into()), ("https://a.test/2".into(), "Two".into())])));
    w.click("found-add-1");
    assert!(w.rt.state.feeds.all.len() == 1 && w.rt.state.feeds.all[0].name == "Two" && w.rt.state.feeds.found.is_empty());
    w.with(|s, _| s.found_feeds(Ok(vec![("https://a.test/2".into(), "Two".into())])));
    assert_eq!(w.rt.state.feeds.all.len(), 1);
}

/// The places to begin are there, and a few sites say where their feeds are.
#[test]
#[ignore = "needs the internet"]
fn real_feeds_are_read() {
    for (name, url) in crate::feeds::BEGIN {
        let t = std::time::Instant::now();
        match crate::feeds::ask(url, "", "").got {
            Ok(Some((d, g))) => {
                let again = crate::feeds::ask(url, &g.etag, &g.changed).got;
                println!("{name}: {} stories, {} with a day, {} with words, {:?}. Again: {}", d.items.len(), d.items.iter().filter(|i| i.at.is_some()).count(), d.items.iter().filter(|i| i.html.len() > 80).count(), t.elapsed(), match again { Ok(None) => "nothing new".into(), Ok(Some(_)) => "all of it".to_string(), Err(e) => e });
            }
            other => println!("{name}: FAILED {:?}", other.map(|_| ())),
        }
    }
    // Pages of real stories, to draw and look at.
    if let Ok(dir) = std::env::var("LETTERS_PAGES") {
        for (i, (_, url)) in crate::feeds::BEGIN.iter().enumerate() {
            let Ok(Some((d, _))) = crate::feeds::ask(url, "", "").got else { continue };
            let Some(s) = d.items.iter().find(|i| i.html.contains("<img")).or(d.items.first()) else { continue };
            std::fs::write(format!("{dir}/{i}.html"), crate::web::safe(&crate::feeds::set(&s.html, 17, ""), true)).unwrap();
            let whole = crate::tls::get(&s.url, 12 << 20).ok().and_then(|(at, _, b)| crate::rss::story_in(&crate::rss::decoded(&b), &at));
            println!("{}: whole story {:?} characters, feed {}", s.url, whole.as_ref().map(String::len), s.html.len());
            if let Some(w) = whole {
                std::fs::write(format!("{dir}/{i}w.html"), crate::web::safe(&crate::feeds::set(&w, 17, ""), true)).unwrap();
            }
        }
    }
    for site in ["simonwillison.net", "xkcd.com", "https://www.youtube.com/@NASA", "theverge.com", "tjshafer.com", "nothing.invalid"] {
        println!("{site}: {:?}", crate::feeds::find(site).map(|v| v.into_iter().take(3).collect::<Vec<_>>()));
    }
}

/// Where the time goes when Letters opens on real mail, away from the internet. Only numbers.
/// `LETTERS_DB` is a copy.
#[test]
#[ignore = "needs a copy of real mail"]
fn opening_on_real_mail() {
    fn open() -> App {
        App::with(Store::open(std::path::Path::new(&std::env::var("LETTERS_DB").unwrap())).unwrap(), Credentials::memory())
    }
    let ms = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1000.0;
    let t = std::time::Instant::now();
    let mut w = Window::open(open);
    println!("{:>8.1} ms  open and draw", ms(t));
    let mut job = |what: &str, f: &mut dyn FnMut(&mut App, &mut Tx)| {
        let t = std::time::Instant::now();
        w.with(|s, tx| f(s, tx));
        let first = ms(t);
        let t = std::time::Instant::now();
        w.with(|s, tx| f(s, tx));
        println!("{first:>8.1} ms, then {:>7.1}  {what}", ms(t));
    };
    let now = crate::app::now();
    job("today", &mut |s, tx| s.command("today", tx));
    job("inbox", &mut |s, tx| s.command("inbox", tx));
    job("refresh", &mut |s, _| s.refresh());
    job("new message", &mut |s, tx| { s.command("write", tx); s.command("inbox", tx); });
    job("find anything", &mut |s, tx| { s.command("bar", tx); s.bar = None; });
    job("people", &mut |s, tx| s.command("folk", tx));
    job("who gets in", &mut |s, tx| s.command("gate", tx));
    job("settings as text", &mut |s, tx| { s.command("settings-text", tx); s.fill_sheet(); });
    println!("     0 ms, then   settings that can't be read back: {}", crate::sheet::read(&w.rt.state.sheet.edit.text).1.len());
    w.rt.state.peek = false;
    let mut job = |what: &str, f: &mut dyn FnMut(&mut App, &mut Tx)| {
        let t = std::time::Instant::now();
        w.with(|s, tx| f(s, tx));
        let first = ms(t);
        let t = std::time::Instant::now();
        w.with(|s, tx| f(s, tx));
        println!("{first:>8.1} ms, then {:>7.1}  {what}", ms(t));
    };
    job("unsubscribe", &mut |s, tx| s.command("quit", tx));
    let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
    w.rt.state.quit.all.iter().for_each(|s| *kinds.entry(format!("{:?} {:?}", s.part, s.way)).or_default() += 1);
    println!("     0 ms, then   {kinds:?}");
    let who = w.rt.state.store.contacts().unwrap().first().map(|c| c.1.clone()).unwrap_or_default();
    let mut job = |what: &str, f: &mut dyn FnMut(&mut App, &mut Tx)| {
        let t = std::time::Instant::now();
        w.with(|s, tx| f(s, tx));
        let first = ms(t);
        let t = std::time::Instant::now();
        w.with(|s, tx| f(s, tx));
        println!("{first:>8.1} ms, then {:>7.1}  {what}", ms(t));
    };
    job("a person", &mut |s, tx| s.open_person(&who, tx));
    job("learn_boards", &mut |s, _| s.learn_boards());
    job("receipts", &mut |s, _| s.look_for_receipts());
    job("suspects", &mut |s, _| s.sweep_suspects());
    job("lists", &mut |s, _| s.find_lists_if_due());
    job("fixed", &mut |s, _| { s.close_fixed(now); });
    job("tidy", &mut |s, _| { s.tidy(now); });
    job("invites", &mut |s, _| { s.clear_invites(now); });
    job("codes", &mut |s, _| { s.clear_codes(now); });
    job("money", &mut |s, _| s.find_money());
    job("purse", &mut |s, _| s.read_purse());
    job("feeds", &mut |s, _| s.read_feeds());
    job("menu bar", &mut |s, _| { s.shown_in_menu_bar(); });
    let emails: Vec<String> = w.rt.state.accounts.iter().map(|a| a.email.clone()).collect();
    let t = std::time::Instant::now();
    for e in &emails {
        let known = w.rt.state.store.known(e).unwrap();
        w.with(|s, _| { s.apply_rules(e, &[], now); s.junk_if_due(e, now); });
        std::hint::black_box(known);
    }
    println!("{:>8.1} ms  what each of {} accounts does after a check", ms(t), emails.len());
}

#[test]
fn a_practice_inbox_waits_in_front_of_setup_and_sends_nothing() {
    use crate::app::Page;
    let mut w = Window::open(|| App::with(Store::memory(), Credentials::memory()));
    w.with(|s, _| s.setup.email = rune::TextEdit::new("me@"));
    w.click("practice");
    w.with(|s, _| {
        assert!(s.practice && s.real.is_some() && !s.setting_up() && s.handle.is_none());
        assert!(s.mail.len() > 9 && s.tour.going.is_some());
        assert!(!s.callers(None).is_empty(), "someone waits to be let in");
        assert!(s.accounts.iter().all(|a| !a.can_tell()));
    });
    assert!(w.rt.find("practice").is_some() || w.rt.find("leave-practice").is_some());
    // What needs a real account does nothing.
    w.with(|s, tx| {
        for id in ["add-account", "check", "look-for-update", "be-default", "practice"] {
            s.command(id, tx);
            assert!(s.practice && !s.adding, "{id}");
            assert!(!s.can(id), "{id}");
        }
        s.write_to("Priya", "priya@northfork.test", tx);
        let wr = s.writing.as_mut().unwrap();
        wr.subject = rune::TextEdit::new("Practice");
        wr.body = rune::TextEdit::new("Only trying it.");
        s.save_writing();
        s.send(tx);
        if s.writing.is_some() {
            s.send(tx);
        }
        assert_eq!(s.outbox.len(), 1);
        s.post(crate::app::now() + 3600);
        assert!(s.outbox.is_empty() && s.drafts.is_empty(), "{:?}", s.drafts.iter().map(|d| &d.trouble).collect::<Vec<_>>());
        s.command("sent", tx);
        assert!(s.rows.iter().any(|r| r.subject == "Practice"));
        assert_eq!(s.page, Page::Read);
    });
    w.frames(2);
    w.click("leave-practice");
    w.with(|s, _| assert!(!s.practice && s.setting_up() && s.real.is_none() && s.setup.email.text == "me@"));
}

#[test]
fn a_narrow_window_shows_the_list_or_the_message() {
    use crate::app::Page;
    let mut w = Window::open(demo::two);
    w.with(|s, tx| {
        s.space.set((900.0, 600.0));
        assert!(s.shows_list());
        s.show(s.rows[0].thread, tx);
        assert!(!s.shows_list() && s.is_tucked());
        // Looking for something, and going back, both bring the list out.
        s.command("search", tx);
        assert!(s.shows_list() && s.open.is_none());
        s.show(s.rows[0].thread, tx);
        s.back_to_list(tx);
        assert!(s.shows_list());
        s.command("write", tx);
        assert!(s.page == Page::Write && !s.shows_list());
        s.space.set((1280.0, 800.0));
        assert!(s.shows_list());
    });
}

/// Everything VoiceOver or the keyboard would stumble on, over every screen.
fn stumbles() -> std::collections::BTreeMap<String, usize> {
    // Names here say more than the screen does, such as when mail came, so they needn't match it word
    // for word. Colours are checked in the theme, mixed the way the screen mixes them.
    let rules = rune::A11yAuditOptions::new().min_target_size(18.0).disable(rune::A11yAuditRule::LabelInNameMismatch);
    let mut all = std::collections::BTreeMap::new();
    for (name, set) in demo::SCENES {
        let mut rt = crate::build(demo::two).headless_runtime((1200.0, 780.0), Env::new(false, 2.0));
        rt.update(|s, _| set(s));
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
        for i in rt.a11y_audit_with(&rules) {
            let key = i.key.unwrap_or_default();
            // These are picked with the arrows from the box being typed in.
            if key.starts_with("hit-") || key.starts_with("slash-") {
                continue;
            }
            *all.entry(format!("{} | {} | {key} | {} | {name}", i.rule.as_str(), i.role, i.detail)).or_default() += 1;
        }
        for e in rt.elements() {
            let key = e.key.unwrap_or_default();
            // The same as keys that act on what's pointed at or pick a run of it, drawn for the mouse.
            let drawn = ["az-", "perch-archive-", "perch-read-", "perch-delete-", "offer-", "map-", "face-", "slide-", "wheel", "slash-"].iter().any(|k| key.starts_with(k));
            if !drawn && matches!(e.role, "button" | "tab" | "radio" | "switch" | "checkbox" | "link" | "menuitem") && !e.focusable && !e.inert && !e.disabled && !e.exiting {
                *all.entry(format!("unreachable | {} | {key} | {} | {name}", e.role, e.accessible_name.unwrap_or_default())).or_default() += 1;
            }
        }
    }
    all
}

#[test]
#[ignore = "draws every screen, which takes a minute"]
fn nothing_stumbles_voiceover_or_the_keyboard() {
    let found = stumbles();
    assert!(found.is_empty(), "{}", found.iter().map(|(k, n)| format!("{n} × {k}")).collect::<Vec<_>>().join("\n"));
}

#[test]
#[ignore = "prints where Tab goes"]
fn where_tab_goes() {
    for scene in ["two", "write", "today", "settings", "suggest", "bar"] {
        let set = demo::SCENES.iter().find(|(n, _)| *n == scene).unwrap().1;
        let mut rt = crate::build(demo::two).headless_runtime((1200.0, 780.0), Env::new(false, 2.0));
        rt.update(|s, _| set(s));
        for _ in 0..60 { rt.frame(1.0 / 60.0); }
        let mut all = Vec::new();
        for _ in 0..70 {
            rt.key(KeyEvent::from(Key::Tab));
            for _ in 0..2 { rt.frame(1.0 / 60.0); }
            let f = rt.elements().into_iter().find(|e| e.focused);
            all.push(f.map_or("-".into(), |e| format!("{}{}", e.key.or(e.accessible_name).unwrap_or_default(), if e.focus_visible { "" } else { "(no ring)" })));
        }
        println!("TAB {scene}: {}", all.join(", "));
    }
}

#[test]
fn the_keyboard_reaches_mail_in_a_few_steps_and_works_there() {
    let mut w = Window::open(demo::two);
    let at = |w: &Window| w.rt.elements().into_iter().find(|e| e.focused).map(|e| (e.key.unwrap_or_default(), e.accessible_name.unwrap_or_default(), e.focus_visible)).unwrap_or_default();
    let mut seen = Vec::new();
    for _ in 0..14 {
        w.rt.key(KeyEvent::from(Key::Tab));
        w.frames(2);
        let (key, name, ring) = at(&w);
        assert!(ring, "{key} {name} shows no ring");
        seen.push(name.clone());
        if name.starts_with("Unread, Priya") {
            break;
        }
    }
    assert!(seen.last().unwrap().starts_with("Unread, Priya Raman, Re: Listing pages for January, ") && seen.len() <= 10, "{seen:#?}");
    // The arrows move among the conversations without opening any, and Return opens one.
    w.rt.key(KeyEvent::from(Key::Down));
    w.frames(3);
    let (_, name, _) = at(&w);
    assert!(w.rt.state.open.is_none() && name.starts_with("Unread, Stackyard"), "{name}");
    w.rt.key(KeyEvent::from(Key::Enter));
    w.frames(3);
    assert!(w.rt.state.open.is_some());
    // The menu a right-click opens.
    w.keys("x");
    assert!(w.rt.popup_menu().is_some() || w.rt.state.menu.is_some());
}

#[test]
fn eleven_mailboxes_stay_on_one_line_over_the_junk() {
    let mut w = Window::open(demo::many);
    w.with(|s, tx| s.shelve(crate::app::Shelf::Junk, tx));
    let shown = |w: &Window| w.rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("junk-"))).map(|e| (e.key.unwrap(), e.rect)).collect::<Vec<_>>();
    let all = shown(&w);
    assert!(all.iter().any(|(k, _)| k == "junk-more") && all.iter().any(|(k, _)| k == "junk-alex@morgan.test"), "{all:?}");
    let listed = w.rt.state.rows.len();
    w.click("junk-alex@morgan.test");
    assert_eq!((w.rt.state.only.as_deref(), w.rt.state.rows.len()), (Some("alex@morgan.test"), 143));
    // One of the others is picked from the button, and takes a place on the line.
    w.with(|s, tx| s.junk_of(Some("desk@citymagazine.test".into()), tx));
    assert!(shown(&w).iter().any(|(k, _)| k == "junk-desk@citymagazine.test"));
    w.click("junk-all");
    assert_eq!(w.rt.state.rows.len(), listed);
}

#[test]
fn a_card_over_everything_keeps_the_keyboard_and_esc_closes_it() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.command("suggest", tx));
    for _ in 0..12 {
        w.rt.key(KeyEvent::from(Key::Tab));
        w.frames(2);
        let f = w.rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key).unwrap_or_default();
        assert!(f.starts_with("wish-"), "{f}");
    }
    w.rt.key(KeyEvent::from(Key::Escape));
    w.frames(3);
    assert!(w.rt.state.wish.is_none());
}

/// How long a frame takes on each page, and each thing that's done often, with a large mailbox.
#[test]
#[ignore = "a measurement"]
fn where_the_time_goes() {
    big::fill(50_000);
    let ms = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1000.0;
    let t = std::time::Instant::now();
    let mut w = Window::open(big::open);
    println!("open {:.1}", ms(t));
    w.with(|s, tx| {
        crate::mess::begin(&s.store);
        s.read_choices();
        s.turn_tab(crate::tabs::Tab::All, tx);
        s.store.set_setting("calendar", "on").unwrap();
        s.agenda.at = crate::app::now();
        let day = crate::cal::midnight(crate::app::now());
        s.agenda.every = (0..400).map(|i| crate::cal::Busy { id: i.to_string(), title: format!("Event {i}"), starts: day + (i - 200) * 9000, ends: day + (i - 200) * 9000 + 3600, alone: true, ..Default::default() }).collect();
        s.sift_agenda();
    });
    for page in ["inbox", "today", "agenda", "money", "trips", "folk", "files", "privacy", "week", "feeds", "sent", "all", "junk", "pins", "gate", "subs", "ai", "help"] {
        let t = std::time::Instant::now();
        w.with(|s, tx| s.command(page, tx));
        w.frames(1);
        let first = ms(t);
        w.frames(12);
        let t = std::time::Instant::now();
        for _ in 0..20 {
            // Something changed, so the page is built again.
            w.with(|_, _| {});
            w.frames(1);
        }
        println!("{page:>8}: opens {first:6.1}  frame {:6.2}", ms(t) / 20.0);
    }
    let mut time = |what: &str, f: &mut dyn FnMut(&mut App, &mut Tx)| {
        let mut all: Vec<f64> = (0..9).map(|_| { let t = std::time::Instant::now(); w.with(|s, tx| f(s, tx)); ms(t) }).collect();
        all.sort_by(f64::total_cmp);
        println!("{what:>14}: {:.2}", all[4]);
    };
    time("purse again", &mut |s, _| { s.purse = Default::default(); s.read_purse(); });
    time("refresh", &mut |s, _| s.refresh());
    time("list", &mut |s, _| s.list());
    time("find_money", &mut |s, _| s.find_money());
    time("read_today", &mut |s, _| s.look_at_today());
    time("after new mail", &mut |s, _| { s.today.looked = 0; s.look_at_today(); });
    time("purse", &mut |s, tx| s.open_purse(crate::purse::Tab::Bills, tx));
    time("counts", &mut |s, _| for _ in 0..100 { std::hint::black_box(s.counts().0); });
    time("poll", &mut |s, tx| { s.looked -= 30; s.poll_time(tx); });
    time("callers", &mut |s, _| { std::hint::black_box(s.callers(None).len()); });
    time("marks", &mut |s, _| { std::hint::black_box(s.marks(0, i64::MAX).len()); });
    time("read_person", &mut |s, _| { std::hint::black_box(s.read_person("s3@d3.test")); });
    time("list_book", &mut |s, _| s.list_book());
    time("new message", &mut |s, tx| s.command("write", tx));
    time("find anything", &mut |s, tx| { s.command("bar", tx); s.bar = None; });
    time("names", &mut |s, _| { std::hint::black_box(s.store.names().unwrap()); });
    time("tiring", &mut |s, _| { std::hint::black_box(s.store.tiring(crate::app::now() - 45 * 86_400).unwrap()); });
}


/// What the menu that's open says, which has to be one a Mac would open.
fn menu_told(w: &Window) -> String {
    let menu = w.rt.popup_menu().cloned().or_else(|| w.rt.state.menu.as_ref().map(|r| r.menu().clone())).expect("no menu opened");
    assert_eq!(menu.validate(&mut Default::default()), Ok(()));
    format!("{menu:?}")
}

fn pick_in_menu(w: &mut Window, id: Option<&str>) {
    menu_told(w);
    if w.rt.state.menu.take().is_some() {
        let id = id.map(String::from);
        w.with(move |_, tx| tx.resolve_popup_menu(id.as_deref()));
    } else {
        w.rt.resolve_popup(id).unwrap();
    }
    w.frames(3);
}

#[test]
fn a_right_click_on_the_calendar_copies_moves_and_takes_back() {
    let pick = |w: &mut Window, id: &str| pick_in_menu(w, Some(id));
    let right = |w: &mut Window, key: &str| {
        let (x, y) = w.rt.find(key).unwrap();
        w.rt.pointer_move(x, y);
        w.rt.secondary_down(x, y);
        w.rt.secondary_up(x, y);
        w.frames(2);
    };
    let find = |w: &Window, t: &str| w.rt.state.agenda.all.iter().filter(|b| b.title == t).cloned().collect::<Vec<_>>();
    let mut w = Window::open(demo::week_ahead);
    w.with(|s, tx| s.command("agenda", tx));
    w.frames(3);
    let dentist = find(&w, "Dentist")[0].clone();
    w.with(|s, tx| s.event_menu(&dentist, (100.0, 100.0), tx));
    pick(&mut w, "day 1");
    assert_eq!(find(&w, "Dentist")[0].starts, dentist.starts + 86_400);
    assert!(w.rt.state.notice.as_ref().unwrap().undo == crate::app::Undo::Event);
    // What takes it back is a move to where it was.
    let back = w.rt.state.agenda.back.clone().unwrap().0;
    assert_eq!((back.what, back.starts, back.at), ("move", dentist.starts, Some(dentist.starts + 86_400)));
    w.click("undo");
    assert!(w.rt.state.agenda.back.is_none() && !w.rt.state.can("undo-archive"));
    // Copied, and pasted on an empty hour and on a day.
    let call = find(&w, "Call Dana")[0].clone();
    w.with(|s, tx| s.event_menu(&call, (100.0, 100.0), tx));
    pick(&mut w, "copy");
    assert!(w.copied().unwrap().starts_with("Call Dana\n"));
    // Not on today, whose hours hold something else late in the evening.
    let free = if crate::agenda::weekday(crate::app::now()) == 5 { 6 } else { 5 };
    right(&mut w, &format!("col-{free}"));
    pick(&mut w, "paste");
    let two = find(&w, "Call Dana");
    assert!(two.len() == 2 && two[1].ends - two[1].starts == 3600 && two[1].starts % 1800 == 0 && crate::agenda::weekday(two[1].starts) == free);
    let monday = crate::agenda::plus(crate::agenda::View::Week.days(w.rt.state.agenda.at).0, 1);
    right(&mut w, &format!("head-{monday}"));
    pick(&mut w, "paste");
    assert_eq!(find(&w, "Call Dana")[2].starts % 86_400, call.starts % 86_400, "a day keeps its hour");
    // One with other people on it can be copied, not moved.
    let review = find(&w, "Design review")[0].clone();
    w.with(|s, tx| s.event_menu(&review, (100.0, 100.0), tx));
    let told = menu_told(&w);
    assert!(told.contains("Duplicate") && told.contains("Write to Everyone") && !told.contains("To the Day Before") && !told.contains("Delete"), "{told}");
    pick(&mut w, "twin 7");
    assert!(find(&w, "Design review")[1].people.is_empty(), "nobody is invited to a copy");
    // Deleting is taken back by adding it again.
    w.with(|s, _| s.look_at_event(&call));
    w.rt.key(KeyEvent::from(Key::Backspace));
    w.frames(2);
    assert!(find(&w, "Call Dana").iter().all(|b| b.starts != call.starts) && w.rt.state.agenda.open.is_none());
    assert_eq!(w.rt.state.agenda.back.as_ref().unwrap().0.what, "add");
    w.keys("z");
    assert!(w.rt.state.agenda.back.is_none());
}

#[test]
fn the_calendar_has_keys_and_menus_for_everything_on_it() {
    let mut w = Window::open(demo::week_ahead);
    w.with(|s, tx| s.command("agenda", tx));
    w.frames(3);
    let mail = w.rt.state.mail.len();
    // Keys that move mail don't, from here.
    for k in ["e", "u", "#", "!", "D", "s", "a", "r"] {
        w.keys(k);
    }
    w.rt.key(KeyEvent::from(Key::Backspace));
    w.frames(2);
    assert!(w.rt.state.mail.len() == mail && w.rt.state.page == crate::app::Page::Agenda && w.rt.state.writing.is_none());
    use crate::agenda::View;
    for (k, v) in [("m", View::Month), ("l", View::List), ("d", View::Day), ("w", View::Week)] {
        w.keys(k);
        assert_eq!(w.rt.state.agenda.view, v);
    }
    let at = w.rt.state.agenda.at;
    w.rt.key(KeyEvent::from(Key::Right));
    w.frames(2);
    assert!(w.rt.state.agenda.at > at);
    w.keys("t");
    w.with(|s, _| s.hide_weekends(true));
    assert!(w.rt.find("col-4").is_some() && w.rt.find("col-5").is_none());
    w.with(|s, _| s.hide_weekends(false));
    // Finding one goes to its day.
    w.keys("/");
    w.keys("mesa cantina");
    w.click("seek-0");
    assert_eq!(w.rt.state.agenda.open.as_ref().unwrap().title, "Lunch with Priya");
    assert!(w.rt.state.agenda.seek.is_none());
    w.with(|s, tx| {
        let m = s.marks(0, i64::MAX / 2).into_iter().find(|m| m.kind == crate::diary::Kind::Todo && !m.done).unwrap();
        s.mark_menu(&m, (9.0, 9.0), tx);
    });
    assert!(menu_told(&w).contains("Mark as Done"));
    pick_in_menu(&mut w, None);
    w.with(|s, tx| s.calendar_menu("h", (9.0, 9.0), tx));
    pick_in_menu(&mut w, Some("only"));
    assert!(w.rt.state.agenda.all.iter().all(|b| b.list == "h" || b.list.is_empty()) && w.rt.state.agenda.hidden.contains(&"w".to_string()));
}

#[test]
fn several_senders_are_left_at_once_and_fakes_are_only_blocked() {
    use crate::quit::{Part, Way};
    let mut w = Window::open(demo::quit);
    w.with(|s, tx| s.command("quit", tx));
    w.frames(3);
    let way = |w: &Window, a: &str| w.rt.state.quit.all.iter().find(|s| s.address == a).map(|s| (s.way, s.part));
    assert_eq!(way(&w, "deals@stackyard.test").unwrap().0, Way::Once);
    assert_eq!(way(&w, "offers@bigsavings.test"), Some((Way::Once, Part::Junk)));
    assert_eq!(way(&w, "prize@winners.test"), Some((Way::Block, Part::Junk)), "asking a scam to stop only says someone is there");
    assert_eq!(way(&w, "hello@gardenclub.test"), Some((Way::Site, Part::Never)), "from the link at its end");
    assert_eq!(way(&w, "news@keepswriting.test"), Some((Way::Block, Part::Still)));
    assert!(w.rt.state.quit.all.iter().all(|s| s.address != "priya@northfork.test"));
    for a in ["deals@stackyard.test", "offers@bigsavings.test", "prize@winners.test", "hello@gardenclub.test"] {
        w.click(&format!("quit-{a}"));
    }
    let mail = w.rt.state.mail.len();
    w.click("quit-go");
    assert_eq!(w.rt.state.leave.left(), 3);
    // It's kept until it's been asked, so quitting doesn't lose it.
    assert!(w.rt.state.store.setting("leave queue").unwrap().contains("hello@gardenclub.test"));
    assert!(w.rt.state.is_blocked("prize@winners.test") && w.rt.state.is_blocked("offers@bigsavings.test"));
    w.with(|s, tx| {
        use crate::leave::Went;
        s.left_one("deals@stackyard.test", Went::Done, tx);
        s.left_one("hello@gardenclub.test", Went::Page("It asks you to sign in".into(), "https://gardenclub.test/u".into()), tx);
        // One that's blocked needs nothing more, even if it couldn't be asked.
        s.left_one("offers@bigsavings.test", Went::Failed("No answer".into()), tx);
        s.left_one("nobody@x.test", Went::Done, tx);
    });
    assert_eq!(w.rt.state.notice.as_ref().unwrap().text, "Unsubscribed from 2 senders and deleted what they sent, blocked 1 sender. One needs you, under Go, Unsubscribe From Several Senders");
    assert!(w.rt.state.mail.len() < mail && w.rt.state.mail.iter().all(|m| m.address != "deals@stackyard.test"));
    assert!(w.rt.state.junk.is_empty(), "what was in Junk is deleted");
    w.frames(2);
    assert!(w.rt.find("stuck-open-0").is_some() && w.rt.state.leave.stuck.len() == 1 && w.rt.state.store.setting("leave queue").unwrap().is_empty());
    assert!(w.rt.state.mail.iter().all(|m| m.address != "hello@gardenclub.test"));
    w.click("undo");
    assert!(w.rt.state.mail.iter().any(|m| m.address == "hello@gardenclub.test"));
}

#[test]
fn not_junk_is_offered_while_pointing_and_can_be_taken_back() {
    let mut w = Window::open(demo::quit);
    w.with(|s, tx| s.open_junk(tx));
    w.frames(3);
    let t = w.rt.state.rows.iter().find(|r| r.address == "offers@bigsavings.test").unwrap().thread;
    w.with(|s, _| { s.point(crate::aim::Target::Row(t)); s.rest_now(); });
    assert!(w.rt.find("offer-junk").is_some() && w.rt.find("offer-leave").is_some());
    // The middle of a row opens it, so what's offered stays below that.
    let row = w.rt.state.rows.iter().find(|r| r.thread == t).unwrap().key.clone();
    assert!(w.rt.find("offer-junk").unwrap().1 - 15.0 > w.rt.find(&row).unwrap().1, "the buttons cover the middle of the row");
    w.keys("n");
    let here = |w: &Window| w.rt.state.mail.iter().any(|m| m.thread == t);
    assert!(here(&w) && w.rt.state.store.is_trusted("offers@bigsavings.test"));
    w.click("undo");
    assert!(!here(&w) && !w.rt.state.store.is_trusted("offers@bigsavings.test"));
    // Unsubscribing from Junk deletes it there and then, and keeps the sender out.
    let mut w = Window::open(demo::quit);
    w.with(|s, tx| s.open_junk(tx));
    w.with(|s, _| s.point(crate::aim::Target::Row(t)));
    w.keys("U");
    assert!(w.rt.state.leave.has("offers@bigsavings.test") && w.rt.state.junk.iter().all(|m| m.thread != t) && w.rt.state.is_blocked("offers@bigsavings.test"));
}

#[test]
fn settings_are_typed_checked_saved_and_gone_back_to() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| {
        s.prefs.own_at = "http://studio.local".into();
        s.command("settings-text", tx);
    });
    let was = w.rt.state.prefs.clone();
    let put = |w: &mut Window, a: &str, b: &str| w.with(|s, _| {
        let new = s.sheet.edit.text.replacen(a, b, 1);
        assert_ne!(*s.sheet.edit.text, *new, "{a} isn't there");
        s.sheet.edit = rune::TextEdit::new(new);
    });
    assert!(w.rt.find("sheet-save").is_none(), "there's nothing to save");
    put(&mut w, "\"appearance\": \"match-mac\"", "\"appearance\": \"drak\"");
    assert!(w.rt.find("sheet-wrong-0").is_some() && w.rt.find("sheet-save").is_none());
    w.click("sheet-wrong-0");
    assert_eq!(w.rt.state.sheet.edit.text[..w.rt.state.sheet.edit.focus].lines().last().unwrap().trim(), "\"appearance\": \"drak\",", "it goes to the line");
    // What it can be is a press away.
    w.click("sheet-put-dark");
    w.cmd('s');
    assert_eq!(w.rt.state.prefs, crate::prefs::Prefs { theme: "dark".into(), ..was.clone() });
    assert_eq!(w.rt.state.prefs, crate::prefs::Prefs::read(&w.rt.state.store));
    w.with(|s, tx| s.settings_back_to(0, tx));
    assert_eq!(w.rt.state.prefs, was);
    // A file is shown first. What's about one Mac, and what it can't know, is left out of it.
    w.with(|s, _| s.bring_sheet("Jo.json", r#"{"reading": {"textSize": 18, "zzz": 1}, "general": {"showInMenuBar": false}, "ai": {"own_at": "http://evil.test"}, "privacy": {"loadPictures": true}}"#));
    assert_eq!(w.rt.state.prefs, was, "nothing changes until Save");
    w.click("sheet-save");
    assert_eq!(w.rt.state.prefs, crate::prefs::Prefs { size: 18, pictures: true, ..was.clone() });
    w.with(|s, _| s.bring_sheet("Bad.json", "{ nope"));
    assert!(w.rt.find("sheet-wrong-0").is_some());
    w.click("sheet-undo");
    assert!(w.rt.find("sheet-wrong-0").is_none() && w.rt.find("sheet-save").is_none());
}

#[test]
fn a_style_is_tried_and_taken_off() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| s.command("settings", tx));
    let was = w.rt.state.prefs.clone();
    w.click("style-bold");
    assert_eq!((w.rt.state.prefs.look.as_str(), w.rt.state.prefs.theme.as_str()), ("midnight", "dark"));
    w.click("take-off");
    assert_eq!(w.rt.state.prefs, was);
    w.click("surprise");
    assert!(w.rt.state.prefs.look != was.look && w.rt.state.prefs.accent != was.accent && w.rt.state.prefs.look != "contrast");
    w.click("keep-on");
    assert!(w.rt.state.worn.is_none() && w.rt.state.prefs != was);
    w.with(|_, tx| tx.scroll_into_view("tile-reading"));
    w.frames(40);
    w.click("tile-reading");
    assert!(w.rt.state.pane == crate::settings::Pane::Reading && w.rt.find("swipe-picture").is_some());
}

#[test]
fn mailboxes_with_nothing_new_fold_away_when_there_are_many() {
    let mut w = Window::open(|| {
        let mut s = App::with(Store::memory(), Credentials::memory());
        demo::SCENES.iter().find(|(n, _)| *n == "mailboxes").unwrap().1(&mut s);
        s
    });
    let shows = |w: &Window, a: &str| w.rt.find(&format!("account-{a}")).is_some();
    let quiet: Vec<String> = { let s = &w.rt.state; let n = s.counts().1; s.accounts.iter().map(|a| a.email.clone()).filter(|a| n.get(a.as_str()).copied().unwrap_or_default() == 0).collect() };
    assert!(quiet.len() > 1 && quiet.iter().all(|a| !shows(&w, a)), "{quiet:?}");
    w.click("quiet-accounts");
    w.frames(30);
    assert!(quiet.iter().take(3).all(|a| shows(&w, a)));
    w.click("quiet-accounts");
    w.frames(30);
    // The one that's picked stays.
    let one = quiet[0].clone();
    w.with(|s, tx| s.choose(Some(one.clone()), tx));
    w.frames(4);
    assert!(shows(&w, &one) && !shows(&w, &quiet[1]));
}

#[test]
fn what_is_next_shows_until_something_is_open() {
    let mut w = Window::open(|| {
        let mut s = App::with(Store::memory(), Credentials::memory());
        demo::SCENES.iter().find(|(n, _)| *n == "next").unwrap().1(&mut s);
        s
    });
    assert!(w.rt.find("next-event").is_some() && w.rt.find("next-soon-0").is_some());
    w.click("next-soon-0");
    w.frames(4);
    assert!(w.rt.state.open.is_some() && w.rt.find("next-event").is_none());
}

#[test]
fn a_row_shows_what_it_is_about_to_press_there() {
    use crate::glance::Bit;
    let mut w = Window::open(demo::glance);
    let row = |w: &Window, id: i64| w.rt.state.rows.iter().find(|r| r.thread == id).unwrap().clone();
    assert_eq!(row(&w, 901).bits, [Bit::Move(false, "5.33%".into())]);
    assert_eq!(row(&w, 902).bits, [Bit::Move(true, "4.10%".into())]);
    assert_eq!(row(&w, 908).bits, [Bit::State(false)]);
    assert!(matches!(&row(&w, 905).bits[..], [Bit::Box { url: Some(u), .. }] if u.contains("ups.com")));
    assert!(matches!(&row(&w, 907).bits[..], [Bit::File(..), Bit::File(..), Bit::More(1)]));
    assert!(matches!(&row(&w, 904).bits[..], [Bit::Bill(904, sum, Some(_))] if sum == "$182.40"));
    // Each is pressed without opening its message.
    w.with(|s, _| { s.prefs.layout.group = "none".into(); s.list(); });
    w.frames(3);
    w.click(&format!("bit-{}-0", row(&w, 903).key));
    assert!(w.rt.state.open.is_none() && w.rt.state.notice.as_ref().unwrap().text.contains("482 913"));
    let (key, thread) = (format!("bit-{}-0", row(&w, 901).key), row(&w, 901).thread);
    let (x, y) = w.rt.find(&key).unwrap();
    w.rt.pointer_move(x, y);
    w.with(|s, _| { s.point(crate::aim::Target::Row(thread)); s.rest_now(); });
    w.frames(1);
    // What was over the list has gone, so it's moved up.
    w.frames(20);
    let (x, y) = w.rt.find(&key).unwrap();
    w.rt.pointer_move(x, y);
    w.frames(3);
    w.with(|s, _| s.rest_now());
    w.frames(1);
    w.rt.pointer_down(x, y);
    w.rt.pointer_up(x, y);
    w.frames(3);
    assert!(w.rt.state.open.is_none() && w.rt.state.rows.iter().all(|r| r.address == "alerts@meridian.test"));
    w.with(|s, tx| { s.filter(None, tx); s.done_with("Bill", 904); s.find_money(); s.list(); });
    assert!(!matches!(&row(&w, 904).bits[..], [Bit::Bill(..), ..]));
    // Its face picks it, and so does another's.
    w.with(|s, _| s.scrolled.set(0.0));
    w.frames(3);
    w.click(&format!("face-{}", row(&w, 907).key));
    w.click(&format!("face-{}", row(&w, 901).key));
    assert!(w.rt.state.open.is_none() && w.rt.state.picked.len() == 2);
    // None of it's there when it's turned off, or in Junk, where it could be a trap.
    w.with(|s, tx| { s.unpick(); s.prefer(|p| p.glance = false, tx); s.list(); });
    assert!(w.rt.state.rows.iter().all(|r| r.bits.is_empty()));
}

#[test]
fn a_picture_answers_a_press_and_then_comes_to_rest() {
    let mut w = Window::open(demo::two);
    assert!(w.rt.find("tip-1").is_none());
    w.click("poke");
    assert!(w.rt.find("tip-1").is_some() && w.rt.find("burst-1").is_some());
    w.click("poke");
    assert!(w.rt.find("tip-2").is_some() && w.rt.state.lively.pokes == 2);
    // Looking at it doesn't build the window again.
    let (x, y) = w.rt.find("poke").unwrap();
    w.rt.pointer_move(x + 40.0, y + 30.0);
    w.frames(4);
    assert!(w.rt.find("poke").is_some());
    // Awake it's drawn many times a second. Asleep the window waits for something else to do.
    assert!(w.rt.animating());
    let rest = |w: &mut Window| {
        w.with(|s, tx| { let now = crate::app::now(); s.lively.woke = now - 60; assert!(s.come_to_rest(now, tx)); });
        for _ in 0..80 {
            w.rt.frame(0.1);
        }
        assert!(!w.rt.animating() && w.rt.next_wake().is_none_or(|d| d.as_secs() > 1), "{:?}", w.rt.next_wake());
    };
    rest(&mut w);
    // The mouse over it wakes it, and so does a press.
    w.rt.pointer_move(x + 20.0, y + 10.0);
    w.frames(3);
    assert!(!w.rt.state.lively.resting && w.rt.animating());
    rest(&mut w);
    w.click("poke");
    assert!(!w.rt.state.lively.resting && w.rt.animating());
}

#[test]
fn the_last_thing_is_taken_back_whatever_it_was() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| { s.deeds.clear(); s.turn_to(crate::app::Page::Read, tx); });
    let t = w.rt.state.rows[0].thread;
    assert!(!w.rt.state.can("undo-archive") && w.rt.find("undo-last").is_none());
    let pinned = w.rt.state.pins.clone();
    let seen = |w: &Window| w.rt.state.mail.iter().filter(|m| m.thread == t && m.seen).count();
    let was = seen(&w);
    // Four different things, one after another.
    w.with(|s, tx| {
        s.pin(t);
        s.mark(&[t], was == 0);
        s.to_pile(&[t], crate::piles::Pile::Aside, tx);
        s.snooze(t, Some(crate::app::now() + 3600), tx);
    });
    w.frames(3);
    assert!(w.rt.find("undo-last").is_some() && w.rt.state.last_deed() == Some("Snoozed 1 conversation"));
    w.cmd('z');
    assert!(!w.rt.state.asleep.contains_key(&t) && w.rt.state.piles.contains_key(&t));
    w.keys("z");
    assert!(!w.rt.state.piles.contains_key(&t) && seen(&w) != was);
    w.click("undo-last");
    assert!(seen(&w) == was && w.rt.state.pins != pinned);
    w.keys("z");
    assert!(w.rt.state.pins == pinned && !w.rt.state.can("undo-archive"));
    w.keys("z");
    assert!(w.rt.state.notice.as_ref().unwrap().text.contains("nothing"));
    // Muting archives too, and is one thing.
    w.with(|s, tx| s.mute(&[t], tx));
    assert!(w.rt.state.deeds.len() == 1 && w.rt.state.mail.iter().all(|m| m.thread != t));
    w.click("undo");
    assert!(w.rt.state.muted().is_empty() && w.rt.state.mail.iter().any(|m| m.thread == t));
    // The notice's own Undo is about what it says, not a message on its way out.
    w.with(|s, _| s.find_money());
    let n = w.rt.state.bills.len();
    w.with(|s, _| { let id = s.bills[0].id; s.done_with("Bill", id); });
    assert!(w.rt.state.bills.len() < n);
    w.with(|s, tx| s.undo(tx));
    assert_eq!(w.rt.state.bills.len(), n);
}

#[test]
fn undo_keeps_what_was_known_before_and_gives_drafts_back() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| {
        s.deeds.clear();
        put(s, 987, "kim@maybe.test", "Hello", 60, false);
        s.refresh();
        // Allowed first, then blocked: taking the block back leaves them allowed.
        s.switch_gate("kim@maybe.test", true);
        s.block_now(&["kim@maybe.test".into()], true, tx);
        assert!(s.is_blocked("kim@maybe.test") && s.mail.iter().all(|m| m.id != 987));
        s.undo(tx);
        assert!(!s.is_blocked("kim@maybe.test") && s.lists_say.get("kim@maybe.test") == Some(&true) && s.mail.iter().any(|m| m.id == 987));
        s.undo(tx);
        assert!(!s.lists_say.contains_key("kim@maybe.test"));
        let id = s.store.add_draft(&crate::compose::Draft { to: "a@b.test".into(), body: "Half a thought".into(), ..Default::default() }).unwrap();
        s.read_drafts();
        let n = s.drafts.len();
        s.discard(id, tx);
        assert_eq!(s.drafts.len(), n - 1);
        s.undo(tx);
        assert!(s.drafts.len() == n && s.drafts.iter().any(|d| d.body == "Half a thought"));
        // What's taken back in Activity isn't offered again.
        let some = s.mail[0].thread;
        s.archive(&[some], tx);
        s.activity = s.store.logged().unwrap();
        let n = s.activity[0].n;
        s.undo_logged(n);
        assert!(s.deeds.is_empty());
        // An agent's pin isn't yours to take back by accident.
        s.pin(some);
        let mark = s.deed_mark();
        s.pin(some);
        s.forget_deeds(mark);
        assert_eq!(s.deeds.len(), 1);
    });
}

#[test]
fn letting_in_a_place_lets_in_who_was_blocked_there_before() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| {
        (s.prefs.door, s.prefs.strict) = (true, true);
        s.learned_sent(demo::GMAIL, &["priya@northfork.test".into()]);
        s.refresh();
        // Theirs is the only card, and it's for everyone where they are.
        for c in s.waiting_cards() {
            s.set_gate(&c.address, true, "You let them in");
        }
        put(s, 991, "info@bids.test", "You won", 1, true);
        s.set_gate("info@bids.test", false, "You blocked them");
        s.refresh();
        let c = s.waiting_cards().into_iter().next().unwrap();
        assert_eq!(c.address, "info@bids.test");
        if !s.whole_place(&c) { s.deck.turned.insert(c.address.clone()); }
        assert!(s.whole_place(&c));
        s.decide(true, tx);
        s.deck.leaving = None;
        assert!(s.waiting_cards().is_empty() && !s.is_blocked("info@bids.test") && !s.is_blocked("other@bids.test"));
        s.undo(tx);
        assert!(s.is_blocked("info@bids.test") && s.waiting_cards().len() == 1);
    });
}

#[test]
fn the_panel_in_the_menu_bar_does_things_without_the_window() {
    let mut w = Window::open(|| {
        let mut s = App::with(Store::memory(), Credentials::memory());
        demo::SCENES.iter().find(|(n, _)| *n == "perch").unwrap().1(&mut s);
        s
    });
    let first = w.rt.state.lately(1)[0].0.thread;
    assert!(w.rt.find("perch-new").is_some() && w.rt.find("perch-code").is_some() && w.rt.find("perch-box").is_some());
    // Put away from there, whatever the window's on, and back again.
    w.with(|s, _| s.shelf = crate::app::Shelf::Junk);
    let here = |w: &Window| w.rt.state.mail.iter().any(|m| m.thread == first);
    let (x, y) = w.rt.find(&format!("perch-mail-{first}")).unwrap();
    w.rt.pointer_move(x, y);
    w.frames(10);
    w.click(&format!("perch-archive-{first}"));
    assert!(!here(&w) && w.rt.state.shelf == crate::app::Shelf::Junk);
    w.frames(5);
    w.click("perch-undo");
    assert!(here(&w));
    // Read there, it's off the list.
    w.frames(5);
    w.click(&format!("perch-read-{first}"));
    assert!(w.rt.state.lately(9).iter().all(|(m, _)| m.thread != first));
    // Pressing one opens it in the window.
    let next = w.rt.state.lately(1)[0].0.thread;
    w.frames(5);
    w.click(&format!("perch-mail-{next}"));
    assert!(!w.rt.state.perch.peek && w.rt.state.open == Some(next));
    // Locked, it says nothing.
    w.with(|s, _| { s.perch.peek = true; s.lock.on = true; });
}

#[test]
fn people_are_found_as_they_are_typed_and_cards_keep_to_themselves() {
    use crate::book::{Born, Contact, Dated, Line, Row};
    let line = |v: &str| Line { value: v.into(), ..Line::default() };
    let mut w = Window::open(demo::contacts);
    w.with(|s, tx| s.command("folk", tx));
    w.frames(3);
    // Typing in the box is enough.
    w.click("book-find");
    for c in "okafor".chars() {
        w.rt.key(KeyEvent::from(Key::Text(c.to_string().into())));
    }
    w.frames(3);
    assert!(!w.rt.state.book.people.is_empty() && w.rt.state.book.people.iter().all(|e| e.name.contains("Okafor")), "{}", w.rt.state.book.people.len());
    w.with(|s, _| {
        s.book.query = rune::TextEdit::new("jose nun");
        // Two people at one address, one with an accent, and someone with a birthday and no address.
        let mut all = s.book.all.clone();
        all.push(Contact { id: "a".into(), given: "José".into(), family: "Núñez".into(), emails: vec![line("casa@nunez.test"), line("jose@work.test")], phones: vec![line("(602) 555-0177 x12")], ..Contact::default() });
        all.push(Contact { id: "b".into(), given: "Luz".into(), family: "Núñez".into(), emails: vec![line("casa@nunez.test")], ..Contact::default() });
        let t = rune::LocalTime::at(crate::app::now() * 1000);
        all.push(Contact { id: "c".into(), given: "Abe".into(), family: "Stone".into(), phones: vec![line("602 555 0101")], birthday: Some(Born { month: t.month, day: t.day, year: 1950 }), dates: vec![Dated { label: "anniversary".into(), month: t.month, day: t.day, year: 0 }], ..Contact::default() });
        s.book.take(all, Vec::new());
        s.list_book();
        assert_eq!(s.book.people.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["José Núñez"]);
        s.book.query = rune::TextEdit::new("nunez");
        s.list_book();
        let keys: Vec<String> = s.book.people.iter().map(|e| e.key.clone()).collect();
        assert_eq!(keys, ["casa@nunez.test", "card b"]);
        assert_eq!((s.read_person(&keys[0]).name.as_str(), s.read_person(&keys[1]).name.as_str()), ("José Núñez", "Luz Núñez"));
        // A number with an extension is the one that's known.
        assert!(s.book.of("card a").unwrap().has_phone("602-555-0177"));
        // What's known about someone holds at each of their addresses.
        s.set_folk("jose@work.test", crate::folk::Folk { important: true, note: "Likes tea".into(), ..Default::default() });
        assert!(s.is_important("casa@nunez.test") && s.folk("CASA@nunez.test").note == "Likes tea");
        s.set_folk("casa@nunez.test", crate::folk::Folk::default());
        assert!(!s.is_important("jose@work.test"));
        // Today says what's coming without any of the insides showing.
        let days = s.days_soon(crate::app::now());
        let abe: Vec<_> = days.iter().filter(|d| d.title.starts_with("Abe")).collect();
        assert_eq!(abe.len(), 2);
        assert!(abe.iter().any(|d| d.about.starts_with("Turns ")) && days.iter().all(|d| !d.about.contains("card ")));
        // A message finds someone by both names, by a nickname, and without the accent.
        s.contacts.push(("Zora Ann Bell".into(), "zb@bell.test".into()));
        let to = |s: &App, w: &str| s.fitting(w).into_iter().map(|(n, _)| n).collect::<Vec<_>>();
        assert_eq!((to(s, "zora be"), to(s, "jose nu")[0].as_str()), (vec!["Zora Ann Bell".to_string()], "José Núñez"));
        s.book.query = rune::TextEdit::new("");
        s.list_book();
    });
    // Favorites go on top, and come off again.
    w.with(|s, _| {
        s.star(&["card b".into()], true);
        assert!(s.book.rows[0] == Row::Title("Favorites") && s.book.people[0].name == "Luz Núñez");
    });
    w.with(|s, tx| s.undo_deed(tx));
    assert!(matches!(w.rt.state.book.rows[0], Row::Letter(_)));
    // Ordered other ways.
    w.with(|s, tx| {
        s.order_people("last", tx);
        let names: Vec<String> = s.book.people.iter().filter(|e| e.card).map(|e| e.name.clone()).collect();
        assert!(names.iter().position(|n| n == "Abe Stone") > names.iter().position(|n| n == "José Núñez"), "{names:?}");
        s.order_people("heard", tx);
        assert!(matches!(s.book.rows[0], Row::Title(_)) && s.book.people[0].about.starts_with("Wrote "));
        s.order_people("first", tx);
    });
}

#[test]
fn a_card_with_something_unsaved_is_not_lost() {
    let mut w = Window::open(demo::contacts);
    w.with(|s, tx| { s.command("folk", tx); s.pick_person("priya@northfork.test", tx); });
    w.frames(3);
    w.keys("e");
    w.frames(3);
    assert!(w.rt.state.book.edit.as_ref().is_some_and(|e| !e.is_changed()) && w.rt.find("card-place-street-0").is_some());
    // Nothing changed, so going elsewhere asks nothing.
    w.with(|s, tx| s.pick_person("dana@whitlock.test", tx));
    assert!(w.rt.state.book.edit.is_none());
    w.with(|s, tx| { s.edit_card(Some("dana@whitlock.test"), tx); s.book.edit.as_mut().unwrap().places.push((Default::default(), [rune::TextEdit::new("1 Elm St"), Default::default(), Default::default(), Default::default()])); });
    w.frames(3);
    w.click("who-ben@citymagazine.test");
    w.frames(3);
    assert!(w.rt.state.book.edit.is_some() && w.rt.find("card-unsaved").is_some());
    w.click("card-keep-on");
    w.frames(2);
    assert!(w.rt.find("card-unsaved").is_none());
    w.click("who-ben@citymagazine.test");
    w.frames(3);
    w.click("card-drop-changes");
    assert!(w.rt.state.book.edit.is_none() && w.rt.state.person.name == "Ben Castellano");
    // While one's on its way, pressing Save again does nothing.
    w.with(|s, tx| {
        s.edit_card(None, tx);
        s.book.saving = true;
        s.save_card();
        assert!(s.book.edit.as_ref().unwrap().trouble.is_none());
        s.book.saving = false;
        s.save_card();
        assert!(s.book.edit.as_ref().unwrap().trouble.is_some());
        s.book.edit = None;
    });
    for (no, yes) in [("javascript:alert(1)", "shop.test"), ("file:///etc/passwd", "https://a.test/x"), ("two words.com", "HTTP://a.test")] {
        assert!(crate::book::web_page(no).is_none() && crate::book::web_page(yes).is_some(), "{no}");
    }
}

#[test]
fn several_people_are_dealt_with_together() {
    let mut w = Window::open(demo::contacts);
    w.with(|s, tx| {
        s.command("folk", tx);
        s.pick_person(&s.book.people[1].key.clone(), tx);
        let to = s.book.people[3].key.clone();
        s.pick_more(&to, true, tx);
        assert_eq!(s.book.several.len(), 3);
        let one = s.book.people[2].key.clone();
        s.pick_more(&one, false, tx);
        assert_eq!(s.book.several.len(), 2);
        s.book.several = ["priya@northfork.test", "card 6", "dana@whitlock.test"].map(String::from).into();
        s.write_several(tx);
        // The one without an address is left out.
        assert_eq!(&*s.writing.as_ref().unwrap().to.text, "\"Dana Whitlock\" <dana@whitlock.test>, \"Priya Raman\" <priya@northfork.test>");
        // The same person twice is found, and left alone for good when that's wrong.
        s.command("folk", tx);
        assert_eq!(s.book.doubles.len(), 1);
        let ids = s.book.doubles[0].clone();
        s.keep_apart(&ids);
        s.find_doubles();
        assert!(s.book.doubles.is_empty());
        s.undo_deed(tx);
        assert_eq!(s.book.doubles.len(), 1);
    });
}

#[test]
fn the_map_shows_only_what_is_picked() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.turn_tab(crate::tabs::Tab::All, tx));
    w.frames(2);
    let all = w.rt.state.rows.len();
    let kinds = w.rt.state.kinds.all.clone();
    assert!(kinds.len() > 2 && kinds.iter().map(|k| k.1).sum::<usize>() == all);
    w.click("kind-Bills");
    w.click("kind-Offers");
    let n = |name: &str| kinds.iter().find(|k| k.0.name() == name).unwrap().1;
    assert_eq!(w.rt.state.rows.len(), n("Bills") + n("Offers"));
    assert_eq!(w.rt.state.kinds.all.len(), kinds.len(), "the map still shows the rest");
    w.click("kind-Bills");
    assert_eq!(w.rt.state.rows.len(), n("Offers"));
    // Archiving what's listed leaves what isn't.
    w.with(|s, _| assert!(s.is_narrowed()));
    w.rt.key(KeyEvent::from(Key::Escape));
    w.frames(2);
    assert_eq!(w.rt.state.rows.len(), all);
    w.click("kind-new");
    assert!(w.rt.state.rows.iter().all(|r| r.unread) && w.rt.state.rows.len() < all);
    // People has no map, and isn't narrowed by one.
    w.with(|s, tx| s.turn_tab(crate::tabs::Tab::People, tx));
    w.frames(2);
    assert!(w.rt.find("map").is_none() && !w.rt.state.is_narrowed());
}

#[test]
fn the_sidebar_tabs_and_menus_can_be_ones_own() {
    let mut w = Window::open(demo::two);
    let ids = |w: &Window, word: &str| w.rt.state.in_order(word);
    w.with(|s, tx| s.show_mine("side", "pins", false, tx));
    w.with(|s, tx| s.move_mine("side", "trash", -20, tx));
    w.frames(2);
    assert!(w.rt.find("pins").is_none() && ids(&w, "side")[0] == "trash");
    assert!(w.rt.find("trash").unwrap().1 < w.rt.find("today").unwrap().1, "it's drawn where it was put");
    // What has to stay does, whatever's kept.
    w.with(|s, tx| s.show_mine("side", "inbox", false, tx));
    w.frames(2);
    assert!(w.rt.find("all-senders").is_some());
    // A tab that's gone isn't the one that's open.
    w.with(|s, tx| { s.turn_tab(crate::tabs::Tab::People, tx); s.show_mine("tabs", "tab-people", false, tx); });
    w.frames(2);
    assert!(w.rt.find("tab-people").is_none() && w.rt.state.tab == crate::tabs::Tab::All);
    // Every line at the top of a menu is one that can be moved.
    for (word, m) in w.rt.state.sample_menus() {
        let known = crate::mine::catalog(&w.rt.state, word);
        for id in crate::mine::tops(&m) {
            assert!(known.iter().any(|(k, _)| *k == id), "{id} in {word} can't be arranged");
        }
        assert_eq!(m.validate(&mut Default::default()), Ok(()));
    }
    // The menus at the top of the screen.
    w.with(|s, tx| { s.show_mine("mac-Go", "trips", false, tx); s.move_mine("mac-Go", "feeds", -99, tx); });
    let s = &w.rt.state;
    let all = crate::menus(|_| true, |m| (m == "Go").then(|| s.way_of("mac-Go")), |_| None);
    let go: Vec<&str> = all.iter().filter(|i| matches!(i.location(), rune::MenuLocation::Named(n) if n == "Go")).map(|i| i.item_id()).collect();
    assert!(go[0] == "feeds" && !go.contains(&"trips") && go.contains(&"today"));
    // And back.
    w.with(|s, tx| for p in ["side", "tabs", "mac-Go"] { s.usual_again(p, tx) });
    assert!(w.rt.state.prefs.mine.is_empty());
}

#[test]
fn a_row_is_dragged_to_another_place_in_settings() {
    let mut w = Window::open(|| { let mut s = demo::two(); s.pane = crate::settings::Pane::Mine; s.arranging = true; s.peek = true; s });
    w.frames(3);
    let was = w.rt.state.in_order("side");
    let (x, y) = w.rt.find("grip-today").unwrap();
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    for i in 1..=8 {
        w.rt.pointer_move(x, y + 10.0 * i as f32);
        w.frames(1);
    }
    assert!(w.rt.state.mine_held.is_some());
    w.rt.pointer_up(x, y + 80.0);
    w.frames(3);
    let now = w.rt.state.in_order("side");
    assert!(w.rt.state.mine_held.is_none() && now[2] == "today" && now[0] == was[1], "{now:?}");
    let see = |w: &mut Window, k: &'static str| { w.with(|_, tx| tx.scroll_into_view_in("settings-body", k)); w.frames(30); w.click(k); };
    see(&mut w, "shows-trash");
    assert!(!w.rt.state.in_order("side").contains(&"trash".to_string()));
    see(&mut w, "mine-usual");
    assert_eq!(w.rt.state.in_order("side"), was);
}

#[test]
fn a_quick_press_anywhere_on_a_message_opens_it() {
    let mut w = Window::open(demo::two);
    let first = w.rt.state.rows.iter().find(|r| r.bits.iter().any(|b| matches!(b, crate::glance::Bit::When(..) | crate::glance::Bit::Bill(..)))).unwrap().clone();
    let key = format!("bit-{}-0", first.key);
    let (x, y) = w.rt.find(&key).unwrap();
    w.rt.pointer_move(x, y);
    w.frames(2);
    // No buttons yet, and the press opens the conversation rather than the calendar.
    assert!(w.rt.find("offers").is_none());
    w.rt.pointer_down(x, y);
    w.rt.pointer_up(x, y);
    w.frames(3);
    assert_eq!((w.rt.state.open, w.rt.state.page), (Some(first.thread), crate::app::Page::Read));
    // After a rest, the buttons are there and what's on the message does its own thing.
    std::thread::sleep(std::time::Duration::from_secs_f64(crate::aim::REST + 0.05));
    w.with(|s, _| assert!(s.poll_rest()));
    w.frames(2);
    assert!(w.rt.find("offers").is_some());
}

#[test]
fn a_tab_of_ones_own_is_made_from_what_is_picked_or_a_search() {
    use crate::kinds::Made;
    use crate::tabs::Tab;
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.turn_tab(Tab::All, tx));
    w.frames(2);
    w.click("kind-Bills");
    let bills = w.rt.state.rows.len();
    w.with(|s, tx| s.make(Made { kinds: vec!["Bills".into()], tab: true, ..Made::default() }, tx));
    w.frames(3);
    assert!(w.rt.state.tab == Tab::Mine(0) && w.rt.state.rows.len() == bills && w.rt.find("made-tab-0").is_some() && w.rt.find("made-box").is_some());
    w.rt.key(KeyEvent::from(Key::Text("Pay".into())));
    w.frames(1);
    w.click("made-done");
    assert_eq!(w.rt.state.prefs.made[0].name, "Pay");
    // One from a search shows what matches, in the inbox.
    w.with(|s, tx| s.make(Made { asks: "is:unread".into(), tab: true, ..Made::default() }, tx));
    w.frames(3);
    assert!(!w.rt.state.rows.is_empty() && w.rt.state.rows.iter().all(|r| r.unread));
    assert!(w.rt.state.kinds.made[1] == w.rt.state.rows.len() && w.rt.state.kinds.made[0] == bills);
    w.with(|s, tx| { s.kinds.name = None; s.make(Made { kinds: vec!["Bills".into(), "Offers".into()], ..Made::default() }, tx); s.kinds.name = None; s.turn_tab(Tab::All, tx); s.every_kind(tx); });
    w.frames(3);
    // A button shows its categories, and again stops.
    let all = w.rt.state.rows.len();
    w.click("made-2");
    assert!(w.rt.state.is_narrowed() && w.rt.state.rows.len() < all && w.rt.state.rows.len() > bills);
    w.click("made-2");
    assert_eq!(w.rt.state.rows.len(), all);
    // Taken away, nothing is left pointing at it.
    w.with(|s, tx| { s.turn_tab(Tab::Mine(1), tx); s.prefer(|p| p.made.clear(), tx); s.list(); });
    w.frames(2);
    assert!(w.rt.state.tab == Tab::All && w.rt.state.rows.len() == all);
}

#[test]
fn what_is_picked_is_remembered_for_each_tab() {
    use crate::tabs::Tab;
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.turn_tab(Tab::All, tx));
    w.frames(2);
    w.click("kind-Bills");
    w.with(|s, tx| s.turn_tab(Tab::People, tx));
    w.frames(2);
    assert!(!w.rt.state.is_narrowed());
    w.with(|s, tx| s.turn_tab(Tab::All, tx));
    w.frames(2);
    assert!(w.rt.state.is_narrowed());
    w.with(|s, tx| { s.prefer(|p| p.keeps_kinds = false, tx); s.every_kind(tx); s.turn_tab(Tab::People, tx); s.turn_tab(Tab::All, tx); });
    assert!(!w.rt.state.is_narrowed());
}

#[test]
fn a_message_let_go_on_a_category_moves_its_sender_and_can_be_undone() {
    use crate::mess::Kind;
    use crate::sorts::Sort;
    let mut w = Window::open(demo::two);
    let m = w.rt.state.mail.iter().find(|m| w.rt.state.sort_of(m) == Some(Sort::Bills)).unwrap().clone();
    w.with(|s, tx| s.drop_on_kind(m.thread, Kind::Sort(Sort::Travel), tx));
    w.frames(2);
    assert_eq!(w.rt.state.sort_of(&m), Some(Sort::Travel));
    w.with(|s, tx| s.undo(tx));
    w.frames(2);
    assert_eq!(w.rt.state.sort_of(&m), Some(Sort::Bills));
}

#[test]
fn a_key_can_be_changed_and_swaps_with_what_had_it() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.turn_tab(crate::tabs::Tab::All, tx));
    w.frames(2);
    w.with(|s, tx| s.set_letter("g", "t", tx));
    assert_eq!(w.rt.state.prefs.keys.len(), 2);
    let was = w.rt.state.prefs.layout.group.clone();
    w.keys("t");
    assert!(w.rt.state.prefs.layout.group != was && w.rt.state.page == crate::app::Page::Read);
    w.keys("g");
    assert!(w.rt.state.page == crate::app::Page::Today);
    w.with(|s, tx| s.set_letter("g", "g", tx));
    assert!(w.rt.state.prefs.keys.is_empty());
    // One with nothing on it leaves the old one doing nothing.
    w.with(|s, tx| { s.turn_to(crate::app::Page::Read, tx); s.set_letter("g", "9", tx); });
    let was = w.rt.state.prefs.layout.group.clone();
    w.keys("g");
    assert_eq!(w.rt.state.prefs.layout.group, was);
    w.keys("9");
    assert_ne!(w.rt.state.prefs.layout.group, was);
    // Every letter that can be changed is one that does something.
    let code = include_str!("app.rs");
    for (k, what) in crate::keys::LETTERS {
        assert!(code.contains(&format!("                \"{k}\" ")), "{k} ({what}) does nothing");
    }
    // And each shortcut in the menus is read as it should be.
    for (_, id, _, k) in crate::mac_keys() {
        assert!(k.is_empty() || k.parse::<rune::Shortcut>().is_ok(), "{id}: {k}");
    }
}

#[test]
fn the_sidebar_has_headings_numbers_and_a_layout_for_each_profile() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| { s.mine_name = Some(rune::TextEdit::new("  Later   on ")); s.add_heading("side", tx); });
    w.frames(2);
    assert!(w.rt.find("head-Later on").is_some());
    w.with(|s, tx| s.move_mine("side", "=Later on", -99, tx));
    assert_eq!(w.rt.state.in_order("side")[0], "=Later on");
    // Only what's unread is counted, once asked.
    let (every, _) = w.rt.state.counts();
    assert_eq!(w.rt.state.side_count("inbox", every, || 1), every);
    w.with(|s, tx| s.count_by("inbox", "unread", tx));
    assert_eq!(w.rt.state.side_count("inbox", every, || 1), 1);
    w.with(|s, tx| s.count_by("inbox", "none", tx));
    assert_eq!(w.rt.state.side_count("inbox", every, || 1), 0);
    w.frames(2);
    // A layout goes to a file and back, without an address, and can be undone.
    let said = w.rt.state.layout_said();
    assert!(said.contains("=Later on") && !said.contains('@'), "{said}");
    w.with(|s, tx| { s.usual_again("side", tx); s.count_by("inbox", "", tx); s.take_layout(&said, tx); });
    w.frames(2);
    assert!(w.rt.state.in_order("side")[0] == "=Later on" && w.rt.state.prefs.count_as.len() == 1);
    w.with(|s, tx| s.undo(tx));
    assert!(w.rt.state.prefs.mine.is_empty());
    w.with(|s, tx| for bad in ["", "{}", "[1]", "{\"lettersLayout\":1,\"places\":7}"] { s.take_layout(bad, tx); });
    assert!(w.rt.state.prefs.mine.is_empty());
    // With one for each profile, what's changed in one stays there.
    w.with(|s, tx| {
        s.profiles.all = vec![crate::profiles::Profile { name: "Work".into(), accounts: vec![s.accounts[0].email.clone()], ..Default::default() }];
        s.prefer(|p| p.mine_each = true, tx);
        s.pick_profile(Some(0), tx);
        s.show_mine("side", "trash", false, tx);
    });
    w.frames(2);
    assert!(w.rt.find("trash").is_none());
    w.with(|s, tx| s.pick_profile(None, tx));
    w.frames(2);
    assert!(w.rt.find("trash").is_some());
}

fn scene(name: &str, s: &mut App) {
    (demo::SCENES.iter().find(|(n, _)| *n == name).unwrap().1)(s);
}

#[test]
fn an_introduction_is_thanked_for_and_moved_to_bcc() {
    let mut w = Window::open(|| { let mut s = demo::two(); scene("intro", &mut s); s });
    // Turning to a tab closed what was open.
    w.with(|s, _| scene("intro", s));
    w.frames(3);
    assert!(w.rt.state.introduced().is_some(), "{:?}", w.rt.state.letters.iter().map(|l| &l.extra.message_id).collect::<Vec<_>>());
    w.click("intro-go");
    let d = w.with(|s, _| { s.look_with(); s.writing.as_ref().map(|w| (w.to.text.to_string(), w.cc.text.to_string(), w.bcc.text.to_string(), w.body.text.to_string())).unwrap() });
    assert!(d.0.contains("dana@whitlock.test") && !d.0.contains("priya") && d.1.is_empty() && d.2.contains("priya@northfork.test"), "{d:?}");
    assert!(d.3.starts_with("Thanks for the introduction, Priya. Moving you to Bcc.\n\nHi"), "{}", d.3);
    // Lee is usually on what goes to Dana, and one press adds them.
    assert_eq!(w.rt.state.often().iter().map(|(_, a)| a.as_str()).collect::<Vec<_>>(), ["lee@northfork.test"]);
    w.frames(2);
    w.click("often-lee@northfork.test");
    w.with(|s, _| { s.look_with(); });
    assert!(w.rt.state.often().is_empty() && w.rt.state.writing.as_ref().unwrap().to.text.contains("lee@northfork.test") && w.rt.state.introduced().is_none());
}

#[test]
fn bcc_goes_to_the_server_and_nowhere_in_the_message() {
    let d = crate::compose::Draft { from: "alex@example.test".into(), to: "dana@whitlock.test".into(), bcc: "Priya <priya@northfork.test>, dana@whitlock.test".into(), subject: "Hi".into(), body: "Hello".into(), ..Default::default() };
    let (to, raw) = crate::compose::made(&d);
    assert_eq!(to, ["dana@whitlock.test", "priya@northfork.test"]);
    let raw = String::from_utf8_lossy(&raw).to_lowercase();
    assert!(!raw.contains("priya") && !raw.contains("bcc"), "{raw}");
}

#[test]
fn a_saved_reply_fills_itself_in() {
    let mut w = Window::open(|| { let mut s = demo::two(); scene("intro", &mut s); s });
    w.with(|s, _| {
        s.writing.as_mut().unwrap().to = rune::TextEdit::new("\"Dana Whitlock\" <dana@whitlock.test>");
        // Friday, January 1, 2027, at noon or so wherever this runs.
        let at = crate::cal::midnight(1_798_830_000) + 12 * 3600;
        let (said, times) = s.filled("Hi {name} ({full name}), about {subject}: {today}, {tomorrow}, {friday}, {monday}, {next week}. {my name} {odd} { x", at);
        assert_eq!(said, "Hi Dana (Dana Whitlock), about Re: Alex, meet Dana: Friday, January 1, Saturday, January 2, Friday, January 8, Monday, January 4, Monday, January 4. Alex Morgan {odd} { x");
        assert!(!times && s.filled("{times}", at) == ("{times}".into(), true));
        // Every one that Help lists is one that's known.
        for (word, _) in crate::with::FILLS {
            let (out, _) = s.filled(&format!("{{{word}}}"), at);
            assert!(word == "times" || word == "company" || !out.contains('{'), "{word}: {out}");
        }
    });
}

#[test]
fn a_meeting_is_told_of_once_with_what_was_last_said() {
    let mut w = Window::open(|| { let mut s = demo::two(); scene("meeting-soon", &mut s); s });
    w.with(|s, _| s.page = crate::app::Page::Today);
    w.frames(3);
    assert!(w.rt.find("meet-join").is_some() && w.rt.find("meet-0").is_some());
    w.with(|s, _| {
        let at = crate::app::now();
        let due = s.meetings_due(at);
        assert!(due.len() == 1 && due[0].1.starts_with("Design review at ") && due[0].2.starts_with("With Priya and Dana. Last: “"), "{due:?}");
        assert!(s.meetings_due(at).is_empty());
        s.store.set_setting("meetings told", "").unwrap();
        assert!(s.meetings_due(at - 3600).is_empty());
        s.set_told("meetings", false);
        assert!(s.meetings_due(at).is_empty());
    });
}

#[test]
fn senders_never_opened_are_offered_once_a_week() {
    let mut w = Window::open(|| { let mut s = demo::two(); scene("meeting-soon", &mut s); s });
    w.with(|s, _| s.page = crate::app::Page::Today);
    w.frames(3);
    let who = |w: &Window| w.rt.state.drops.all.iter().map(|d| d.address.clone()).collect::<Vec<_>>();
    assert!(who(&w).contains(&"deals@canyonoutlet.test".to_string()), "{:?}", who(&w));
    let again = |s: &mut App| { s.drops = Default::default(); s.look_for_drops(crate::app::now()); };
    w.with(|_, tx| tx.scroll_into_view_in("page", "drop-keep-0"));
    w.frames(20);
    w.click("drop-keep-0");
    w.with(|s, _| again(s));
    assert!(!who(&w).contains(&"deals@canyonoutlet.test".to_string()));
    w.with(|s, _| { s.store.set_setting("drops kept", "").unwrap(); again(s); });
    w.frames(2);
    w.with(|_, tx| tx.scroll_into_view_in("page", "drop-later"));
    w.frames(20);
    w.click("drop-later");
    w.with(|s, _| again(s));
    assert!(who(&w).is_empty());
}

#[test]
fn the_macs_focus_picks_a_profile_and_puts_back_what_was_there() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| {
        let p = |name: &str, focus: bool| crate::profiles::Profile { name: name.into(), accounts: vec![s.accounts[0].email.clone()], focus, ..Default::default() };
        s.profiles.all = vec![p("Home", false), p("Work", true)];
        s.pick_profile(Some(0), tx);
        s.focus_with_mac(true, "", tx).unwrap();
        assert!(s.profiles.on == Some(1) && s.is_focused(crate::app::now()));
        s.focus_with_mac(false, "", tx).unwrap();
        assert!(s.profiles.on == Some(0) && !s.is_focused(crate::app::now()));
        s.focus_with_mac(true, "work", tx).unwrap();
        assert!(s.focus_with_mac(true, "Nobody", tx).is_err() && s.profiles.on == Some(1));
        let (n, a) = crate::dev::typed(&["focus".into(), "on".into(), "Home".into()], String::new).unwrap();
        s.agent_asks("Terminal", n, &a, tx).unwrap();
        assert_eq!(s.profiles.on, Some(0));
    });
}

#[test]
fn stories_with_a_muted_word_are_skipped_unless_saved() {
    let mut w = Window::open(|| { let mut s = demo::two(); scene("feeds", &mut s); s });
    w.with(|s, tx| {
        s.feeds.tab = crate::feeds::Tab::All;
        s.feeds.open = None;
        s.list_stories();
        let (title, n) = (s.feeds.stories[0].title.clone(), s.feeds.stories.len());
        let word = title.split_whitespace().find(|w| w.len() > 4 && w.chars().all(char::is_alphanumeric)).unwrap().to_string();
        s.mute_word(&word, tx);
        assert!(s.feeds.stories.len() < n && s.feeds.stories.iter().all(|x| x.title != title), "{word}");
        // Only as a word of its own.
        s.prefer(|p| p.feed_mutes = word[..word.len() - 1].to_string(), tx);
        s.list_stories();
        assert!(s.feeds.stories.iter().any(|x| x.title == title));
    });
}

#[test]
fn several_are_picked_and_left_in_the_background() {
    let mut w = Window::open(demo::quit);
    w.with(|s, _| s.refresh());
    let of = |w: &Window, a: &str| w.rt.state.mail.iter().find(|m| m.address == a).unwrap().thread;
    let all = [of(&w, "deals@stackyard.test"), of(&w, "hello@gardenclub.test")];
    w.with(|s, tx| s.leave_threads(&all, tx));
    w.frames(3);
    assert!(w.rt.state.leave.left() == 2 && w.rt.find("leaving").is_some());
    assert!(w.rt.state.mail.iter().all(|m| !all.contains(&m.thread)));
    // Asked again, it isn't in twice. And it's read back after quitting.
    let again: Vec<_> = w.rt.state.leave.waiting.iter().cloned().collect();
    w.with(|s, _| { s.leave_these(again); s.leave = Default::default(); s.read_leaving(); });
    assert_eq!(w.rt.state.leave.left(), 2);
}

#[test]
fn blocking_asks_a_real_list_to_stop_and_its_mail_has_a_place() {
    let mut w = Window::open(demo::quit);
    let who = "deals@stackyard.test";
    w.with(|s, tx| s.block_now(&[who.into()], false, tx));
    assert!(w.rt.state.leave.waiting.iter().any(|j| j.address == who && j.quiet));
    // A scam isn't asked, whoever blocks it.
    w.with(|s, tx| s.block_now(&["prize@winners.test".into()], false, tx));
    assert!(!w.rt.state.leave.has("prize@winners.test"));
    // Taken back before it's been asked, it isn't.
    w.with(|s, tx| { s.undo(tx); s.undo(tx); });
    assert!(!w.rt.state.leave.has(who) && !w.rt.state.is_turned_away(who));
    w.with(|s, tx| { s.prefer(|p| p.block_leaves = false, tx); s.block_now(&["offers@bigsavings.test".into()], false, tx); });
    assert_eq!(w.rt.state.leave.left(), 0);
    // It's in Blocked, and not in Junk.
    w.with(|s, tx| { s.open_junk(tx); s.mess = None; s.list(); });
    let from = |w: &Window| w.rt.state.rows.iter().filter(|r| r.address == "offers@bigsavings.test").count();
    assert_eq!(from(&w), 0);
    w.with(|s, tx| s.command("blocked", tx));
    w.frames(3);
    assert!(from(&w) == 1 && w.rt.find("blocked").is_some());
}

#[test]
fn a_search_finds_what_is_blocked_only_when_asked_to() {
    let mut w = Window::open(demo::quit);
    w.with(|s, tx| { s.block_now(&["offers@bigsavings.test".into()], false, tx); s.choose(None, tx); });
    let find = |w: &mut Window| { w.with(|s, _| { s.search = rune::TextEdit::new("bigsavings"); s.list(); }); w.rt.state.rows.iter().filter(|r| r.address == "offers@bigsavings.test").count() };
    assert_eq!(find(&mut w), 0);
    w.with(|s, tx| s.prefer(|p| p.finds_blocked = true, tx));
    assert_eq!(find(&mut w), 1);
}

#[test]
fn columns_are_pulled_wider_narrower_and_away() {
    let mut w = Window::open(demo::two);
    let drag = |w: &mut Window, key: &str, by: f32| {
        let (x, y) = w.rt.find(key).unwrap();
        w.rt.pointer_move(x, y);
        w.rt.pointer_down(x, y);
        for i in 1..=4 {
            w.rt.pointer_move(x + by * i as f32 / 4.0, y);
            w.frames(1);
        }
        w.rt.pointer_up(x + by, y);
        w.frames(3);
    };
    let (side, list) = (crate::shape::side_w(&w.rt.state), crate::shape::list_w(&w.rt.state));
    drag(&mut w, "edge-side", 60.0);
    assert_eq!(crate::shape::side_w(&w.rt.state), side + 60.0);
    drag(&mut w, "edge-list", 50.0);
    assert_eq!(w.rt.state.prefs.list_wide as f32, list + 50.0);
    // Narrow, it's pictures, and each still goes where it did.
    drag(&mut w, "edge-side", -190.0);
    assert!(w.rt.state.prefs.side_show == "icons" && w.rt.find("rail-drafts").is_some());
    w.click("rail-drafts");
    assert!(w.rt.state.page == crate::app::Page::Drafts);
    w.click("rail-inbox");
    assert!(w.rt.state.page == crate::app::Page::Read);
    // None, and back again.
    w.with(|s, tx| s.command("side-next", tx));
    w.frames(3);
    assert!(crate::shape::side_w(&w.rt.state) == 0.0 && w.rt.find("rail-drafts").is_none());
    w.click("side-next");
    assert!(w.rt.state.prefs.side_show.is_empty() && w.rt.find("drafts").is_some());
}

#[test]
fn the_list_has_the_window_until_something_opens() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.prefer(|p| p.tucks = true, tx));
    w.frames(3);
    assert!(crate::shape::is_spread(&w.rt.state) && crate::shape::list_w(&w.rt.state) > 900.0);
    let t = w.rt.state.rows[0].thread;
    w.with(|s, tx| s.show(t, tx));
    w.frames(3);
    assert!(!w.rt.state.shows_list() && w.rt.state.open == Some(t));
    w.rt.key(KeyEvent::from(Key::Escape));
    w.frames(3);
    assert!(w.rt.state.shows_list() && w.rt.state.open.is_none());
}

#[test]
fn held_down_the_sidebar_is_arranged_where_it_is() {
    let mut w = Window::open(demo::two);
    let (x, y) = w.rt.find("drafts").unwrap();
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    w.frames(90);
    assert!(w.rt.state.wiggle.is_some(), "holding a row begins it");
    w.rt.pointer_up(x, y);
    w.frames(3);
    assert!(w.rt.state.page == crate::app::Page::Read, "and doesn't open it");
    let was = w.rt.state.in_order("side");
    let (x, y) = w.rt.find("wiggle-today").unwrap();
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    for i in 1..=8 { w.rt.pointer_move(x, y + 8.0 * i as f32); w.frames(1); }
    w.rt.pointer_up(x, y + 64.0);
    w.frames(3);
    let now = w.rt.state.in_order("side");
    assert!(now[2] == "today" && now[0] == was[1], "{now:?}");
    w.click("wiggle-off-sent");
    assert!(!w.rt.state.in_order("side").contains(&"sent".to_string()));
    w.click("wiggle-on-sent");
    assert!(w.rt.state.in_order("side").contains(&"sent".to_string()));
    w.click("wiggle-done");
    assert!(w.rt.state.wiggle.is_none() && w.rt.find("drafts").is_some());
}

#[test]
fn a_ready_made_layout_is_picked_and_taken_back() {
    let mut w = Window::open(demo::two);
    w.with(|s, tx| s.prefer(|p| { p.accent = "green".into(); p.keys.insert("g".into(), "9".into()); }, tx));
    let was = w.rt.state.prefs.clone();
    for (i, r) in crate::shape::READY.iter().enumerate() {
        w.with(|s, tx| s.pick_layout(i, tx));
        w.frames(3);
        // What's one's own stays.
        assert!(w.rt.state.prefs.accent == "green" && w.rt.state.prefs.keys.len() == 1, "{}", r.name);
        w.with(|s, tx| s.undo(tx));
        assert!(w.rt.state.prefs == was, "{}", r.name);
    }
}

#[test]
fn cards_say_what_a_message_is_about() {
    use crate::hat::Hat;
    let of = |name: &str| { let mut s = demo::two(); scene(name, &mut s); s.hats.get(&2100).cloned().flatten() };
    let Some(Hat::Box { state, tracking, arrives, city, .. }) = of("hat-box") else { panic!() };
    assert!(state == "On its way" && tracking.unwrap().1.contains("usps.com") && arrives.is_some() && city.as_deref() == Some("Mesa, AZ"));
    let Some(Hat::Bill { sum, due, before, pay, paid: false }) = of("hat-bill") else { panic!() };
    assert!(sum == "$142.18" && due.is_some() && before.len() == 6 && before[5].1 == 11_832 && pay.as_deref() == Some("https://pay.desertpower.test/b/1"));
    assert!(matches!(of("hat-post"), Some(Hat::Post { n: 3, .. })));
    assert!(matches!(of("hat-alert"), Some(Hat::Alert { up: true, past, .. }) if past.iter().filter(|p| !p.1).count() == 3));
    assert!(matches!(of("hat-offer"), Some(Hat::Offer { code: Some(c), .. }) if c == "CANYON30"));
    assert!(matches!(of("hat-trip"), Some(Hat::Trip(p)) if p.len() == 2));
}

#[test]
fn a_card_marks_a_bill_paid_and_can_be_turned_off() {
    let mut w = Window::open(demo::two);
    w.with(|s, _| scene("hat-bill", s));
    w.frames(3);
    w.click("hat-paid-834");
    assert!(w.rt.state.is_done_with("Bill", 2100));
    w.with(|s, tx| { s.prefer(|p| p.hats_off.push("bills".into()), tx); s.hats.clear(); s.look_at_hats(); });
    w.frames(2);
    assert!(w.rt.find("hat-card-834").is_none());
    // A person's mail, and what may be a trick, has none.
    w.with(|s, _| { s.prefs.hats_off.clear(); s.hats.clear(); s.suspects.insert(2100, "It looks odd".into()); s.look_at_hats(); });
    assert!(!w.rt.state.hats.contains_key(&2100));
    w.with(|s, tx| { s.show(1001, tx); });
    assert!(w.rt.state.hats.get(&1001).cloned().flatten().is_none());
}

/// Counts the cards on a copy of real mail, and says nothing of what's in it.
#[test]
#[ignore = "needs LETTERS_DB, a copy"]
fn cards_on_real_mail() {
    use crate::hat::Hat;
    let mut s = App::with(Store::open(std::path::Path::new(&std::env::var("LETTERS_DB").unwrap())).unwrap(), Credentials::memory());
    s.list();
    let ids: Vec<i64> = s.store.lately(4000).unwrap().iter().map(|m| m.id).collect();
    let mut n: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    let (mut slow, mut all) = (0.0_f64, 0.0_f64);
    for id in &ids {
        s.open = Some(*id);
        s.hats.clear();
        let m = s.store.lately(4000).unwrap().into_iter().find(|m| m.id == *id).unwrap();
        s.letters = s.letter_of(m).into_iter().collect();
        let t = std::time::Instant::now();
        s.look_at_hats();
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        (slow, all) = (slow.max(ms), all + ms);
        let hat = s.hats.get(id).cloned().flatten();
        let mut add = |k: String| *n.entry(k).or_default() += 1;
        match hat {
            None => {
                let l = s.letters.iter().find(|l| l.mail.id == *id);
                add(match l {
                    None => "not loaded".into(),
                    Some(l) if s.hats.contains_key(id) => format!("none, {}", s.sort_of(&l.mail).map_or("a person", |k| k.name())),
                    Some(l) => format!("skipped: bulk {} sorted {} suspect {} strange {} junk {} event {} code {} mine {}", l.mail.bulk, s.sort_of(&l.mail).is_some(), s.suspects.contains_key(id), s.strange.contains_key(id), s.in_junk(*id), l.extra.event.is_some(), l.code.is_some(), s.is_mine(&l.mail.account, &l.mail.address)),
                });
            }
            Some(h) => {
                add(h.word().into());
                match h {
                    Hat::Box { tracking, arrives, city, state, page, .. } => { if page.is_some() { add("box page".into()) } add(format!("box {state}")); if tracking.is_some() { add("box tracking".into()) } if arrives.is_some() { add("box day".into()) } if city.is_some() { add("box city".into()) } }
                    Hat::Bill { due, before, pay, paid, .. } => { if paid { add("bill paid".into()) } if due.is_some() { add("bill due".into()) } if !before.is_empty() { add("bill before".into()) } if pay.is_some() { add("bill pay".into()) } }
                    Hat::Order { sum, number, page } => { if sum.is_some() { add("order sum".into()) } if number.is_some() { add("order number".into()) } if page.is_some() { add("order page".into()) } }
                    Hat::Offer { off, code, last } => { if off.is_some() { add("offer off".into()) } if code.is_some() { add("offer code".into()) } if last.is_some() { add("offer last".into()) } }
                    Hat::Alert { up, .. } => add(format!("alert up {up}")),
                    Hat::Read { heads, .. } => if heads.is_empty() { add("read no heads".into()) },
                    Hat::Post { n: k, .. } => add(format!("post {k}")),
                    Hat::Trip(_) | Hat::Own(_) => {}
                    // Health and mourning are only counted.
                    Hat::Else(c) => add(if ["🦷", "🩺", "👁️", "💊", "🧪", "💉", "🏥", "🧠", "🦴", "🕯️"].contains(&c.icon.as_str()) { "else: private".into() } else { format!("else: {}", c.title) }),
                }
            }
        }
    }
    println!("{} looked at, {:.2} ms each, slowest {slow:.1} ms\n{n:#?}", ids.len(), all / ids.len().max(1) as f64);
}

/// How bills and deliveries word it, with every other word and number blanked.
#[test]
#[ignore = "needs LETTERS_DB, a copy"]
fn wording_of_real_mail() {
    use crate::hat::Hat;
    let mut s = App::with(Store::open(std::path::Path::new(&std::env::var("LETTERS_DB").unwrap())).unwrap(), Credentials::memory());
    s.list();
    let known = ["due", "by", "on", "amount", "payment", "pay", "bill", "invoice", "balance", "total", "date", "track", "tracking", "number", "package", "shipment", "usps", "ups", "fedex", "dhl", "estimated", "delivery", "arriving", "arrives", "expected", "statement", "autopay", "will", "be", "is", "your", "the", "a", "of", "minimum", "new", "ready", "view", "charged", "paid", "order", "to", "for", "has", "shipped", "jan", "january", "dec", "december", "nov", "november", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];
    let blank = |t: &str| t.split_whitespace().map(|w| {
        let low: String = w.chars().filter(|c| c.is_alphabetic()).collect::<String>().to_lowercase();
        if known.contains(&low.as_str()) { w.to_string() } else { w.chars().map(|c| if c.is_ascii_digit() { '9' } else if c.is_alphabetic() { 'x' } else { c }).collect() }
    }).collect::<Vec<_>>().join(" ");
    for m in s.store.lately(4000).unwrap() {
        let id = m.id;
        s.hats.clear();
        s.letters = s.letter_of(m).into_iter().collect();
        s.look_at_hats();
        let (what, looks): (&str, &[&str]) = match s.hats.get(&id).cloned().flatten() {
            Some(Hat::Bill { due: None, paid: false, .. }) => ("BILL", &["due", "pay"]),
            Some(Hat::Box { tracking: None, .. }) => ("BOX", &["track", "arriv", "deliver"]),
            _ => continue,
        };
        let body = s.letters[0].body.to_string();
        println!("--- {what} {} chars: {}", body.len(), blank(&s.letters[0].mail.subject));
        let low = body.to_lowercase();
        for l in looks {
            for (i, _) in low.match_indices(l).take(3) {
                let (mut a, mut b) = (i.saturating_sub(50), (i + 90).min(body.len()));
                while !body.is_char_boundary(a) { a -= 1 }
                while !body.is_char_boundary(b) { b += 1 }
                println!("    {l}: {}", blank(&body[a..b]));
            }
        }
        let links = s.store.html(id).map_or(0, |h| h.matches("track").count());
        println!("    links that say track: {links}");
    }
}

#[test]
fn a_card_is_written_saved_and_taken_away() {
    let mut w = Window::open(demo::two);
    w.with(|s, _| scene("card-write", s));
    w.frames(3);
    let word = w.rt.state.bench.as_ref().unwrap().sort.word();
    w.with(|s, tx| s.save_bench(tx));
    assert!(w.rt.state.crafts[word].script.contains("card(mail)") && w.rt.state.crafts[word].takes == "rovers, match day");
    // Mail that says so goes in it, and a person's doesn't.
    let m = |address: &str, subject: &str, bulk: bool| crate::store::Mail { id: 77_000 + i64::from(bulk), account: demo::GMAIL.into(), address: address.into(), subject: subject.into(), bulk, ..Default::default() };
    assert_eq!(w.rt.state.sort_of(&m("news@other.test", "Match Day at four", true)).map(crate::sorts::Sort::name), Some("Team"));
    assert!(w.rt.state.sort_of(&m("news@other.test", "A rematch", true)).is_none_or(|k| k.name() != "Team"));
    w.with(|s, tx| s.undo(tx));
    assert!(!w.rt.state.crafts.contains_key(word), "and it can be taken back");
}

#[test]
fn a_header_has_the_day_and_puts_it_on_the_calendar() {
    let mut w = Window::open(demo::two);
    w.with(|s, _| { scene("else-dentist", s); s.look_for_visit(); });
    w.frames(3);
    assert!(w.rt.find("hat-add-834").is_some() && w.rt.find("visit").is_none(), "one place for it, not two");
    w.with(|s, _| { s.hats.clear(); });
    w.frames(2);
    assert!(w.rt.find("visit").is_some());
}
