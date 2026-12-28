//! Keeps the mail here and the mail at Gmail the same.
//!
//! One thread holds the connection and does one thing at a time. The app never waits for it: a
//! change shows at once, is written down, and is sent when there is a connection.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use rune::AppHandle;

use crate::app::App;
use crate::imap::{self, Entry, Error, Imap};
use crate::message::{self, Parsed};
use crate::store::Change;

/// How often to look for new mail.
const EVERY: Duration = Duration::from_secs(60);
/// The most of one message to fetch. Text comes before attachments, so it's nearly always whole.
const MOST: usize = 400_000;
/// How many messages to fetch at a time, so the list fills in as they come.
const BATCH: usize = 15;

pub enum Job {
    /// Look for mail now.
    Check,
    Send(Vec<(i64, Change)>),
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
    Sent(Vec<(i64, Change)>),
    /// Finished looking.
    Done,
    /// Will try again by itself.
    Offline(String),
    /// Gmail won't sign in with this password.
    Denied,
}

/// Starts the thread. Dropping the sender ends it.
pub fn start(app: AppHandle<App>, email: String, password: String, known: HashSet<i64>) -> Sender<Job> {
    let (send, jobs) = channel();
    std::thread::spawn(move || {
        let tell = move |news| {
            app.update(move |app, tx| app.hear(news, tx));
        };
        run(&jobs, &tell, &known, || {
            let mut imap = imap::connect()?;
            imap.login(&email, &password)?;
            Ok(imap)
        });
    });
    send
}

/// Works until the app hangs up or the password is refused.
pub fn run<S: Read + Write>(
    jobs: &Receiver<Job>,
    tell: &dyn Fn(News),
    known: &HashSet<i64>,
    open: impl Fn() -> imap::Result<Imap<S>>,
) {
    let mut known = known.clone();
    let mut unsent: Vec<(i64, Change)> = Vec::new();
    loop {
        let mut session = match open() {
            Ok(imap) => imap,
            Err(Error::Refused(e)) if denied(&e) => return tell(News::Denied),
            Err(e) => {
                tell(News::Offline(e.to_string()));
                match gather(jobs, &mut unsent, Duration::from_secs(20)) {
                    Some(_) => continue,
                    None => return,
                }
            }
        };
        tell(News::Connected);
        loop {
            match round(&mut session, &mut unsent, &mut known, tell) {
                Ok(()) => tell(News::Done),
                Err(e) => {
                    tell(News::Offline(e.to_string()));
                    // A lost connection is worth reopening soon. A refusal will likely repeat.
                    let wait = if matches!(e, Error::Lost(_)) { 5 } else { 60 };
                    if gather(jobs, &mut unsent, Duration::from_secs(wait)).is_none() {
                        return;
                    }
                    break;
                }
            }
            if gather(jobs, &mut unsent, EVERY).is_none() {
                return;
            }
        }
    }
}

/// Whether a refusal to sign in is about the password, not a limit that will pass.
fn denied(why: &str) -> bool {
    ["AUTHENTICATIONFAILED", "ALERT", "Invalid", "password"].iter().any(|s| why.contains(s))
}

/// Waits for something to do, then takes everything that has piled up. `None` once the app is gone.
fn gather(jobs: &Receiver<Job>, unsent: &mut Vec<(i64, Change)>, wait: Duration) -> Option<()> {
    let mut take = |job| {
        if let Job::Send(changes) = job {
            unsent.extend(changes);
        }
    };
    match jobs.recv_timeout(wait) {
        Ok(job) => take(job),
        Err(RecvTimeoutError::Timeout) => return Some(()),
        Err(RecvTimeoutError::Disconnected) => return None,
    }
    // Keys held down make many small jobs. One command does them all.
    std::thread::sleep(Duration::from_millis(if cfg!(test) { 0 } else { 150 }));
    jobs.try_iter().for_each(take);
    Some(())
}

/// Sends what changed here, then fetches what changed there.
fn round<S: Read + Write>(
    imap: &mut Imap<S>,
    unsent: &mut Vec<(i64, Change)>,
    known: &mut HashSet<i64>,
    tell: &dyn Fn(News),
) -> imap::Result<()> {
    imap.select("INBOX")?;
    let mut entries = imap.entries()?;
    if !unsent.is_empty() {
        send(imap, unsent, &entries)?;
        tell(News::Sent(std::mem::take(unsent)));
        imap.select("INBOX")?;
        entries = imap.entries()?;
    }
    tell(News::Inbox(entries.clone()));
    let mut new: Vec<Entry> = entries.into_iter().filter(|e| !known.contains(&e.id)).collect();
    new.sort_by_key(|e| std::cmp::Reverse(e.uid));
    for batch in new.chunks(BATCH) {
        let uids: Vec<u32> = batch.iter().map(|e| e.uid).collect();
        let fetched = imap.fetch(&uids, MOST)?;
        let arrived: Vec<Arrived> = (fetched.into_iter())
            .filter_map(|f| {
                Some(Arrived {
                    entry: *batch.iter().find(|e| e.uid == f.uid)?,
                    received: f.received,
                    parsed: message::read(&f.raw).unwrap_or_default(),
                })
            })
            .collect();
        known.extend(arrived.iter().map(|a| a.entry.id));
        tell(News::Arrived(arrived));
    }
    Ok(())
}

/// Makes changes at Gmail. With several to one message, only the last of each kind counts.
fn send<S: Read + Write>(
    imap: &mut Imap<S>,
    changes: &[(i64, Change)],
    inbox: &[Entry],
) -> imap::Result<()> {
    let last = |want: &[Change]| -> Vec<(i64, Change)> {
        let mut out: Vec<(i64, Change)> = Vec::new();
        for (id, c) in changes.iter().filter(|(_, c)| want.contains(c)) {
            out.retain(|(o, _)| o != id);
            out.push((*id, *c));
        }
        out
    };
    let of = |list: &[(i64, Change)], want: Change| -> Vec<i64> {
        list.iter().filter(|(_, c)| *c == want).map(|(id, _)| *id).collect()
    };
    let uids = |ids: &[i64]| -> Vec<u32> {
        inbox.iter().filter(|e| ids.contains(&e.id)).map(|e| e.uid).collect()
    };
    let read = last(&[Change::Read, Change::Unread]);
    imap.mark_seen(&uids(&of(&read, Change::Read)), true)?;
    imap.mark_seen(&uids(&of(&read, Change::Unread)), false)?;

    let moves = last(&[Change::Archive, Change::Unarchive]);
    let archive = uids(&of(&moves, Change::Archive));
    let back: Vec<i64> = (of(&moves, Change::Unarchive).into_iter())
        .filter(|id| inbox.iter().all(|e| e.id != *id))
        .collect();
    if archive.is_empty() && back.is_empty() {
        return Ok(());
    }
    // Everything at Gmail is always in All Mail, so moving there only takes it out of the inbox.
    let all = imap.all_mail()?;
    imap.move_to(&archive, &all)?;
    if !back.is_empty() {
        imap.select(&all)?;
        let mut found = Vec::new();
        for id in back {
            found.extend(imap.find(id)?);
        }
        imap.copy_to(&found, "INBOX")?;
    }
    Ok(())
}
