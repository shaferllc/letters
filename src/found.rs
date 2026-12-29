//! Checklists Letters makes by itself, when the mail shows there's one to keep.

use std::collections::HashMap;

use crate::app::{App, now};
use crate::lists::{List, SUBJECT, fields, is_trouble};
use crate::store::Mail;

const DAY: i64 = 86_400;
/// How often to look, and the most to make at a time.
const EVERY: i64 = 6 * 3600;
const MOST: usize = 3;

const APPOINTMENTS: &str = "appointment, reservation, your booking, your visit";
const BILLS: &str = "bill is ready, invoice, payment due, amount due, statement is ready, payment reminder";

/// Whether a message is an answer or was passed on, so what it quotes isn't its own.
fn is_answer(subject: &str) -> bool {
    subject.split_once(':').is_some_and(|(k, _)| ["re", "fw", "fwd", "aw"].contains(&k.trim().to_lowercase().as_str()))
}

fn says(words: &str, subject: &str) -> bool {
    let subject = subject.to_lowercase();
    words.split(", ").any(|w| subject.contains(w))
}

impl App {
    /// Makes the checklists that are missing. Returns their names.
    pub fn find_lists(&mut self, now: i64) -> Vec<String> {
        if !self.prefs.finds_lists {
            return Vec::new();
        }
        let refused: Vec<String> = self.store.setting("lists refused").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let recent: Vec<Mail> = self.store.lately(1500).unwrap_or_default().into_iter()
            .filter(|m| m.received > now - 60 * DAY && !self.is_mine(&m.account, &m.address) && !self.is_blocked(&m.address) && !self.suspects.contains_key(&m.id))
            .collect();
        // 0.27.1 took people answering a form for the form. Those lists go, and real ones are found again.
        if self.store.setting("lists mended").is_none() {
            for l in self.lists.iter().filter(|l| l.auto.contains('@')) {
                self.store.drop_list(l.n).ok();
            }
            self.lists = self.store.lists().unwrap_or_default();
            self.store.set_setting("lists mended", "1").ok();
        }
        let mut out: Vec<List> = Vec::new();
        let kept = |m: &Mail| self.lists.iter().any(|l| l.takes(&m.address, &m.subject));

        let broke: Vec<&Mail> = recent.iter().filter(|m| m.bulk && m.received > now - 14 * DAY && is_trouble(&m.subject) && !kept(m)).collect();
        if broke.len() >= 3 && !self.lists.iter().any(|l| l.together) {
            let mut from: Vec<&str> = broke.iter().map(|m| m.address.as_str()).collect();
            from.sort_unstable();
            from.dedup();
            out.push(List { name: "Errors".into(), address: from.join(", "), says: "exception, error, failed, failure, down, cron, critical".into(), title: SUBJECT.into(), together: true, auto: "errors".into(), ..List::default() });
        }
        let ahead = self.invites.values().filter(|i| !i.cancelled && !i.is_past(now)).count();
        let visits = recent.iter().filter(|m| says(APPOINTMENTS, &m.subject) && !kept(m)).count();
        if (ahead >= 1 || visits >= 2) && !self.lists.iter().any(|l| l.invites) {
            out.push(List { name: "Appointments".into(), says: APPOINTMENTS.into(), title: SUBJECT.into(), invites: true, auto: "appointments".into(), ..List::default() });
        }
        if recent.iter().filter(|m| m.bulk && says(BILLS, &m.subject) && !kept(m)).count() >= 2 {
            out.push(List { name: "Bills to Pay".into(), says: BILLS.into(), title: SUBJECT.into(), shown: vec!["Amount due".into(), "Due date".into()], auto: "bills".into(), ..List::default() });
        }

        // Mail that comes in the same shape each time: a website's forms, orders to fill, requests.
        let mut alike: HashMap<(String, String), Vec<&Mail>> = HashMap::new();
        for m in recent.iter().filter(|m| !kept(m) && !is_answer(&m.subject) && !self.leavable.contains(&m.id) && !is_trouble(&m.subject) && !self.invites.contains_key(&m.id)) {
            let kind = crate::lists::kind_of(&m.subject);
            if kind.chars().count() >= 3 {
                alike.entry((m.address.clone(), kind)).or_default().push(m);
            }
        }
        let mut shapes: Vec<((String, String), Vec<&Mail>)> = alike.into_iter().filter(|(_, m)| m.iter().map(|m| m.thread).collect::<std::collections::HashSet<_>>().len() >= 3).collect();
        shapes.sort_by_key(|(k, m)| (std::cmp::Reverse(m.len()), k.clone()));
        for ((address, kind), mail) in shapes {
            let bodies: Vec<Vec<(String, String)>> = mail.iter().take(4).map(|m| fields(&self.store.body(m.id).ok().flatten().map(|(b, _)| b).unwrap_or_default())).collect();
            let same: Vec<String> = bodies[0].iter().filter(|(l, v)| !v.starts_with("http") && bodies.iter().all(|b| b.iter().any(|(o, _)| o == l))).map(|(l, _)| l.clone()).collect();
            // Labels that are in all of them make it a form. Without those it's only a habit of writing.
            if same.len() < 2 {
                continue;
            }
            let like = self.list_like(mail[0].id);
            let shown = same.into_iter().filter(|l| *l != like.title).take(3).collect();
            out.push(List { name: kind.clone(), shown, auto: format!("{address} {kind}"), ..like });
        }

        out.retain(|l| !refused.contains(&l.auto));
        out.truncate(MOST);
        let names: Vec<String> = out.iter().filter(|l| self.store.set_list(l).is_ok()).map(|l| l.name.clone()).collect();
        if !names.is_empty() {
            self.lists = self.store.lists().unwrap_or_default();
            self.feed_lists();
        }
        names
    }

    /// Looks for lists to make every few hours, once mail has been checked.
    pub fn find_lists_if_due(&mut self) {
        let at = now();
        if self.lists_looked + EVERY > at {
            return;
        }
        self.lists_looked = at;
        let made = self.find_lists(at);
        if !made.is_empty() {
            self.say(&format!("Made {}: {}. Right-click one to change or remove it", if made.len() == 1 { "a checklist" } else { "checklists" }, made.join(", ")));
        }
    }

    /// Puts conversations on a checklist by hand.
    pub fn add_to_list(&mut self, n: i64, threads: &[i64]) {
        let ids: Vec<i64> = threads.iter().filter_map(|t| self.mail.iter().chain(&self.results).filter(|m| m.thread == *t).max_by_key(|m| m.received).map(|m| m.id)).collect();
        for id in &ids {
            self.store.put_on_list(n, *id).ok();
        }
        self.feed_lists();
        let name = self.lists.iter().find(|l| l.n == n).map_or("the list", |l| &l.name).to_string();
        self.say(&format!("Added to {name}"));
    }
}
