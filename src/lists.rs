//! Checklists made from mail that comes in the same shape each time.
//!
//! A list says which mail it's fed by. A message goes on it when it reaches the inbox, and stays
//! until someone ticks it off, whatever happens to the message.

use std::collections::HashMap;

use rune::{TextEdit, Tx};
use serde::{Deserialize, Serialize};

use crate::app::{App, Page, now, plural};
use crate::store::{Change, Mail};

/// The field that is always there.
pub const SUBJECT: &str = "Subject";
const DONE_SHOWN: usize = 15;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct List {
    #[serde(skip)]
    pub n: i64,
    pub name: String,
    /// Who feeds it. Empty for anyone.
    pub address: String,
    /// Words the subject has to have one of, separated by commas. Empty for any subject.
    pub says: String,
    /// The label whose value names an item, and the ones shown under it.
    pub title: String,
    pub shown: Vec<String>,
    /// Whether items with the same name are one, with a count.
    pub together: bool,
    /// Whether calendar invitations go on it too, until they're over.
    pub invites: bool,
    /// What Letters made it for, if it made it. Empty when someone did.
    pub auto: String,
}

impl List {
    pub fn takes(&self, address: &str, subject: &str) -> bool {
        let subject = subject.to_lowercase();
        let mut says = self.says.split(',').map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).peekable();
        if self.address.trim().is_empty() && says.peek().is_none() {
            return false;
        }
        let from = self.address.is_empty() || self.address.split(',').any(|a| a.trim() == address);
        from && (says.peek().is_none() || says.any(|s| subject.contains(&s)))
    }
}

/// One thing to do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Task {
    /// The messages behind it, newest first.
    pub ids: Vec<i64>,
    pub title: String,
    pub shown: Vec<(String, String)>,
    /// Everything else the message says in labelled lines.
    pub more: Vec<(String, String)>,
    pub links: Vec<(String, String)>,
    pub received: i64,
    pub done: bool,
    /// Whether the mail has left the inbox some other way.
    pub away: bool,
    /// The event it's about, and when that begins.
    pub event: String,
    pub begins: Option<i64>,
}

/// The form for making or changing a list.
#[derive(Default)]
pub struct ListForm {
    pub n: i64,
    pub name: TextEdit,
    pub address: TextEdit,
    pub says: TextEdit,
    pub title: String,
    pub shown: Vec<String>,
    pub together: bool,
    pub invites: bool,
    pub trouble: Option<String>,
}

/// The labelled lines in a message, such as `Listing: Outbound Sedona`, in order. A label with
/// nothing after it takes the lines below it, up to a blank one.
pub fn fields(body: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut lines = body.lines();
    while let Some(line) = lines.next() {
        let Some((label, value)) = line.split_once(':') else { continue };
        let (label, value) = (label.trim(), value.trim());
        let named = label.chars().next().is_some_and(char::is_alphabetic)
            && label.chars().count() <= 32
            && label.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '/' | '\'' | '’'))
            && !value.starts_with("//");
        if !named {
            continue;
        }
        let value = if value.is_empty() {
            let below: Vec<&str> = lines.by_ref().take_while(|l| !l.trim().is_empty()).collect();
            below.join("\n")
        } else {
            value.to_string()
        };
        if !value.is_empty() && out.iter().all(|(l, _)| l != label) {
            out.push((label.into(), value));
        }
    }
    out
}

/// A name with its numbers made the same, so the same error on another day is the same error.
pub fn alike(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        if !c.is_ascii_digit() {
            out.push(c);
        } else if !out.ends_with('#') {
            out.push('#');
        }
    }
    out
}

/// Whether a subject says something broke.
pub fn is_trouble(subject: &str) -> bool {
    const SAYS: [&str; 15] = [
        "exception", "error", "failed", "failure", "is down", "went down", "cron", "critical", "incident", "not reaching", "not responding", "unreachable",
        "timed out", "timeout", "outage",
    ];
    let subject = subject.to_lowercase();
    SAYS.iter().any(|w| subject.contains(w))
}

/// What comes before the last colon is usually the kind of mail, and after it which one.
pub fn kind_of(subject: &str) -> String {
    let kind = subject.rsplit_once(": ").map_or("", |(k, _)| k);
    let kind = kind.rsplit_once(']').map_or(kind, |(_, k)| k).trim();
    if ["re", "fw", "fwd"].contains(&kind.to_lowercase().as_str()) { String::new() } else { kind.replace(',', " ") }
}

fn is_link(value: &str) -> bool {
    (value.starts_with("https://") || value.starts_with("http://")) && !value.contains(char::is_whitespace)
}

impl App {
    /// Puts new mail on the lists it feeds.
    pub fn feed_lists(&mut self) {
        if self.lists.is_empty() {
            return;
        }
        let on = self.store.listed().unwrap_or_default();
        let mail = self.store.inbox().unwrap_or_default();
        for l in &self.lists {
            let invited = |m: &Mail| l.invites && self.invites.contains_key(&m.id);
            for m in mail.iter().filter(|m| (l.takes(&m.address, &m.subject) || invited(m)) && !on.contains(&(l.n, m.id)) && !self.suspects.contains_key(&m.id)) {
                self.store.put_on_list(l.n, m.id).ok();
            }
        }
        self.count_lists();
    }

    fn count_lists(&mut self) {
        self.left = self.lists.iter().map(|l| (l.n, self.tasks_of(l).iter().filter(|t| !t.done).count())).collect();
        self.tasks = self.lists.iter().find(|l| l.n == self.list_open).map(|l| self.tasks_of(l)).unwrap_or_default();
    }

    /// What's on a list: things to do, newest first, then the last few done.
    fn tasks_of(&self, l: &List) -> Vec<Task> {
        let items = self.store.on_list(l.n).unwrap_or_default();
        let here: std::collections::HashSet<i64> = self.mail.iter().map(|m| m.id).collect();
        let done: HashMap<i64, i64> = items.iter().copied().collect();
        let ids: Vec<i64> = items.iter().map(|(id, _)| *id).collect();
        let mail: Vec<Mail> = self.store.some(&ids).unwrap_or_default();
        let mut out: Vec<Task> = Vec::new();
        let now = now();
        let mut events: std::collections::HashSet<String> = std::collections::HashSet::new();
        for m in &mail {
            let finished = done.get(&m.id).is_some_and(|d| *d > 0);
            if let Some(i) = self.invite(m.id) {
                // The newest word on an event is the one that counts, and the first one met.
                if !events.insert(i.uid.clone()) {
                    if let Some(o) = out.iter_mut().find(|o| o.event == i.uid) {
                        o.ids.push(m.id);
                        o.away &= !here.contains(&m.id);
                    }
                } else if finished || !(i.cancelled || i.is_past(now)) {
                    let shown = [("When", i.when), ("Where", i.place)].into_iter().filter(|(_, v)| !v.is_empty());
                    out.push(Task {
                        ids: vec![m.id],
                        title: if i.title.is_empty() { m.subject.clone() } else { i.title },
                        shown: shown.map(|(l, v)| (l.into(), v)).collect(),
                        received: m.received,
                        done: finished,
                        event: i.uid,
                        begins: i.begins,
                        ..Task::default()
                    });
                }
                continue;
            }
            let body = self.store.body(m.id).ok().flatten().map(|(b, _)| b).unwrap_or_default();
            let mut all = fields(&body);
            let title = (all.iter().find(|(l2, _)| *l2 == l.title))
                .map_or_else(|| m.subject.clone(), |(_, v)| v.lines().next().unwrap_or_default().into());
            all.retain(|(label, _)| *label != l.title);
            let (links, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|(_, v)| is_link(v));
            let (mut shown, more): (Vec<_>, Vec<_>) = rest.into_iter().partition(|(label, _)| l.shown.contains(label));
            shown.sort_by_key(|(label, _)| l.shown.iter().position(|s| s == label));
            let t = Task {
                ids: vec![m.id],
                title,
                shown,
                more,
                links,
                received: m.received,
                done: finished,
                away: !finished && !here.contains(&m.id),
                ..Task::default()
            };
            match out.iter_mut().find(|o| l.together && o.event.is_empty() && alike(&o.title) == alike(&t.title) && o.done == t.done) {
                Some(o) => {
                    o.ids.push(m.id);
                    o.away &= t.away;
                }
                None => out.push(t),
            }
        }
        let (mut todo, mut did): (Vec<Task>, Vec<Task>) = out.into_iter().partition(|t| !t.done);
        // What has a time comes first, the soonest on top.
        todo.sort_by_key(|t| t.begins.unwrap_or(i64::MAX));
        did.sort_by_key(|t| std::cmp::Reverse(done.get(&t.ids[0]).copied()));
        did.truncate(DONE_SHOWN);
        todo.append(&mut did);
        todo
    }

    /// Archived mail that would have been on the open list had it been there.
    pub fn older(&self) -> Vec<i64> {
        let Some(l) = self.lists.iter().find(|l| l.n == self.list_open) else { return Vec::new() };
        let on = self.store.listed().unwrap_or_default();
        let kept = self.store.archived().unwrap_or_default();
        (kept.into_iter()).filter(|(id, a, s)| l.takes(a, s) && !on.contains(&(l.n, *id))).map(|(id, ..)| id).collect()
    }

    pub fn add_older(&mut self) {
        for id in self.older() {
            self.store.put_on_list(self.list_open, id).ok();
        }
        self.count_lists();
    }

    pub fn open_list(&mut self, n: i64, tx: &mut Tx) {
        self.turn_to(Page::Tasks, tx);
        self.list_open = n;
        self.unfolded.clear();
        self.count_lists();
        tx.scroll_to_instant("page", 0.0, 0.0);
    }

    /// Ticks something off, which archives its mail, or puts it back.
    pub fn tick(&mut self, ids: &[i64], done: bool) {
        let (list, all, deeds) = (self.list_open, ids.to_vec(), self.deed_mark());
        self.did("Ticked", move |s, _| {
            s.store.tick(list, &all, if done { 0 } else { now() }).ok();
            s.refresh();
            s.count_lists();
        });
        self.store.tick(self.list_open, ids, if done { now() } else { 0 }).ok();
        let here: Vec<i64> = if done {
            self.mail.iter().map(|m| m.id).filter(|id| ids.contains(id)).collect()
        } else {
            self.store.spare(ids).ok();
            ids.iter().copied().filter(|id| self.mail.iter().all(|m| m.id != *id)).collect()
        };
        if done && !here.is_empty() {
            self.put(here, Change::Archive, "A checklist");
        } else {
            self.change(&here, Change::Unarchive);
        }
        self.did_as_one(deeds, if done { "Ticked something off" } else { "Unticked something" });
        self.refresh();
        self.count_lists();
    }

    /// Takes something off a list without doing it. Its mail stays where it is.
    pub fn off_list(&mut self, ids: &[i64]) {
        self.store.tick(self.list_open, ids, -1).ok();
        self.count_lists();
        self.say("Taken off the list. Its mail is still where it was");
    }

    pub fn edit_list(&mut self, l: List, tx: &mut Tx) {
        self.turn_to(Page::ListForm, tx);
        self.list_form = ListForm {
            n: l.n,
            name: TextEdit::new(l.name),
            address: TextEdit::new(l.address),
            says: TextEdit::new(l.says),
            title: if l.title.is_empty() { SUBJECT.into() } else { l.title },
            shown: l.shown,
            together: l.together,
            invites: l.invites,
            trouble: None,
        };
        tx.focus("list-name", false);
    }

    /// A list for mail like this message.
    pub fn list_like(&self, id: i64) -> List {
        let Some(m) = self.store.get(id).ok().flatten() else { return List::default() };
        let kind = kind_of(&m.subject);
        let body = self.store.body(id).ok().flatten().map(|(b, _)| b).unwrap_or_default();
        let named = m.subject.rsplit_once(": ").map(|(_, v)| v.trim());
        // The label that says the same as the subject does is the item's name.
        let title = fields(&body).into_iter().find(|(_, v)| named.is_some_and(|n| v.lines().next().is_some_and(|v| v.starts_with(n))));
        List { address: m.address, says: kind, title: title.map(|(l, _)| l).unwrap_or_default(), ..List::default() }
    }

    /// Senders whose mail reads like alerts from a program, for a list that gathers them.
    pub fn alert_senders(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for m in self.store.lately(1500).unwrap_or_default() {
            if m.bulk && is_trouble(&m.subject) && !out.contains(&m.address) {
                out.push(m.address);
            }
        }
        out
    }

    /// Fills the form in for a list of errors.
    pub fn list_of_alerts(&mut self) {
        self.list_form.name = TextEdit::new("Errors");
        self.list_form.address = TextEdit::new(self.alert_senders().join(", "));
        self.list_form.says = TextEdit::new("exception, error, failed, failure, down, cron, critical");
        self.list_form.title = SUBJECT.into();
        self.list_form.together = true;
    }

    fn formed_list(&self) -> List {
        let f = &self.list_form;
        List {
            n: f.n,
            name: f.name.text.trim().into(),
            address: f.address.text.trim().to_lowercase(),
            says: f.says.text.trim().into(),
            title: f.title.clone(),
            shown: f.shown.clone(),
            together: f.together,
            invites: f.invites,
            // Changed by hand, it's theirs, and still not one to make again.
            auto: self.lists.iter().find(|l| l.n == f.n).map(|l| l.auto.clone()).unwrap_or_default(),
        }
    }

    /// How many inbox messages the form's list would start with, and the labels they have, the
    /// most common first.
    pub fn list_sample(&self) -> (usize, Vec<(String, String)>) {
        let l = self.formed_list();
        let fed: Vec<&Mail> = self.mail.iter().filter(|m| l.takes(&m.address, &m.subject)).collect();
        let mut seen: Vec<(String, String, usize)> = Vec::new();
        for m in fed.iter().take(8) {
            let body = self.store.body(m.id).ok().flatten().map(|(b, _)| b).unwrap_or_default();
            for (label, value) in fields(&body).into_iter().filter(|(_, v)| !is_link(v)) {
                match seen.iter_mut().find(|(s, ..)| *s == label) {
                    Some(s) => s.2 += 1,
                    None => seen.push((label, value, 1)),
                }
            }
        }
        // A label in only a few of them is chance, not part of the layout.
        let enough = fed.len().min(8).div_ceil(3);
        seen.retain(|(label, _, n)| *n >= enough || self.list_form.shown.contains(label) || self.list_form.title == *label);
        seen.sort_by_key(|(.., n)| std::cmp::Reverse(*n));
        (fed.len(), seen.into_iter().take(14).map(|(l, v, _)| (l, v)).collect())
    }

    pub fn save_list(&mut self, tx: &mut Tx) {
        let l = self.formed_list();
        self.list_form.trouble = if l.name.is_empty() {
            Some("Give the list a name.".into())
        } else if !l.invites && l.address.is_empty() && l.says.split(',').all(|s| s.trim().chars().count() < 3) {
            Some("Say who the mail is from, or some words of three letters or more in its subject.".into())
        } else {
            None
        };
        if self.list_form.trouble.is_some() {
            return;
        }
        match self.store.set_list(&l) {
            Ok(n) => {
                self.lists = self.store.lists().unwrap_or_default();
                self.feed_lists();
                self.open_list(n, tx);
            }
            Err(e) => self.list_form.trouble = Some(format!("Letters couldn’t save that: {e}")),
        }
    }

    pub fn drop_list(&mut self, n: i64, tx: &mut Tx) {
        // One Letters made isn't made again.
        if let Some(l) = self.lists.iter().find(|l| l.n == n && !l.auto.is_empty()) {
            let mut no: Vec<String> = self.store.setting("lists refused").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
            no.push(l.auto.clone());
            self.store.set_setting("lists refused", &serde_json::to_string(&no).unwrap_or_default()).ok();
        }
        self.store.drop_list(n).ok();
        self.lists = self.store.lists().unwrap_or_default();
        self.list_open = 0;
        self.count_lists();
        self.turn_to(Page::Read, tx);
        self.say("List removed. Its mail is still where it was");
    }

    /// The message behind a task, opened wherever it is now.
    pub fn open_task(&mut self, id: i64, tx: &mut Tx) {
        let Some(m) = self.store.get(id).ok().flatten() else { return };
        self.choose(None, tx);
        if self.mail.iter().any(|x| x.id == id) {
            self.show(m.thread, tx);
        } else {
            // It's archived, so it's shown the way a wider search shows what it finds.
            self.search = TextEdit::new(crate::look::quoted(&m.subject));
            self.search_everywhere();
            self.show(m.thread, tx);
        }
    }

    pub fn left_on(&self, n: i64) -> usize {
        self.left.iter().find(|(l, _)| *l == n).map_or(0, |(_, c)| *c)
    }

    /// A list for an agent to read.
    pub fn list_told(&self, l: &List) -> serde_json::Value {
        let tasks = self.tasks_of(l);
        serde_json::json!({"name": l.name, "left": tasks.iter().filter(|t| !t.done).count(),
            "items": tasks.iter().filter(|t| !t.done).take(100).map(|t| serde_json::json!({
                "message_ids": t.ids.iter().map(ToString::to_string).collect::<Vec<_>>(), "title": t.title,
                "fields": t.shown.iter().chain(&t.more).cloned().collect::<HashMap<_, _>>(),
            })).collect::<Vec<_>>()})
    }

    pub fn times(t: &Task) -> Option<String> {
        (t.ids.len() > 1).then(|| plural(t.ids.len(), "message"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labelled_lines_become_fields() {
        let body = "★ INTERESTED\n\nFrom: Jo <jo@a.test> (staff)\nListing: Outbound Sedona (new listing)\n\nChanges asked for:\nName: \"\" → \"Outbound\"\nCity: \"\" → \"Sedona\"\n\nNote: Open 9: to 5\nhttps://x.test/a: b\nBILGE · ON WATCH: no\nApprove or reject: https://docs.test/x#1";
        let f = fields(body);
        let labels: Vec<&str> = f.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(labels, ["From", "Listing", "Changes asked for", "Note", "Approve or reject"]);
        assert_eq!(f[2].1, "Name: \"\" → \"Outbound\"\nCity: \"\" → \"Sedona\"");
        assert!(is_link(&f[4].1) && !is_link(&f[3].1) && !is_link("https://a.test and more"));
        let l = List { says: "change request, interest".into(), address: "wp@a.test".into(), ..List::default() };
        assert!(l.takes("wp@a.test", "City Guide Change Request: X") && !l.takes("wp@a.test", "Weekly health"));
        assert!(!l.takes("me@a.test", "change request") && !List::default().takes("a", "b"));
    }
}
