//! Calendar invitations among the mail: which are still to come, and clearing out the rest.

use std::collections::{HashMap, HashSet};

use crate::app::{App, plural};
use crate::event::Event;
use crate::store::Change;

/// How long after it ends an invitation stays, so today's address is still to hand tonight.
const AFTER: i64 = 86_400;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Invite {
    pub uid: String,
    pub title: String,
    pub when: String,
    pub place: String,
    pub begins: Option<i64>,
    pub ends: Option<i64>,
    pub repeats: bool,
    pub cancelled: bool,
}

impl Invite {
    fn of(e: &Event) -> Self {
        Self {
            uid: e.uid.clone(),
            title: e.title.clone(),
            when: e.when(),
            place: e.place.clone(),
            begins: e.begins(),
            ends: e.finishes(),
            repeats: e.repeats,
            cancelled: e.cancelled,
        }
    }

    /// Whether it's over. One that repeats never is, as far as its invitation says.
    pub fn is_past(&self, now: i64) -> bool {
        !self.repeats && self.ends.is_some_and(|e| e + AFTER < now)
    }
}

impl App {
    /// Reads the invitations in the inbox that haven't been read yet.
    pub fn read_invites(&mut self) {
        let ids: HashSet<i64> = self.store.invited().unwrap_or_default().into_iter().collect();
        self.invites.retain(|id, _| ids.contains(id));
        for id in ids {
            if !self.invites.contains_key(&id)
                && let Some(i) = self.invite(id)
            {
                self.invites.insert(id, i);
            }
        }
    }

    pub fn invite(&self, id: i64) -> Option<Invite> {
        self.invites.get(&id).cloned().or_else(|| self.store.extra(id).event.as_ref().map(Invite::of))
    }

    /// Archives invitations to what's over, and to what was cancelled once that's been read.
    /// Anything someone put back stays, and so does whatever is open.
    pub fn clear_invites(&mut self, now: i64) -> usize {
        if !self.prefs.invites {
            return 0;
        }
        let spared = self.store.spared().unwrap_or_default();
        // What each cancellation takes with it, when it came, and whether it's for a whole series.
        let mut off: HashMap<&str, (i64, bool)> = HashMap::new();
        for m in &self.mail {
            if let Some(i) = self.invites.get(&m.id).filter(|i| i.cancelled && !i.uid.is_empty() && (m.seen || i.is_past(now))) {
                let o = off.entry(&i.uid).or_insert((m.received, i.repeats));
                *o = (o.0.max(m.received), o.1 || i.repeats);
            }
        }
        let ids: Vec<i64> = (self.mail.iter())
            .filter(|m| !spared.contains(&m.id) && self.open != Some(m.thread) && !self.is_asleep(m.thread, now))
            .filter(|m| {
                self.invites.get(&m.id).is_some_and(|i| {
                    let called_off = off.get(i.uid.as_str()).is_some_and(|(at, series)| m.received <= *at && (*series || !i.repeats));
                    i.is_past(now) || (i.cancelled && m.seen) || called_off
                })
            })
            .map(|m| m.id)
            .collect();
        if ids.is_empty() {
            return 0;
        }
        self.change(&ids, Change::Archive);
        self.store.log(now, "Old invitations", Change::Archive, &ids).ok();
        self.refresh();
        self.say(&format!("Cleared {}. Activity can put them back", plural(ids.len(), "old invitation")));
        ids.len()
    }
}
