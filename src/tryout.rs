//! Trying what's new, from What's New: it opens the thing itself, or a message it works on.

use rune::Tx;

use crate::app::App;
use crate::store::Mail;

/// What can be tried on a message, with the help topic to show when no message suits.
const ON_MAIL: [(&str, &str); 9] = [
    ("wheel", "The wheel"), ("clean", "Reader view"), ("note", "Notes to yourself"), ("call", "Call a conversation something else"), ("aloud", "Read a message aloud"),
    ("beside", "Two conversations side by side"), ("together", "Read several on one page"), ("translate", "Translate a message"), ("timeline", "See a long conversation at a glance"),
];
/// What only opens a page.
#[cfg(test)]
const PAGES: [&str; 34] = ["feeds", "breaches", "privacy", "company-addresses", "links", "folders", "dev-terminal", "dev", "dev-apps", "dev-mail", "tune", "week", "money", "trips", "agenda", "projects", "folk", "room", "pins", "activity", "issue", "clips", "help", "tutorials", "road", "gate", "files", "subs", "ai", "today", "snoozed", "bar", "settings", "focus"];

#[cfg(test)]
pub fn is_known(id: &str) -> bool {
    ON_MAIL.iter().any(|(i, _)| *i == id) || PAGES.contains(&id)
        || id.strip_prefix("settings-").is_some_and(|p| crate::settings::pane_of(p).is_some())
        || id.strip_prefix("help-").is_some_and(|t| crate::help::has_topic(t))
}

impl App {
    /// The newest message that suits, among those already read, so trying something marks nothing read.
    fn one_to_try(&self, suits: impl Fn(&Mail) -> bool) -> Option<Mail> {
        let mut all: Vec<&Mail> = self.mail.iter().filter(|m| m.seen && !self.suspects.contains_key(&m.id) && !self.is_mine(&m.account, &m.address)).collect();
        all.sort_by_key(|m| std::cmp::Reverse(m.received));
        all.into_iter().filter(|m| self.mail.iter().all(|x| x.thread != m.thread || x.seen)).take(80).find(|m| suits(m)).cloned()
    }

    pub fn try_out(&mut self, id: &str, tx: &mut Tx) {
        if let Some(topic) = id.strip_prefix("help-") {
            return self.open_topic(topic, tx);
        }
        let Some((_, topic)) = ON_MAIL.iter().find(|(i, _)| *i == id) else { return self.command(id, tx) };
        let long = |s: &Self, m: &Mail, n: usize| s.store.body(m.id).ok().flatten().is_some_and(|(b, _)| b.len() > n);
        let found = match id {
            "clean" | "aloud" => self.one_to_try(|m| m.bulk && long(self, m, 900)),
            "translate" => self.one_to_try(|m| self.store.body(m.id).ok().flatten().is_some_and(|(b, _)| crate::reading::is_foreign(&b))),
            "timeline" => self.one_to_try(|m| self.mail.iter().filter(|x| x.thread == m.thread).count() >= 5),
            _ => self.one_to_try(|_| true),
        };
        let Some(m) = found else {
            self.open_topic(topic, tx);
            return self.say("No message here suits it yet, so this is how it works");
        };
        match id {
            "beside" | "together" => {
                let Some(other) = self.one_to_try(|x| x.thread != m.thread) else { return self.open_topic(topic, tx) };
                let both = [m.thread, other.thread];
                if id == "beside" { self.open_beside(&both, tx) } else { self.read_together(&both, tx) }
            }
            "timeline" => self.show(m.thread, tx),
            "clean" => {
                self.reading_in.clean.insert(m.id);
                self.show(m.thread, tx);
            }
            "wheel" => {
                self.show(m.thread, tx);
                self.wheel_here(tx);
            }
            _ => {
                self.show(m.thread, tx);
                self.command(id, tx);
            }
        }
    }
}
