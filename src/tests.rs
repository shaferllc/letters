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
use crate::imap::Imap;
use crate::provider::{self, Kind};
use crate::setup::Step;
use crate::store::Store;
use crate::sync::{self, Job, News};

/// What Gmail holds: every message, and which are in the inbox under what UID.
#[derive(Default)]
struct Gmail {
    all: BTreeMap<i64, (String, bool)>,
    inbox: BTreeMap<u32, i64>,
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
            let keep = |l: &&str| ["message-id:", "date:", "from:", "subject:"].iter().any(|h| l.to_lowercase().starts_with(h));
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
            ["UID", "FETCH", set, rest @ ..] => {
                for uid in uids(set) {
                    let Some((raw, ..)) = here.get(&uid) else { continue };
                    out.push(if rest.join(" ").contains("HEADER") {
                        literal(format!("* 1 FETCH (UID {uid} BODY[HEADER.FIELDS (MESSAGE-ID DATE FROM SUBJECT)]"), &head(raw))
                    } else {
                        literal(format!("* 1 FETCH (UID {uid} INTERNALDATE \"{uid:02}-Dec-2026 08:00:00 -0700\" BODY[]<0>"), raw)
                    });
                }
            }
            ["FETCH", set, ..] => {
                let wanted = uids(set);
                for (n, (uid, (raw, ..))) in here.iter().enumerate().filter(|(n, _)| wanted.contains(&(*n as u32 + 1))) {
                    out.push(literal(format!("* {} FETCH (UID {uid} BODY[HEADER.FIELDS (MESSAGE-ID DATE FROM SUBJECT)]", n + 1), &head(raw)));
                }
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
        let raw = format!("From: {from}\r\nTo: tom@example.test\r\nSubject: {subject}\r\n\r\n{body}\r\n");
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
                if *who == "\"tom@example.test\"" && *pass == good {
                    return (out, ok);
                }
                return (out, "NO [AUTHENTICATIONFAILED] Invalid credentials (Failure)".into());
            }
            ["LIST", ..] => {
                out.push(b"* LIST (\\HasNoChildren) \"/\" \"INBOX\"".to_vec());
                out.push(b"* LIST (\\All \\HasNoChildren) \"/\" \"[Gmail]/Alle Nachrichten\"".to_vec());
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
            ["UID", "FETCH", set, ..] => {
                for uid in uids(set) {
                    let Some(id) = self.inbox.get(&uid) else { continue };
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
                assert_eq!(folder, "INBOX");
                assert!(line.ends_with("\"[Gmail]/Alle Nachrichten\""), "moved somewhere odd: {line}");
                self.log.push(line.into());
                for uid in uids(set) {
                    self.inbox.remove(&uid);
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
            ["UID", "SEARCH", "X-GM-MSGID", id] => {
                let id: i64 = id.parse().unwrap();
                let found = if self.all.contains_key(&id) { format!(" {}", id as u32 + ALL) } else { String::new() };
                out.push(format!("* SEARCH{found}").into_bytes());
            }
            ["UID", "STORE", set, sign, "(\\Seen)"] => {
                self.log.push(line.into());
                for uid in uids(set) {
                    let id = self.inbox[&uid];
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
        for line in BufReader::new(there.try_clone().unwrap()).lines().map_while(Result::ok) {
            let (tag, command) = line.split_once(' ').unwrap();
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
}

impl Window {
    fn open(init: fn() -> App) -> Self {
        let mut rt = crate::build(init).headless_runtime((1200.0, 780.0), Env::new(false, 2.0));
        rt.use_clipboard(&rune::clipboard::memory());
        let mut w = Self { rt };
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
        let known: HashSet<i64> = self.rt.state.store.known(email).unwrap().into_keys().collect();
        let (send, jobs) = channel();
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
    w.keys("tj@shaferhouse.test\n");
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
    assert!(w.rt.state.letters[0].body.starts_with("Hi Tom"));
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
    w.click("from-deals@stackyard.test");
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
    assert_eq!(names, ["list_senders", "list_messages", "read_message", "archive", "unarchive"]);
    assert!(w.rt.state.can_undo());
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
    w.click("from-deals@b.test");
    assert_eq!(w.subjects().len(), 3, "a sender's mail from both");
    w.click("account-tj@shaferhouse.test");
    assert_eq!(w.subjects().len(), 3);
    w.click("from-deals@b.test");
    assert_eq!(w.subjects(), ["No id"]);
    let accounts = w.rt.state.hears_from("deals@b.test");
    w.with(|s, tx| s.always_archive(&accounts, "deals@b.test", true, tx));
    w.click("all-senders");
    assert_eq!(w.subjects().len(), 5, "the rule is for the account it was made in");
    w.sync(&g, PASSWORD);
    w.sync_cloud(&c);
    assert_eq!(g.lock().unwrap().in_inbox(), [1, 2, 3].into());
    assert_eq!(c.lock().unwrap().subjects("Archive"), ["No id"]);
}

#[test]
fn setup_says_where_to_get_a_password() {
    let mut w = Window::open(|| App::with(Store::memory(), Credentials::memory()));
    w.click("email");
    w.keys("nonsense\n");
    assert!(w.rt.state.setup.trouble.is_some());
    w.with(|s, tx| s.setup_use("tom@gmail.com", tx));
    assert_eq!(w.rt.state.setup.step, Step::Password(Kind::Google));
    assert!(w.rt.find("get-password").is_some() && w.rt.find("login").is_none());
    w.click("sign-in");
    assert!(w.rt.state.setup.trouble.is_some() && w.rt.state.setup.trying.is_none());
    w.click("back");
    w.with(|s, tx| s.setup_use("tom@icloud.com", tx));
    assert!(w.rt.find("login").is_none(), "an iCloud address signs in as itself");
    w.click("back");
    w.with(|s, tx| s.setup_use("tom@work.test", tx));
    w.with(|s, tx| s.setup_looked_up(0, Some("1 aspmx.l.google.com."), tx));
    assert_eq!(w.rt.state.setup.step, Step::Address, "an old answer is ignored");
    let asked = w.rt.state.setup.asked();
    w.with(|s, tx| s.setup_looked_up(asked, Some("0 mx.elsewhere.test."), tx));
    assert_eq!(w.rt.state.setup.step, Step::Who { elsewhere: true });
    w.click("pick-apple");
    assert!(w.rt.find("login").is_none() && w.rt.find("password").is_some());
}

#[test]
fn spark_gives_addresses_only() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, tx| s.add_account(tx));
    w.with(|s, _| s.setup_ask_spark());
    let asked = w.rt.state.setup.asked();
    let said = "\nEmail Account: tom@example.test (Access: read-only)\n├── Calendar: x@y.test - read-write (x@y.test:x)\n\nEmail Account: TJ@shaferhouse.test (Access: read-only)\n";
    w.with(|s, _| s.setup_spark_said(asked, Some(said)));
    assert_eq!(w.rt.state.setup.found.as_ref().unwrap(), &["tom@example.test", "tj@shaferhouse.test"]);
    w.click("found-tj@shaferhouse.test");
    assert_eq!(w.rt.state.setup.address(), "tj@shaferhouse.test");
}

#[test]
fn a_conversation_is_named_for_the_other_person_after_your_reply() {
    let w = Window::open(crate::demo::inbox);
    let row = w.rt.state.rows.iter().find(|r| r.subject.contains("Listing pages")).unwrap();
    assert_eq!((row.count, row.name.as_str()), (2, "Priya Raman"));
}
