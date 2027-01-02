//! A small map over the list: a bar with each category as long as it has mail, and a chip for each to show only that.
//! Several can be on at once, with only what's unread, or not.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::RwLock;

use rune::{Align, El, Icon, PointerPress, PopupItem, PopupMenu, TextEdit, Tx, col, el, icon, row, text, text_input};
use serde::{Deserialize, Serialize};

use crate::app::{App, Row, now};
use crate::mess::Kind;
use crate::store::Change;
use crate::tabs::Tab;
use crate::theme::{Theme, font, icons};

/// How much of each kind is listed, and what someone asked to see.
#[derive(Clone, Debug, Default)]
pub struct Kinds {
    /// Each kind, how many conversations, and how many of them unread.
    pub all: Vec<(Kind, usize, usize)>,
    pub only: Vec<Kind>,
    pub new: bool,
    /// What was picked for each mailbox and tab.
    kept: HashMap<String, (Vec<Kind>, bool)>,
    /// How much is in each tab someone made.
    pub made: Vec<usize>,
    /// What each search for one found, and the newest message there was then.
    found: HashMap<String, (i64, HashSet<i64>)>,
    /// The one being named.
    pub name: Option<(usize, TextEdit)>,
    /// The one a message is being held over.
    held: Option<Kind>,
}

/// A tab or a button someone made: what it looks for, which categories it shows, and whether only what's unread.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Made {
    pub name: String,
    pub asks: String,
    pub kinds: Vec<String>,
    pub new: bool,
    /// Whether it's a tab. Otherwise it's a button on the map.
    pub tab: bool,
}

/// How many tabs of one's own there's room for.
pub const TABS: usize = 4;

/// The colors to choose from, on light and on dark.
pub const COLORS: [(&str, u32, u32); 12] = [
    ("Blue", 0x1d4ed8, 0x7fb0ff), ("Sky", 0x0369a1, 0x67bdf0), ("Teal", 0x0e7490, 0x5cc8dc), ("Green", 0x15803d, 0x6bcb8b), ("Lime", 0x4d7c0f, 0xa7d05c), ("Gold", 0x854d0e, 0xe3bf4f),
    ("Orange", 0xc2410c, 0xfb9a6b), ("Red", 0xb91c1c, 0xff8a85), ("Pink", 0xbe185d, 0xf58bbb), ("Purple", 0x7c3aed, 0xb99cff), ("Indigo", 0x4338ca, 0xa0a4ff), ("Gray", 0x475569, 0xa3b0c2),
];
/// And the pictures.
pub const ICONS: [(&str, &Icon); 20] = [
    ("Tag", &icons::TAG), ("Star", &icons::STAR), ("Bag", &icons::BAG), ("Box", &icons::BOX), ("Card", &icons::MONEY), ("Plane", &icons::PLANE), ("Key", &icons::KEY), ("Warning", &icons::BUG), ("People", &icons::PEOPLE), ("Person", &icons::PERSON),
    ("News", &icons::NEWS), ("Bell", &icons::BELL), ("Calendar", &icons::CALENDAR), ("Gift", &icons::GIFT), ("Sun", &icons::SUN), ("Chat", &icons::CHAT), ("Phone", &icons::PHONE), ("Video", &icons::VIDEO), ("Shield", &icons::SHIELD), ("Feed", &icons::FEED),
];

type Looks = BTreeMap<String, (String, String)>;
/// The ones chosen, for the many places that draw a category and have nothing but its name.
static LOOKS: RwLock<Looks> = RwLock::new(BTreeMap::new());

pub fn keep_looks(l: &Looks) {
    // Tests run side by side, and share this.
    if !cfg!(test) && let Ok(mut all) = LOOKS.write() && *all != *l {
        all.clone_from(l);
    }
}

fn color_in(all: &Looks, name: &str) -> Option<(u32, u32)> {
    let (c, _) = all.get(name)?;
    COLORS.iter().find(|(n, ..)| n == c).map(|(_, a, b)| (*a, *b))
}

pub fn color_for(name: &str) -> Option<(u32, u32)> {
    color_in(&*LOOKS.read().ok()?, name)
}

pub fn icon_for(name: &str) -> Option<&'static Icon> {
    let all = LOOKS.read().ok()?;
    let (_, i) = all.get(name)?;
    ICONS.iter().find(|(n, _)| n == i).map(|(_, i)| *i)
}

impl Made {
    /// A name for it, from what it's made of.
    fn named(&self) -> String {
        let n = if self.asks.is_empty() { self.kinds.join(" and ") } else { self.asks.replace('"', "") };
        let n = if n.is_empty() { "Unread".into() } else { n };
        n.chars().take(18).collect::<String>().trim().to_string()
    }
}

impl App {
    /// Whether the map is over this list.
    pub fn is_mapped(&self) -> bool {
        self.prefs.map && self.is_tabbed() && matches!(self.tab, Tab::Rest | Tab::All | Tab::Mine(_))
    }

    /// Counts what's listed by kind, and leaves only the kinds asked for.
    pub fn keep_kinds(&mut self, rows: &mut Vec<Row>) {
        self.kinds.all.clear();
        if !self.is_mapped() {
            return;
        }
        let mut all: Vec<(Kind, usize, usize)> = Vec::new();
        for r in rows.iter() {
            let Some(k) = self.kind_of(r) else { continue };
            let i = all.iter().position(|(x, ..)| *x == k).unwrap_or_else(|| { all.push((k, 0, 0)); all.len() - 1 });
            all[i].1 += 1;
            all[i].2 += usize::from(r.unread);
        }
        all.sort_by_key(|(k, ..)| k.rank());
        // One that's run out has nothing to show, so it's let go.
        self.kinds.only.retain(|k| all.iter().any(|(x, ..)| x == k));
        if all.iter().all(|(.., n)| *n == 0) {
            self.kinds.new = false;
        }
        if !self.kinds.only.is_empty() || self.kinds.new {
            let (only, new, open) = (self.kinds.only.clone(), self.kinds.new, self.open);
            let keep: Vec<bool> = rows.iter().map(|r| (only.is_empty() || self.kind_of(r).is_some_and(|k| only.contains(&k))) && (!new || r.unread || open == Some(r.thread))).collect();
            let mut keep = keep.into_iter();
            rows.retain(|_| keep.next().unwrap_or(true));
        }
        self.kinds.all = all;
    }

    pub fn is_narrowed(&self) -> bool {
        self.is_mapped() && (self.kinds.new || !self.kinds.only.is_empty())
    }

    /// Shows a kind, or stops. `alone` is instead of whatever else is on.
    pub fn pick_kind(&mut self, k: Kind, alone: bool, tx: &mut Tx) {
        let on = self.kinds.only.contains(&k);
        if alone {
            self.kinds.only = if on && self.kinds.only.len() == 1 { Vec::new() } else { vec![k] };
        } else if on {
            self.kinds.only.retain(|x| *x != k);
        } else {
            self.kinds.only.push(k);
            // All of them on is the same as none.
            if self.kinds.only.len() == self.kinds.all.len() {
                self.kinds.only.clear();
            }
        }
        self.list_kinds(tx);
    }

    pub fn every_kind(&mut self, tx: &mut Tx) {
        (self.kinds.only, self.kinds.new) = (Vec::new(), false);
        self.list_kinds(tx);
    }

    /// Which mailbox and tab is listed, for remembering what was picked there.
    fn kinds_key(&self) -> String {
        format!("{} {:?} {:?}", self.only.as_deref().unwrap_or_default(), self.tab, self.profiles.on)
    }

    /// Goes back to what was picked the last time this mailbox and tab were open.
    pub fn recall_kinds(&mut self) {
        if self.prefs.keeps_kinds {
            (self.kinds.only, self.kinds.new) = self.kinds.kept.get(&self.kinds_key()).cloned().unwrap_or_default();
        }
    }

    /// What a made one's search found, among what's in the inbox.
    pub fn hits_of(&mut self, m: &Made) -> Option<HashSet<i64>> {
        if m.asks.trim().is_empty() {
            return None;
        }
        let newest = self.store.newest_id();
        if let Some((at, hits)) = self.kinds.found.get(&m.asks) && *at == newest {
            return Some(hits.clone());
        }
        let ids: HashSet<i64> = self.store.search_at(&m.asks, true, 5000, now()).unwrap_or_default().into_iter().collect();
        let hits: HashSet<i64> = self.mail.iter().filter(|x| ids.contains(&x.id)).map(|x| x.thread).collect();
        self.kinds.found.insert(m.asks.clone(), (newest, hits.clone()));
        Some(hits)
    }

    pub fn is_made_of(&self, m: &Made, r: &Row, hits: Option<&HashSet<i64>>) -> bool {
        hits.is_none_or(|h| h.contains(&r.thread)) && (!m.new || r.unread || self.open == Some(r.thread)) && (m.kinds.is_empty() || self.kind_of(r).is_some_and(|k| m.kinds.iter().any(|n| n == k.name())))
    }

    pub fn count_made(&mut self, rows: &[Row]) {
        if self.prefs.made.is_empty() {
            return self.kinds.made.clear();
        }
        let all = self.prefs.made.clone();
        self.kinds.made = all.iter().map(|m| {
            if !m.tab {
                return 0;
            }
            let hits = self.hits_of(m);
            rows.iter().filter(|r| self.is_made_of(m, r, hits.as_ref())).count()
        }).collect();
    }

    /// Makes a tab or a button, and asks what to call it.
    pub fn make(&mut self, m: Made, tx: &mut Tx) {
        if m.tab && self.prefs.made.iter().filter(|x| x.tab).count() >= TABS {
            return self.say("There’s room for four tabs of your own. Right-click one to remove it");
        }
        let mut name = m.named();
        let first = name.clone();
        let mut n = 2;
        while self.prefs.made.iter().any(|x| x.name.eq_ignore_ascii_case(&name)) {
            name = format!("{first} {n}");
            n += 1;
        }
        let (i, tab) = (self.prefs.made.len(), m.tab);
        self.prefer(|p| p.made.push(Made { name: name.clone(), ..m }), tx);
        if tab {
            self.turn_tab(Tab::Mine(i), tx);
        }
        let mut e = TextEdit::new(name.clone());
        e.set_selection(0, name.len());
        self.kinds.name = Some((i, e));
        tx.focus("made-name", false);
    }

    pub fn keep_made_name(&mut self, tx: &mut Tx) {
        let Some((i, e)) = self.kinds.name.take() else { return };
        tx.blur();
        let name: String = e.text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(24).collect();
        if name.is_empty() || self.prefs.made.iter().enumerate().any(|(j, m)| j != i && m.name.eq_ignore_ascii_case(&name)) {
            return if !name.is_empty() { self.say("There’s one by that name already") };
        }
        let was = self.prefs.made.get(i).map(|m| m.name.clone()).unwrap_or_default();
        self.prefer(|p| {
            // Its place among the tabs goes by its name.
            for w in p.mine.values_mut() {
                for id in w.order.iter_mut().chain(w.off.iter_mut()).filter(|id| **id == format!("made {was}")) {
                    *id = format!("made {name}");
                }
            }
            if let Some(m) = p.made.get_mut(i) { m.name = name }
        }, tx);
    }

    fn drop_made(&mut self, i: usize, tx: &mut Tx) {
        if i < self.prefs.made.len() {
            self.kinds.name = None;
            self.tab = Tab::All;
            self.prefer(|p| { p.made.remove(i); }, tx);
            self.turn_tab(Tab::All, tx);
        }
    }

    pub fn made_menu(&mut self, i: usize, at: PointerPress, tx: &mut Tx) {
        let Some(m) = self.prefs.made.get(i).cloned() else { return };
        let menu = PopupMenu::new().item(PopupItem::new("name", "Rename…")).item(PopupItem::new("turn", if m.tab { "Make It a Button on the Map" } else { "Make It a Tab" })).separator().item(PopupItem::new("drop", if m.tab { "Remove This Tab" } else { "Remove This Button" }));
        tx.popup_menu(menu, at, move |s: &mut App, picked, tx| match picked {
            Some("name") => {
                let mut e = TextEdit::new(m.name.clone());
                e.set_selection(0, m.name.len());
                s.kinds.name = Some((i, e));
                tx.focus("made-name", false);
            }
            Some("turn") if !m.tab && s.prefs.made.iter().filter(|x| x.tab).count() >= TABS => s.say("There’s room for four tabs of your own. Right-click one to remove it"),
            // A search has nowhere to show on the map.
            Some("turn") if m.tab && !m.asks.is_empty() => s.say("This one’s a search, so it can only be a tab"),
            Some("turn") => {
                s.tab = Tab::All;
                s.prefer(|p| if let Some(m) = p.made.get_mut(i) { m.tab = !m.tab }, tx);
            }
            Some(_) => s.drop_made(i, tx),
            None => {}
        });
    }

    /// Shows what a button on the map was made to show, or stops.
    fn use_made(&mut self, i: usize, tx: &mut Tx) {
        let Some(m) = self.prefs.made.get(i).cloned() else { return };
        if self.is_made_on(&m) {
            return self.every_kind(tx);
        }
        self.kinds.only = self.kinds.all.iter().map(|k| k.0).filter(|k| m.kinds.iter().any(|n| n == k.name())).collect();
        self.kinds.new = m.new;
        if self.kinds.only.is_empty() && !m.kinds.is_empty() {
            self.kinds.new = false;
            return self.say(&format!("Nothing in {} right now", m.name));
        }
        self.list_kinds(tx);
    }

    fn is_made_on(&self, m: &Made) -> bool {
        self.kinds.new == m.new && !(self.kinds.only.is_empty() && !m.kinds.is_empty()) && self.kinds.only.iter().all(|k| m.kinds.iter().any(|n| n == k.name()))
            && self.kinds.all.iter().filter(|k| m.kinds.iter().any(|n| n == k.0.name())).count() == self.kinds.only.len() && (m.new || !m.kinds.is_empty())
    }

    fn keep_menu(&mut self, tx: &mut Tx) {
        let m = Made { kinds: self.kinds.only.iter().map(|k| k.name().to_string()).collect(), new: self.kinds.new, ..Made::default() };
        tx.popup_menu(PopupMenu::new().item(PopupItem::new("button", "As a Button Here")).item(PopupItem::new("tab", "As a Tab")), "kind-keep", move |s: &mut App, picked, tx| if let Some(p) = picked {
            s.make(Made { tab: p == "tab", ..m }, tx);
        });
    }

    /// A message let go over a category: everything from its sender goes there from now on.
    pub fn drop_on_kind(&mut self, thread: i64, k: Kind, tx: &mut Tx) {
        self.kinds.held = None;
        let Some(m) = self.mail.iter().find(|m| m.thread == thread).cloned() else { return };
        if self.is_mine(&m.account, &m.address) {
            return self.say("That one’s from you");
        }
        let since = self.deed_mark();
        let name = if m.name.is_empty() { m.address.clone() } else { m.name.clone() };
        match k {
            Kind::Sort(s) => {
                let person = self.tab_of(&m) == Tab::People;
                let was = self.placed.clone();
                self.sort_sender(&m.address, Some(s));
                if person {
                    self.place(&m.address, Tab::Rest);
                    self.did("Moved a sender to Other", move |s, _| s.placed_back(was));
                }
            }
            Kind::People => {
                let was = self.placed.clone();
                self.sort_sender(&m.address, None);
                self.place(&m.address, Tab::People);
                self.did("Moved a sender to People", move |s, _| s.placed_back(was));
            }
            _ => return self.say("Invitations go there by themselves"),
        }
        let said = format!("Mail from {name} goes under {} now", k.name());
        self.did_as_one(since, &said);
        self.refresh();
        self.done(&said);
        tx.animated();
    }

    fn placed_back(&mut self, was: HashMap<String, String>) {
        self.store.set_setting("tabs", &serde_json::to_string(&was).unwrap_or_default()).ok();
        self.placed = was;
        self.refresh();
    }

    fn look_menu(&self, k: Kind) -> (PopupMenu, PopupMenu) {
        let now = self.prefs.kind_looks.get(k.name()).cloned().unwrap_or_default();
        let c = COLORS.iter().fold(PopupMenu::new(), |m, (n, ..)| m.item(PopupItem::new(format!("color {n}"), *n).checked(now.0 == *n))).separator().item(PopupItem::new("color ", "As It Comes"));
        let i = ICONS.iter().fold(PopupMenu::new(), |m, (n, _)| m.item(PopupItem::new(format!("icon {n}"), *n).checked(now.1 == *n))).separator().item(PopupItem::new("icon ", "As It Comes"));
        (c, i)
    }

    fn set_look(&mut self, name: &str, color: Option<&str>, picture: Option<&str>, tx: &mut Tx) {
        let (name, color, picture) = (name.to_string(), color.map(String::from), picture.map(String::from));
        self.prefer(|p| {
            let l = p.kind_looks.entry(name.clone()).or_default();
            if let Some(c) = color { l.0 = c }
            if let Some(i) = picture { l.1 = i }
            if l.0.is_empty() && l.1.is_empty() { p.kind_looks.remove(&name); }
        }, tx);
    }

    fn list_kinds(&mut self, tx: &mut Tx) {
        self.kinds.kept.insert(self.kinds_key(), (self.kinds.only.clone(), self.kinds.new));
        self.unpick();
        self.list();
        tx.scroll_to_instant(crate::app::LIST, 0.0, 0.0);
        tx.animated();
    }

    fn threads_of_kind(&self, k: Kind) -> Vec<i64> {
        self.rows.iter().filter(|r| self.kind_of(r) == Some(k)).map(|r| r.thread).collect()
    }

    fn kind_menu(&mut self, k: Kind, at: PointerPress, tx: &mut Tx) {
        let (colors, pictures) = self.look_menu(k);
        let menu = PopupMenu::new().item(PopupItem::new("only", format!("Show Only {}", k.name()))).separator()
            .submenu("Color", colors).submenu("Picture", pictures).separator()
            .item(PopupItem::new("read", "Mark All as Read")).item(PopupItem::new("archive", format!("Archive All {}", k.name()))).item(PopupItem::new("delete", format!("Delete All {}", k.name())))
            .separator().item(PopupItem::new("off", "Hide This Map"));
        tx.popup_menu(menu, at, move |s: &mut App, picked, tx| match picked {
            Some("only") => {
                s.kinds.only = vec![k];
                s.list_kinds(tx);
            }
            Some("off") => {
                s.every_kind(tx);
                s.prefer(|p| p.map = false, tx);
                s.say("Hidden. Settings, Look brings it back");
            }
            Some(p) if p.starts_with("color ") => s.set_look(k.name(), Some(&p[6..]), None, tx),
            Some(p) if p.starts_with("icon ") => s.set_look(k.name(), None, Some(&p[5..]), tx),
            Some(what) => {
                // Only what was listed when it was asked. If the kind isn't showing now, nothing is meant.
                let all = s.threads_of_kind(k);
                match what {
                    "read" => s.mark(&all, true),
                    "archive" => s.go(&all, Change::Archive, tx),
                    _ => s.go(&all, Change::Trash, tx),
                }
            }
            None => {}
        });
    }
}

pub fn strip(app: &App, t: &Theme) -> Option<El> {
    if !app.is_mapped() || app.kinds.all.len() < 2 {
        return None;
    }
    let k = &app.kinds;
    let lit = |x: Kind| k.only.is_empty() || k.only.contains(&x);
    let bar = row().w_full().h(7.0).gap(2.0).a11y_hidden().children(k.all.iter().map(|(x, n, _)| {
        let x = *x;
        // A few are never too thin to press, and many don't crowd out the rest.
        el().key(format!("map-{}", x.name())).h_full().grow((*n as f32).sqrt()).flex_basis(0.0).min_w(8.0).radius(3.5).fill(x.color(t).alpha(if lit(x) { 0.9 } else { 0.22 })).hover_brightness(1.15)
            .help(format!("{}, {n}", x.name())).help_delay(0.0)
            .on_press(move |s: &mut App, tx: &mut Tx| s.pick_kind(x, !tx.mods().cmd, tx))
    }));
    let chips = k.all.iter().map(|(x, n, new)| {
        let (x, on) = (*x, k.only.contains(x));
        let c = x.color(t);
        row().key(format!("kind-{}", x.name())).role("button").checked(on).label(format!("{}, {n}, {new} new", x.name())).focusable(true).h(24.0).px(7.0).gap(4.0).items_center().radius(12.0)
            .fill(c.alpha(if on { if t.dark { 0.34 } else { 0.2 } } else if t.dark { 0.13 } else { 0.08 })).border(1.0, c.alpha(if on { 0.8 } else { 0.0 })).hover_brightness(if t.dark { 1.25 } else { 0.96 }).press_scale(0.95)
            .child(icon(x.icon(), 12.0).color(c))
            .child(text(x.name()).font(font(11.5, if on { 700.0 } else { 550.0 })).color(if lit(x) { t.text } else { t.soft }))
            .child(text(n.to_string()).font(font(11.5, if *new > 0 { 700.0 } else { 450.0 })).color(if *new > 0 { c } else { t.soft }))
            .children((k.held == Some(x)).then(|| text("Put it here").font(font(11.5, 700.0)).color(c)))
            .on_payload_hover(move |s: &mut App, h: &rune::PayloadHover, _: &mut Tx| if h.over() { s.kinds.held = Some(x) } else if s.kinds.held == Some(x) { s.kinds.held = None })
            .on_payload_drop_as(move |s: &mut App, d: &crate::diary::Dragged, _, tx: &mut Tx| s.drop_on_kind(d.0, x, tx))
            .on_press(move |s: &mut App, tx: &mut Tx| s.pick_kind(x, false, tx))
            .on_secondary_press(move |s: &mut App, at: PointerPress, tx: &mut Tx| s.kind_menu(x, at, tx))
    });
    let any = k.all.iter().any(|(.., n)| *n > 0);
    let new = any.then(|| row().key("kind-new").role("button").checked(k.new).label("Only unread").help("Only what’s unread").focusable(true).h(24.0).px(9.0).items_center().radius(12.0)
        .fill(if k.new { t.accent } else { t.field }).press_scale(0.95)
        .child(text("Unread").font(font(11.5, 600.0)).color(if k.new { t.on_accent } else { t.text }))
        .on_press(|s: &mut App, tx: &mut Tx| {
            s.kinds.new = !s.kinds.new;
            s.list_kinds(tx);
        }));
    let sets = app.prefs.made.iter().enumerate().filter(|(_, m)| !m.tab).map(|(i, m)| {
        let on = app.is_made_on(m);
        row().key(format!("made-{i}")).role("button").checked(on).label(format!("Show {}", m.name)).focusable(true).h(24.0).px(8.0).gap(4.0).items_center().radius(12.0).fill(if on { t.accent } else { t.accent.alpha(if t.dark { 0.16 } else { 0.1 }) }).press_scale(0.95)
            .child(icon(&icons::STAR, 11.0).color(if on { t.on_accent } else { t.accent })).child(text(m.name.clone()).font(font(11.5, 650.0)).color(if on { t.on_accent } else { t.accent }))
            .on_press(move |s: &mut App, tx: &mut Tx| s.use_made(i, tx))
            .on_secondary_press(move |s: &mut App, at: PointerPress, tx: &mut Tx| s.made_menu(i, at, tx))
    }).collect::<Vec<_>>();
    let keep = (app.is_narrowed() && !app.prefs.made.iter().any(|m| !m.tab && app.is_made_on(m))).then(|| row().key("kind-keep").role("button").label("Keep what’s picked").help("As a button here, or a tab").focusable(true).h(24.0).px(7.0).items_center().radius(12.0).hover(t.hover)
        .child(text("Keep…").font(font(11.5, 650.0)).color(t.accent)).on_press(|s: &mut App, tx: &mut Tx| s.keep_menu(tx)));
    let clear = app.is_narrowed().then(|| row().key("kind-all").role("button").label("Show everything").focusable(true).h(24.0).px(7.0).gap(3.0).items_center().radius(12.0).hover(t.hover)
        .child(icon(&icons::CLOSE, 10.0).color(t.accent)).child(text("Show All").font(font(11.5, 650.0)).color(t.accent)).on_press(|s: &mut App, tx: &mut Tx| s.every_kind(tx)));
    Some(col().key("map").w_full().px(12.0).pt(9.0).pb(3.0).gap(7.0).child(bar)
        .child(row().role("group").label("Categories").focus_group().w_full().gap(5.0).flex_wrap().items_center().children(sets).children(chips).children(new).children(clear).children(keep)))
}

/// The box for what a new tab or button is called.
pub fn naming(app: &App, t: &Theme) -> Option<El> {
    let (_, e) = app.kinds.name.as_ref()?;
    Some(row().key("made-box").w_full().px(12.0).pt(9.0).gap(7.0).items_center()
        .child(row().grow(1.0).min_w(0.0).h(30.0).px(10.0).items_center().radius(8.0).fill(t.field)
            .child(text_input(e, font(13.0, 500.0)).key("made-name").label("What to call it").test_id(crate::shy::PICTURE).placeholder("What to call it", t.faint).on_edit(|s: &mut App| &mut s.kinds.name.as_mut().expect("something is being named").1)
                .single_line().color(t.text).caret(t.accent, t.accent.alpha(0.25)).align_y(Align::Center).no_focus_ring().w_full().h_full().on_submit(|s: &mut App, tx: &mut Tx| s.keep_made_name(tx))))
        .child(crate::pages::button(t, "made-done", "Done", true).on_press(|s: &mut App, tx: &mut Tx| s.keep_made_name(tx))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_is_one_of_those_there_are() {
        let all: Looks = [("Bills".to_string(), ("Pink".to_string(), "Gift".to_string())), ("Offers".into(), ("Plaid".into(), String::new()))].into();
        assert_eq!(color_in(&all, "Bills"), Some((0xbe185d, 0xf58bbb)));
        assert!(color_in(&all, "Offers").is_none() && color_in(&all, "Travel").is_none());
        assert_eq!(Made { kinds: vec!["Bills".into(), "Orders".into()], ..Made::default() }.named(), "Bills and Orders");
        assert_eq!(Made { asks: "from:priya \"page\"".into(), ..Made::default() }.named(), "from:priya page");
    }
}
