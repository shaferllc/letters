//! Each account's own junk folder, and moving junk there without being asked.

use std::collections::HashSet;

use rune::Tx;

use crate::app::{App, Shelf, now, plural};
use crate::store::{Change, Store};
use crate::sync::Job;

/// Seconds between looks at the junk folders.
pub const LOOK: i64 = 900;
/// How sure the filter has to be to move something by itself.
pub const SURE: f64 = 8.0;
/// Who moved it, in the activity.
pub const FILTER: &str = "Junk filter";

/// The senders whose mail someone has called junk.
pub fn blocked(store: &Store) -> HashSet<String> {
    store.setting("junked").and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
}

pub fn set_blocked(store: &Store, address: &str, on: bool) {
    let mut all = blocked(store);
    let changed = if on { all.insert(address.into()) } else { all.remove(address) };
    if changed {
        store.set_setting("junked", &serde_json::to_string(&all).unwrap_or_default()).ok();
    }
}

impl App {
    /// Whether a message is in its account's junk folder.
    pub fn in_junk(&self, id: i64) -> bool {
        self.junk.iter().any(|m| m.id == id)
    }

    pub fn open_junk(&mut self, tx: &mut Tx) {
        self.look_in_junk();
        self.shelve(Shelf::Junk, tx);
    }

    /// Lists one account's junk, or every one's.
    pub fn junk_of(&mut self, account: Option<String>, tx: &mut Tx) {
        self.only = account;
        self.filter(None, tx);
    }

    pub fn look_in_junk(&mut self) {
        for a in &self.accounts {
            a.tell(Job::Junk);
        }
    }

    /// Looks in an account's junk folder again if it's been a while.
    pub fn junk_if_due(&mut self, email: &str, now: i64) {
        let last = self.junk_at.entry(email.into()).or_insert(0);
        if now - *last >= LOOK {
            *last = now;
            if let Some(a) = self.accounts.iter().find(|a| a.email == email) {
                a.tell(Job::Junk);
            }
        }
    }

    /// Moves messages to junk on the filter's word alone.
    pub fn auto_junk(&mut self, ids: &[i64]) {
        let ids: Vec<i64> = ids.iter().copied().filter(|i| !self.mail.iter().any(|m| m.id == *i && self.pins.contains(&m.thread))).collect();
        let ids = ids.as_slice();
        if ids.is_empty() {
            return;
        }
        self.change(ids, Change::Junk);
        self.store.log(now(), FILTER, Change::Junk, ids).ok();
        self.refresh();
    }

    /// Moves everything waiting as suspected, if that's how someone wants it.
    pub fn sweep_suspects(&mut self) {
        if self.prefs.junk == "all" {
            let ids: Vec<i64> = self.mail.iter().filter(|m| self.suspects.contains_key(&m.id) && self.open != Some(m.thread)).map(|m| m.id).collect();
            self.auto_junk(&ids);
        }
    }

    /// Moves everything listed in Junk to the trash, where the mail service keeps it a while.
    /// How many messages are in junk in the accounts on screen, listed or not.
    pub fn all_junk(&self) -> usize {
        self.accounts.iter().filter(|a| self.shows(self.only.as_deref(), &a.email)).map(|a| {
            let here = self.junk.iter().filter(|m| m.account == a.email).count();
            here.max(self.junk_all.get(&a.email).copied().unwrap_or(0))
        }).sum()
    }

    /// Asks first when there's more than what's listed, then empties the folders themselves.
    pub fn ask_to_empty(&mut self, tx: &mut Tx) {
        let (all, listed) = (self.all_junk(), self.rows.iter().map(|r| r.count).sum::<usize>());
        if all <= listed || self.is_narrowed_junk() {
            return self.empty_junk(tx);
        }
        let menu = rune::PopupMenu::new()
            .item(rune::PopupItem::new("all", format!("Empty Junk ({all} messages)")))
            .item(rune::PopupItem::new("listed", format!("Delete Only What’s Listed ({listed})")));
        tx.popup_menu(menu, "empty-junk", |s: &mut App, picked, tx| match picked {
            Some("all") => s.empty_all_junk(tx),
            Some(_) => s.empty_junk(tx),
            None => {}
        });
    }

    /// Keeps the total right between looks at the folder.
    fn left_junk(&mut self, ids: &[i64]) {
        for m in self.junk.iter().filter(|m| ids.contains(&m.id)) {
            if let Some(n) = self.junk_all.get_mut(&m.account) {
                *n = n.saturating_sub(1);
            }
        }
    }

    fn is_narrowed_junk(&self) -> bool {
        !self.listed.trim().is_empty() || self.sender.is_some() || self.sort.is_some() || self.mess.is_some()
    }

    /// Has each service move its whole junk folder to its trash.
    pub fn empty_all_junk(&mut self, tx: &mut Tx) {
        let n = self.all_junk();
        self.empty_junk(tx);
        let which: Vec<String> = self.accounts.iter().filter(|a| self.shows(self.only.as_deref(), &a.email)).map(|a| a.email.clone()).collect();
        for a in self.accounts.iter().filter(|a| which.contains(&a.email)) {
            a.tell(Job::EmptyJunk);
            self.junk_all.remove(&a.email);
        }
        self.say(&format!("Moving {} to the trash…", plural(n, "junk message")));
    }

    pub fn empty_junk(&mut self, tx: &mut Tx) {
        let all: Vec<i64> = self.rows.iter().map(|r| r.thread).collect();
        self.trash_junk(&all, tx);
    }

    pub fn trash_junk(&mut self, threads: &[i64], tx: &mut Tx) {
        let ids: Vec<i64> = self.junk.iter().filter(|m| threads.contains(&m.thread)).map(|m| m.id).collect();
        if ids.is_empty() {
            return;
        }
        let next = self.open.filter(|t| threads.contains(t)).and_then(|_| self.after(threads));
        self.left_junk(&ids);
        self.change(&ids, Change::Trash);
        self.refresh();
        self.say(&format!("Moved {} to the trash", plural(ids.len(), "junk message")));
        if let Some(next) = next.filter(|_| self.prefs.after == "next") {
            self.show(next, tx);
        }
    }

    /// Puts back in Junk what was just taken out of it, and stops trusting who sent it.
    pub fn unfree(&mut self, tx: &mut Tx) {
        self.notice = None;
        let threads = std::mem::take(&mut self.freed);
        let who: std::collections::HashSet<String> = self.mail.iter().filter(|m| threads.contains(&m.thread)).map(|m| m.address.clone()).collect();
        for a in &who {
            self.store.trust(a, false).ok();
        }
        let shelf = self.shelf;
        self.shelf = crate::app::Shelf::Inbox;
        self.report_spam(&threads, tx);
        self.shelf = shelf;
        self.refresh();
        self.say("Back in Junk");
    }

    /// Puts conversations from junk in the inbox. Their senders are trusted from then on.
    pub fn rescue(&mut self, threads: &[i64]) {
        let ids: Vec<i64> = self.junk.iter().filter(|m| threads.contains(&m.thread)).map(|m| m.id).collect();
        let mine = self.store.logged().unwrap_or_default();
        for m in self.junk.iter().filter(|m| ids.contains(&m.id)).cloned().collect::<Vec<_>>() {
            let by = if mine.iter().any(|l| l.who == FILTER && l.ids.contains(&m.id)) { FILTER } else { "The mail service" };
            self.missed("not junk", &m, by, "inbox");
        }
        self.learn(&ids, false, 1);
        self.store.spare(&ids).ok();
        self.left_junk(&ids);
        self.change(&ids, Change::Unjunk);
        self.close_reader();
        self.refresh();
        self.unpick();
        self.freed = threads.to_vec();
        self.say_with(if threads.len() == 1 { "Moved to the inbox. Its sender won’t be junked again" } else { "Moved to the inbox. Their senders won’t be junked again" }, crate::app::Undo::Freed);
    }
}
