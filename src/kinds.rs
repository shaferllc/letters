//! A small map over the list: a bar with each category as long as it has mail, and a chip for each to show only that.
//! Several can be on at once, with only what's unread, or not.

use rune::{El, PointerPress, PopupItem, PopupMenu, Tx, col, el, icon, row, text};

use crate::app::{App, Row};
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
}

impl App {
    /// Whether the map is over this list.
    pub fn is_mapped(&self) -> bool {
        self.prefs.map && self.is_tabbed() && matches!(self.tab, Tab::Rest | Tab::All)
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

    fn list_kinds(&mut self, tx: &mut Tx) {
        self.unpick();
        self.list();
        tx.scroll_to_instant(crate::app::LIST, 0.0, 0.0);
        tx.animated();
    }

    fn threads_of_kind(&self, k: Kind) -> Vec<i64> {
        self.rows.iter().filter(|r| self.kind_of(r) == Some(k)).map(|r| r.thread).collect()
    }

    fn kind_menu(&mut self, k: Kind, at: PointerPress, tx: &mut Tx) {
        let menu = PopupMenu::new().item(PopupItem::new("only", format!("Show Only {}", k.name()))).separator()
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
    let clear = app.is_narrowed().then(|| row().key("kind-all").role("button").label("Show everything").focusable(true).h(24.0).px(7.0).gap(3.0).items_center().radius(12.0).hover(t.hover)
        .child(icon(&icons::CLOSE, 10.0).color(t.accent)).child(text("Show All").font(font(11.5, 650.0)).color(t.accent)).on_press(|s: &mut App, tx: &mut Tx| s.every_kind(tx)));
    Some(col().key("map").w_full().px(12.0).pt(9.0).pb(3.0).gap(7.0).child(bar)
        .child(row().role("group").label("Categories").focus_group().w_full().gap(5.0).flex_wrap().items_center().children(chips).children(new).children(clear)))
}
