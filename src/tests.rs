//! Letters against a pretend Gmail, and the window as a person uses it.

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

    fn uids(set: &str) -> Vec<u32> {
        set.split(',')
            .flat_map(|r| {
                let (a, b) = r.split_once(':').unwrap_or((r, r));
                a.parse::<u32>().unwrap()..=b.parse::<u32>().unwrap()
            })
            .collect()
    }

    /// The untagged lines and the ending for a command.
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
                for uid in Self::uids(set) {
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
                for uid in Self::uids(set) {
                    self.inbox.remove(&uid);
                }
            }
            ["UID", "COPY", set, "\"INBOX\""] => {
                assert_eq!(folder, "[Gmail]/Alle Nachrichten");
                self.log.push(line.into());
                for uid in Self::uids(set) {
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
                for uid in Self::uids(set) {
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
fn serve(gmail: Arc<Mutex<Gmail>>) -> UnixStream {
    let (here, mut there) = UnixStream::pair().unwrap();
    std::thread::spawn(move || {
        there.write_all(b"* OK Gimap ready\r\n").unwrap();
        let mut folder = String::new();
        for line in BufReader::new(there.try_clone().unwrap()).lines().map_while(Result::ok) {
            let (tag, command) = line.split_once(' ').unwrap();
            let (out, end) = gmail.lock().unwrap().answer(&mut folder, command);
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

    /// Runs the sync thread's whole life on `gmail`: `jobs` in order, then hangs up.
    fn sync(&mut self, gmail: &Arc<Mutex<Gmail>>, password: &str) {
        let known: HashSet<i64> = self.rt.state.store.known().unwrap().into_keys().collect();
        let (send, jobs) = channel();
        let waiting = self.rt.state.store.waiting().unwrap();
        // The first look, then one with what waits, as when the app starts.
        send.send(Job::Send(waiting)).unwrap();
        send.send(Job::Check).unwrap();
        drop(send);
        let news = Mutex::new(Vec::new());
        sync::run(&jobs, &|n| news.lock().unwrap().push(n), &known, || {
            let mut imap = Imap::new(serve(gmail.clone()))?;
            imap.login("tom@example.test", password)?;
            Ok(imap)
        });
        for n in news.into_inner().unwrap() {
            self.with(|s, tx| s.hear(n, tx));
        }
    }

    fn subjects(&self) -> Vec<&str> {
        self.rt.state.rows.iter().map(|r| r.subject.as_str()).collect()
    }
}

fn signed_in() -> App {
    let store = Store::memory();
    store.set_setting("account", "tom@example.test").unwrap();
    App::with(store, Credentials::memory())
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
    assert!(matches!(w.rt.state.status, Status::Checked(_)));

    w.with(|s, tx| s.filter(Some("deals@b.test".into()), tx));
    w.click("archive-all");
    assert_eq!(w.subjects(), ["Plans"]);
    assert_eq!(g.lock().unwrap().in_inbox(), [1, 2, 3].into(), "nothing is sent until there's a connection");
    w.sync(&g, PASSWORD);
    assert_eq!(g.lock().unwrap().in_inbox(), [1].into());
    assert_eq!(g.lock().unwrap().all.len(), 3, "archived mail is still at Gmail");
    assert!(w.rt.state.store.waiting().unwrap().is_empty());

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
    w.with(|s, tx| s.archive(&[1], tx));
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
    w.with(|s, tx| s.archive(&[1], tx));
    // Gmail's answer from just before the archive reached it.
    let entries = (1..=3).map(|id| crate::imap::Entry { uid: id as u32, id, thread: id, seen: false }).collect();
    w.with(|s, tx| s.hear(News::Inbox(entries), tx));
    assert_eq!(w.subjects(), ["Bigger sale", "Sale"]);
}

#[test]
fn reading_marks_read_at_gmail_and_changes_made_elsewhere_show_here() {
    let g = gmail();
    let mut w = Window::open(signed_in);
    w.sync(&g, PASSWORD);
    w.with(|s, tx| s.show(1, tx));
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
    w.with(|s, tx| s.always_archive("deals@b.test", true, tx));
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
    assert!(w.rt.state.account.is_none());
    assert!(w.rt.state.trouble.as_ref().unwrap().contains("app password"));
    assert_eq!(w.rt.state.mail.len(), 3);
    assert!(w.rt.find("sign-in").is_some());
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
fn signing_out_forgets_everything() {
    let mut w = Window::open(demo::inbox);
    w.with(|s, _| s.sign_out());
    let s = &w.rt.state;
    assert!(s.account.is_none() && s.mail.is_empty() && s.store.setting("account").is_none());
    assert!(s.store.known().unwrap().is_empty());
}

#[test]
fn a_conversation_is_named_for_the_other_person_after_your_reply() {
    let w = Window::open(crate::demo::inbox);
    let row = w.rt.state.rows.iter().find(|r| r.subject.contains("Listing pages")).unwrap();
    assert_eq!((row.count, row.name.as_str()), (2, "Priya Raman"));
}
