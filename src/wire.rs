//! What Letters is saying to the mail servers, as it happens. It's kept in memory only, and
//! never holds a password.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

const MOST: usize = 600;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub n: u64,
    pub account: String,
    /// What it's for, in words, and the command itself.
    pub what: String,
    pub line: String,
    /// Milliseconds since 1970.
    pub at: i64,
    /// How long it took and what the server said, once it's over.
    pub done: Option<Done>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Done {
    pub took: i64,
    pub ok: bool,
    pub said: String,
}

thread_local! {
    static MINE: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// Says which account the rest of this thread speaks for.
pub fn speak_for(account: &str) {
    MINE.with(|m| *m.borrow_mut() = account.into());
}

/// `begin`, for the account this thread speaks for.
pub fn step(what: &str, line: &str) -> Step {
    begin(&MINE.with(|m| m.borrow().clone()), what, line)
}

static LOG: Mutex<VecDeque<Event>> = Mutex::new(VecDeque::new());
static LAST: AtomicU64 = AtomicU64::new(0);
/// Goes up with each change, so a window knows when to draw again.
static TURN: AtomicU64 = AtomicU64::new(0);

fn log() -> MutexGuard<'static, VecDeque<Event>> {
    LOG.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn clock() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn short(s: &str, most: usize) -> String {
    let s: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    if s.chars().count() <= most { s.trim().into() } else { s.chars().take(most).collect::<String>().trim().to_string() + "…" }
}

/// Notes that something began. Dropping what's returned without ending it means it was cut off.
pub fn begin(account: &str, what: &str, line: &str) -> Step {
    let n = LAST.fetch_add(1, Ordering::Relaxed) + 1;
    let mut log = log();
    if log.len() >= MOST {
        log.pop_front();
    }
    log.push_back(Event { n, account: account.into(), what: what.into(), line: short(line, 220), at: clock(), done: None });
    TURN.fetch_add(1, Ordering::Relaxed);
    Step { n, open: true }
}

pub struct Step {
    n: u64,
    open: bool,
}

impl Step {
    pub fn end(mut self, ok: bool, said: &str) {
        self.close(ok, said);
    }

    fn close(&mut self, ok: bool, said: &str) {
        self.open = false;
        if let Some(e) = log().iter_mut().rev().find(|e| e.n == self.n) {
            e.done = Some(Done { took: clock() - e.at, ok, said: short(said, 200) });
        }
        TURN.fetch_add(1, Ordering::Relaxed);
    }
}

impl Drop for Step {
    fn drop(&mut self) {
        if self.open {
            self.close(false, "The connection was lost");
        }
    }
}

pub fn turn() -> u64 {
    TURN.load(Ordering::Relaxed)
}

/// Everything noted, newest first.
pub fn all() -> Vec<Event> {
    log().iter().rev().cloned().collect()
}

/// What an account is in the middle of.
#[cfg(test)]
fn now(account: &str) -> Option<Event> {
    log().iter().rev().find(|e| e.account == account && e.done.is_none()).cloned()
}

/// An IMAP command in words, and as it may be shown.
pub fn told(command: &str) -> (String, String) {
    let command = command.trim();
    let mut words = command.split_whitespace();
    let mut first = words.next().unwrap_or_default().to_uppercase();
    if first == "LOGIN" || first == "AUTHENTICATE" {
        return ("Signing in".into(), format!("{first} ••••••"));
    }
    if first == "UID" {
        first = words.next().unwrap_or_default().to_uppercase();
    }
    let folder = || command.rsplit('"').nth(1).unwrap_or("another folder").to_string();
    // One uid, or several with commas and colons between them.
    let count = |set: &str| -> usize {
        set.split(',').map(|r| match r.split_once(':') {
            Some((a, b)) => match (a.parse::<usize>(), b.parse::<usize>()) {
                (Ok(a), Ok(b)) => b.abs_diff(a) + 1,
                _ => 0,
            },
            None => 1,
        }).sum()
    };
    let some = |n: usize| crate::app::plural(n, "message");
    let set = words.next().unwrap_or_default().to_string();
    let what = match first.as_str() {
        "SELECT" => format!("Opening {}", folder()),
        "LIST" => "Listing folders".into(),
        "CAPABILITY" => "Asking what the server can do".into(),
        "FETCH" if command.contains("BODY.PEEK[HEADER]") => "Getting headers".into(),
        "FETCH" if command.contains("BODY.PEEK[]") => format!("Getting {}", some(count(&set))),
        "FETCH" if command.contains("HEADER.FIELDS") => format!("Identifying {}", some(count(&set))),
        "FETCH" => "Checking for changes".into(),
        "SEARCH" => "Searching".into(),
        "MOVE" => format!("Moving {} to {}", some(count(&set)), folder()),
        "COPY" => format!("Copying {} to {}", some(count(&set)), folder()),
        "STORE" if command.contains("Seen") => format!("Marking {} {}", some(count(&set)), if command.contains("+FLAGS") { "read" } else { "unread" }),
        "STORE" => format!("Clearing {}", some(count(&set))),
        "EXPUNGE" => "Finishing a move".into(),
        "APPEND" => "Filing a sent message".into(),
        "CREATE" => "Making a folder".into(),
        "IDLE" => "Waiting for new mail".into(),
        _ => first,
    };
    (what, command.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_told_in_words_without_passwords() {
        let (what, line) = told("LOGIN \"tom\" \"secret\"");
        assert!(what == "Signing in" && !line.contains("secret") && !line.contains("tom"));
        assert_eq!(told("UID MOVE 4,7:9 \"Archive\"").0, "Moving 4 messages to Archive");
        assert_eq!(told("UID STORE 4 +FLAGS.SILENT (\\Seen)").0, "Marking 1 message read");
        let step = begin("wire@test", "Trying", "X");
        assert_eq!(now("wire@test").unwrap().what, "Trying");
        drop(step);
        assert!(now("wire@test").is_none() && !all().iter().find(|e| e.account == "wire@test").unwrap().done.as_ref().unwrap().ok);
    }
}
