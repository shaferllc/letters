//! The shape of the window: how wide the sidebar and the list are, the sidebar as pictures only, arranging it where it is,
//! layouts to pick from, and a picture in Settings of what an arrangement looks like.

use std::time::Duration;

use rune::{Beat, Color, Drag, El, Icon, LoopSpec, Phase, ScrollSpec, Sequence, Tx, col, el, icon, row, text};
use rune_kit::Kit;
use rune_kit::ScrollBar as _;

use crate::app::{App, Page, Shelf};
use crate::mess::Mess;
use crate::mine::{PLACES, Way, catalog, heading_of, is_line};
use crate::piles::Pile;
use crate::prefs::Prefs;
use crate::theme::{Theme, font, icons};
use crate::ui::{BAR_H, LIST_W, SIDE_W, command, icon_button};

/// How wide the sidebar is with pictures only. The window's own buttons have to fit over it.
const RAIL: f32 = 78.0;
const SIDE: (f32, f32) = (190.0, 360.0);
const LIST: (f32, f32) = (280.0, 640.0);
/// What a message needs beside the list, at the least, and one being written.
const READING: f32 = 456.0;
const WRITING: f32 = 576.0;
/// How long the sidebar is held down before it can be arranged.
pub const HOLD: Duration = Duration::from_millis(900);
/// How tall a row is while it's being arranged.
const TALL: f32 = 32.0;
const PARTS: [(&str, &str); 3] = [("side", "Your Mail"), ("side-folders", "Folders"), ("side-tools", "Tools")];

/// What's being pulled wider or narrower, and how wide it is now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pull {
    side: bool,
    from: f32,
    wide: f32,
}

/// The sidebar while it's arranged where it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wiggle {
    held: Option<(&'static str, String, usize, f32)>,
}

/// A row of the sidebar in a few words, for where it's drawn small.
struct Item {
    id: String,
    glyph: &'static Icon,
    name: String,
    count: usize,
    on: bool,
}

pub fn side_w(app: &App) -> f32 {
    if let Some(p) = app.pull_wide.filter(|p| p.side) {
        return shown(p.wide);
    }
    match app.prefs.side_show.as_str() {
        "icons" => RAIL,
        "hidden" => 0.0,
        _ if app.prefs.side_wide > 0 => (app.prefs.side_wide as f32).clamp(SIDE.0, SIDE.1),
        _ => SIDE_W,
    }
}

/// What a pull comes to: pictures only when it's narrow, and nothing at the edge.
fn shown(w: f32) -> f32 {
    if w < 40.0 { 0.0 } else if w < 145.0 { RAIL } else { w.clamp(SIDE.0, SIDE.1) }
}

/// How wide the list is. By itself, it has all the room there is.
pub fn list_w(app: &App) -> f32 {
    let room = app.space.get().0 - side_w(app);
    if is_spread(app) {
        return room.max(LIST.0);
    }
    let own = match (app.pull_wide.filter(|p| !p.side), app.prefs.list_wide) {
        (Some(p), _) => p.wide,
        (None, n) if n > 0 => n as f32,
        _ => match app.prefs.wide.as_str() { "narrow" => 320.0, "wide" => 450.0, _ => LIST_W },
    };
    own.clamp(LIST.0, LIST.1).min((room * 0.6).max(LIST.0))
}

/// Whether the list has the window to itself until something's opened.
pub fn is_spread(app: &App) -> bool {
    app.prefs.tucks && app.page == Page::Read && app.picked.is_empty() && (app.open.is_none() || app.letters.is_empty())
}

/// Whether there isn't room for the list and a message at once.
pub fn is_tight(app: &App, writing: bool) -> bool {
    let list = match app.prefs.list_wide { n if n > 0 => n as f32, _ => LIST_W };
    app.space.get().0 - side_w(app) - list < if writing { WRITING } else { READING }
}

impl App {
    /// Goes from the whole sidebar to pictures, to none, and back.
    pub fn next_side(&mut self, tx: &mut Tx) {
        let next = match self.prefs.side_show.as_str() { "" => "icons", "icons" => "hidden", _ => "" };
        self.wiggle = None;
        self.prefer(|p| p.side_show = next.into(), tx);
        tx.animated();
    }

    fn pull_side(&mut self, side: bool, d: &Drag, tx: &mut Tx) {
        match d.phase {
            // Twice puts it back.
            Phase::Down if d.clicks > 1 => {
                self.pull_wide = None;
                self.prefer(|p| if side { (p.side_wide, p.side_show) = (0, String::new()) } else { (p.list_wide, p.wide) = (0, String::new()) }, tx);
                tx.animated();
            }
            Phase::Down => {
                let from = if side { side_w(self) } else { list_w(self) };
                self.pull_wide = Some(Pull { side, from, wide: from });
            }
            Phase::Move => if let Some(p) = &mut self.pull_wide { p.wide = p.from + d.dx },
            Phase::Up => if let Some(p) = self.pull_wide.take().filter(|p| (p.wide - p.from).abs() > 1.0) {
                if side {
                    let w = shown(p.wide);
                    self.prefer(|p| {
                        p.side_show = if w == 0.0 { "hidden" } else if w == RAIL { "icons" } else { "" }.into();
                        if w > RAIL { p.side_wide = w as i64 }
                    }, tx);
                } else {
                    self.prefer(|x| x.list_wide = p.wide.clamp(LIST.0, LIST.1) as i64, tx);
                }
            },
        }
    }

    pub fn start_wiggle(&mut self, tx: &mut Tx) {
        if self.prefs.side_show != "" {
            self.prefer(|p| p.side_show.clear(), tx);
        }
        self.wiggle = Some(Wiggle::default());
        tx.animated();
    }

    /// What shows in a part of the sidebar, as it's arranged.
    fn items(&self, word: &str) -> Vec<Item> {
        let names = catalog(self, word);
        self.in_order(word).into_iter().filter_map(|id| {
            let name = heading_of(&id).map(str::to_string).or_else(|| names.iter().find(|(i, _)| *i == id).map(|(_, n)| n.clone()))?;
            let (glyph, count, on) = self.about_item(&id);
            Some(Item { id, glyph, name, count, on })
        }).collect()
    }

    fn about_item(&self, id: &str) -> (&'static Icon, usize, bool) {
        let at = |p: Page| self.page == p;
        let on = |s: Shelf| at(Page::Read) && self.shelf == s;
        let junk = |m: Mess| on(Shelf::Junk) && self.mess == Some(m);
        match id {
            "today" => (&icons::SUN, 0, at(Page::Today) || at(Page::Pass)),
            "inbox" => (&icons::INBOX, self.side_count("inbox", self.counts().0, || self.mail.iter().filter(|m| !m.seen).count()), on(Shelf::Inbox)),
            "gate" => (&icons::PEOPLE, self.callers(None).len(), at(Page::Gate) || on(Shelf::Door)),
            "pins" => (&icons::PIN, 0, on(Shelf::Pins)),
            "show-later" => (&icons::REPLY, self.in_pile(Pile::Later), on(Shelf::Later)),
            "show-aside" => (&icons::BOX, self.in_pile(Pile::Aside), on(Shelf::Aside)),
            "snoozed" => (&icons::CLOCK, self.snoozed(), on(Shelf::Snoozed)),
            "agenda" => (&icons::CALENDAR, 0, at(Page::Agenda)),
            "drafts" => (&icons::DRAFT, self.drafts.len() + self.scheduled.len(), at(Page::Drafts)),
            "sent" => (&icons::SENT, 0, on(Shelf::Sent)),
            "trash" => (&icons::TRASH, 0, at(Page::Room) && self.room.tab == crate::room::Tab::Trash),
            "folders" => (&icons::BOX, 0, at(Page::Places)),
            "kept" => (&icons::ARCHIVE, 0, on(Shelf::Archive)),
            "digest" => (&icons::NEWS, 0, on(Shelf::Digest)),
            "junk" => (&icons::BIN, 0, on(Shelf::Junk) && !junk(Mess::Blocked)),
            "blocked" => (&icons::BLOCK, 0, junk(Mess::Blocked)),
            "suspects" => (&icons::SHIELD, self.suspected(), on(Shelf::Suspects)),
            "own" => (&icons::TAG, 0, false),
            "feeds" => (&icons::FEED, self.feeds.new, at(Page::Feeds)),
            "files" => (&icons::CLIP, 0, at(Page::Files)),
            "money" => (&icons::MONEY, 0, at(Page::Subs) || at(Page::Purse)),
            "privacy" => (&icons::SHIELD, 0, at(Page::Guard)),
            "dev" => (&icons::BUG, 0, at(Page::Dev)),
            "trips" => (&icons::PLANE, 0, at(Page::Trips)),
            "projects" => (&icons::LIST, 0, at(Page::Plans)),
            "folk" => (&icons::PERSON, 0, at(Page::Folk)),
            "room" => (&icons::BAG, 0, at(Page::Room)),
            "ai" => (&icons::ASK, self.thinking.len(), at(Page::Ai)),
            _ => (&icons::LIST, 0, false),
        }
    }

    /// Whether there's anything to show for a row that only comes up when there is.
    fn has_item(&self, i: &Item) -> bool {
        match i.id.as_str() {
            "gate" | "show-later" | "show-aside" | "snoozed" | "suspects" => i.count > 0 || i.on,
            "digest" => !self.digest.is_empty(),
            "blocked" => i.on || self.junk.iter().any(|m| self.is_turned_away(&m.address)),
            "dev" => self.here.tools,
            "ai" => self.can_ask() || !self.uses.is_empty(),
            "own" => false,
            _ => true,
        }
    }

    /// Puts something at a place among those that show.
    fn place_mine(&mut self, word: &str, id: &str, to: usize, tx: &mut Tx) {
        let shown = self.in_order(word);
        let Some(there) = shown.get(to.min(shown.len().saturating_sub(1))).cloned() else { return };
        let all = self.way_of(word).order;
        if let (Some(a), Some(b)) = (all.iter().position(|x| x == id), all.iter().position(|x| *x == there)) {
            self.move_mine(word, id, b as i64 - a as i64, tx);
        }
    }
}

/// The edge between two columns, to pull. It's wider than it looks, so it's easy to take hold of.
pub fn edge(app: &App, t: &Theme, side: bool) -> El {
    let x = if side { side_w(app) } else { side_w(app) + list_w(app) };
    let on = app.pull_wide.is_some_and(|p| p.side == side);
    row().key(if side { "edge-side" } else { "edge-list" }).a11y_hidden().pin(Some((x - 4.0).max(0.0)), Some(0.0), None, Some(0.0)).w(9.0).justify_center().cursor(rune::Cursor::ResizeColumn).hover_group()
        .child(el().w(3.0).h_full().fill(t.accent).group_opacity(if on { 1.0 } else { 0.0 }, 1.0))
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.pull_side(side, d, tx))
}

/// A strip over everything when there's no sidebar, where the window's own buttons go and where it's brought back.
pub fn cap(t: &Theme, lights: f32, hair: f32) -> El {
    col().w_full().child(row().w_full().h(36.0).pl(if lights > 0.0 { lights + 8.0 } else { 10.0 }).items_center().fill(t.side).window_drag()
        .child(icon_button(t, "side-next", "Show the Sidebar", &icons::SIDE))
        .child(icon_button(t, "write", "New Message (C)", &icons::WRITE)))
        .child(el().w_full().h(hair).fill(t.edge))
}

/// The sidebar as pictures, each with its name as soon as it's pointed at.
pub fn rail(app: &App, t: &Theme, kit: &Kit, lights: f32, hair: f32) -> El {
    let one = |i: Item| {
        let (id, tip) = (i.id.clone(), if i.count > 0 { format!("{}, {}", i.name, i.count) } else { i.name.clone() });
        let goes: Option<&'static str> = PLACES.iter().flat_map(|p| p.ids()).find(|x| *x == id);
        let e = el().key(format!("rail-{id}")).role("button").label(tip.clone()).help(tip).help_delay(0.0).focusable(true).size(42.0, 34.0).center().radius(9.0).press_scale(0.92)
            .child(icon(i.glyph, 19.0).color(if i.on { t.accent } else { t.soft }))
            .children((i.count > 0 && app.prefs.side_counts).then(|| row().pin(None, Some(2.0), Some(1.0), None).h(14.0).min_w(14.0).px(3.5).center().radius(7.0).fill(if i.on { t.accent } else { t.field }).child(text(if i.count > 99 { "99+".to_string() } else { i.count.to_string() }).font(font(9.0, 700.0)).color(if i.on { t.on_accent } else { t.soft }))))
            .on_press(move |s: &mut App, tx: &mut Tx| if id == "inbox" { s.choose(None, tx) } else if let Some(g) = goes { s.command(g, tx) });
        if i.on { e.fill(t.accent.alpha(if t.dark { 0.18 } else { 0.11 })) } else { e.hover(t.hover) }
    };
    let gap = || el().w(22.0).h(hair.max(1.0)).fill(t.edge).my(5.0);
    let mut all: Vec<El> = Vec::new();
    for (n, (word, _)) in PARTS.iter().enumerate() {
        if n > 0 { all.push(gap()) }
        for i in app.items(word) {
            if is_line(&i.id) || heading_of(&i.id).is_some() {
                all.push(gap());
            } else if app.has_item(&i) {
                let inbox = i.id == "inbox";
                all.push(one(i));
                if inbox {
                    // Each mailbox by its color, without the ones with nothing new when there are many.
                    let (_, each) = app.counts();
                    let mine: Vec<_> = app.arranged("mailboxes", app.accounts.iter().filter(|a| app.shows(None, &a.email)).map(|a| (a.email.as_str(), a)).collect());
                    let many = mine.len() > 5;
                    all.extend(mine.into_iter().filter(|a| !many || each.get(a.email.as_str()).is_some_and(|n| *n > 0) || app.only.as_deref() == Some(a.email.as_str())).take(8).map(|a| {
                        let (on, pick) = (app.only.as_deref() == Some(a.email.as_str()), a.email.clone());
                        el().key(format!("rail-{}", a.email)).role("button").label(a.email.clone()).help(a.email.clone()).help_delay(0.0).focusable(true).size(42.0, 22.0).center().radius(7.0).hover(t.hover)
                            .child(el().size(if on { 13.0 } else { 9.0 }, if on { 13.0 } else { 9.0 }).radius(6.5).fill(app.color_of(&a.email)))
                            .on_press(move |s: &mut App, tx: &mut Tx| s.choose(Some(pick.clone()), tx))
                    }));
                }
            }
        }
    }
    col().w(RAIL).h_full().fill(t.side).items_center()
        .child(el().w_full().h(if lights > 0.0 { 40.0 } else { 10.0 }).window_drag())
        .child(icon_button(t, "write", "New Message (C)", &icons::WRITE))
        .child(col().key("side").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).scroll_edge_fade(20.0).child(col().role("navigation").label("Mailboxes").w_full().items_center().gap(2.0).py(8.0).children(all)).scroll_bar(kit))
        .child(col().items_center().gap(2.0).py(8.0)
            .children(app.updates.ready.as_ref().map(|r| icon_button(t, "update", &format!("Letters {} Is Ready", r.version), &icons::GIFT)))
            .children(app.last_deed().map(|d| icon_button(t, "undo-last", &format!("Undo: {d} (Z)"), &icons::UNDO).on_press(command("undo-archive"))))
            .child(icon_button(t, "check", "Check for Mail", &icons::REFRESH))
            .child(icon_button(t, "settings", "Settings (⌘,)", &icons::GEAR))
            .child(icon_button(t, "side-next", "Hide the Sidebar", &icons::SIDE)))
}

static SHAKE: [[Beat; 3]; 2] = [
    [Beat::new(0.0).rotate(-0.011), Beat::new(0.14).rotate(0.011), Beat::new(0.28).rotate(-0.011)],
    [Beat::new(0.0).rotate(0.01), Beat::new(0.16).rotate(-0.01), Beat::new(0.32).rotate(0.01)],
];

/// The sidebar while it's arranged: everything wiggles, and is dragged where it's wanted.
pub fn wiggling(app: &App, t: &Theme, kit: &Kit, lights: f32, hair: f32) -> El {
    let held = app.wiggle.as_ref().and_then(|w| w.held.as_ref());
    let mut all: Vec<El> = Vec::new();
    for (word, title) in PARTS {
        all.push(text(title).role("heading").font(font(12.0, 600.0)).color(t.soft).pl(8.0).pt(10.0).pb(3.0));
        let place = crate::mine::place(word).unwrap_or(&PLACES[0]);
        let mut items = app.items(word);
        let n = items.len();
        let mine = held.filter(|h| h.0 == word);
        let to = mine.map(|h| ((h.2 as f32 + (h.3 / TALL).round()).clamp(0.0, n.saturating_sub(1) as f32)) as usize);
        if let (Some(h), Some(to)) = (mine, to) && h.2 < n {
            let x = items.remove(h.2);
            items.insert(to, x);
        }
        all.extend(items.into_iter().enumerate().map(|(at, i)| {
            let lifted = mine.is_some_and(|h| h.1 == i.id);
            let (id, gone) = (i.id.clone(), i.id.clone());
            let line = is_line(&i.id);
            let stays = place.has_to_stay(&i.id);
            let inside = row().w_full().h(28.0).px(8.0).gap(8.0).items_center().radius(8.0).fill(if lifted { t.bg } else { t.field.alpha(if t.dark { 0.07 } else { 0.05 }) })
                .children((!line && heading_of(&i.id).is_none()).then(|| icon(i.glyph, 15.0).color(t.soft)))
                .child(if line { el().grow(1.0).h(1.0).fill(t.faint) } else { text(i.name.clone()).font(font(12.5, 500.0)).color(t.text).truncate().grow(1.0).min_w(0.0) })
                .children((!stays).then(|| el().key(format!("wiggle-off-{}", i.id)).role("button").label(format!("Hide {}", i.name)).help("Hide it").help_delay(0.0).focusable(true).size(18.0, 18.0).center().radius(9.0).fill(t.hover).hover(t.danger.alpha(0.3)).child(icon(&icons::CLOSE, 9.0).color(t.text))
                    .on_press(move |s: &mut App, tx: &mut Tx| { s.show_mine(word, &gone, false, tx); tx.animated(); })));
            let inside = if lifted { inside.shadow(3.0, 12.0, t.shadow.alpha(0.3)) } else if app.prefs.motion == "none" { inside } else { inside.looping(LoopSpec::sequence(Sequence::new(&SHAKE[at % 2]))) };
            let r = row().key(format!("wiggle-{}", i.id)).label(format!("Drag {}", i.name)).w_full().h(TALL).items_center().cursor(rune::Cursor::Grab).child(inside)
                .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
                    let Some(w) = &mut s.wiggle else { return };
                    match d.phase {
                        Phase::Down => w.held = None,
                        Phase::Move => match &mut w.held {
                            Some(h) => h.3 = d.dy,
                            None => w.held = Some((word, id.clone(), at, d.dy)),
                        },
                        Phase::Up => if let Some(h) = w.held.take() {
                            let to = (h.2 as f32 + (h.3 / TALL).round()).max(0.0) as usize;
                            s.place_mine(word, &h.1, to, tx);
                        },
                    }
                });
            match (lifted, mine, to) {
                (true, Some(h), Some(to)) => r.offset(0.0, h.3 - (to as f32 - h.2 as f32) * TALL).paint_order(2),
                _ => r,
            }
        }));
        // What's been hidden waits to be put back.
        let w = app.way_of(word);
        let names = catalog(app, word);
        let off: Vec<(String, String)> = w.order.iter().filter(|id| w.off.contains(id)).filter_map(|id| names.iter().find(|(i, _)| i == id).cloned()).filter(|(id, _)| !is_line(id)).collect();
        if !off.is_empty() {
            all.push(row().w_full().gap(5.0).py(4.0).flex_wrap().children(off.into_iter().map(|(id, name)| {
                row().key(format!("wiggle-on-{id}")).role("button").label(format!("Show {name}")).focusable(true).h(23.0).px(8.0).gap(4.0).items_center().radius(11.5).border(1.0, t.edge).hover(t.hover)
                    .child(icon(&icons::ADD, 9.0).color(t.accent)).child(text(name).font(font(11.5, 550.0)).color(t.soft))
                    .on_press(move |s: &mut App, tx: &mut Tx| { s.show_mine(word, &id, true, tx); tx.animated(); })
            })));
        }
    }
    col().w(side_w(app)).h_full().fill(t.side)
        .child(row().w_full().h(BAR_H).pl(if lights > 0.0 { lights + 8.0 } else { 14.0 }).pr(10.0).items_center().window_drag().child(el().grow(1.0))
            .child(crate::pages::button(t, "wiggle-done", "Done", true).h(26.0).on_press(|s: &mut App, tx: &mut Tx| { s.wiggle = None; tx.animated(); })))
        .child(col().key("side").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(col().w_full().px(8.0).pb(12.0).children(all)).scroll_bar(kit))
        .child(el().w_full().h(hair).fill(t.edge))
        .child(row().w_full().px(14.0).py(9.0).child(text("Drag to move. Press × to hide.").font(font(12.0, 450.0)).color(t.soft)))
}

// Ready-made

/// A layout to pick: its name, what it's for, and what it changes.
pub struct Ready {
    pub name: &'static str,
    pub about: &'static str,
    /// Full, icons or hidden; whether the list hides while a message is open; compact, comfortable or roomy rows.
    side: &'static str,
    tucks: bool,
    rows: &'static str,
    list: i64,
    hover: &'static str,
    map: bool,
    counts: bool,
    /// What's in each place, in order. A place that isn't here is as it comes.
    places: &'static [(&'static str, &'static [&'static str])],
}

const PLAIN: Ready = Ready { name: "", about: "", side: "", tucks: false, rows: "", list: 0, hover: "icons", map: true, counts: true, places: &[] };

pub const READY: [Ready; 10] = [
    Ready { name: "Classic", about: "How Letters comes", ..PLAIN },
    Ready { name: "Minimal", about: "Pictures on the left, and few buttons", side: "icons", map: false, places: &[
        ("side", &["today", "inbox", "pins", "drafts", "sent"]), ("side-tools", &["feeds", "files"]), ("side-folders", &["kept", "junk"]), ("hover", &["archive", "delete", "more"]), ("bar", &["reply", "archive", "delete", "snooze"])], ..PLAIN },
    Ready { name: "Reader", about: "One message at a time, across the window", side: "hidden", tucks: true, rows: "roomy", map: false, places: &[("hover", &["archive", "delete", "more"])], ..PLAIN },
    Ready { name: "Calm", about: "No numbers, no chips, and little to press", rows: "roomy", hover: "off", map: false, counts: false, places: &[
        ("parts", &["mail"]), ("side", &["today", "inbox", "agenda", "drafts", "sent"]), ("tabs", &["tab-people", "tab-all"]), ("bar", &["reply", "archive", "delete"])], ..PLAIN },
    Ready { name: "Triage", about: "Every button, to clear mail fast", rows: "compact", list: 440, places: &[
        ("hover", &["archive", "delete", "block-gone", "snooze", "leave", "later", "mark", "more"]), ("side", &["today", "inbox", "gate", "show-later", "show-aside", "snoozed", "-1", "pins", "drafts", "sent", "trash"])], ..PLAIN },
    Ready { name: "Wide List", about: "More of each message before you open it", side: "icons", list: 540, ..PLAIN },
    Ready { name: "Planner", about: "Your day first: calendar, replies and lists", places: &[
        ("parts", &["mail", "lists", "people", "folders", "tools"]), ("side", &["today", "agenda", "show-later", "snoozed", "-1", "inbox", "pins", "show-aside", "drafts", "sent"]), ("side-tools", &["projects", "trips", "folk", "money"]), ("hover", &["archive", "snooze", "later", "aside", "more"])], ..PLAIN },
    Ready { name: "Newsroom", about: "Feeds and newsletters up front", tucks: true, places: &[
        ("parts", &["mail", "tools", "folders"]), ("side-tools", &["feeds", "files", "room"]), ("tabs", &["tab-rest", "tab-people", "tab-all"]), ("hover", &["archive", "leave", "delete", "more"])], ..PLAIN },
    Ready { name: "Workshop", about: "For building things: what broke, and projects", side: "", rows: "compact", places: &[
        ("parts", &["mail", "tools", "folders"]), ("side-tools", &["dev", "projects", "ai", "files", "privacy"]), ("hover", &["archive", "reply", "snooze", "mark", "more"])], ..PLAIN },
    Ready { name: "Correspondent", about: "People first, and answering them", list: 400, map: false, places: &[
        ("parts", &["mail", "people", "folders", "tools"]), ("side", &["inbox", "show-later", "drafts", "sent", "-1", "today", "agenda", "pins", "snoozed"]), ("side-tools", &["folk", "projects", "files"]), ("tabs", &["tab-people", "tab-invites", "tab-all"]), ("hover", &["reply", "later", "archive", "delete", "more"]), ("bar", &["reply", "reply-all", "forward", "later", "note", "archive", "delete"])], ..PLAIN },
];

impl Ready {
    /// Changes what a layout is about, and leaves the rest: your tabs, keys, colors and menus.
    fn put(&self, p: &mut Prefs) {
        p.side_show = self.side.into();
        (p.side_wide, p.list_wide, p.tucks) = (0, self.list, self.tucks);
        (p.compact, p.airy) = (self.rows == "compact", self.rows == "roomy");
        (p.hover, p.map, p.side_counts) = (self.hover.into(), self.map, self.counts);
        p.wide.clear();
        for word in ["parts", "side", "side-folders", "side-tools", "tabs", "hover", "bar"] {
            p.mine.remove(word);
        }
        for (word, ids) in self.places {
            let all = crate::mine::place(word).map(|p| p.ids().collect::<Vec<_>>()).unwrap_or_default();
            let off = all.into_iter().filter(|i| !ids.contains(i)).map(String::from).collect();
            p.mine.insert((*word).into(), Way { order: ids.iter().map(|i| (*i).to_string()).collect(), off, up: Vec::new() });
        }
    }

    /// Whether this is how things are.
    fn is_on(&self, p: &Prefs) -> bool {
        let mut q = p.clone();
        self.put(&mut q);
        q == *p
    }
}

impl App {
    pub fn pick_layout(&mut self, i: usize, tx: &mut Tx) {
        let Some(r) = READY.get(i) else { return };
        let was = self.prefs.clone();
        self.tab = crate::tabs::Tab::All;
        self.wiggle = None;
        self.prefer(|p| r.put(p), tx);
        self.menus = u64::MAX;
        self.list();
        self.did("Changed the layout", move |s, tx| { s.prefer(|p| *p = was, tx); s.menus = u64::MAX; s.list(); });
        self.done(&format!("{} it is. ⌘Z puts yours back", r.name));
    }
}

/// A window drawn small, as a layout would have it.
fn small(t: &Theme, r: &Ready, w: f32, h: f32) -> El {
    let bar = |w: f32, c: Color| el().w(w).h(3.0).radius(1.5).fill(c);
    let n = r.places.iter().find(|(p, _)| *p == "side").map_or(8, |(_, i)| i.len()).min(9);
    let side = match r.side {
        "hidden" => None,
        "icons" => Some(col().w(w * 0.09).h_full().py(7.0).gap(4.0).items_center().fill(t.side).children((0..n).map(|i| el().size(5.0, 5.0).radius(1.5).fill(if i == 1 { t.accent } else { t.faint })))),
        _ => Some(col().w(w * 0.23).h_full().px(5.0).py(7.0).gap(4.5).fill(t.side).children((0..n).map(|i| bar(w * (0.1 + 0.03 * (i % 3) as f32), if i == 1 { t.accent } else { t.faint })))),
    };
    let tall = match r.rows { "compact" => 7.0, "roomy" => 15.0, _ => 11.0 };
    let wide = if r.tucks { 0.0 } else { w * (0.3 + (r.list as f32 / 2600.0)) };
    let mut list = col().h_full().px(4.0).py(5.0).gap(3.0).fill(t.list);
    list = if r.tucks { list.grow(1.0).min_w(0.0) } else { list.w(wide) };
    if r.map {
        list = list.child(row().w_full().gap(1.5).children([0x3B82F6, 0xA855F7, 0x10B981, 0xEC4899].map(|c| el().grow(1.0).h(3.0).radius(1.5).fill(Color::srgb(c).alpha(0.75)))));
    }
    list = list.children((0..((h - 16.0) / (tall + 3.0)) as usize).map(|i| row().w_full().h(tall).px(3.0).gap(3.0).items_center().radius(2.5).fill(if i == 1 { t.accent.alpha(0.22) } else { t.field.alpha(if t.dark { 0.08 } else { 0.06 }) })
        .child(el().size((tall - 3.0).min(7.0), (tall - 3.0).min(7.0)).radius(2.0).fill(crate::theme::hue(i + 2))).child(el().grow(1.0).h(2.5).radius(1.0).fill(t.faint))
        .children((i == 1 && r.hover != "off").then(|| row().gap(1.5).children((0..r.places.iter().find(|(p, _)| *p == "hover").map_or(4, |(_, i)| i.len()).min(7)).map(|_| el().size(3.0, 3.0).radius(1.5).fill(t.accent)))))));
    row().size(w, h).clip_rounded(7.0).border(1.0, t.edge).fill(t.bg).a11y_hidden().children(side).child(list)
        .children((!r.tucks).then(|| col().grow(1.0).h_full().px(7.0).py(8.0).gap(4.0).child(bar(w * 0.2, t.soft)).children([0.24, 0.2, 0.26, 0.15].map(|x| bar(w * x, t.faint)))))
}

/// The ones to pick from, with a few choices about the window under them.
pub fn gallery(app: &App, t: &Theme, wide: f32) -> El {
    let across = if wide > 900.0 { 5.0 } else if wide > 620.0 { 4.0 } else { 3.0 };
    let w = ((wide - (across - 1.0) * 12.0) / across).floor();
    row().w_full().gap(12.0).flex_wrap().role("radiogroup").label("Layouts").children(READY.iter().enumerate().map(|(i, r)| {
        let on = r.is_on(&app.prefs);
        col().key(format!("layout-{i}")).role("radio").checked(on).label(format!("{}: {}", r.name, r.about)).focusable(true).w(w).px(7.0).py(7.0).gap(5.0).radius(12.0).border(if on { 2.0 } else { 1.0 }, if on { t.accent } else { t.edge }).hover(t.hover).press_scale(0.97)
            .child(small(t, r, w - 16.0, 84.0))
            .child(text(r.name).font(font(13.0, 650.0)).color(t.text).truncate().w_full())
            .child(text(r.about).font(font(11.5, 400.0)).color(t.soft).wrap().max_lines(2).w_full())
            .on_press(move |s: &mut App, tx: &mut Tx| s.pick_layout(i, tx))
    }))
}

// What an arrangement looks like

/// A place drawn the way it will look, beside where it's arranged.
pub fn preview(app: &App, t: &Theme, word: &str) -> El {
    let frame = |e: El| col().key("mine-preview").w_full().gap(7.0).child(text("How it looks").font(font(11.5, 650.0)).color(t.soft)).child(e);
    let names = catalog(app, word);
    let w = app.way_of(word);
    let name = |id: &str| names.iter().chain(&w.up).find(|(i, _)| i == id).map(|(_, n)| n.clone()).or_else(|| heading_of(id).map(String::from)).unwrap_or_default();
    let shown = app.in_order(word);
    let line = |i: &Item| {
        if is_line(&i.id) { return el().w_full().h(8.0) }
        if heading_of(&i.id).is_some() { return text(i.name.clone()).font(font(10.5, 650.0)).color(t.soft).pl(6.0).pt(5.0) }
        row().w_full().h(22.0).px(6.0).gap(7.0).items_center().radius(5.0).fill(if i.id == "inbox" { t.accent.alpha(0.16) } else { Color::TRANSPARENT })
            .child(icon(i.glyph, 12.0).color(if i.id == "inbox" { t.accent } else { t.soft })).child(text(i.name.clone()).font(font(11.5, if i.id == "inbox" { 600.0 } else { 450.0 })).color(if i.id == "inbox" { t.accent } else { t.text }).truncate().grow(1.0).min_w(0.0))
            .children((i.count > 0 && app.prefs.side_counts).then(|| text(i.count.to_string()).font(font(10.5, 400.0)).color(t.soft)))
    };
    let panel = |e: El| e.w_full().radius(10.0).border(1.0, t.edge).fill(t.side);
    frame(match word {
        "parts" | "side" | "side-folders" | "side-tools" => {
            // The whole sidebar, since what's moved is seen among the rest.
            let mut all = col().px(8.0).py(9.0).gap(1.0);
            for part in app.in_order("parts") {
                let (inside, title) = match part.as_str() { "mail" => ("side", ""), "folders" => ("side-folders", "Folders"), "tools" => ("side-tools", "Tools"), "people" => ("", "People"), "lists" => ("", "Checklists"), "searches" => ("", "Searches"), _ => continue };
                if !title.is_empty() { all = all.child(text(title).font(font(10.5, 650.0)).color(t.soft).pl(6.0).pt(7.0).pb(1.0)) }
                if !inside.is_empty() {
                    let here = inside == word || word == "parts";
                    all = all.child(col().w_full().opacity(if here { 1.0 } else { 0.45 }).children(app.items(inside).iter().map(line)));
                }
            }
            panel(all)
        }
        "mailboxes" => panel(col().px(8.0).py(9.0).gap(1.0).children(shown.iter().map(|a| row().w_full().h(22.0).px(6.0).gap(8.0).items_center().child(el().size(8.0, 8.0).radius(4.0).fill(app.color_of(a))).child(text(a.clone()).font(font(11.5, 450.0)).color(t.text).truncate().grow(1.0).min_w(0.0))))),
        "tabs" => panel(row().px(8.0).py(8.0).gap(3.0).flex_wrap().children(shown.iter().map(|i| row().h(24.0).px(9.0).center().radius(6.0).fill(if i == app.tab.word() { t.accent.alpha(0.2) } else { t.field }).child(text(name(i)).font(font(11.5, 600.0)).color(t.text))))),
        "hover" => panel(col().px(10.0).py(10.0).gap(4.0)
            .child(text("Priya Raman").font(font(12.5, 650.0)).color(t.text)).child(text("Listing pages for January").font(font(11.5, 450.0)).color(t.soft).truncate().w_full())
            .child(row().w_full().justify_end().child(if app.prefs.hover == "off" { text("Nothing shows. Turn it on under Layouts").font(font(11.5, 450.0)).color(t.soft) } else {
                row().px(3.0).py(2.0).radius(7.0).fill(t.bg).border(1.0, t.edge).flex_wrap().children(shown.iter().map(|i| if app.prefs.hover == "words" { row().h(20.0).px(5.0).center().child(text(name(i).split(' ').next().unwrap_or_default().to_string()).font(font(10.5, 600.0)).color(t.text)) } else { el().size(22.0, 20.0).center().child(icon(crate::ui::offer_icon(i), 13.0).color(t.text)) }))
            }))),
        "bar" => panel(row().px(6.0).py(8.0).gap(2.0).flex_wrap().children(shown.iter().map(|i| col().min_w(40.0).px(4.0).gap(2.0).items_center().child(icon(crate::ui::offer_icon(i), 14.0).color(t.soft)).child(text(name(i)).font(font(9.5, 550.0)).color(t.soft))))),
        // Menus, as they open.
        _ => col().w_full().radius(9.0).border(1.0, t.edge).fill(t.bg).shadow(3.0, 14.0, t.shadow.alpha(0.25)).px(5.0).py(5.0).children(shown.iter().take(34).map(|i| if is_line(i) { el().w_full().h(1.0).my(4.0).fill(t.edge) } else {
            row().w_full().h(21.0).px(8.0).gap(6.0).items_center().child(text(name(i)).font(font(11.5, 450.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
                .children(i.starts_with('>').then(|| icon(&icons::CHEVRON, 9.0).color(t.soft)))
        })),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_made_layouts_name_only_what_there_is() {
        let mut seen = std::collections::HashSet::new();
        for r in &READY {
            assert!(seen.insert(r.name) && !r.about.is_empty());
            for (word, ids) in r.places {
                let p = crate::mine::place(word).unwrap_or_else(|| panic!("{}: {word}", r.name));
                let all: Vec<&str> = p.ids().collect();
                for i in *ids {
                    assert!(all.contains(i), "{}: {i} isn't in {word}", r.name);
                }
                // What has to stay is always there.
                assert!(all.iter().filter(|i| p.has_to_stay(i)).all(|i| ids.contains(i)), "{}: {word}", r.name);
            }
            let mut p = Prefs::default();
            r.put(&mut p);
            assert!(r.is_on(&p));
        }
        assert!(READY[0].is_on(&Prefs::default()), "Classic is how it comes");
        assert_eq!((shown(20.0), shown(100.0), shown(150.0), shown(250.0), shown(900.0)), (0.0, RAIL, SIDE.0, 250.0, SIDE.1));
    }
}
