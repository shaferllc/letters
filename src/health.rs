//! What's up and what's down, from the alerts that came by mail.

use std::collections::HashMap;

use crate::app::{App, now};
use crate::closes::state;

/// How far back an alert still says anything.
const BACK: i64 = 10 * 86_400;

/// One thing that's watched, as its last alert left it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thing {
    /// What it's called when alerts are matched up.
    pub what: String,
    pub up: bool,
    pub at: i64,
    pub id: i64,
    pub subject: String,
}

/// An app, and the things about it that alerts name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Health {
    pub name: String,
    pub things: Vec<Thing>,
}

impl Health {
    pub fn is_up(&self) -> bool {
        self.things.iter().all(|t| t.up)
    }
}

impl App {
    pub fn fixed_by_hand(&self) -> HashMap<String, i64> {
        self.store.setting("fixed by hand").and_then(|f| serde_json::from_str(&f).ok()).unwrap_or_default()
    }

    /// Works out how each app is, down ones first.
    pub fn read_health(&self, of: Option<&str>) -> Vec<Health> {
        self.health_since(of, now() - BACK)
    }

    pub fn health_since(&self, of: Option<&str>, since: i64) -> Vec<Health> {
        const SAYS: [&str; 12] = ["down", " up", "reach", "recover", "resolved", "offline", "online", "respond", "normal", "firing", "triggered", "[up]"];
        // Alerts that are archived or thrown away were still true.
        let all: Vec<_> = self.store.about(&SAYS, since).unwrap_or_default().into_iter()
            .filter(|m| self.shows(of, &m.account) && !self.suspects.contains_key(&m.id))
            .filter_map(|m| state(&m.subject).map(|(up, what)| (m, up, what))).collect();
        // Only a sender who has said something came back is a monitor. "Prices are down" is a sale.
        let monitors: std::collections::HashSet<&str> = all.iter().filter(|(m, up, what)| *up && all.iter().any(|(d, u, w)| !u && w == what && d.address == m.address)).map(|(m, ..)| m.address.as_str()).collect();
        let hand = self.fixed_by_hand();
        let mut out: Vec<Health> = Vec::new();
        let mut seen: Vec<&str> = Vec::new();
        // The newest word on each thing is the one that counts, and these are newest first.
        for (m, up, what) in all.iter().filter(|(m, ..)| monitors.contains(m.address.as_str())) {
            if seen.contains(&what.as_str()) {
                continue;
            }
            seen.push(what);
            let up = *up || hand.get(what).is_some_and(|at| *at >= m.received);
            let name = crate::board::named(&m.subject, &self.boards).cloned().unwrap_or_else(|| m.name.clone());
            let thing = Thing { what: what.clone(), up, at: m.received, id: m.id, subject: crate::board::item(&m.subject) };
            match out.iter_mut().find(|h| h.name == name) {
                Some(h) => h.things.push(thing),
                None => out.push(Health { name, things: vec![thing] }),
            }
        }
        out.sort_by_key(|h| (h.is_up(), h.name.to_lowercase()));
        out
    }

    /// Takes someone's word that a thing is fixed, until there's another alert about it.
    pub fn is_fixed(&mut self, what: &str) {
        let was = self.store.setting("fixed by hand").unwrap_or_default();
        self.did_settings("Marked something fixed", vec![("fixed by hand", was)], |s, _| s.look_at_today());
        let mut all = self.fixed_by_hand();
        let old = now() - BACK;
        all.retain(|_, at| *at > old);
        all.insert(what.into(), now());
        self.store.set_setting("fixed by hand", &serde_json::to_string(&all).unwrap_or_default()).ok();
        self.look_at_today();
        self.done("Marked as fixed. Another alert brings it back");
    }
}
