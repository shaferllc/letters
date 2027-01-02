//! Accounts that stay out of sight until Touch ID or the Mac's password. Their mail still comes, and
//! rules still run, but nothing shows it, tells of it, finds it, or hands it to Claude or an agent.

use std::collections::HashSet;

use rune::Tx;

use crate::app::{Account, App, plural};

/// How long Letters can be in the background before they're put away again, in seconds.
const AWAY: i64 = 300;

#[derive(Default)]
pub struct Shut {
    pub hidden: HashSet<String>,
    /// Whether someone has shown who they are since.
    pub open: bool,
    /// When Letters went to the background.
    away: Option<i64>,
}

impl App {
    pub fn read_shut(&mut self) {
        self.shut.hidden = self.store.setting("hidden accounts").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        self.shut.open = false;
        self.tell_shut();
    }

    /// Has the database leave them out.
    pub fn tell_shut(&self) {
        let out: Vec<&String> = if self.shut.open { Vec::new() } else { self.shut.hidden.iter().collect() };
        self.store.shut(&out).ok();
    }

    pub fn is_shut(&self, account: &str) -> bool {
        !self.shut.open && self.shut.hidden.contains(account)
    }

    /// The accounts that can be seen now.
    pub fn in_sight(&self) -> impl Iterator<Item = &Account> {
        self.accounts.iter().filter(|a| !self.is_shut(&a.email))
    }

    /// Reads everything again, with nothing left on screen from an account that isn't there now.
    fn after_shut(&mut self, tx: &mut Tx) {
        self.tell_shut();
        self.save_writing();
        if self.writing.as_ref().is_some_and(|w| self.is_shut(&w.draft.from)) {
            self.stop_writing(tx);
        }
        if self.only.clone().is_some_and(|o| self.is_shut(&o)) {
            self.only = None;
        }
        if self.today_of.clone().is_some_and(|o| self.is_shut(&o)) {
            self.today_of = None;
        }
        self.undo.clear();
        self.deeds.clear();
        self.kin = None;
        self.search.clear();
        self.drafts = self.store.drafts().unwrap_or_default();
        self.close_reader();
        self.unpick();
        self.refresh();
        // The other pages may be showing its mail.
        if self.page != crate::app::Page::Read {
            self.command("today", tx);
        }
        if self.prefs.spotlight {
            self.use_spotlight(true, tx);
        }
    }

    pub fn hide_account(&mut self, email: &str, tx: &mut Tx) {
        if self.accounts.iter().filter(|a| !self.shut.hidden.contains(&a.email)).count() < 2 && !self.shut.hidden.contains(email) {
            return self.say("Keep at least one account in sight");
        }
        self.shut.hidden.insert(email.into());
        self.keep_shut();
        self.shut.open = false;
        self.after_shut(tx);
        self.say(&format!("{email} is hidden. View, Show Hidden Accounts brings it back"));
    }

    /// Only offered once it's in sight, so whoever does this has shown who they are.
    pub fn stop_hiding(&mut self, email: &str) {
        if self.is_shut(email) {
            return;
        }
        self.shut.hidden.remove(email);
        self.keep_shut();
        self.say(&format!("{email} always shows now"));
    }

    fn keep_shut(&self) {
        self.store.set_setting("hidden accounts", &serde_json::to_string(&self.shut.hidden).unwrap_or_default()).ok();
    }

    /// Shows them after Touch ID, or puts them away.
    pub fn turn_shut(&mut self, tx: &mut Tx) {
        if self.shut.hidden.is_empty() {
            return self.say("No account is hidden. Right-click one to hide it");
        }
        if self.shut.open {
            return self.put_away(tx);
        }
        let Some(handle) = self.handle.clone().filter(|_| !self.lock.asking) else { return };
        self.lock.asking = true;
        std::thread::spawn(move || {
            let yes = crate::lock::ask();
            handle.update(move |app: &mut Self, tx| {
                app.lock.asking = false;
                if yes {
                    app.show_shut(tx);
                } else {
                    app.say("That wasn’t confirmed, so they stay hidden");
                }
            });
        });
    }

    pub fn show_shut(&mut self, tx: &mut Tx) {
        self.shut.open = true;
        self.after_shut(tx);
        self.say(&format!("Showing {}", plural(self.shut.hidden.len(), "hidden account")));
    }

    pub fn put_away(&mut self, tx: &mut Tx) {
        if self.shut.open && !self.shut.hidden.is_empty() {
            self.shut.open = false;
            self.after_shut(tx);
        }
    }

    /// Follows Letters going to the background and coming back.
    pub fn shut_after(&mut self, front: bool, at: i64, tx: &mut Tx) {
        if !front {
            self.shut.away.get_or_insert(at);
        } else if self.shut.away.take().is_some_and(|since| at - since >= AWAY) {
            self.put_away(tx);
        }
    }
}
