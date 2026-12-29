//! Where Letters guessed wrong and someone put it right, so the guesses can be made better.

use serde::Serialize;

use crate::app::{App, now};
use crate::store::Mail;

/// Who, in the activity, is a person or something they asked for by name.
const ASKED: [&str; 5] = ["You", "An agent", "A checklist", "A new rule", "Used codes"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Miss {
    pub at: i64,
    /// What was wrong: tidied, junked, not junked, category or tab.
    pub kind: String,
    pub address: String,
    pub subject: String,
    /// What Letters thought, and what it should have been.
    pub was: String,
    pub is: String,
}

impl App {
    pub fn missed(&mut self, kind: &str, m: &Mail, was: &str, is: &str) {
        let miss = Miss { at: now(), kind: kind.into(), address: m.address.clone(), subject: m.subject.clone(), was: was.into(), is: is.into() };
        self.store.miss(&miss).ok();
    }

    /// Notes messages that something automatic moved and someone brought back. What was tidied
    /// away by age stays from then on, whoever it's from.
    pub fn brought_back(&mut self, ids: &[i64]) {
        let log = self.store.logged().unwrap_or_default();
        for m in self.store.some(ids).unwrap_or_default() {
            let Some(who) = log.iter().find(|l| l.ids.contains(&m.id)).map(|l| l.who.clone()).filter(|w| !ASKED.contains(&w.as_str())) else { continue };
            self.missed("moved", &m, &who, "inbox");
            if who == "Tidying up" && !self.lasting.contains(&m.address) {
                self.lasting.push(m.address.clone());
                self.store.set_setting("lasting", &serde_json::to_string(&self.lasting).unwrap_or_default()).ok();
            }
        }
    }

    /// The log for someone to look into, without what messages say.
    pub fn misses_told(&self) -> String {
        serde_json::to_string_pretty(&self.store.misses().unwrap_or_default()).unwrap_or_default()
    }
}
