//! What gets a notification: people, trouble, bills coming due, and senders picked by hand.

use crate::app::{App, now};
use crate::lists::{alike, is_trouble};
use crate::store::Mail;
use crate::tabs::Tab;

/// The same trouble is told once in this long.
const AGAIN: i64 = 3600;
/// Bills are told this many days ahead, and looked for this often.
const AHEAD: i64 = 3;
const LOOK: i64 = 4 * 3600;

pub const KINDS: [(&str, &str, &str); 5] = [
    ("codes", "Sign-in codes", "Shows the code itself. A click copies it"),
    ("people", "People", "Mail that a person wrote, and their invitations"),
    ("errors", "Errors", "Exceptions, failed jobs and sites going down. The same one is told once an hour"),
    ("meetings", "Meetings with people", "Ten minutes before: who’s on it, and the last thing they wrote you"),
    ("bills", "Bills and trials", "Three days before a bill is due, and two before a trial charges"),
];

impl App {
    pub fn is_told(&self, kind: &str) -> bool {
        self.store.setting(&format!("notify {kind}")).as_deref() != Some("off")
    }

    pub fn set_told(&mut self, kind: &str, on: bool) {
        self.store.set_setting(&format!("notify {kind}"), if on { "on" } else { "off" }).ok();
        if on && self.handle.is_some() {
            rune_notify::request_permission(|_| {});
        }
    }

    /// Whether anything at all could be told, which a run while the app is closed is for.
    pub fn tells(&self) -> bool {
        !self.watched.is_empty() || !self.people.known.is_empty() || KINDS.iter().any(|(k, ..)| self.is_told(k))
    }

    /// Whether new mail is worth a notification.
    pub fn is_news(&mut self, m: &Mail, now: i64) -> bool {
        if self.watched.contains(&m.address) || self.is_important(&m.address) {
            return true;
        }
        if self.is_mine(&m.account, &m.address) {
            return false;
        }
        if is_trouble(&m.subject) && m.bulk {
            if !self.is_told("errors") {
                return false;
            }
            let key = format!("{} {}", m.address, alike(&m.subject));
            let told = self.told.get(&key).is_some_and(|t| now - t < AGAIN);
            if !told {
                self.told.insert(key, now);
            }
            return !told;
        }
        !m.bulk && matches!(self.tab_of(m), Tab::People | Tab::Invites) && self.is_told("people")
    }

    /// Bills due soon that haven't been told yet: the message, who it's from, and what to say.
    pub fn bills_due(&mut self, now: i64) -> Vec<(i64, String, String)> {
        if !self.is_told("bills") {
            return Vec::new();
        }
        self.find_money();
        let mut told: Vec<i64> = self.store.setting("bills told").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let here = now + i64::from(rune::LocalTime::at(now * 1000).offset);
        let today = here.div_euclid(86_400);
        let mut out = Vec::new();
        for b in &self.bills {
            let Some(days) = b.due.map(|d| d.div_euclid(86_400) - today).filter(|d| (0..=AHEAD).contains(d)) else { continue };
            if told.contains(&b.id) {
                continue;
            }
            told.push(b.id);
            let when = match days {
                0 => "Due today".to_string(),
                1 => "Due tomorrow".to_string(),
                n => format!("Due in {n} days"),
            };
            let sum = b.amount.as_ref().map(|a| format!("{a}. ")).unwrap_or_default();
            out.push((b.id, b.name.clone(), format!("{sum}{when}")));
        }
        if !out.is_empty() {
            let keep = told.len().saturating_sub(200);
            self.store.set_setting("bills told", &serde_json::to_string(&told[keep..]).unwrap_or_default()).ok();
        }
        out
    }

    /// Looks for bills now and then, in the daytime.
    pub fn tell_bills(&mut self) {
        let now = now();
        let last = self.store.setting("bills looked").and_then(|t| t.parse::<i64>().ok()).unwrap_or(0);
        let hour = rune::LocalTime::at(now * 1000).hour;
        if now - last < LOOK || self.prefs.hushed(hour) || !(8..21).contains(&rune::LocalTime::at(now * 1000).hour) {
            return;
        }
        self.store.set_setting("bills looked", &now.to_string()).ok();
        for (id, who, what) in self.bills_due(now) {
            let thread = self.store.get(id).ok().flatten().map_or(0, |m| m.thread);
            crate::app::post_notice(&format!("bill {id}"), &format!("Bill from {who}"), &what, thread);
        }
    }
}
