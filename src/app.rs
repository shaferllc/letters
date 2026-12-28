//! What the window shows, and what a person does with it: read, archive, undo, search.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::Sender;

use rune::credentials::Credentials;
use rune::prefs::Prefs;
use rune::time::{SystemTime, UNIX_EPOCH};
use rune::{AppHandle, Key, KeyEvent, PopupMenuRequest, TextEdit, Tx};

use crate::provider::{Kind, domain};
use crate::setup::Setup;
use crate::store::{Change, Edit, Mail, Store};
use crate::sync::{self, Job, Login, News};

pub const APP_ID: &str = "app.letters";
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
    pub account: String,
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
    /// Its password doesn't work, or isn't in the Keychain.
    Denied,
}

pub struct Account {
    pub email: String,
    pub kind: Kind,
    /// The address it signs in with.
    pub login: String,
    pub status: Status,
    jobs: Option<Sender<Job>>,
    /// Which thread's news to believe.
    pub run: u64,
}

pub struct App {
    pub store: Store,
    creds: Credentials,
    pub handle: Option<AppHandle<Self>>,
    pub accounts: Vec<Account>,
    /// The account whose mail is listed, or every one's.
    pub only: Option<String>,
    runs: u64,

    pub setup: Setup,
    /// Whether setup is up to add another account.
    pub adding: bool,

    pub mail: Vec<Mail>,
    /// The conversations listed, newest first.
    pub rows: Vec<Row>,
    pub senders: Vec<Correspondent>,
    /// Accounts, and the senders each archives as mail comes in.
    pub rules: Vec<(String, String)>,
    /// The address whose mail is listed, or everyone's.
    pub sender: Option<String>,
    pub search: TextEdit,
    /// The search the list was last worked out for.
    listed: String,
    pub open: Option<i64>,
    pub letters: Vec<Letter>,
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
            app.setup.trouble = Some("Letters can’t reach the Keychain, so it will ask again next time.".into());
        }
        app
    }

    pub fn with(store: Store, creds: Credentials) -> Self {
        let accounts = (store.accounts().unwrap_or_default().into_iter())
            .map(|(email, kind, login)| Account { email, kind, login, status: Status::Checking, jobs: None, run: 0 })
            .collect();
        let mut app = Self {
            rules: store.rules().unwrap_or_default(),
            store,
            creds,
            handle: None,
            accounts,
            only: None,
            runs: 0,
            setup: Setup::default(),
            adding: false,
            mail: Vec::new(),
            rows: Vec::new(),
            senders: Vec::new(),
            sender: None,
            search: TextEdit::new(""),
            listed: String::new(),
            open: None,
            letters: Vec::new(),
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
        for i in 0..self.accounts.len() {
            let a = &self.accounts[i];
            let (email, kind, login) = (a.email.clone(), a.kind, a.login.clone());
            match self.creds.read_account(kind.service(), &email) {
                Ok(Some(c)) => {
                    let password = String::from_utf8_lossy(c.secret()).into_owned();
                    let (run, jobs) = self.connect(&Login { email, kind, login, password });
                    (self.accounts[i].run, self.accounts[i].jobs) = (run, jobs);
                }
                _ => self.accounts[i].status = Status::Denied,
            }
        }
    }

    /// Starts a thread for an account.
    pub fn connect(&mut self, who: &Login) -> (u64, Option<Sender<Job>>) {
        self.runs += 1;
        let Some(handle) = self.handle.clone() else { return (self.runs, None) };
        let known = self.store.known(&who.email).unwrap_or_default().into_keys().collect();
        let jobs = sync::start(handle, who.clone(), self.runs, known);
        let waiting = self.store.waiting(&who.email).unwrap_or_default();
        if !waiting.is_empty() {
            jobs.send(Job::Send(waiting)).ok();
        }
        (self.runs, Some(jobs))
    }

    /// Forgets an account's password and every message kept from it. The server is left alone.
    pub fn remove_account(&mut self, email: &str, tx: &mut Tx) {
        let Some(i) = self.accounts.iter().position(|a| a.email == email) else { return };
        let gone = self.accounts.remove(i);
        self.creds.delete_account(gone.kind.service(), email).ok();
        if let Err(e) = self.store.forget(email) {
            self.say(&format!("Letters couldn’t remove all of its mail: {e}"));
        }
        self.rules = self.store.rules().unwrap_or_default();
        // A step back may hold messages that are gone now.
        self.undo.clear();
        self.setup.found = None;
        if self.accounts.is_empty() {
            self.search.clear();
            self.setup_back(tx);
        }
        self.filter(None, tx);
        self.refresh();
    }

    /// Changes made here that an account's server doesn't have yet.
    pub fn unsent(&self, email: &str) -> usize {
        self.store.waiting(email).map_or(0, |w| w.len())
    }

    pub fn check(&mut self) {
        for a in &mut self.accounts {
            if let Some(jobs) = &a.jobs {
                jobs.send(Job::Check).ok();
                a.status = Status::Checking;
            }
        }
    }

    /// How all the accounts are doing, as one line. The worst news comes first.
    pub fn status(&self) -> Status {
        let several = self.accounts.len() > 1;
        let mut out = Status::Checked(now());
        for a in &self.accounts {
            match (&a.status, &out) {
                (Status::Denied, _) => return Status::Denied,
                (Status::Offline(why), Status::Checked(_) | Status::Checking) => {
                    out = Status::Offline(if several { format!("{}: {why}", a.email) } else { why.clone() });
                }
                (Status::Checking, Status::Checked(_)) => out = Status::Checking,
                (Status::Checked(at), Status::Checked(oldest)) if at < oldest => out = Status::Checked(*at),
                _ => {}
            }
        }
        out
    }

    /// A short name for an account, for the list.
    pub fn short(&self, email: &str) -> String {
        let name = |email: &str| match domain(email) {
            "gmail.com" => "Gmail".to_string(),
            "icloud.com" => "iCloud".into(),
            d => d.into(),
        };
        let mine = name(email);
        if self.accounts.iter().any(|a| a.email != email && name(&a.email) == mine) { email.into() } else { mine }
    }

    /// Takes in what the sync thread has to say.
    pub fn hear(&mut self, run: u64, news: News, tx: &mut Tx) {
        if self.setup.trying.as_ref().is_some_and(|t| t.run == run) {
            match news {
                News::Connected => self.signed_in(tx),
                News::Denied => {
                    let kind = self.setup.trying.as_ref().map(|t| t.who.kind);
                    return self.setup_failed(match kind {
                        Some(Kind::Apple) => "iCloud didn’t accept that. Check the @icloud.com address, and that this is an app-specific password.".into(),
                        _ => "Gmail didn’t accept that. Check the address, and that this is an app password, not your usual one.".into(),
                    });
                }
                News::Offline(why) => return self.setup_failed(why),
                _ => {}
            }
            return;
        }
        // Left over from an account since removed or signed in to again.
        let Some(i) = self.accounts.iter().position(|a| a.run == run) else { return };
        let email = self.accounts[i].email.clone();
        match news {
            News::Connected => self.accounts[i].status = Status::Checking,
            News::Inbox(entries) => {
                let held = self.held(&email);
                let known = self.store.known(&email).unwrap_or_default();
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
                            s.add(&email, &a.entry, a.received, &a.parsed)?;
                        }
                        Ok(())
                    })
                    .ok();
                let ruled: Vec<i64> = (arrived.iter())
                    .filter(|a| self.is_ruled(&email, &a.parsed.address))
                    .map(|a| a.entry.id)
                    .collect();
                self.change(&ruled, Change::Archive);
                self.refresh();
            }
            News::Sent(changes) => {
                self.store
                    .together(|s| changes.iter().try_for_each(|e| s.sent(e.id, e.change)))
                    .ok();
            }
            News::Done => self.accounts[i].status = Status::Checked(now()),
            News::Offline(why) => self.accounts[i].status = Status::Offline(why),
            News::Denied => {
                self.accounts[i].jobs = None;
                self.accounts[i].status = Status::Denied;
            }
        }
    }

    /// Keeps the account that has just signed in.
    fn signed_in(&mut self, tx: &mut Tx) {
        let Some(t) = self.setup.trying.take() else { return };
        let who = t.who;
        self.store.set_account(&who.email, who.kind, &who.login).ok();
        let saved = self.creds.write_account(who.kind.service(), &who.email, who.password.as_bytes());
        let account = Account {
            email: who.email.clone(),
            kind: who.kind,
            login: who.login,
            status: Status::Checking,
            jobs: t.jobs,
            run: t.run,
        };
        match self.accounts.iter_mut().find(|a| a.email == who.email) {
            Some(old) => *old = account,
            None => self.accounts.push(account),
        }
        self.setup_done(tx);
        match saved {
            Ok(_) => self.say(&format!("Signed in to {}", who.email)),
            Err(e) => self.say(&format!("The Keychain didn’t save your password: {e}")),
        }
    }

    /// Messages whose place, and whose read mark, wait to be sent. What Gmail says of those is old.
    fn held(&self, account: &str) -> (HashSet<i64>, HashSet<i64>) {
        let mut out = (HashSet::new(), HashSet::new());
        for e in self.store.waiting(account).unwrap_or_default() {
            match e.change {
                Change::Archive | Change::Unarchive => out.0.insert(e.id),
                Change::Read | Change::Unread => out.1.insert(e.id),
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
        let mut edits: HashMap<String, Vec<Edit>> = HashMap::new();
        for id in ids {
            if let Ok(Some((account, key))) = self.store.place(*id) {
                edits.entry(account).or_default().push(Edit { id: *id, key, change });
            }
        }
        for a in &self.accounts {
            if let (Some(jobs), Some(edits)) = (&a.jobs, edits.remove(&a.email)) {
                jobs.send(Job::Send(edits)).ok();
            }
        }
    }

    pub fn say(&mut self, what: &str) {
        self.notice = Some((what.into(), None));
    }

    /// Works out the lists again from what is kept.
    pub fn refresh(&mut self) {
        self.mail = self.store.inbox().unwrap_or_default();
        if self.only.as_ref().is_some_and(|o| self.accounts.iter().all(|a| a.email != *o)) {
            self.only = None;
        }

        self.senders = self.correspondents(self.only.as_ref());
        if self.sender.as_ref().is_some_and(|s| self.senders.iter().all(|x| x.address != *s)) {
            self.sender = None;
        }
        self.list();
    }

    fn correspondents(&self, only: Option<&String>) -> Vec<Correspondent> {
        let mut senders: HashMap<&str, (usize, &str)> = HashMap::new();
        for m in self.mail.iter().filter(|m| only.is_none_or(|o| *o == m.account)) {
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
        senders
    }

    /// Everyone with mail in any inbox.
    pub fn everyone(&self) -> Vec<Correspondent> {
        self.correspondents(None)
    }

    fn is_me(&self, address: &str) -> bool {
        self.accounts.iter().any(|a| [&a.email, &a.login].iter().any(|m| m.eq_ignore_ascii_case(address)))
    }

    /// Works out the conversations to list.
    pub fn list(&mut self) {
        self.listed = self.search.text.clone();
        let query = self.listed.trim();
        let found: Option<HashSet<i64>> =
            (!query.is_empty()).then(|| self.store.search(query).unwrap_or_default().into_iter().collect());
        let wanted: HashSet<i64> = (self.mail.iter())
            .filter(|m| self.only.as_ref().is_none_or(|o| *o == m.account))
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
                account: m.account.clone(),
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

    /// Lists one account's mail, or every one's.
    pub fn choose(&mut self, account: Option<String>, tx: &mut Tx) {
        self.only = account;
        self.filter(None, tx);
        self.refresh();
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

    /// Takes conversations out of the inbox. They stay in the archive.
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

    pub fn is_ruled(&self, account: &str, address: &str) -> bool {
        self.rules.iter().any(|(a, s)| a == account && s == address)
    }

    /// The accounts being looked at that have mail from a sender.
    pub fn hears_from(&self, address: &str) -> Vec<String> {
        (self.accounts.iter())
            .filter(|a| self.only.as_ref().is_none_or(|o| *o == a.email))
            .filter(|a| self.mail.iter().any(|m| m.address == address && m.account == a.email))
            .map(|a| a.email.clone())
            .collect()
    }

    /// Archives a sender's mail as it comes in to these accounts, along with what's here.
    pub fn always_archive(&mut self, accounts: &[String], address: &str, on: bool, tx: &mut Tx) {
        for a in accounts {
            self.store.set_rule(a, address, on).ok();
        }
        self.rules = self.store.rules().unwrap_or_default();
        if !on {
            return self.say(&format!("New mail from {address} will stay in the inbox"));
        }
        let threads: Vec<i64> = (self.mail.iter())
            .filter(|m| m.address == address && accounts.contains(&m.account))
            .map(|m| m.thread)
            .collect();
        self.archive(&threads, tx);
        self.say(&format!("Mail from {address} will skip the inbox"));
    }

    /// The account the open conversation is in.
    pub fn open_account(&self) -> Option<&Account> {
        let account = &self.letters.last()?.mail.account;
        self.accounts.iter().find(|a| a.email == *account)
    }

    /// The open conversation's mail service, which can reply to it and show its pictures. Gmail
    /// can be sent to the conversation itself. iCloud can only be sent to its inbox.
    pub fn open_on_web(&self, tx: &mut Tx) {
        let (Some(a), Some(last)) = (self.open_account(), self.letters.last()) else { return };
        let url = match a.kind {
            Kind::Google => {
                format!("https://mail.google.com/mail/?authuser={}#all/{}", a.email, last.mail.link)
            }
            Kind::Apple => "https://www.icloud.com/mail/".into(),
        };
        tx.open_url(&url).ok();
    }

    pub fn command(&mut self, id: &str, tx: &mut Tx) {
        // The menus stay usable while setup covers the mail, but they mustn't act on it unseen.
        if self.setting_up() && id != "add-account" {
            return;
        }
        match id {
            "check" => self.check(),
            "archive" => self.archive_open(tx),
            "archive-all" => self.archive_listed(tx),
            "undo-archive" => self.undo(tx),
            "unread" => self.mark_unread(),
            "web" => self.open_on_web(tx),
            "search" => tx.focus("search", false),
            "inbox" => self.choose(None, tx),
            "add-account" => self.add_account(tx),
            _ => {}
        }
    }

    /// Keys pressed anywhere but in a text field.
    pub fn key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        if self.setting_up() || tx.text_focused() {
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
                "o" => self.open_on_web(tx),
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
