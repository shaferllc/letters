//! Arranging the list: what it's grouped by, what's inside each group, and in what order.

use std::cmp::Reverse;
use std::collections::HashSet;

use rune::{LocalTime, PopupItem, PopupMenu, Tx};

use crate::app::{App, LIST, Row, Shelf, now};
use crate::mess::Kind;
use crate::prefs::Layout;
use crate::tabs::Tab;
use crate::provider::domain;
use crate::sorts::Sort;

pub const BY: [(&str, &str); 8] =
    [("sections", "Sections by Kind"), ("none", "Nothing"), ("sender", "Sender"), ("company", "Company"), ("category", "Category"), ("day", "Date"), ("effort", "Effort"), ("account", "Account")];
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
    /// What it's a section of.
    pub kind: Option<Kind>,
    pub sort: Option<Sort>,
    pub inside: bool,
    /// Who's in it, for when it's shut.
    pub who: String,
    pub threads: Vec<i64>,
    pub unread: usize,
    pub folded: bool,
}

/// One line of the list: a heading, or a conversation by its place in the rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Group(Group),
    Row(usize),
    /// How many more a section has, by its key. None at all puts them away again.
    More(String, usize),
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
    kind: Option<Kind>,
    sort: Option<Sort>,
    rank: i64,
    rows: Vec<usize>,
}

impl App {
    /// How what's listed is arranged. Everything Else has its own way.
    pub fn layout(&self) -> &Layout {
        if self.is_tabbed() && self.tab == Tab::Rest { &self.prefs.rest } else { &self.prefs.layout }
    }

    /// How the list is arranged right now. Sections are for the inbox and Junk. People and invitations
    /// are one kind each, so those go by day.
    fn way(&self) -> Layout {
        let mut p = self.layout().clone();
        if p.group == "sections" {
            let one = self.is_tabbed() && matches!(self.tab, Tab::People | Tab::Invites);
            let fits = self.is_tabbed() || self.shelf == Shelf::Junk && self.mess.is_none() && self.listed.trim().is_empty() && self.sender.is_none();
            if one {
                p.group = "day".into();
            } else if !fits {
                p.group = "none".into();
            }
            p.inner = if one || !fits { "none".into() } else { p.inner };
        }
        p
    }

    /// Whether what's listed is in sections, each with its color.
    pub fn is_sectioned(&self) -> bool {
        self.lines.iter().any(|l| matches!(l, Line::Group(g) if g.kind.is_some()))
    }

    fn parts(&self, p: &Layout, by: &str, rows: &[Row], of: &[usize], now: i64) -> Vec<Part> {
        let mut out: Vec<Part> = Vec::new();
        let mut at: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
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
                "sections" => {
                    let k = self.kind_of(r).unwrap_or(Kind::People);
                    rank = k.rank();
                    (k.name().to_string(), k.name().to_string())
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
            match at.get(&id) {
                Some(o) => out[*o].rows.push(i),
                None => {
                    at.insert(id.clone(), out.len());
                    out.push(Part { address: (by == "sender").then(|| r.address.clone()), kind: self.kind_of(r).filter(|_| by == "sections"), sort: r.sort.filter(|_| by == "category"), id, name, rank, rows: vec![i] });
                }
            }
        }
        if by == "day" {
            out.sort_by_key(|o| o.rank);
            if p.order != "oldest" {
                out.reverse();
            }
            return out;
        }
        if by == "effort" || by == "sections" {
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
        let p = self.way();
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
                    "category" | "sections" => said[*i].category = true,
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
                kind: part.kind,
                sort: part.sort,
                inside,
                who: {
                    let mut who: Vec<&str> = Vec::new();
                    part.rows.iter().for_each(|i| if who.len() < 6 && !who.contains(&rows[*i].name.as_str()) { who.push(&rows[*i].name) });
                    who.join(", ")
                },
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
            if part.rows.len() == 1 && !matches!(p.group.as_str(), "day" | "effort" | "sections") {
                add(&part, true, &mut lines);
                continue;
            }
            under(&mut said, &part.rows, &p.group);
            let key = format!("g:{}", part.id);
            let folded = self.is_folded(&key, part.kind);
            lines.push(heading(&part, &key, false, folded));
            let inner = if p.inner == "none" || p.inner == p.group || part.kind == Some(Kind::People) { Vec::new() } else { self.parts(&p, &p.inner, &rows, &part.rows, now) };
            // A section shows a few lines. The rest wait behind a button.
            let (mut left, mut more) = (match part.kind { Some(k) if !self.opened.contains(&key) => k.most(), _ => usize::MAX }, 0);
            let many = part.kind.is_some_and(|k| inner.len().max(if inner.len() < 2 { part.rows.len() } else { 0 }) > k.most());
            let end = |lines: &mut Vec<Line>, more: usize| if many && !folded { lines.push(Line::More(key.clone(), more)) };
            // One group inside another says nothing.
            if inner.len() < 2 {
                let (first, rest) = part.rows.split_at(part.rows.len().min(left));
                let of = |rows: &[usize]| Part { id: String::new(), name: String::new(), address: None, kind: None, sort: None, rank: 0, rows: rows.to_vec() };
                add(&of(first), !folded, &mut lines);
                add(&of(rest), false, &mut lines);
                end(&mut lines, rest.len());
                continue;
            }
            for sub in inner {
                if left == 0 {
                    more += sub.rows.len();
                    add(&sub, false, &mut lines);
                    continue;
                }
                left -= 1;
                if sub.rows.len() == 1 && p.inner != "day" {
                    add(&sub, !folded, &mut lines);
                    continue;
                }
                under(&mut said, &sub.rows, &p.inner);
                let key = format!("{key}/{}", sub.id);
                // Inside a section, a sender with several is one line to begin with.
                let shut = self.is_folded(&key, None) != part.kind.is_some();
                if !folded {
                    lines.push(heading(&sub, &key, true, shut));
                }
                add(&sub, !folded && !shut, &mut lines);
            }
            end(&mut lines, more);
        }
        let mut from: Vec<Option<Row>> = rows.into_iter().zip(said).map(|(r, under)| Some(Row { under, ..r })).collect();
        self.rows = placed.into_iter().filter_map(|i| from[i].take()).collect();
        self.hidden = hidden;
        self.lines = lines;
    }

    /// Whether a group is shut. Folding them all leaves which ones differ to be counted from there.
    fn is_folded(&self, key: &str, kind: Option<Kind>) -> bool {
        // Folding everything leaves the groups inside open, so opening one shows its mail.
        let shut = (self.prefs.folded || kind.is_some_and(Kind::is_low)) && !key.contains('/');
        shut != self.folds.contains(key)
    }

    pub fn fold(&mut self, key: &str) {
        if !self.folds.remove(key) {
            self.folds.insert(key.into());
        }
        self.keep_folds();
        self.list();
    }

    /// Sections stay as they were left. What's inside one starts over.
    fn keep_folds(&self) {
        let all: Vec<&String> = self.folds.iter().filter(|k| k.starts_with("g:") && !k.contains('/') && !k.contains('@')).collect();
        self.store.set_setting("folds", &serde_json::to_string(&all).unwrap_or_default()).ok();
    }

    pub fn kept_folds(store: &crate::store::Store) -> HashSet<String> {
        store.setting("folds").and_then(|f| serde_json::from_str(&f).ok()).unwrap_or_default()
    }

    /// Shows all of a section, or only its first few again.
    pub fn show_more(&mut self, key: &str) {
        if !self.opened.remove(key) {
            self.opened.insert(key.into());
        }
        self.list();
    }

    pub fn fold_all(&mut self, shut: bool, tx: &mut Tx) {
        self.folds.clear();
        // Some sections begin shut, so opening them all says so for those.
        if !shut && self.way().group == "sections" {
            self.folds.extend([Sort::Social, Sort::Letters, Sort::Offers].map(|s| format!("g:{}", s.name())));
        }
        self.keep_folds();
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
        // Back to how it was, which is in sections unless someone never had them.
        let to = match self.layout().group.as_str() { "sender" if self.store.setting("sections begun").is_some() => "sections", "sender" => "none", _ => "sender" };
        self.arrange_by("group", to, tx);
    }

    pub fn arrange_by(&mut self, what: &str, to: &str, tx: &mut Tx) {
        self.folds.clear();
        self.keep_folds();
        let to = to.to_string();
        let rest = self.is_tabbed() && self.tab == Tab::Rest;
        self.prefer(
            |p| {
                let l = if rest { &mut p.rest } else { &mut p.layout };
                match what {
                    "group" => {
                        if to == "sections" && l.inner == "none" {
                            l.inner = "sender".into();
                        }
                        l.group = to;
                    }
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
        all.iter().filter(|(w, _)| (*w != not || *w == "none") && (what == "group" || *w != "sections")).fold(PopupMenu::new(), |m, (w, name)| m.item(PopupItem::new(format!("{what} {w}"), *name).checked(*w == now)))
    };
    let mut m = PopupMenu::new().submenu("Group By", of("group", &BY, &p.group, ""));
    if p.group != "none" {
        let inner = if p.inner == p.group { "none" } else { &p.inner };
        m = m.submenu("Inside Each Group, Group By", of("inner", &BY, inner, &p.group));
        if !matches!(p.group.as_str(), "day" | "effort" | "sections") {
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
