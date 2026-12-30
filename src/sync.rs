//! Keeps the mail here and the mail on the server the same.
//!
//! Each account has a thread that holds its connection and does one thing at a time. The app never waits for it: a
//! change shows at once, is written down, and is sent when there is a connection.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::Duration;

use rune::AppHandle;

use crate::app::App;
use crate::imap::{self, Entry, Error, Imap, Light, Patient, Want};
use crate::message::{self, Parsed};
use crate::provider::{self, Kind};
use crate::store::{Change, Edit};

/// How often to look for new mail on a server that can't say when there is some.
const EVERY: Duration = Duration::from_secs(60);
/// How long to wait for word from one that can, before asking anyway.
const WAIT: Duration = Duration::from_secs(9 * 60);
/// The most messages one search brings back from a folder.
const FINDS: usize = 40;
/// The most messages to list from the junk folder.
const JUNK: usize = 150;
/// The most of one message to fetch. Text comes before attachments, so it's nearly always whole.
const MOST: usize = 400_000;
/// How many messages to fetch at a time, so the list fills in as they come.
const BATCH: usize = 15;
/// How many messages a look through a whole account lists at once. The rest come with the next look.
const SURVEYS: usize = 10_000;

pub enum Job {
    /// Look for mail now.
    Check,
    Send(Vec<Edit>),
    /// Look through everything for these words.
    Find(String),
    /// Look through everything for these words too, for a page made from what's found.
    Gather(String),
    /// File a message that was just sent.
    Keep(Vec<u8>),
    /// Get one message whole, with what's attached.
    Whole(i64, String),
    /// Get some of what this person has sent lately.
    Samples,
    /// Look in the junk folder.
    Junk,
    /// Move everything in junk to the trash.
    EmptyJunk,
    /// See who's been written to, for the allow list.
    Wrote,
    /// Get one message's headers.
    Head(i64, String),
    /// Go through the whole account by headers alone.
    Survey(Want),
    /// Move messages a survey found to the trash.
    Bin(Vec<Light>),
    /// Move those back where they were.
    Unbin(Vec<Light>),
    /// Move messages out of the trash: these to Sent, and these to the archive.
    Refile(Vec<Light>, Vec<Light>),
    /// Get one message a survey found, to read it here.
    Bring(Light),
    /// See what folders there are.
    Folders,
    /// See what's newest in one.
    Folder(String),
    NewFolder(String),
    /// Move messages from the inbox to a folder, and back.
    Put(Vec<(i64, String)>, String),
    Unput(Vec<String>, String),
}

/// What has piled up to do.
#[derive(Default)]
struct Todo {
    changes: Vec<Edit>,
    find: Option<String>,
    gather: Vec<String>,
    keep: Vec<Vec<u8>>,
    whole: Vec<(i64, String)>,
    samples: bool,
    junk: bool,
    empty: bool,
    wrote: bool,
    heads: Vec<(i64, String)>,
    survey: Vec<Want>,
    bin: Vec<Light>,
    unbin: Vec<Light>,
    refile: Vec<(Light, bool)>,
    bring: Vec<Light>,
    folders: bool,
    folder: Option<String>,
    make: Vec<String>,
    put: Vec<(Vec<(i64, String)>, String)>,
    unput: Vec<(Vec<String>, String)>,
}

impl Todo {
    fn take(&mut self, job: Job) {
        match job {
            Job::Check => {}
            Job::Send(changes) => self.changes.extend(changes),
            // Only the latest search still matters.
            Job::Find(words) => self.find = Some(words),
            Job::Survey(want) => self.survey.push(want),
            Job::Bin(some) => self.bin.extend(some),
            Job::Unbin(some) => self.unbin.extend(some),
            Job::Refile(sent, rest) => self.refile.extend(sent.into_iter().map(|l| (l, true)).chain(rest.into_iter().map(|l| (l, false)))),
            Job::Bring(one) => self.bring.push(one),
            Job::Folders => self.folders = true,
            Job::Folder(name) => self.folder = Some(name),
            Job::NewFolder(name) => self.make.push(name),
            Job::Put(mail, to) => self.put.push((mail, to)),
            Job::Unput(keys, from) => self.unput.push((keys, from)),
            Job::Gather(words) => self.gather.push(words),
            Job::Keep(raw) => self.keep.push(raw),
            Job::Whole(id, key) => self.whole.push((id, key)),
            Job::Samples => self.samples = true,
            Job::Junk => self.junk = true,
            Job::EmptyJunk => self.empty = true,
            Job::Wrote => self.wrote = true,
            Job::Head(id, key) => self.heads.push((id, key)),
        }
    }
}

/// A message that has just been fetched.
pub struct Arrived {
    pub entry: Entry,
    pub received: i64,
    pub parsed: Parsed,
}

/// What the thread tells the app.
pub enum News {
    /// Signed in, and about to look.
    Connected,
    /// What the inbox holds now. Anything else kept here has left it.
    Inbox(Vec<Entry>),
    Arrived(Vec<Arrived>),
    /// Messages a search found outside the inbox, and whether that's all of them.
    Found(String, Vec<Arrived>, bool),
    Sent(Vec<Edit>),
    /// A message with what's attached, or nothing if the server no longer has it.
    Whole(i64, Option<Vec<u8>>),
    Head(i64, Option<Vec<u8>>),
    Samples(Vec<Parsed>),
    /// Messages in junk that weren't kept here yet.
    Junked(Vec<Arrived>),
    /// What the junk folder holds now.
    Junk(Vec<Entry>, usize),
    /// Who's been written to lately, and the messages those were answers to.
    Wrote(Vec<String>, Vec<String>),
    /// How many went to the trash when junk was emptied.
    Emptied(usize),
    /// Some of what a survey found, and whether that was the last of it.
    Surveyed(Want, Vec<Light>, bool),
    /// Messages a survey found that are in the trash now, and whether that's all of them.
    Binned(Vec<i64>, bool),
    /// Messages back from the trash.
    Unbinned(Vec<i64>),
    /// Messages that are out of the trash now, and whether that's all of them.
    Refiled(Vec<i64>, bool),
    Brought(Arrived),
    Folders(Vec<crate::places::Folder>),
    /// What's in a folder, and whether that's all of it.
    Folder(String, Vec<Light>, bool),
    /// Something asked for that the server wouldn't do.
    Wouldnt(String),
    /// Finished looking.
    Done,
    /// Will try again by itself.
    Offline(String),
    /// The server won't sign in with this password.
    Denied,
}

/// What signing in takes.
#[derive(Clone)]
pub struct Login {
    /// The account's address, as Letters shows it.
    pub email: String,
    pub kind: Kind,
    /// The address to sign in with, which for iCloud can be another one.
    pub login: String,
    pub password: String,
}

/// Starts the thread. Dropping the sender ends it. `run` tells its news from another thread's.
pub fn start(app: AppHandle<App>, who: Login, run: u64, known: HashSet<i64>) -> Sender<Job> {
    let (send, jobs) = channel();
    std::thread::spawn(move || {
        let tell = move |news| {
            app.update(move |app, tx| app.hear(run, news, tx));
        };
        let users = who.kind.users(&who.login);
        let works = Cell::new(0);
        self::run(&jobs, &tell, &who.email, &known, || {
            sign_in(&users, &who.password, &works, || imap::connect(who.kind, &who.email))
        });
    });
    send
}

/// Signs in with the first name the server takes, and starts from that one next time.
pub fn sign_in<S: Read + Write>(
    users: &[String],
    password: &str,
    works: &Cell<usize>,
    connect: impl Fn() -> imap::Result<Imap<S>>,
) -> imap::Result<Imap<S>> {
    let from = works.get();
    let mut out = Err(Error::Refused("Invalid".into()));
    for (i, user) in users.iter().enumerate().skip(from) {
        // Some servers hang up after a wrong name, so each gets a connection of its own.
        let mut imap = connect()?;
        out = match imap.login(user, password) {
            Ok(()) => {
                works.set(i);
                return Ok(imap);
            }
            Err(Error::Refused(e)) if denied(&e) => Err(Error::Refused(e)),
            Err(e) => return Err(e),
        };
    }
    out
}

/// Works until the app hangs up or the password is refused.
pub fn run<S: Read + Write + Patient>(
    jobs: &Receiver<Job>,
    tell: &dyn Fn(News),
    account: &str,
    known: &HashSet<i64>,
    open: impl Fn() -> imap::Result<Imap<S>>,
) {
    let mut known = known.clone();
    let mut todo = Todo::default();
    loop {
        let mut session = match open() {
            Ok(imap) => imap,
            Err(Error::Refused(e)) if denied(&e) => return tell(News::Denied),
            Err(e) => {
                tell(News::Offline(e.to_string()));
                match gather(jobs, &mut todo, Duration::from_secs(20)) {
                    Some(()) => continue,
                    None => return,
                }
            }
        };
        tell(News::Connected);
        loop {
            match round(&mut session, account, &mut todo, &mut known, tell) {
                Ok(()) => tell(News::Done),
                Err(e) => {
                    tell(News::Offline(e.to_string()));
                    // A lost connection is worth reopening soon. A refusal will likely repeat.
                    let wait = if matches!(e, Error::Lost(_)) { 5 } else { 60 };
                    if gather(jobs, &mut todo, Duration::from_secs(wait)).is_none() {
                        return;
                    }
                    break;
                }
            }
            match rest(&mut session, jobs, &mut todo) {
                Ok(Some(())) => {}
                Ok(None) => return,
                // Connections drop when a Mac sleeps. Opening another is all it takes.
                Err(_) => break,
            }
        }
    }
}

/// Waits for news from the server or for something to do. `None` once the app is gone.
fn rest<S: Read + Write + Patient>(
    imap: &mut Imap<S>,
    jobs: &Receiver<Job>,
    todo: &mut Todo,
) -> imap::Result<Option<()>> {
    // What came in during the round goes first.
    match jobs.try_recv() {
        Ok(job) => {
            todo.take(job);
            jobs.try_iter().for_each(|j| todo.take(j));
            return Ok(Some(()));
        }
        Err(TryRecvError::Disconnected) => return Ok(None),
        Err(TryRecvError::Empty) => {}
    }
    if !imap.can_wait()? {
        return Ok(gather(jobs, todo, EVERY));
    }
    let mut gone = false;
    imap.idle(WAIT, || match jobs.try_recv() {
        Ok(job) => {
            todo.take(job);
            true
        }
        Err(TryRecvError::Disconnected) => {
            gone = true;
            true
        }
        Err(TryRecvError::Empty) => false,
    })?;
    jobs.try_iter().for_each(|j| todo.take(j));
    Ok((!gone).then_some(()))
}

/// Whether a refusal to sign in is about the password, not a limit that will pass.
fn denied(why: &str) -> bool {
    let why = why.to_lowercase();
    let says = |words: &[&str]| words.iter().any(|w| why.contains(w));
    !says(&["simultaneous", "unavailable", "try again", "[limit]"])
        && says(&["authenticationfailed", "authentication failed", "alert", "invalid", "password", "no such user", "login failed", "incorrect", "bad credentials"])
}

/// Waits for something to do, then takes everything that has piled up. `None` once the app is gone.
fn gather(jobs: &Receiver<Job>, todo: &mut Todo, wait: Duration) -> Option<()> {
    match jobs.recv_timeout(wait) {
        Ok(job) => todo.take(job),
        Err(RecvTimeoutError::Timeout) => return Some(()),
        Err(RecvTimeoutError::Disconnected) => return None,
    }
    // Keys held down make many small jobs. One command does them all.
    std::thread::sleep(Duration::from_millis(if cfg!(test) { 0 } else { 150 }));
    jobs.try_iter().for_each(|j| todo.take(j));
    Some(())
}

/// Sends what changed here, then fetches what changed there.
fn round<S: Read + Write>(
    imap: &mut Imap<S>,
    account: &str,
    todo: &mut Todo,
    known: &mut HashSet<i64>,
    tell: &dyn Fn(News),
) -> imap::Result<()> {
    let inbox = imap.select("INBOX")?;
    let mut entries = imap.entries(inbox)?;
    if !todo.changes.is_empty() {
        send(imap, &todo.changes, &entries)?;
        tell(News::Sent(std::mem::take(&mut todo.changes)));
        let inbox = imap.select("INBOX")?;
        entries = imap.entries(inbox)?;
    }
    if !todo.put.is_empty() || !todo.unput.is_empty() {
        // Each is tried once. What isn't moved shows in the inbox again, since that's where it is.
        for (mail, to) in std::mem::take(&mut todo.put) {
            let ids: HashSet<i64> = mail.iter().map(|(id, _)| *id).collect();
            let here: Vec<u32> = entries.iter().filter(|e| ids.contains(&e.id)).map(|e| e.uid).collect();
            tried(imap.shift(&here, &to), tell)?;
        }
        for (keys, from) in std::mem::take(&mut todo.unput) {
            let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
            tried(carry(imap, &from, &keys, "INBOX").map(|_| ()), tell)?;
        }
        let inbox = imap.select("INBOX")?;
        entries = imap.entries(inbox)?;
    }
    tell(News::Inbox(entries.clone()));
    let mut new: Vec<Entry> = entries.into_iter().filter(|e| !known.contains(&e.id)).collect();
    new.sort_by_key(|e| std::cmp::Reverse(e.uid));
    // Two copies of one message are one message here.
    let mut once = HashSet::new();
    new.retain(|e| once.insert(e.id));
    for batch in new.chunks(BATCH) {
        let arrived = fetch(imap, account, batch)?;
        known.extend(arrived.iter().map(|a| a.entry.id));
        tell(News::Arrived(arrived));
    }
    while let Some(raw) = todo.keep.first() {
        imap.keep_sent(raw)?;
        todo.keep.remove(0);
    }
    while let Some((id, key)) = todo.whole.first().cloned() {
        let raw = imap.whole(&key, id)?;
        todo.whole.remove(0);
        tell(News::Whole(id, raw));
        imap.select("INBOX")?;
    }
    while let Some((id, key)) = todo.heads.first().cloned() {
        let raw = imap.heads(&key, id)?;
        todo.heads.remove(0);
        tell(News::Head(id, raw));
        imap.select("INBOX")?;
    }
    if std::mem::take(&mut todo.samples) {
        let sent = imap.sent_lately(25, 60_000)?;
        tell(News::Samples(sent.iter().filter_map(|f| message::read(&f.raw)).collect()));
        imap.select("INBOX")?;
    }
    if todo.wrote {
        let (to, answers) = imap.written_to(2000)?;
        todo.wrote = false;
        tell(News::Wrote(to, answers));
        imap.select("INBOX")?;
    }
    if todo.empty {
        let n = imap.empty_junk()?;
        todo.empty = false;
        todo.junk = true;
        tell(News::Emptied(n));
        imap.select("INBOX")?;
    }
    if std::mem::take(&mut todo.junk) {
        let (there, all) = imap.junk_lately(JUNK)?;
        let mut new: Vec<Entry> = there.iter().filter(|e| !known.contains(&e.id)).cloned().collect();
        new.sort_by_key(|e| std::cmp::Reverse(e.uid));
        for batch in new.chunks(BATCH) {
            let arrived = fetch(imap, account, batch)?;
            known.extend(arrived.iter().map(|a| a.entry.id));
            tell(News::Junked(arrived));
        }
        tell(News::Junk(there, all));
        imap.select("INBOX")?;
    }
    while !todo.bring.is_empty() {
        let one = todo.bring.remove(0);
        if imap.select(&one.folder)?.validity == one.validity {
            fetch(imap, account, &[one.entry])?.into_iter().for_each(|a| tell(News::Brought(a)));
        }
        imap.select("INBOX")?;
    }
    if !todo.bin.is_empty() {
        // Taken off the list first: moving mail to the trash is never tried again by itself.
        let all = std::mem::take(&mut todo.bin);
        let mut places: Vec<(&str, u32)> = all.iter().map(|l| (l.folder.as_str(), l.validity)).collect();
        places.sort_unstable();
        places.dedup();
        let mut went = Ok(());
        for (folder, validity) in places {
            let ids: HashMap<u32, i64> = all.iter().filter(|l| l.folder == folder && l.validity == validity).map(|l| (l.entry.uid, l.entry.id)).collect();
            let mut uids: Vec<u32> = ids.keys().copied().collect();
            uids.sort_unstable();
            went = went.and_then(|()| imap.bin(folder, validity, &uids, |some| tell(News::Binned(some.iter().map(|u| ids[u]).collect(), false))));
        }
        tell(News::Binned(Vec::new(), true));
        went?;
        imap.select("INBOX")?;
    }
    if !todo.unbin.is_empty() {
        let back = imap.unbin(&todo.unbin)?;
        todo.unbin.clear();
        tell(News::Unbinned(back));
        imap.select("INBOX")?;
    }
    if !todo.refile.is_empty() {
        let all = std::mem::take(&mut todo.refile);
        let mut went = Ok(());
        for sent in [true, false] {
            let some: Vec<&Light> = all.iter().filter(|(_, s)| *s == sent).map(|(l, _)| l).collect();
            let Some(first) = some.first() else { continue };
            let ids: HashMap<u32, i64> = some.iter().filter(|l| l.validity == first.validity).map(|l| (l.entry.uid, l.entry.id)).collect();
            let mut uids: Vec<u32> = ids.keys().copied().collect();
            uids.sort_unstable();
            went = went.and_then(|()| imap.refile(first.validity, &uids, sent, |some| tell(News::Refiled(some.iter().map(|u| ids[u]).collect(), false))));
        }
        tell(News::Refiled(Vec::new(), true));
        went?;
        imap.select("INBOX")?;
    }
    for name in std::mem::take(&mut todo.make) {
        tried(imap.make_folder(&name), tell)?;
        todo.folders = true;
    }
    if std::mem::take(&mut todo.folders) {
        tell(News::Folders(imap.every_folder()?));
    }
    if let Some(name) = todo.folder.take() {
        let looked = imap.survey(&Want::In(name.clone()), crate::places::LISTED, |some| tell(News::Folder(name.clone(), some, false)));
        tell(News::Folder(name.clone(), Vec::new(), true));
        tried(looked, tell)?;
        imap.select("INBOX")?;
    }
    for want in std::mem::take(&mut todo.survey) {
        let looked = imap.survey(&want, SURVEYS, |some| tell(News::Surveyed(want.clone(), some, false)));
        tell(News::Surveyed(want.clone(), Vec::new(), true));
        looked?;
        imap.select("INBOX")?;
    }
    for words in todo.find.take().into_iter().chain(std::mem::take(&mut todo.gather)) {
        let looked = imap.look(&words, FINDS, |imap, found| {
            let new: Vec<Entry> = found.into_iter().collect();
            for batch in new.chunks(BATCH) {
                let arrived = fetch(imap, account, batch)?;
                tell(News::Found(words.clone(), arrived, false));
            }
            Ok(())
        });
        // One that failed has still ended.
        tell(News::Found(words, Vec::new(), true));
        looked?;
        imap.select("INBOX")?;
    }
    Ok(())
}

/// Passes on a refusal, which is no reason to stop. A lost connection is.
fn tried(done: imap::Result<()>, tell: &dyn Fn(News)) -> imap::Result<()> {
    match done {
        Err(Error::Refused(why)) => {
            tell(News::Wouldnt(why));
            Ok(())
        }
        done => done,
    }
}

/// Opens another connection to an account, for something long.
pub fn on_its_own(who: &Login) -> imap::Result<Imap<crate::tls::Tls>> {
    sign_in(&who.kind.users(&who.login), &who.password, &Cell::new(0), || imap::connect(who.kind, &who.email))
}

/// Messages in the selected folder, whole.
pub fn fetch<S: Read + Write>(imap: &mut Imap<S>, account: &str, batch: &[Entry]) -> imap::Result<Vec<Arrived>> {
    let uids: Vec<u32> = batch.iter().map(|e| e.uid).collect();
    let fetched = imap.fetch(&uids, MOST)?;
    Ok((fetched.into_iter())
        .filter_map(|f| {
            let mut entry = batch.iter().find(|e| e.uid == f.uid)?.clone();
            let parsed = message::read(&f.raw).unwrap_or_default();
            if imap.kind != Kind::Google {
                let root = if parsed.root.is_empty() { &entry.key } else { &parsed.root };
                entry.thread = provider::id(account, root);
            }
            // Each change to an invitation comes as a message of its own. They belong together.
            if let Some(e) = &parsed.extra.event {
                entry.thread = provider::id(account, &format!("event {}", e.uid));
            }
            Some(Arrived { entry, received: f.received, parsed })
        })
        .collect())
}

/// Makes changes on the server. With several to one message, only the last of each kind counts.
fn send<S: Read + Write>(imap: &mut Imap<S>, changes: &[Edit], inbox: &[Entry]) -> imap::Result<()> {
    let last = |want: &[Change]| -> Vec<&Edit> {
        let mut out: Vec<&Edit> = Vec::new();
        for e in changes.iter().filter(|e| want.contains(&e.change)) {
            out.retain(|o| o.id != e.id);
            out.push(e);
        }
        out
    };
    let uids = |list: &[&Edit], want: Change| -> Vec<u32> {
        let ids: HashSet<i64> = list.iter().filter(|e| e.change == want).map(|e| e.id).collect();
        inbox.iter().filter(|e| ids.contains(&e.id)).map(|e| e.uid).collect()
    };
    let read = last(&[Change::Read, Change::Unread]);
    imap.mark_seen(&uids(&read, Change::Read), true)?;
    imap.mark_seen(&uids(&read, Change::Unread), false)?;
    // Junk and the archive have mail to read too.
    let away: Vec<&&Edit> = read.iter().filter(|e| inbox.iter().all(|i| i.id != e.id)).collect();
    if !away.is_empty() {
        let mut left = away;
        for junk in [true, false] {
            if left.is_empty() {
                break;
            }
            let Ok(place) = (if junk { imap.junk() } else { imap.archive() }) else { continue };
            let there = imap.select(&place)?;
            let mut newest = None;
            let (mut yes, mut no, mut rest) = (Vec::new(), Vec::new(), Vec::new());
            for e in left {
                match imap.find(&e.key, there, &mut newest)? {
                    Some(uid) if e.change == Change::Read => yes.push(uid),
                    Some(uid) => no.push(uid),
                    None => rest.push(e),
                }
            }
            imap.mark_seen(&yes, true)?;
            imap.mark_seen(&no, false)?;
            left = rest;
        }
        imap.select("INBOX")?;
    }
    let moves: Vec<&Edit> = {
        let mut out: Vec<&Edit> = Vec::new();
        for e in changes.iter().filter(|e| e.change.moves()) {
            out.retain(|o| o.id != e.id);
            out.push(e);
        }
        out
    };
    for (change, place) in [(Change::Archive, 0), (Change::Trash, 1), (Change::Junk, 2)] {
        let going: Vec<&&Edit> = moves.iter().filter(|e| e.change == change).collect();
        if going.is_empty() {
            continue;
        }
        // Everything at Gmail is always in All Mail, so moving there only takes it out of the inbox.
        let to = folder(imap, place)?;
        let ids: HashSet<i64> = going.iter().map(|e| e.id).collect();
        let here: Vec<u32> = inbox.iter().filter(|e| ids.contains(&e.id)).map(|e| e.uid).collect();
        imap.shift(&here, &to)?;
        // One that wasn't in the inbox is in the archive, or in junk if it's being thrown away.
        let away: Vec<&&&Edit> = going.iter().filter(|e| place > 0 && inbox.iter().all(|i| i.id != e.id)).collect();
        if !away.is_empty() {
            let keys: Vec<&str> = away.iter().map(|e| e.key.as_str()).collect();
            let mut found = 0;
            if change == Change::Trash {
                let junk = imap.junk()?;
                found = carry(imap, &junk, &keys, &to)?;
            }
            if found < keys.len() {
                let archive = imap.archive()?;
                carry(imap, &archive, &keys, &to)?;
            }
            imap.select("INBOX")?;
        }
    }
    for (change, place) in [(Change::Unarchive, 0), (Change::Untrash, 1), (Change::Unjunk, 2)] {
        let back = moves.iter().filter(|e| e.change == change && inbox.iter().all(|i| i.id != e.id));
        let keys: Vec<&str> = back.map(|e| e.key.as_str()).collect();
        if !keys.is_empty() {
            let from = folder(imap, place)?;
            carry(imap, &from, &keys, "INBOX")?;
        }
    }
    Ok(())
}

fn folder<S: Read + Write>(imap: &mut Imap<S>, place: u8) -> imap::Result<String> {
    match place {
        0 => imap.archive(),
        1 => imap.trash(),
        _ => imap.junk(),
    }
}

/// Finds messages in a folder by their keys and moves them. Returns how many were there.
fn carry<S: Read + Write>(imap: &mut Imap<S>, from: &str, keys: &[&str], to: &str) -> imap::Result<usize> {
    let there = imap.select(from)?;
    let mut found = Vec::new();
    // What a search doesn't find is looked for among the newest, which are read once for all of them.
    let mut newest = if keys.len() > 5 { imap.newest(there)? } else { None };
    for key in keys {
        found.extend(imap.find(key, there, &mut newest)?);
    }
    // All Mail keeps everything, so mail comes back from there by being put in the inbox as well.
    if imap.kind == Kind::Google && to == "INBOX" && imap.archive()? == from {
        imap.copy_to(&found, to)?;
    } else {
        imap.shift(&found, to)?;
    }
    Ok(found.len())
}
