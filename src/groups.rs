//! Arranging the list: what it's grouped by, what's inside each group, and in what order.

use std::cmp::Reverse;
use std::collections::HashSet;

use rune::{LocalTime, PopupItem, PopupMenu, Tx};

use crate::app::{App, LIST, Row, now};
use crate::prefs::Layout;
use crate::tabs::Tab;
use crate::provider::domain;
use crate::sorts::Sort;

pub const BY: [(&str, &str); 7] =
    [("none", "Nothing"), ("sender", "Sender"), ("company", "Company"), ("category", "Category"), ("day", "Date"), ("effort", "Effort"), ("account", "Account")];
const ORDER: [(&str, &str); 5] =
    [("newest", "Newest First"), ("oldest", "Oldest First"), ("unread", "Unread First"), ("subject", "Subject"), ("name", "Sender’s Name")];
const GROUPS: [(&str, &str); 3] = [("newest", "Newest First"), ("most", "Most Mail First"), ("name", "Name")];

/// The heading of a group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// Says which group it is, and which one it's in.
    pub key: String,
    pub name: String,
    /// The sender, when that's what it's grouped by.
    pub address: Option<String>,
    pub sort: Option<Sort>,
    pub inside: bool,
    pub threads: Vec<i64>,
    pub unread: usize,
    pub folded: bool,
}

/// One line of the list: a heading, or a conversation by its place in the rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Group(Group),
    Row(usize),
}

/// The part of a domain that someone registers.
fn company(address: &str) -> String {
    let d = domain(address).to_lowercase();
    let parts: Vec<&str> = d.split('.').collect();
    let n = parts.len();
    // Such as .co.uk and .com.au, which have a part more.
    let take = if n > 2 && parts[n - 1].len() == 2 && parts[n - 2].len() <= 3 { 3 } else { 2 };
    parts[n.saturating_sub(take)..].join(".")
}

fn bare(subject: &str) -> String {
    let mut s = subject.trim().to_lowercase();
    while let Some(rest) = ["re:", "fwd:", "fw:"].iter().find_map(|p| s.strip_prefix(p)) {
        s = rest.trim().to_string();
    }
    s
}

/// A stretch of time to group by, with a number that puts them in order.
fn day(at: i64, now: i64) -> (i64, String) {
    let (then, today) = (LocalTime::at(at * 1000), LocalTime::at(now * 1000));
    let same = |a: &LocalTime, b: &LocalTime| (a.year, a.month, a.day) == (b.year, b.month, b.day);
    if same(&then, &today) || at > now {
        return (i64::MAX, "Today".into());
    }
    // Noon the day before is yesterday, whatever the clocks did in the night.
    let noon = now - i64::from(today.hour) * 3600 - 12 * 3600;
    if same(&then, &LocalTime::at(noon * 1000)) {
        return (i64::MAX - 1, "Yesterday".into());
    }
    if at > now - 7 * 86_400 {
        return (i64::MAX - 2, "Last 7 Days".into());
    }
    let n = i64::from(then.year) * 12 + i64::from(then.month);
    (n, format!("{} {}", crate::ui::month(then.month), then.year))
}

/// What the headings over a row say already, so the row needn't.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Under {
    pub sender: bool,
    pub category: bool,
    pub account: bool,
}

struct Part {
    id: String,
    name: String,
    address: Option<String>,
    sort: Option<Sort>,
    rank: i64,
    rows: Vec<usize>,
}

impl App {
    /// How what's listed is arranged. Everything Else has its own way.
    pub fn layout(&self) -> &Layout {
        if self.is_tabbed() && self.tab == Tab::Rest { &self.prefs.rest } else { &self.prefs.layout }
    }

    fn parts(&self, p: &Layout, by: &str, rows: &[Row], of: &[usize], now: i64) -> Vec<Part> {
        let mut out: Vec<Part> = Vec::new();
        for &i in of {
            let r = &rows[i];
            let mut rank = 0;
            let (id, name) = match by {
                "sender" => (r.address.to_lowercase(), r.name.clone()),
                "company" => {
                    // Two people at Gmail have nothing to do with each other.
                    let c = if crate::spam::is_free(&r.address) { r.address.to_lowercase() } else { company(&r.address) };
                    (c.clone(), c)
                }
                "category" => {
                    let n = r.sort.map_or(r.tab.name(), Sort::name);
                    (n.to_string(), n.to_string())
                }
                "day" => {
                    let (n, name) = day(r.received, now);
                    rank = n;
                    (n.to_string(), name)
                }
                "effort" => {
                    let id = self.pool().iter().filter(|m| m.thread == r.thread).max_by_key(|m| m.received).map(|m| m.id).unwrap_or_default();
                    let (body, files) = self.store.body(id).ok().flatten().unwrap_or_default();
                    rank = crate::sweep::effort(r.tab == Tab::Rest, &body, !files.is_empty());
                    (rank.to_string(), ["Seconds", "Minutes", "Needs a Sit-Down"][rank as usize].to_string())
                }
                _ => (r.account.clone(), r.account.clone()),
            };
            match out.iter_mut().find(|p| p.id == id) {
                Some(o) => o.rows.push(i),
                None => out.push(Part { address: (by == "sender").then(|| r.address.clone()), sort: r.sort.filter(|_| by == "category"), id, name, rank, rows: vec![i] }),
            }
        }
        if by == "day" {
            out.sort_by_key(|o| o.rank);
            if p.order != "oldest" {
                out.reverse();
            }
            return out;
        }
        if by == "effort" {
            out.sort_by_key(|o| o.rank);
            return out;
        }
        let newest = |p: &Part| Reverse(p.rows.iter().map(|i| rows[*i].received).max());
        match p.groups.as_str() {
            "name" => out.sort_by_key(|o| o.name.to_lowercase()),
            "most" => out.sort_by_key(|o| (Reverse(o.rows.len()), newest(o))),
            _ => out.sort_by_key(newest),
        }
        out
    }

    /// Puts the rows in the order chosen, under their headings. They come newest first.
    pub fn arrange(&mut self, mut rows: Vec<Row>) {
        let p = self.layout().clone();
        match p.order.as_str() {
            "oldest" => rows.reverse(),
            "unread" => rows.sort_by_key(|r| !r.unread),
            "subject" => rows.sort_by_key(|r| bare(&r.subject)),
            "name" => rows.sort_by_key(|r| r.name.to_lowercase()),
            _ => {}
        }
        self.hidden.clear();
        // A stable sort, so each part keeps its order.
        rows.sort_by_key(|r| !r.pinned);
        if p.group == "none" {
            self.lines = (0..rows.len()).map(Line::Row).collect();
            self.rows = rows;
            return;
        }
        let now = now();
        let pinned: Vec<usize> = (0..rows.len()).filter(|i| rows[*i].pinned).collect();
        let all: Vec<usize> = (0..rows.len()).filter(|i| !rows[*i].pinned).collect();
        let (mut lines, mut placed): (Vec<Line>, Vec<usize>) = (Vec::new(), Vec::new());
        let mut hidden = HashSet::new();
        let mut said: Vec<Under> = vec![Under::default(); rows.len()];
        let under = |said: &mut Vec<Under>, of: &[usize], by: &str| {
            for i in of {
                match by {
                    "sender" => said[*i].sender = true,
                    "category" => said[*i].category = true,
                    "account" => said[*i].account = true,
                    _ => {}
                }
            }
        };
        let heading = |part: &Part, key: &str, inside: bool, folded: bool| {
            Line::Group(Group {
                key: key.into(),
                name: part.name.clone(),
                address: part.address.clone(),
                sort: part.sort,
                inside,
                threads: part.rows.iter().map(|i| rows[*i].thread).collect(),
                unread: part.rows.iter().filter(|i| rows[**i].unread).count(),
                folded,
            })
        };
        // What's pinned is above every group.
        for i in &pinned {
            lines.push(Line::Row(placed.len()));
            placed.push(*i);
        }
        let mut add = |part: &Part, shown: bool, lines: &mut Vec<Line>| {
            for i in &part.rows {
                if shown {
                    lines.push(Line::Row(placed.len()));
                } else {
                    hidden.insert(rows[*i].thread);
                }
                placed.push(*i);
            }
        };
        for part in self.parts(&p, &p.group, &rows, &all, now) {
            // One message needs no heading. A date does, or the one above it would seem to cover it.
            if part.rows.len() == 1 && !matches!(p.group.as_str(), "day" | "effort") {
                add(&part, true, &mut lines);
                continue;
            }
            under(&mut said, &part.rows, &p.group);
            let key = format!("g:{}", part.id);
            let folded = self.is_folded(&key);
            lines.push(heading(&part, &key, false, folded));
            let inner = if p.inner == "none" || p.inner == p.group { Vec::new() } else { self.parts(&p, &p.inner, &rows, &part.rows, now) };
            // One group inside another says nothing.
            if inner.len() < 2 {
                add(&part, !folded, &mut lines);
                continue;
            }
            for sub in inner {
                if sub.rows.len() == 1 && p.inner != "day" {
                    add(&sub, !folded, &mut lines);
                    continue;
                }
                under(&mut said, &sub.rows, &p.inner);
                let key = format!("{key}/{}", sub.id);
                let shut = self.is_folded(&key);
                if !folded {
                    lines.push(heading(&sub, &key, true, shut));
                }
                add(&sub, !folded && !shut, &mut lines);
            }
        }
        let mut from: Vec<Option<Row>> = rows.into_iter().zip(said).map(|(r, under)| Some(Row { under, ..r })).collect();
        self.rows = placed.into_iter().filter_map(|i| from[i].take()).collect();
        self.hidden = hidden;
        self.lines = lines;
    }

    /// Whether a group is shut. Folding them all leaves which ones differ to be counted from there.
    fn is_folded(&self, key: &str) -> bool {
        // Folding everything leaves the groups inside open, so opening one shows its mail.
        let shut = self.prefs.folded && !key.contains('/');
        shut != self.folds.contains(key)
    }

    pub fn fold(&mut self, key: &str) {
        if !self.folds.remove(key) {
            self.folds.insert(key.into());
        }
        self.list();
    }

    pub fn fold_all(&mut self, shut: bool, tx: &mut Tx) {
        self.folds.clear();
        self.prefer(|p| p.folded = shut, tx);
        tx.scroll_to_instant(LIST, 0.0, 0.0);
    }

    pub fn group_of(&self, key: &str) -> Option<&Group> {
        self.lines.iter().find_map(|l| match l {
            Line::Group(g) if g.key == key => Some(g),
            _ => None,
        })
    }

    /// The rows that aren't folded away.
    pub fn shown_rows(&self) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(|r| !self.hidden.contains(&r.thread))
    }

    /// Groups by sender, or stops grouping.
    pub fn toggle_groups(&mut self, tx: &mut Tx) {
        let to = if self.layout().group == "sender" { "none" } else { "sender" };
        self.arrange_by("group", to, tx);
    }

    pub fn arrange_by(&mut self, what: &str, to: &str, tx: &mut Tx) {
        self.folds.clear();
        let to = to.to_string();
        let rest = self.is_tabbed() && self.tab == Tab::Rest;
        self.prefer(
            |p| {
                let l = if rest { &mut p.rest } else { &mut p.layout };
                match what {
                    "group" => l.group = to,
                    "inner" => l.inner = to,
                    "groups" => l.groups = to,
                    _ => l.order = to,
                }
            },
            tx,
        );
        tx.scroll_to_instant(LIST, 0.0, 0.0);
    }
}

pub fn menu(p: &Layout) -> PopupMenu {
    let of = |what: &str, all: &[(&str, &str)], now: &str, not: &str| {
        all.iter().filter(|(w, _)| *w != not || *w == "none").fold(PopupMenu::new(), |m, (w, name)| m.item(PopupItem::new(format!("{what} {w}"), *name).checked(*w == now)))
    };
    let mut m = PopupMenu::new().submenu("Group By", of("group", &BY, &p.group, ""));
    if p.group != "none" {
        let inner = if p.inner == p.group { "none" } else { &p.inner };
        m = m.submenu("Inside Each Group, Group By", of("inner", &BY, inner, &p.group));
        if p.group != "day" && p.group != "effort" {
            m = m.submenu("Order Groups By", of("groups", &GROUPS, &p.groups, ""));
        }
    }
    m = m.submenu(if p.group == "none" { "Sort By" } else { "Sort Messages By" }, of("order", &ORDER, &p.order, ""));
    if p.group != "none" {
        m = m.separator().item(PopupItem::new("fold all", "Fold All Groups")).item(PopupItem::new("unfold all", "Open All Groups"));
    }
    m
}

pub fn open_menu(s: &mut App, tx: &mut Tx) {
    tx.popup_menu(menu(s.layout()), "arrange", |s: &mut App, picked, tx| match picked.and_then(|p| p.split_once(' ')) {
        Some(("fold", _)) => s.fold_all(true, tx),
        Some(("unfold", _)) => s.fold_all(false, tx),
        Some((what, to)) => s.arrange_by(what, to, tx),
        None => {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_subjects_are_boiled_down() {
        assert_eq!(company("a@mail.news.shop.com"), "shop.com");
        assert_eq!(company("a@mail.shop.co.uk"), "shop.co.uk");
        assert_eq!(bare("Re: FWD: Lunch"), "lunch");
        let now = 1_798_500_000;
        assert_eq!(day(now - 60, now).1, "Today");
        assert_eq!(day(now - 86_400, now).1, "Yesterday");
        assert_eq!(day(now - 4 * 86_400, now).1, "Last 7 Days");
        assert!(day(now - 60 * 86_400, now).0 > day(now - 90 * 86_400, now).0);
    }
}
