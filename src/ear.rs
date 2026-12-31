//! Writing down what's said, on this Mac: into a message, or into the box that finds anything.
//! The helper does the listening, with macOS's own recognition. No sound or word leaves this Mac.

use std::io::BufRead;
use std::process::{Child, Command, Stdio};

use rune::{El, TextEdit, Tx, el, row, text};

use crate::app::{App, Page};
use crate::theme::{Theme, font};

/// Where the words go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    Message,
    Bar,
}

pub struct Ear {
    child: Option<Child>,
    n: u64,
    pub to: To,
    /// What was already written, on each side of the words.
    before: String,
    after: String,
    /// What Letters last put there. Anything else means someone typed.
    put: String,
}

impl Ear {
    #[cfg(test)]
    pub fn number(&self) -> u64 {
        self.n
    }
}

impl Drop for Ear {
    fn drop(&mut self) {
        // It ends by itself once nobody is at the other end.
        if let Some(mut c) = self.child.take() {
            drop(c.stdin.take());
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(2));
                c.kill().ok();
                c.wait().ok();
            });
        }
    }
}

/// What someone asked for out loud.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    Command(&'static str),
    Search(String),
    Write(String),
    Ask(String),
    /// Something to pick from the list.
    Look(String),
}

/// What may be done just by saying it. Nothing here sends or deletes, and each can be undone.
const ALOUD: [(&str, &str); 22] = [
    ("archive", "archive"), ("archive this", "archive"), ("archive it", "archive"), ("reply", "reply"), ("reply all", "reply-all"), ("forward", "forward"), ("forward this", "forward"),
    ("read aloud", "aloud"), ("read it to me", "aloud"), ("read this to me", "aloud"), ("sum it up", "gist"), ("sum this up", "gist"), ("check for mail", "check"), ("check my mail", "check"),
    ("undo", "undo-archive"), ("undo that", "undo-archive"), ("new message", "write"), ("write a message", "write"), ("write an email", "write"), ("pin this", "pin"), ("mute this", "mute"), ("set this aside", "aside"),
];
const ASKS: [&str; 22] = ["who", "what", "when", "where", "why", "how", "which", "did", "does", "do", "is", "are", "was", "were", "has", "have", "can", "should", "whats", "whens", "am", "will"];
/// Pages and places, by the words people use for them.
const PLACES: [(&str, &str); 15] = [
    ("today", "today"), ("feeds", "feeds"), ("inbox", "inbox"), ("people", "folk"), ("calendar", "agenda"), ("projects page", "projects"), ("files", "files"), ("trips", "trips"), ("money", "money"), ("developer", "dev"),
    ("projects", "projects"), ("settings", "settings"), ("help", "help"), ("drafts", "drafts"), ("subscriptions", "subs"),
];

pub fn meant(said: &str) -> Said {
    let plain = |s: &str| s.trim().trim_matches(|c: char| c.is_ascii_punctuation() || c.is_whitespace()).to_string();
    let mut words = plain(said);
    for start in ["hey letters", "letters", "please", "can you", "could you"] {
        if let Some(head) = words.get(..start.len()) && head.eq_ignore_ascii_case(start) && words[start.len()..].starts_with([' ', ',']) {
            words = plain(&words[start.len()..]);
        }
    }
    let low = words.to_lowercase();
    if let Some((_, id)) = ALOUD.iter().find(|(w, _)| *w == low) {
        return Said::Command(id);
    }
    let after = |starts: &[&str]| starts.iter().find(|s| low.starts_with(**s)).and_then(|s| words.get(s.len()..)).map(plain).filter(|s| !s.is_empty());
    if let Some(place) = after(&["open ", "go to ", "show me ", "show "]) {
        let p = place.to_lowercase();
        let p = p.strip_prefix("the ").or(p.strip_prefix("my ")).unwrap_or(&p);
        return PLACES.iter().find(|(w, _)| *w == p).map_or(Said::Look(place), |(_, id)| Said::Command(id));
    }
    if let Some(what) = after(&["search for ", "search ", "find me ", "find ", "look for "]) {
        return Said::Search(what);
    }
    if let Some(who) = after(&["write to ", "email ", "write ", "send an email to ", "new message to "]) {
        return Said::Write(who);
    }
    let first: String = low.split(' ').next().unwrap_or_default().chars().filter(char::is_ascii_alphanumeric).collect();
    if ASKS.contains(&first.as_str()) || low.starts_with("remember ") { Said::Ask(words) } else { Said::Look(words) }
}

impl App {
    pub fn is_heard(&self, to: To) -> bool {
        self.ear.as_ref().is_some_and(|e| e.to == to)
    }

    /// Starts writing what's said into the message, or stops.
    pub fn dictate(&mut self) {
        if self.is_heard(To::Message) {
            self.ear = None;
            return self.say("Stopped listening");
        }
        let Some(w) = self.writing.as_ref().filter(|_| self.page == Page::Write) else { return self.say("Start a message first, then dictate it") };
        let all = w.body.text.to_string();
        let at = all.floor_char_boundary(w.body.focus.min(all.len()));
        let (before, after) = (all[..at].to_string(), all[at..].to_string());
        self.listen(To::Message, before, after);
    }

    /// Opens the box that finds anything, and fills it with what's said.
    pub fn talk(&mut self, tx: &mut Tx) {
        if self.is_heard(To::Bar) {
            self.ear = None;
            return self.close_bar(tx);
        }
        self.open_bar(tx);
        self.listen(To::Bar, String::new(), String::new());
    }

    fn listen(&mut self, to: To, before: String, after: String) {
        static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let n = LAST.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let put = format!("{before}{after}");
        self.ear = Some(Ear { child: None, n, to, before, after, put });
        if cfg!(test) {
            return;
        }
        let started = crate::web::helper().zip(self.handle.clone()).and_then(|(h, handle)| {
            let pause = if to == To::Bar { "1.5" } else { "0" };
            Some((Command::new(h).args(["listen", pause]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?, handle))
        });
        let Some((mut child, handle)) = started else {
            self.ear = None;
            return self.say("Letters can’t listen here");
        };
        let out = child.stdout.take();
        let id = child.id();
        if let Some(e) = &mut self.ear {
            e.child = Some(child);
        }
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(out?).lines().map_while(Result::ok) {
                let Ok(said) = serde_json::from_str::<String>(&line) else { continue };
                handle.update(move |s: &mut App, _| s.heard(n, &said));
            }
            handle.update(move |s: &mut App, tx| {
                // Its answer is looked at once it has gone.
                let Some(e) = s.ear.as_mut().filter(|e| e.n == n && e.child.as_ref().is_some_and(|c| c.id() == id)) else { return };
                let code = e.child.take().and_then(|mut c| c.wait().ok()).and_then(|c| c.code());
                s.done_listening(code, tx);
            });
            Some(())
        });
    }

    /// Puts what's been said so far where it goes.
    pub fn heard(&mut self, n: u64, said: &str) {
        let Some(e) = self.ear.as_mut().filter(|e| e.n == n) else { return };
        let at = match e.to {
            To::Message => self.writing.as_mut().map(|w| &mut w.body),
            To::Bar => self.bar.as_mut(),
        };
        let Some(at) = at.filter(|a| *a.text == *e.put) else {
            // Closed, or being typed in, so the person has it from here.
            self.ear = None;
            return;
        };
        let gap = |a: &str, b: &str| if a.is_empty() || b.is_empty() || a.ends_with(char::is_whitespace) || b.starts_with(char::is_whitespace) { "" } else { " " };
        let start = format!("{}{}{said}", e.before, gap(&e.before, said));
        let caret = start.len();
        e.put = format!("{start}{}{}", gap(said, &e.after), e.after);
        *at = TextEdit::new(e.put.clone());
        at.set_selection(caret, caret);
        self.bar_at = 0;
    }

    pub fn done_listening(&mut self, code: Option<i32>, tx: &mut Tx) {
        let Some(e) = self.ear.take() else { return };
        match code {
            Some(7) => return self.say("Letters may not listen yet. Turn on Microphone and Speech Recognition for it in System Settings, Privacy & Security"),
            Some(0) => {}
            _ => return self.say("This Mac couldn’t listen. Turning on Dictation in System Settings, Keyboard may help"),
        }
        if e.to == To::Bar && let Some(said) = self.bar.as_ref().map(|b| b.text.trim().to_string()) {
            if said.is_empty() {
                return self.close_bar(tx);
            }
            self.do_said(&said, tx);
        }
    }

    pub fn do_said(&mut self, said: &str, tx: &mut Tx) {
        match meant(said) {
            Said::Command(id) => {
                self.close_bar(tx);
                if self.can(id) { self.command(id, tx) } else { self.say("Open a conversation first") }
            }
            Said::Search(q) => {
                self.close_bar(tx);
                self.search = TextEdit::new(q);
                self.search_everywhere();
            }
            Said::Ask(q) => {
                self.close_bar(tx);
                self.ask_page(&q, tx);
            }
            Said::Write(who) => {
                let low = who.to_lowercase();
                let fits = |n: &str| low.split(' ').all(|w| n.to_lowercase().split(' ').any(|x| x == w));
                let mut found = self.contacts.iter().filter(|(n, a)| fits(n) || *a == low);
                // Two people by that name are for someone to pick from.
                match (found.next().cloned(), found.next()) {
                    (Some((n, a)), None) => {
                        self.close_bar(tx);
                        self.write_to(&n, &a, tx);
                    }
                    _ => self.bar = Some(TextEdit::new(who)),
                }
            }
            Said::Look(words) => self.bar = Some(TextEdit::new(words)),
        }
    }
}

/// Says that it's listening, with a way to stop.
pub fn sign(t: &Theme) -> El {
    row().key("listening").role("status").label("Listening").h(24.0).px(9.0).gap(7.0).items_center().radius(12.0).fill(t.danger.alpha(0.12))
        .child(el().size(7.0, 7.0).radius(4.0).fill(t.danger))
        .child(text("Listening").font(font(12.0, 600.0)).color(t.text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_said_is_understood_and_nothing_sends_or_deletes() {
        assert_eq!(meant("Archive this."), Said::Command("archive"));
        assert_eq!(meant("Please go to my calendar."), Said::Command("agenda"));
        assert_eq!(meant("Search for the fence quote."), Said::Search("the fence quote".into()));
        assert_eq!(meant("Email Dana Whitlock."), Said::Write("Dana Whitlock".into()));
        assert_eq!(meant("When’s the vet visit?"), Said::Ask("When’s the vet visit".into()));
        assert_eq!(meant("Letters, when does Dana arrive?"), Said::Ask("when does Dana arrive".into()));
        for no in ["Send", "Send it", "Delete everything", "Delete this", "Block them", "Unsubscribe"] {
            assert!(matches!(meant(no), Said::Look(_)), "{no}");
        }
        assert!(ALOUD.iter().chain(&PLACES).all(|(_, id)| !["send", "send-later", "delete", "gone-all", "spam", "unsubscribe", "archive-all"].contains(id)));
        assert_eq!(meant(""), Said::Look(String::new()));
    }
}
