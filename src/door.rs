//! Someone's first message waits to be let in. It stays in the inbox at the mail service, and only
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
        let since: std::collections::HashMap<String, i64> = self.accounts.iter().map(|a| (a.email.clone(), self.door_since(&a.email))).collect();
        let met = self.store.met().unwrap_or_default();
        let sites: HashSet<&str> = met.iter().map(|a| crate::spam::domain(a)).filter(|d| !d.is_empty() && !crate::spam::is_free(&format!("x@{d}"))).collect();
        let (mut held, mut known) = (HashSet::new(), HashSet::new());
        for m in &self.mail {
            let Some(from) = since.get(&m.account).filter(|s| m.received >= **s) else { continue };
            if met.contains(&m.address) || known.contains(&m.address) || self.suspects.contains_key(&m.id) || self.is_mine(&m.account, &m.address) {
                continue;
            }
            if self.store.is_trusted(&m.address)
                || self.watched.contains(&m.address)
                || self.placed.contains_key(&m.address)
                || sites.contains(crate::spam::domain(&m.address))
                || self.store.wrote_before(&m.address, *from)
            {
                known.insert(m.address.clone());
                continue;
            }
            // An invitation, a code that's wanted now and an answer to something here come straight in.
            if self.invites.contains_key(&m.id) || self.mail.iter().any(|x| x.thread == m.thread && self.is_mine(&x.account, &x.address)) {
                continue;
            }
            let extra = self.store.extra(m.id);
            if extra.references.iter().any(|r| self.store.by_message(r).is_some()) {
                continue;
            }
            let body = self.store.body(m.id).ok().flatten().map(|(b, _)| b).unwrap_or_default();
            if crate::codes::find(&m.subject, &body).is_none() {
                held.insert(m.id);
            }
        }
        for a in &known {
            self.store.meet(a).ok();
        }
        self.held = held;
    }

    /// Who's at the door, newest first.
    pub fn callers(&self, of: Option<&str>) -> Vec<Caller> {
        let mut out: Vec<Caller> = Vec::new();
        for m in self.mail.iter().filter(|m| self.held.contains(&m.id) && of.is_none_or(|o| o == m.account)) {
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
        self.store.meet(address).ok();
        self.after_door();
        self.say("Let in. Their mail comes to the inbox from now on");
    }

    pub fn let_everyone_in(&mut self) {
        for c in self.callers(None) {
            self.store.meet(&c.address).ok();
        }
        self.after_door();
        self.say("Everyone’s in");
    }

    /// Sends what someone wrote to junk, with whatever else they send.
    pub fn turn_away(&mut self, address: &str, tx: &mut rune::Tx) {
        let threads: Vec<i64> = self.mail.iter().filter(|m| m.address == address && self.held.contains(&m.id)).map(|m| m.thread).collect();
        self.report_spam(&threads, tx);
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
