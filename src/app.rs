//! What the window shows, and what a person does with it: read, archive, undo, search.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::Sender;

use rune::credentials::Credentials;
use rune::prefs::Prefs;
use rune::time::{SystemTime, UNIX_EPOCH};
use rune::{AppHandle, Key, KeyEvent, PopupMenuRequest, TextEdit, Tx};

use crate::store::{Change, Mail, Store};
use crate::sync::{self, Job, News};

pub const APP_ID: &str = "app.letters";
/// What the password is kept under in the Keychain.
const SERVICE: &str = "app.letters.gmail";
const UNDO_LIMIT: usize = 100;
/// How long a notice stays, in seconds.
const NOTICE: f64 = 6.0;
pub const LIST: &str = "list";
pub const READER: &str = "reader";

/// One conversation in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub thread: i64,
    pub key: String,
    pub name: String,
    pub address: String,
    pub subject: String,
    pub snippet: String,
    pub received: i64,
    pub count: usize,
    pub unread: bool,
}

/// Someone with mail in the inbox.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Correspondent {
    pub address: String,
    pub name: String,
    pub count: usize,
}

/// A message on screen in full.
#[derive(Clone, Debug)]
pub struct Letter {
    pub mail: Mail,
    pub body: String,
    pub attachments: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Checking,
    /// When it last finished, in seconds since 1970.
    Checked(i64),
    Offline(String),
}

pub struct App {
    pub store: Store,
    creds: Credentials,
    handle: Option<AppHandle<Self>>,
    jobs: Option<Sender<Job>>,

    pub account: Option<String>,
    pub email: TextEdit,
    pub password: TextEdit,
    pub signing_in: bool,
    pub trouble: Option<String>,

    pub mail: Vec<Mail>,
    /// The conversations listed, newest first.
    pub rows: Vec<Row>,
    pub senders: Vec<Correspondent>,
    pub rules: Vec<String>,
    /// The address whose mail is listed, or everyone's.
    pub sender: Option<String>,
    pub search: TextEdit,
    /// The search the list was last worked out for.
    listed: String,
    pub open: Option<i64>,
    pub letters: Vec<Letter>,
    pub status: Status,
    /// What just happened, and when to stop saying so.
    pub notice: Option<(String, Option<f64>)>,
    /// The messages each archive took, last one last.
    undo: Vec<Vec<i64>>,
    pub menu: Option<PopupMenuRequest>,
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// The folder mail is kept in, made if need be and closed to other people on this Mac.
pub fn folder() -> Option<PathBuf> {
    let dir = Prefs::open(APP_ID).path()?.parent()?.join("Letters");
    std::fs::create_dir_all(&dir).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).ok()?;
    }
    Some(dir)
}

pub fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

impl App {
    pub fn launch() -> Self {
        let store = folder().and_then(|d| Store::open(&d.join("mail.db")).ok());
        let mut app = Self::with(store.unwrap_or_else(Store::memory), Credentials::system());
        if !app.creds.is_persistent() {
            app.trouble = Some("Letters can’t reach the Keychain, so it will ask again next time.".into());
        }
        app
    }

    pub fn with(store: Store, creds: Credentials) -> Self {
        let account = store.setting("account");
        let mut app = Self {
            rules: store.rules().unwrap_or_default(),
            email: TextEdit::new(account.clone().unwrap_or_default()),
            password: TextEdit::new("").secure(),
            store,
            creds,
            handle: None,
            jobs: None,
            account,
            signing_in: false,
            trouble: None,
            mail: Vec::new(),
            rows: Vec::new(),
            senders: Vec::new(),
            sender: None,
            search: TextEdit::new(""),
            listed: String::new(),
            open: None,
            letters: Vec::new(),
            status: Status::Checking,
            notice: None,
            undo: Vec::new(),
            menu: None,
        };
        app.refresh();
        app
    }

    /// Called once the window is up.
    pub fn ready(&mut self, handle: AppHandle<Self>) {
        self.handle = Some(handle);
        let Some(email) = self.account.clone() else { return };
        match self.creds.read_account(SERVICE, &email) {
            Ok(Some(c)) => {
                let password = String::from_utf8_lossy(c.secret()).into_owned();
                self.connect(email, password);
            }
            _ => self.ask_again("Enter your app password again to keep checking mail."),
        }
    }

    fn connect(&mut self, email: String, password: String) {
        let Some(handle) = self.handle.clone() else { return };
        let known = self.store.known().unwrap_or_default().into_keys().collect();
        let jobs = sync::start(handle, email, password, known);
        let waiting = self.store.waiting().unwrap_or_default();
        if !waiting.is_empty() {
            jobs.send(Job::Send(waiting)).ok();
        }
        self.jobs = Some(jobs);
    }

    /// Goes back to the sign-in form, keeping the mail.
    fn ask_again(&mut self, why: &str) {
        self.jobs = None;
        self.signing_in = false;
        self.account = None;
        self.trouble = Some(why.into());
    }

    pub fn sign_in(&mut self, tx: &mut Tx) {
        let email = self.email.text.trim().to_lowercase();
        // Google shows app passwords in four groups.
        let password: String = self.password.text.split_whitespace().collect();
        if !email.contains('@') {
            self.trouble = Some("Enter your Gmail address.".into());
            tx.focus("email", false);
        } else if password.is_empty() {
            self.trouble = Some("Enter your app password.".into());
            tx.focus("password", false);
        } else {
            // Another account's mail must not mix with this one's.
            if self.store.setting("account").is_some_and(|a| a != email) {
                self.store.clear().ok();
                self.rules.clear();
                self.undo.clear();
                self.refresh();
            }
            self.trouble = None;
            self.signing_in = true;
            self.connect(email, password);
        }
    }

    /// Forgets the password and every message kept here. Gmail is left alone.
    pub fn sign_out(&mut self) {
        self.jobs = None;
        if let Some(email) = self.account.take() {
            self.creds.delete_account(SERVICE, &email).ok();
        }
        self.store.clear().ok();
        self.rules.clear();
        self.undo.clear();
        self.sender = None;
        self.open = None;
        self.search.clear();
        self.password = TextEdit::new("").secure();
        self.trouble = None;
        self.refresh();
    }

    pub fn check(&mut self) {
        if let Some(jobs) = &self.jobs {
            jobs.send(Job::Check).ok();
            self.status = Status::Checking;
        }
    }

    /// Takes in what the sync thread has to say.
    pub fn hear(&mut self, news: News, tx: &mut Tx) {
        // Left over from an account since signed out of.
        if self.jobs.is_none() && self.handle.is_some() {
            return;
        }
        match news {
            News::Connected => {
                if self.account.is_none() {
                    self.signed_in();
                    tx.blur();
                }
                self.status = Status::Checking;
            }
            News::Inbox(entries) => {
                let held = self.held();
                let known = self.store.known().unwrap_or_default();
                let there: HashMap<i64, bool> = entries.iter().map(|e| (e.id, e.seen)).collect();
                self.store
                    .together(|s| {
                        for (id, (inbox, seen)) in &known {
                            let now = there.get(id);
                            if now.is_some() != *inbox && !held.0.contains(id) {
                                s.set_inbox(*id, now.is_some())?;
                            }
                            if let Some(now) = now.filter(|n| *n != seen && !held.1.contains(id)) {
                                s.set_seen(*id, *now)?;
                            }
                        }
                        Ok(())
                    })
                    .ok();
                self.refresh();
            }
            News::Arrived(arrived) => {
                self.store
                    .together(|s| {
                        for a in &arrived {
                            s.add(a.entry.id, a.entry.thread, a.received, a.entry.seen, &a.parsed)?;
                        }
                        Ok(())
                    })
                    .ok();
                let ruled: Vec<i64> = (arrived.iter())
                    .filter(|a| self.rules.contains(&a.parsed.address))
                    .map(|a| a.entry.id)
                    .collect();
                self.change(&ruled, Change::Archive);
                self.refresh();
            }
            News::Sent(changes) => {
                self.store
                    .together(|s| changes.iter().try_for_each(|(id, c)| s.sent(*id, *c)))
                    .ok();
            }
            News::Done => self.status = Status::Checked(now()),
            News::Offline(why) => {
                if self.account.is_none() {
                    self.ask_again(&why);
                }
                self.status = Status::Offline(why);
            }
            News::Denied => self.ask_again(
                "Gmail didn’t accept that. Use an app password, not your usual one, and check the address.",
            ),
        }
    }

    fn signed_in(&mut self) {
        let email = self.email.text.trim().to_lowercase();
        let password: String = self.password.text.split_whitespace().collect();
        self.store.set_setting("account", &email).ok();
        if let Err(e) = self.creds.write_account(SERVICE, &email, password.as_bytes()) {
            self.say(&format!("The Keychain didn’t save your password: {e}"));
        }
        self.password = TextEdit::new("").secure();
        self.account = Some(email);
        self.signing_in = false;
        self.trouble = None;
    }

    /// Messages whose place, and whose read mark, wait to be sent. What Gmail says of those is old.
    fn held(&self) -> (HashSet<i64>, HashSet<i64>) {
        let mut out = (HashSet::new(), HashSet::new());
        for (id, change) in self.store.waiting().unwrap_or_default() {
            match change {
                Change::Archive | Change::Unarchive => out.0.insert(id),
                Change::Read | Change::Unread => out.1.insert(id),
            };
        }
        out
    }

    /// Makes a change here, and sends it when it can be.
    fn change(&mut self, ids: &[i64], change: Change) {
        if ids.is_empty() {
            return;
        }
        let done = self.store.together(|s| {
            for id in ids {
                match change {
                    Change::Archive => s.set_inbox(*id, false)?,
                    Change::Unarchive => s.set_inbox(*id, true)?,
                    Change::Read => s.set_seen(*id, true)?,
                    Change::Unread => s.set_seen(*id, false)?,
                }
                s.wait(*id, change)?;
            }
            Ok(())
        });
        if let Err(e) = done {
            self.say(&format!("Letters couldn’t save that: {e}"));
            return;
        }
        if let Some(jobs) = &self.jobs {
            jobs.send(Job::Send(ids.iter().map(|id| (*id, change)).collect())).ok();
        }
    }

    pub fn say(&mut self, what: &str) {
        self.notice = Some((what.into(), None));
    }

    /// Works out the lists again from what is kept.
    pub fn refresh(&mut self) {
        self.mail = self.store.inbox().unwrap_or_default();

        let mut senders: HashMap<&str, (usize, &str)> = HashMap::new();
        for m in &self.mail {
            // The newest message gives the name.
            senders.entry(&m.address).or_insert((0, &m.name)).0 += 1;
        }
        let mut senders: Vec<Correspondent> = senders
            .into_iter()
            .map(|(address, (count, name))| Correspondent { address: address.into(), name: name.into(), count })
            .collect();
        senders.sort_by(|a, b| {
            (b.count.cmp(&a.count)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        self.senders = senders;
        if self.sender.as_ref().is_some_and(|s| self.senders.iter().all(|x| x.address != *s)) {
            self.sender = None;
        }
        self.list();
    }

    fn is_me(&self, address: &str) -> bool {
        self.account.as_ref().is_some_and(|a| a.eq_ignore_ascii_case(address))
    }

    /// Works out the conversations to list.
    pub fn list(&mut self) {
        self.listed = self.search.text.clone();
        let query = self.listed.trim();
        let found: Option<HashSet<i64>> =
            (!query.is_empty()).then(|| self.store.search(query).unwrap_or_default().into_iter().collect());
        let wanted: HashSet<i64> = (self.mail.iter())
            .filter(|m| self.sender.as_ref().is_none_or(|s| *s == m.address))
            .filter(|m| found.as_ref().is_none_or(|f| f.contains(&m.id)))
            .map(|m| m.thread)
            .collect();
        let mut rows: Vec<Row> = Vec::new();
        let mut at: HashMap<i64, usize> = HashMap::new();
        for m in self.mail.iter().filter(|m| wanted.contains(&m.thread)) {
            if let Some(i) = at.get(&m.thread) {
                rows[*i].count += 1;
                rows[*i].unread |= !m.seen;
                // After your own reply, the row still says who you are talking to.
                if self.is_me(&rows[*i].address) && !self.is_me(&m.address) {
                    rows[*i].name = m.name.clone();
                    rows[*i].address = m.address.clone();
                }
                continue;
            }
            at.insert(m.thread, rows.len());
            rows.push(Row {
                thread: m.thread,
                key: format!("t{:x}", m.thread),
                name: m.name.clone(),
                address: m.address.clone(),
                subject: if m.subject.is_empty() { "No subject".into() } else { m.subject.clone() },
                snippet: m.snippet.clone(),
                received: m.received,
                count: 1,
                unread: !m.seen,
            });
        }
        self.rows = rows;
        let open = self.open.filter(|t| self.mail.iter().any(|m| m.thread == *t));
        if open.is_none() || self.open_ids().len() != self.letters.len() {
            self.open = open;
            self.load();
        }
    }

    fn open_ids(&self) -> Vec<i64> {
        let Some(thread) = self.open else { return Vec::new() };
        self.mail.iter().filter(|m| m.thread == thread).map(|m| m.id).collect()
    }

    /// Reads the open conversation, oldest message first.
    fn load(&mut self) {
        let mut letters: Vec<Letter> = (self.open_ids().into_iter())
            .filter_map(|id| {
                let mail = self.mail.iter().find(|m| m.id == id)?.clone();
                let (body, attachments) = self.store.body(id).ok()??;
                Some(Letter { mail, body, attachments })
            })
            .collect();
        letters.reverse();
        self.letters = letters;
    }

    pub fn show(&mut self, thread: i64, tx: &mut Tx) {
        if self.open != Some(thread) {
            tx.scroll_to_instant(READER, 0.0, 0.0);
            tx.instant();
        }
        self.open = Some(thread);
        self.load();
        let unread: Vec<i64> = (self.mail.iter())
            .filter(|m| m.thread == thread && !m.seen)
            .map(|m| m.id)
            .collect();
        if !unread.is_empty() {
            self.change(&unread, Change::Read);
            self.refresh();
        }
        if let Some(row) = self.rows.iter().find(|r| r.thread == thread) {
            tx.scroll_into_view_in(LIST, row.key.clone());
        }
    }

    /// Opens the conversation `by` rows on from the open one.
    pub fn step(&mut self, by: isize, tx: &mut Tx) {
        let at = self.open.and_then(|t| self.rows.iter().position(|r| r.thread == t));
        let to = match at {
            Some(i) => i.saturating_add_signed(by).min(self.rows.len().saturating_sub(1)),
            None => 0,
        };
        if let Some(row) = self.rows.get(to) {
            self.show(row.thread, tx);
        }
    }

    pub fn filter(&mut self, address: Option<String>, tx: &mut Tx) {
        self.sender = address;
        self.open = None;
        self.letters.clear();
        self.list();
        tx.scroll_to_instant(LIST, 0.0, 0.0);
        tx.blur();
        tx.instant();
    }

    /// Takes conversations out of the inbox. They stay in All Mail.
    pub fn archive(&mut self, threads: &[i64], tx: &mut Tx) {
        let threads: HashSet<i64> = threads.iter().copied().collect();
        let ids: Vec<i64> =
            self.mail.iter().filter(|m| threads.contains(&m.thread)).map(|m| m.id).collect();
        if ids.is_empty() {
            return;
        }
        // Reading goes on with the conversation after the one that went.
        let next = self.open.filter(|t| threads.contains(t)).and_then(|t| {
            let i = self.rows.iter().position(|r| r.thread == t)?;
            let after = self.rows[i..].iter().find(|r| !threads.contains(&r.thread));
            let before = self.rows[..i].iter().rev().find(|r| !threads.contains(&r.thread));
            after.or(before).map(|r| r.thread)
        });
        self.change(&ids, Change::Archive);
        self.undo.push(ids);
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.refresh();
        self.say(&format!("Archived {}", plural(threads.len(), "conversation")));
        if let Some(next) = next {
            self.show(next, tx);
        }
    }

    /// Archives single messages for an agent, as one step to undo. Returns how many there were.
    pub fn archive_messages(&mut self, ids: &[i64]) -> usize {
        let ids: Vec<i64> = self.mail.iter().map(|m| m.id).filter(|id| ids.contains(id)).collect();
        if !ids.is_empty() {
            self.change(&ids, Change::Archive);
            self.undo.push(ids.clone());
            self.refresh();
            self.say(&format!("An agent archived {}", plural(ids.len(), "message")));
        }
        ids.len()
    }

    pub fn archive_open(&mut self, tx: &mut Tx) {
        if let Some(t) = self.open {
            self.archive(&[t], tx);
        }
    }

    /// Archives everything listed.
    pub fn archive_listed(&mut self, tx: &mut Tx) {
        let all: Vec<i64> = self.rows.iter().map(|r| r.thread).collect();
        self.archive(&all, tx);
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn undo(&mut self, tx: &mut Tx) {
        let Some(ids) = self.undo.pop() else { return };
        self.change(&ids, Change::Unarchive);
        self.refresh();
        self.notice = None;
        let back: HashSet<i64> = ids.iter().copied().collect();
        // Opening it marks it read, so one that wasn't is only put back.
        let thread = self.mail.iter().find(|m| back.contains(&m.id) && m.seen).map(|m| m.thread);
        if let Some(t) = thread.filter(|t| ids.len() == 1 && self.rows.iter().any(|r| r.thread == *t)) {
            self.show(t, tx);
        }
    }

    /// Puts messages back in the inbox.
    pub fn unarchive(&mut self, ids: &[i64]) {
        self.change(ids, Change::Unarchive);
        self.refresh();
    }

    pub fn mark_unread(&mut self) {
        let last = self.letters.last().map(|l| l.mail.id);
        self.open = None;
        self.letters.clear();
        self.change(last.as_slice(), Change::Unread);
        self.refresh();
    }

    /// Archives a sender's mail as it comes in, from now on, along with what's here.
    pub fn always_archive(&mut self, address: &str, on: bool, tx: &mut Tx) {
        self.store.set_rule(address, on).ok();
        self.rules = self.store.rules().unwrap_or_default();
        if !on {
            return self.say(&format!("New mail from {address} will stay in the inbox"));
        }
        let threads: Vec<i64> =
            self.mail.iter().filter(|m| m.address == address).map(|m| m.thread).collect();
        self.archive(&threads, tx);
        self.say(&format!("Mail from {address} will skip the inbox"));
    }

    /// The open conversation at Gmail's website, which can reply to it and show its pictures.
    pub fn open_in_gmail(&self, tx: &mut Tx) {
        if let (Some(thread), Some(email)) = (self.open, &self.account) {
            let url = format!("https://mail.google.com/mail/?authuser={email}#all/{thread:x}");
            tx.open_url(&url).ok();
        }
    }

    pub fn command(&mut self, id: &str, tx: &mut Tx) {
        match id {
            "check" => self.check(),
            "archive" => self.archive_open(tx),
            "archive-all" => self.archive_listed(tx),
            "undo-archive" => self.undo(tx),
            "unread" => self.mark_unread(),
            "gmail" => self.open_in_gmail(tx),
            "search" => tx.focus("search", false),
            "inbox" => self.filter(None, tx),
            "sign-out" => self.sign_out(),
            _ => {}
        }
    }

    /// Keys pressed anywhere but in a text field.
    pub fn key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        if self.account.is_none() || tx.text_focused() {
            return false;
        }
        match &e.key {
            Key::Down => self.step(1, tx),
            Key::Up => self.step(-1, tx),
            Key::Command(c) if *c == 'z' => self.undo(tx),
            Key::Escape if self.sender.is_some() => self.filter(None, tx),
            Key::Backspace | Key::Delete => self.archive_open(tx),
            Key::Text(t) => match t.as_str() {
                "j" => self.step(1, tx),
                "k" => self.step(-1, tx),
                "e" => self.archive_open(tx),
                "z" => self.undo(tx),
                "u" => self.mark_unread(),
                "o" => self.open_in_gmail(tx),
                "/" => tx.focus("search", false),
                _ => return false,
            },
            _ => return false,
        }
        true
    }

    /// Keeps the list to the search, and takes the notice down when its time is up.
    pub fn poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let typed = self.search.text != self.listed;
        if typed {
            self.list();
            tx.scroll_to_instant(LIST, 0.0, 0.0);
        }
        let ended = self.poll_notice(clock, tx);
        typed || ended
    }

    fn poll_notice(&mut self, clock: f64, tx: &mut Tx) -> bool {
        match &mut self.notice {
            Some((_, Some(until))) if clock >= *until => {
                self.notice = None;
                true
            }
            Some((_, until)) => {
                let until = *until.get_or_insert(clock + NOTICE);
                tx.wake_at(until);
                false
            }
            None => false,
        }
    }
}
