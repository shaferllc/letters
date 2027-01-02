//! Clearing the inbox a sender at a time, with one key for each.

use rune::{Key, KeyEvent, Tx};

use crate::app::{App, Page, Undo, now};
use crate::rules::Rule;
use crate::store::{Change, Mail};
use crate::tabs::Tab;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pass {
    /// The one mailbox being cleared, or all of them.
    pub of: Option<String>,
    /// Whose mail to go through, and how far it has got.
    pub who: Vec<String>,
    pub at: usize,
    pub did: Vec<Did>,
    /// Whether the newest message is open to read.
    pub peek: bool,
}

/// What was done with one sender's mail, and what it takes to take it back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Did {
    pub what: &'static str,
    pub at: usize,
    pub messages: usize,
    /// The move, by its number in the activity.
    logged: Option<i64>,
    /// The accounts that got a rule.
    ruled: Vec<String>,
    settled: bool,
    /// What there was to take back before it.
    since: u64,
}

/// What can be done: the word for it, its name, its key, and what it means.
pub const WAYS: [(&str, &str, &str, &str); 8] = [
    ("keep", "Keep", "K", "Leave it all here"),
    ("archive", "Archive", "E", "Out of the inbox, still findable"),
    ("delete", "Delete", "D", "To the trash"),
    ("leave", "Unsubscribe", "U", "Stop it, and delete what’s here"),
    ("always", "Always Archive", "A", "This and everything they send from now on"),
    ("junk", "Junk", "!", "To junk, now and from now on"),
    ("settle", "Never Ask", "N", "Keep, and skip this sender next time"),
    ("open", "Read", "↩", "Open the newest"),
];

fn settled(app: &App) -> Vec<String> {
    app.store.setting("settled").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

impl App {
    /// Starts with whoever has the most mail, and leaves people for last.
    pub fn start_pass(&mut self, tx: &mut Tx) {
        self.pass_through(if self.page == Page::Today { self.today_of.clone() } else { self.only.clone() }, tx);
    }

    /// Clears one mailbox, or all of them.
    pub fn pass_through(&mut self, of: Option<String>, tx: &mut Tx) {
        let (skip, now) = (settled(self), now());
        let mut who: Vec<(String, usize, bool)> = Vec::new();
        for m in self.mail.iter().filter(|m| self.shows(of.as_deref(), &m.account) && !self.is_aside(m, now) && !skip.contains(&m.address) && !self.is_mine(&m.account, &m.address)) {
            let person = self.tab_of(m) != Tab::Rest;
            match who.iter_mut().find(|(a, ..)| *a == m.address) {
                Some(w) => {
                    w.1 += 1;
                    w.2 |= person;
                }
                None => who.push((m.address.clone(), 1, person)),
            }
        }
        who.sort_by_key(|(_, n, person)| (*person, std::cmp::Reverse(*n)));
        self.turn_to(Page::Pass, tx);
        self.stop_pointing();
        self.pass = Pass { of, who: who.into_iter().map(|(a, ..)| a).collect(), ..Pass::default() };
    }

    /// The mail being decided on, newest first. Nothing once it's over.
    pub fn pass_mail(&self) -> Vec<&Mail> {
        let Some(who) = self.pass.who.get(self.pass.at) else { return Vec::new() };
        let now = now();
        self.mail.iter().filter(|m| m.address == *who && self.shows(self.pass.of.as_deref(), &m.account) && !self.is_aside(m, now)).collect()
    }

    pub fn pass_can_leave(&self) -> bool {
        self.pass_mail().first().is_some_and(|m| self.leavable.contains(&m.id))
    }

    pub fn pass_does(&mut self, what: &'static str, tx: &mut Tx) {
        let mail: Vec<Mail> = self.pass_mail().into_iter().cloned().collect();
        let Some(newest) = mail.first().cloned() else { return };
        if what == "leave" && !self.leavable.contains(&newest.id) {
            return self.say("This sender doesn’t offer a way to unsubscribe");
        }
        if what == "open" {
            self.pass.peek ^= true;
            tx.scroll_to_instant("page", 0.0, 0.0);
            return;
        }
        let ids: Vec<i64> = mail.iter().map(|m| m.id).collect();
        let mut did = Did { what, at: self.pass.at, messages: ids.len(), logged: None, ruled: Vec::new(), settled: false, since: self.deed_mark() };
        let change = match what {
            "archive" | "always" => Some(Change::Archive),
            "leave" | "delete" => Some(Change::Trash),
            "junk" => Some(Change::Junk),
            _ => None,
        };
        if what == "always" {
            for m in &mail {
                if !self.is_ruled(&m.account, &m.address) && !did.ruled.contains(&m.account) {
                    self.store.set_rule(&Rule::from(&m.account, &m.address)).ok();
                    did.ruled.push(m.account.clone());
                }
            }
            self.rules = self.store.rules().unwrap_or_default();
        }
        if !did.ruled.is_empty() {
            let (who, accounts) = (newest.address.clone(), did.ruled.clone());
            self.did("A rule", move |s, _| {
                for r in s.rules.iter().filter(|r| r.is_plain() && r.address == who && accounts.contains(&r.account)) {
                    s.store.drop_rule(r.n).ok();
                }
                s.rules = s.store.rules().unwrap_or_default();
            });
        }
        if what == "junk" {
            self.learn(&ids, true, 1);
        }
        if what == "settle" {
            let was = self.store.setting("settled").unwrap_or_default();
            self.did_settings("Settled", vec![("settled", was)], |_, _| {});
            let mut all = settled(self);
            all.push(newest.address.clone());
            self.store.set_setting("settled", &serde_json::to_string(&all).unwrap_or_default()).ok();
            did.settled = true;
        }
        if let Some(change) = change {
            self.put(ids, change, "You");
            did.logged = self.undo.last().map(|s| s.logged);
        }
        if what == "leave" {
            self.leave_list(newest.id, tx);
        }
        self.did_as_one(did.since, &format!("Went through {}", newest.name));
        self.pass.did.push(did);
        self.refresh();
        self.pass_on();
    }

    /// Goes to the next sender who still has mail here.
    fn pass_on(&mut self) {
        self.pass.peek = false;
        self.pass.at += 1;
        while self.pass.at < self.pass.who.len() && self.pass_mail().is_empty() {
            self.pass.at += 1;
        }
    }

    /// Takes the last choice back, and asks again.
    pub fn pass_back(&mut self) {
        let Some(did) = self.pass.did.pop() else { return };
        self.forget_deeds(did.since);
        if let Some(n) = did.logged {
            self.activity = self.store.logged().unwrap_or_default();
            self.undo_logged(n);
        }
        let who = self.pass.who.get(did.at).cloned().unwrap_or_default();
        for r in self.rules.iter().filter(|r| r.is_plain() && r.address == who && did.ruled.contains(&r.account)) {
            self.store.drop_rule(r.n).ok();
        }
        self.rules = self.store.rules().unwrap_or_default();
        if did.settled {
            let left: Vec<String> = settled(self).into_iter().filter(|a| *a != who).collect();
            self.store.set_setting("settled", &serde_json::to_string(&left).unwrap_or_default()).ok();
        }
        self.pass.at = did.at;
        self.pass.peek = false;
        self.refresh();
        if did.what == "leave" {
            self.say_with("Its mail is back. The unsubscribe has already been asked for", Undo::Nothing);
        } else {
            self.notice = None;
        }
    }

    pub fn pass_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        let what = match &e.key {
            Key::Escape => {
                self.open_today(tx);
                return true;
            }
            Key::Backspace | Key::Delete => "delete",
            Key::Enter => "open",
            Key::Right => "keep",
            Key::Left => {
                self.pass_back();
                return true;
            }
            Key::Text(k) if k == "z" => {
                self.pass_back();
                return true;
            }
            Key::Text(k) => match WAYS.iter().find(|(_, _, key, _)| key.eq_ignore_ascii_case(k)) {
                Some((what, ..)) => what,
                None if k == "#" => "delete",
                None if k == " " => "keep",
                None => return false,
            },
            _ => return false,
        };
        self.pass_does(what, tx);
        true
    }

    /// What it came to, once it's over.
    pub fn pass_told(&self) -> String {
        let sum = |all: &[&str]| self.pass.did.iter().filter(|d| all.contains(&d.what)).map(|d| d.messages).sum::<usize>();
        let count = |what: &str| self.pass.did.iter().filter(|d| d.what == what).count();
        let mut out = Vec::new();
        for (n, word) in [(sum(&["archive", "leave", "always"]), "archived"), (sum(&["delete"]), "deleted"), (sum(&["junk"]), "junked")] {
            if n > 0 {
                out.push(format!("{n} {word}"));
            }
        }
        for (n, one) in [(count("leave"), "list unsubscribed"), (count("always"), "new rule")] {
            if n > 0 {
                out.push(if n == 1 { format!("1 {one}") } else if one == "new rule" { format!("{n} new rules") } else { format!("{n} lists unsubscribed") });
            }
        }
        if out.is_empty() { "Everything stayed where it was.".into() } else { format!("{}.", out.join(", ")) }
    }
}
