//! Someone who hasn't been let in waits. With the strict gate that's anyone not on the allow list.
//! Without it, it's someone's first message. It stays in the inbox at the mail service, and only
//! Letters keeps it apart, so nothing is lost if it's never looked at.

use std::collections::HashSet;

use crate::app::{App, now};
use crate::store::Mail;

/// Someone who's written for the first time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caller {
    pub address: String,
    pub name: String,
    /// Their newest message, and how many there are.
    pub newest: Mail,
    pub messages: usize,
}

/// Words without capitals, punctuation or odd spacing, so a phrase is found however it's typed.
pub fn plainly(s: &str) -> String {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

impl App {
    /// When an account began to have a door. Mail from before that was let in without asking.
    fn door_since(&self, account: &str) -> i64 {
        let key = format!("door since {account}");
        self.store.setting(&key).and_then(|s| s.parse().ok()).unwrap_or_else(|| {
            let at = now();
            self.store.set_setting(&key, &at.to_string()).ok();
            at
        })
    }

    /// Works out whose mail is waiting to be let in.
    pub fn answer_door(&mut self) {
        self.held.clear();
        if !self.prefs.door {
            return;
        }
        let strict = self.prefs.strict;
        let since: std::collections::HashMap<String, i64> = self.accounts.iter().map(|a| (a.email.clone(), self.door_since(&a.email))).collect();
        // Until it's known who an account writes to, only first messages wait there.
        let learned: HashSet<String> = self.accounts.iter().filter(|a| strict && self.knows_sent(&a.email)).map(|a| a.email.clone()).collect();
        let met = self.store.met().unwrap_or_default();
        let sites: HashSet<&str> = met.iter().map(|a| crate::spam::domain(a)).filter(|d| !d.is_empty() && !crate::spam::is_free(&format!("x@{d}"))).collect();
        let (mut held, mut known, mut taught) = (HashSet::new(), HashSet::new(), Vec::new());
        let mine: std::collections::HashMap<String, HashSet<String>> = self.accounts.iter()
            .map(|a| (a.email.clone(), [a.email.clone(), a.login.clone()].into_iter().chain(self.aliases(&a.email)).map(|x| x.to_lowercase()).collect())).collect();
        let is_mine = |m: &crate::store::Mail| mine.get(&m.account).is_some_and(|own| if m.address.chars().any(char::is_uppercase) { own.contains(&m.address.to_lowercase()) } else { own.contains(&m.address) });
        let trusted: HashSet<String> = self.store.all_trusted().unwrap_or_default().into_iter().collect();
        let answered: HashSet<i64> = self.mail.iter().filter(|m| is_mine(m)).map(|m| m.thread).collect();
        let phrase = plainly(&self.store.setting("pass phrase").unwrap_or_default());
        let phrase = if phrase.chars().count() < 6 { String::new() } else { phrase };
        if phrase != self.phrase_was {
            // With another phrase, everyone waiting is looked at again.
            self.no_code.clear();
            self.phrase_was.clone_from(&phrase);
        }
        let mut checked = std::mem::take(&mut self.no_code);
        let mut alone = std::mem::take(&mut self.alone_mail);
        for m in &self.mail {
            let Some(from) = since.get(&m.account) else { continue };
            let strict = learned.contains(&m.account);
            if (!strict && m.received < *from) || known.contains(&m.address) || self.suspects.contains_key(&m.id) || is_mine(m) {
                continue;
            }
            match crate::gate::says(&self.lists_say, &m.address) {
                Some(true) => continue,
                Some(false) => {}
                None if trusted.contains(&m.address) => {
                    taught.push((m.address.clone(), "You wrote to them, or brought their mail back"));
                    known.insert(m.address.clone());
                    continue;
                }
                None if self.watched.contains(&m.address) || self.placed.contains_key(&m.address) || self.sorted.contains_key(&m.address) => {
                    taught.push((m.address.clone(), "You sorted their mail"));
                    known.insert(m.address.clone());
                    continue;
                }
                None => {}
            }
            if !strict && (met.contains(&m.address) || sites.contains(crate::spam::domain(&m.address)) || self.store.wrote_before(&m.address, *from)) {
                known.insert(m.address.clone());
                self.store.meet(&m.address).ok();
                continue;
            }
            // An invitation, a code that's wanted now and an answer to something here come straight in.
            if self.invites.contains_key(&m.id) || answered.contains(&m.thread) {
                continue;
            }
            // Most first messages answer nothing, and that doesn't change, so it's read once.
            if !alone.contains(&m.id) {
                let extra = self.store.extra(m.id);
                if extra.references.iter().any(|r| self.store.by_message(r).is_some()) {
                    continue;
                }
                if extra.references.is_empty() {
                    alone.insert(m.id);
                }
            }
            // Whoever says the pass phrase is let in, and stays on the list.
            if !phrase.is_empty() && !checked.contains(&m.id) && crate::gate::says(&self.lists_say, &m.address).is_none() {
                let body = self.store.body(m.id).ok().flatten().map(|(b, _)| b).unwrap_or_default();
                if plainly(&format!("{} {body}", m.subject)).contains(&phrase) {
                    taught.push((m.address.clone(), "They said your pass phrase"));
                    known.insert(m.address.clone());
                    continue;
                }
            }
            // What a message says doesn't change, so it's looked through once.
            if !checked.contains(&m.id) {
                let body = self.store.body(m.id).ok().flatten().map(|(b, _)| b).unwrap_or_default();
                if crate::codes::find(&m.subject, &body).is_some() {
                    continue;
                }
                checked.insert(m.id);
            }
            held.insert(m.id);
        }
        self.no_code = checked;
        self.alone_mail = alone;
        for (a, why) in taught {
            self.set_gate(&a, true, why);
        }
        self.held = held;
    }

    /// Who's at the door, newest first.
    pub fn callers(&self, of: Option<&str>) -> Vec<Caller> {
        let mut out: Vec<Caller> = Vec::new();
        if self.held.is_empty() {
            return out;
        }
        for m in self.mail.iter().filter(|m| self.held.contains(&m.id) && self.shows(of, &m.account)) {
            match out.iter_mut().find(|c| c.address == m.address) {
                Some(c) => c.messages += 1,
                None => out.push(Caller { address: m.address.clone(), name: m.name.clone(), newest: m.clone(), messages: 1 }),
            }
        }
        out
    }

    /// Opens a first message where it waits.
    pub fn open_caller(&mut self, id: i64, tx: &mut rune::Tx) {
        self.shelve(crate::app::Shelf::Door, tx);
        self.open_thread_of(id, tx);
    }

    /// Opens the conversation a message is in, where the list is now.
    pub fn open_thread_of(&mut self, id: i64, tx: &mut rune::Tx) {
        if let Some(t) = self.mail.iter().find(|m| m.id == id).map(|m| m.thread) {
            self.show(t, tx);
        }
    }

    /// Lets someone in, now and from now on.
    pub fn let_in(&mut self, address: &str) {
        let since = self.deed_mark();
        self.did_gate(&[address.into()]);
        self.did_as_one(since, &format!("Let in {address}"));
        self.store.meet(address).ok();
        self.set_gate(address, true, "You let them in");
        self.after_door();
        self.done("Let in. Their mail comes to the inbox from now on");
    }

    pub fn let_everyone_in(&mut self) {
        let all = self.callers(None);
        let since = self.deed_mark();
        self.did_gate(&all.iter().map(|c| c.address.clone()).collect::<Vec<_>>());
        self.did_as_one(since, "Let everyone in");
        for c in all {
            self.store.meet(&c.address).ok();
            self.set_gate(&c.address, true, "You let everyone in");
        }
        self.after_door();
        self.done("Everyone’s in");
    }

    /// Sends what someone wrote to junk, with whatever else they send.
    pub fn turn_away(&mut self, address: &str, tx: &mut rune::Tx) {
        let threads: Vec<i64> = self.mail.iter().filter(|m| m.address == address && self.held.contains(&m.id)).map(|m| m.thread).collect();
        let since = self.deed_mark();
        self.did_gate(&[address.into()]);
        self.set_gate(address, false, "You blocked them");
        self.report_spam(&threads, tx);
        self.did_as_one(since, &format!("Blocked {address}"));
        self.after_door();
        self.say_with("Blocked. Their mail goes to junk from now on", crate::app::Undo::Archive);
    }

    fn after_door(&mut self) {
        let open = self.open.filter(|_| self.shelf == crate::app::Shelf::Door);
        self.refresh();
        if self.held.is_empty() && self.shelf == crate::app::Shelf::Door {
            self.shelf = crate::app::Shelf::Inbox;
            self.list();
        }
        if open.is_some_and(|t| self.rows.iter().all(|r| r.thread != t)) {
            self.close_reader();
        }
    }
}
