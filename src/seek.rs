//! The filters under the search box, and searches that are kept. A filter only writes into the box, so
//! what's asked for is always there to read.

use rune::{El, PointerPress, PopupItem, PopupMenu, TextEdit, Tx, el, icon, row, text};

use crate::app::{App, Page, Shelf, now};
use crate::look::{File, Look, Said, quoted, read};
use crate::theme::{Theme, font, icons};
use crate::ui::side_row;

const MOST: usize = 12;
const TIMES: [(&str, &str); 6] = [("today", "Today"), ("newer:7d", "The Last 7 Days"), ("newer:30d", "The Last 30 Days"), ("this year", "This Year"), ("last year", "Last Year"), ("older:1y", "More Than a Year Ago")];
const SUMS: [(&str, &str); 5] = [("over:20", "Over $20"), ("over:100", "Over $100"), ("over:500", "Over $500"), ("over:1000", "Over $1,000"), ("under:20", "Under $20")];

impl App {
    pub fn read_searches(&mut self) {
        self.searches = self.store.setting("searches").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    }

    fn keep_searches(&self) {
        self.store.set_setting("searches", &serde_json::to_string(&self.searches).unwrap_or_default()).ok();
    }

    pub fn is_kept_search(&self) -> bool {
        let q = self.search.text.trim();
        self.searches.iter().any(|s| s == q)
    }

    /// Keeps what's typed, or lets go of it.
    pub fn keep_search(&mut self) {
        let q = self.search.text.trim().to_string();
        if q.is_empty() {
            return;
        }
        if self.is_kept_search() { self.searches.retain(|s| *s != q) } else { self.searches.push(q) }
        self.keep_searches();
    }

    pub fn drop_search(&mut self, q: &str) {
        self.searches.retain(|s| s != q);
        self.keep_searches();
    }

    pub fn open_search(&mut self, q: &str, tx: &mut Tx) {
        self.turn_to(Page::Read, tx);
        self.choose(None, tx);
        self.search_for(q.into(), tx);
    }

    fn search_for(&mut self, q: String, tx: &mut Tx) {
        self.search = TextEdit::new(q);
        self.list();
        tx.scroll_to_instant(crate::app::LIST, 0.0, 0.0);
    }

    /// Writes one part of the request over, or takes it out.
    fn refine(&mut self, part: &str, with: Option<&str>, tx: &mut Tx) {
        let mut l = read(&self.search.text, now());
        match part {
            "who" => (l.from, l.to) = (None, None),
            "when" => l.when = None,
            "file" => l.file = None,
            _ => l.money = None,
        }
        let rest = l.text();
        self.search_for([rest.as_str(), with.unwrap_or_default()].join(" ").trim().into(), tx);
    }

    /// Who wrote most of what was found.
    fn finders(&self) -> Vec<(String, String)> {
        let mut all: Vec<(&str, &str, usize)> = Vec::new();
        for r in self.rows.iter().filter(|r| !self.is_me(&r.address)) {
            match all.iter_mut().find(|a| a.0 == r.address) {
                Some(a) => a.2 += 1,
                None => all.push((&r.address, &r.name, 1)),
            }
        }
        all.sort_by_key(|a| std::cmp::Reverse(a.2));
        all.into_iter().take(MOST).map(|(a, n, _)| (a.into(), if n.is_empty() { a.into() } else { n.into() })).collect()
    }
}

fn menu(items: impl Iterator<Item = (String, String)>, on: bool, none: &str) -> PopupMenu {
    let m = items.fold(PopupMenu::new(), |m, (id, name)| m.item(PopupItem::new(id, name)));
    if on { m.separator().item(PopupItem::new("none", none)) } else { m }
}

fn told(l: &Look) -> [Option<String>; 4] {
    let bare = |s: &str| {
        let s = s.split_once(':').filter(|(k, _)| k.chars().all(|c| c.is_ascii_alphabetic() || c == '_')).map_or(s, |(_, v)| v).replace('"', "");
        let mut c = s.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    };
    let who = l.from.as_ref().map(|f| format!("From {}", f.is)).or_else(|| l.to.as_ref().map(|f| format!("To {}", f.is)));
    let when = l.when.as_ref().map(|w: &Said<(i64, i64)>| TIMES.iter().find(|t| t.0 == w.said).map_or_else(|| if w.plain { bare(&w.said) } else { w.said.replace(':', " ") }, |t| t.1.into()));
    let much = |c: i64| if c % 100 == 0 { format!("${}", c / 100) } else { format!("${}.{:02}", c / 100, c % 100) };
    let sum = l.money.as_ref().map(|m| if m.is.1 == i64::MAX { format!("Over {}", much(m.is.0)) } else { format!("Under {}", much(m.is.1)) });
    [who, when, l.file.as_ref().map(|f| if f.is == File::Any { "With a File".into() } else { f.is.name().into() }), sum]
}

/// The row of filters, while something's typed.
pub fn filters(app: &App, t: &Theme) -> Option<El> {
    if app.search.text.trim().is_empty() || app.shelf == Shelf::Junk {
        return None;
    }
    let l = read(&app.search.text, now());
    let said = told(&l);
    let chip = |i: usize, id: &'static str, name: &str| {
        let on = said[i].is_some();
        let label = said[i].clone().unwrap_or_else(|| name.into());
        row().key(id).role("button").label(format!("Filter: {label}")).focusable(true).h(26.0).px(9.0).gap(4.0).items_center().radius(13.0)
            .fill(if on { t.accent.alpha(if t.dark { 0.22 } else { 0.12 }) } else { t.field }).hover(t.hover).max_w(210.0)
            .child(text(label).font(font(12.0, if on { 650.0 } else { 500.0 })).color(if on { t.accent } else { t.text }).truncate().min_w(0.0))
            .child(icon(&icons::DOWN, 10.0).color(if on { t.accent } else { t.soft }))
            .on_press(move |s: &mut App, tx: &mut Tx| {
                let m = match id {
                    "seek-who" => menu(s.finders().into_iter().map(|(a, n)| (format!("from:{}", quoted(&a)), n)), on, "Anyone"),
                    "seek-when" => menu(TIMES.iter().map(|(a, b)| ((*a).into(), (*b).into())), on, "Any Time"),
                    "seek-file" => menu(File::EACH.iter().map(|(_, a, b)| (format!("file:{a}"), if *a == "any" { "Any File".into() } else { (*b).into() })), on, "With or Without"),
                    _ => menu(SUMS.iter().map(|(a, b)| ((*a).into(), (*b).into())), on, "Any Amount"),
                };
                tx.popup_menu(m, id, move |s: &mut App, picked, tx| {
                    if let Some(p) = picked {
                        s.refine(&id[5..], (p != "none").then_some(p), tx);
                    }
                });
            })
    };
    Some(row().key("seek").w_full().px(12.0).pt(8.0).pb(2.0).gap(5.0).flex_wrap().items_center()
        .child(chip(0, "seek-who", "Person")).child(chip(1, "seek-when", "Date")).child(chip(2, "seek-file", "File")).child(chip(3, "seek-sum", "Amount")))
}

/// Keeps what's typed in the sidebar, or takes it off.
pub fn keep(app: &App, t: &Theme) -> El {
    let kept = app.is_kept_search();
    let about = if kept { "Take this search off the sidebar" } else { "Keep this search in the sidebar" };
    let asks = app.search.text.trim().to_string();
    let tab = (!app.prefs.made.iter().any(|m| m.asks == asks)).then(|| el().key("seek-tab").role("button").label("Make this search a tab").help("Shows what’s in your inbox that matches, beside People and Other").focusable(true).h(26.0).px(9.0).center().radius(7.0).hover(t.hover)
        .child(text("As a Tab").font(font(12.5, 600.0)).color(t.accent)).on_press(move |s: &mut App, tx: &mut Tx| {
            s.choose(None, tx);
            s.make(crate::kinds::Made { asks: asks.clone(), tab: true, ..Default::default() }, tx);
        }));
    row().children(tab).child(el().key("seek-keep").role("button").label(about).help(about).focusable(true).h(26.0).px(9.0).center().radius(7.0).hover(t.hover)
        .child(text(if kept { "Kept" } else { "Keep" }).font(font(12.5, 600.0)).color(if kept { t.soft } else { t.accent })).on_press(|s: &mut App| s.keep_search()))
}

/// The ones in the sidebar.
pub fn side(app: &App, t: &Theme) -> Vec<El> {
    app.searches.iter().enumerate().map(|(i, q)| {
        let (open, drop) = (q.clone(), q.clone());
        let on = app.page == Page::Read && app.search.text.trim() == q;
        row().w_full().pl(18.0).child(side_row(t, &format!("search-{i}"), &icons::SEARCH, q, 0, on)
            .on_press(move |s: &mut App, tx: &mut Tx| s.open_search(&open, tx))
            .on_secondary_press(move |_: &mut App, at: PointerPress, tx: &mut Tx| {
                let q = drop.clone();
                tx.popup_menu(PopupMenu::new().item(PopupItem::new("drop", "Remove This Search")), at, move |s: &mut App, picked, _| {
                    if picked.is_some() {
                        s.drop_search(&q);
                    }
                });
            }))
    }).collect()
}
