//! The window: senders, conversations and the one being read.

use std::borrow::Cow;

use rune::{
    Align, Cx, El, GrowthSpec, Icon, LocalTime, PointerPress, PopupItem, PopupMenu, ScrollSpec, Side, Tx,
    col, el, icon, row, text, text_input,
};
use rune_kit::{Kit, Menu, ScrollBar};

use crate::tabs::Tab;
use crate::aim::Target;
use crate::groups::{Group, Line};
use crate::mess::Kind as Part;
use crate::sorts::Sort;
use crate::app::{App, LIST, Letter, Page, READER, Row, Shelf, Status, Undo, now, plural};
use crate::event::{Answer, Event};
use crate::files::{self, Want};
use crate::pages;
use crate::piles::Pile;
use crate::pick::How;
use crate::provider::Kind;
use crate::store::Change;
use crate::web::{self, Web};
use crate::theme::{hue, Theme, font, icons, leaded, theme_of};
use crate::welcome::welcome;

pub const BAR_H: f32 = 52.0;
pub const SIDE_W: f32 = 232.0;
pub const LIST_W: f32 = 372.0;

pub use crate::shape::list_w;

/// Whether the clock runs to 24 and the week begins on Monday, for the many places that only have a time to show.
static DAY_LONG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static MONDAY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn keep_time(p: &crate::prefs::Prefs) {
    DAY_LONG.store(p.day_long, std::sync::atomic::Ordering::Relaxed);
    MONDAY.store(p.monday, std::sync::atomic::Ordering::Relaxed);
    crate::kinds::keep_looks(&p.kind_looks);
    crate::keys::keep(&p.keys, &p.menu_keys);
}

pub fn is_monday_first() -> bool {
    MONDAY.load(std::sync::atomic::Ordering::Relaxed)
}

/// An hour by itself, such as beside the calendar.
pub fn hour(h: i64) -> String {
    hour_as(h, DAY_LONG.load(std::sync::atomic::Ordering::Relaxed))
}

fn hour_as(h: i64, long: bool) -> String {
    if long { format!("{h}:00") } else { format!("{} {}", (h + 11) % 12 + 1, if h < 12 { "AM" } else { "PM" }) }
}
const ROW_H: f32 = 82.0;
/// The most of a message to lay out. Hardly any are longer, and the web can show those.
const LONGEST: usize = 60_000;

/// The colours someone chose, the kit in those colours, and how wide a hairline is.
pub fn look(app: &App, cx: &Cx<App>) -> (Theme, Kit, f32) {
    let dark = match app.prefs.theme.as_str() {
        "light" => false,
        "dark" => true,
        _ => cx.system_dark(),
    };
    app.calm.set(cx.system_reduced_motion());
    web::DARK.store(dark, std::sync::atomic::Ordering::Relaxed);
    // Someone who has asked macOS for more contrast gets it here too, unless they've picked a look.
    let more = app.prefs.look.is_empty() && cx.system_increased_contrast();
    let t = theme_of(dark, if more { "contrast" } else { &app.prefs.look }, &app.prefs.accent);
    let mut kit = Kit::neutral(dark);
    kit.c.bg_accent = t.accent;
    (t, kit, if cx.env().scale >= 1.5 { 0.5 } else { 1.0 })
}

/// How tall a row in the list is, with its sender or under their heading.
pub fn row_h(app: &App, own: bool) -> f32 {
    match (own, app.prefs.compact) {
        (true, true) => 36.0,
        (true, false) => 58.0,
        (false, true) => 56.0,
        (false, false) => ROW_H + if app.prefs.airy { 16.0 } else { 0.0 },
    }
}


impl App {
    /// Whether the window is too narrow for the list and a message at once, so only the message shows.
    pub fn is_tucked(&self) -> bool {
        let tight = crate::shape::is_tight(self, self.page == Page::Write) || self.prefs.tucks;
        match self.page {
            Page::Write => tight,
            Page::Read => tight && self.open.is_some() && !self.letters.is_empty() && self.picked.is_empty(),
            Page::Feeds => crate::shape::is_tight(self, false) && (self.feeds.sites || self.is_open_story().is_some()),
            _ => false,
        }
    }

    /// Goes from a message back to the list it came from, where it was.
    pub fn back_to_list(&mut self, tx: &mut Tx) {
        let at = self.scrolled.get();
        if self.page == Page::Feeds {
            (self.feeds.sites, self.feeds.open) = (false, None);
            return;
        }
        self.close_reader();
        tx.scroll_to_instant(LIST, 0.0, at);
    }

    /// How much width a message has.
    pub fn reading_room(&self) -> f32 {
        let alone = (self.alone || self.is_inking()) && matches!(self.page, Page::Read | Page::Write);
        let rest = self.space.get().0 - if alone { 0.0 } else { crate::shape::side_w(self) } - if self.shows_list() { list_w(self) } else { 0.0 } - if self.prefs.strip && self.uses_calendar() && self.beside().is_none() && matches!(self.page, Page::Read | Page::Write) && self.space.get().0 >= crate::agenda::ROOM { 226.0 } else { 0.0 };
        if self.beside().is_some() { rest / 2.0 } else { rest }
    }

    /// Whether the list, and the search box over it, are on screen.
    pub fn shows_list(&self) -> bool {
        !((self.alone || self.is_inking()) && matches!(self.page, Page::Read | Page::Write))
            && !self.is_tucked()
            && !matches!(self.page, Page::Today | Page::Pass | Page::Files | Page::News | Page::Person | Page::Subs | Page::Ai | Page::Gate | Page::Road | Page::Help | Page::Clips | Page::Issue | Page::Together | Page::Week | Page::Sweep | Page::Room | Page::Folk | Page::Plans | Page::Agenda | Page::Trips | Page::Feeds | Page::Purse | Page::Dev | Page::Places | Page::Guard | Page::Quit)
    }
}

pub fn view(app: &App, cx: &mut Cx<App>) -> El {
    if app.lock.on {
        return crate::lock::view(app, cx);
    }
    if app.perch.peek {
        return col().w_full().h_full().center().fill(rune::Color::srgb(0x6E7F9C)).child(crate::perch::view(app, cx));
    }
    if app.jot.peek {
        return crate::jot::view(app, cx);
    }
    if app.peek {
        return crate::settings::view(app, cx);
    }
    cx.keyboard_focus_only();
    cx.press_on_return();
    match app.prefs.motion.as_str() {
        "none" => cx.reduced_motion(true),
        "all" => cx.reduced_motion(false),
        _ => {}
    }
    app.space.set(cx.window_size());
    let (t, kit, hair) = look(app, cx);
    let mut root = row().w_full().h_full().fill(t.bg);
    if app.setting_up() {
        return root.child(welcome(app, &t));
    }
    let alone = (app.alone || app.is_inking()) && matches!(app.page, Page::Read | Page::Write);
    let listed = app.shows_list();
    let (side, lights) = (crate::shape::side_w(app), cx.titlebar_inset());
    let spread = listed && crate::shape::is_spread(app);
    root = root
        .children((!alone && side > 0.0).then(|| crate::side::sidebar(app, &t, &kit, lights, hair)))
        .children((!alone && side > 0.0).then(|| el().w(hair).h_full().fill(t.edge)))
        .children(listed.then(|| conversations(app, &t, &kit, hair)))
        .children((listed && !spread).then(|| el().w(hair).h_full().fill(t.edge)))
        .children((!spread).then(|| row().key(format!("at-{:?}", app.page)).grow(1.0).min_w(0.0).h_full().transition(crate::scene::arrives()).transition_opacity_motion(rune::Curve::tween(0.2, rune::Easing::EASE_OUT), rune::Anim::INSTANT).child(match app.page {
            Page::Read if app.beside().is_some() => row().w_full().h_full().child(reader(app, &t, &kit, hair)).child(el().w(hair).h_full().fill(t.edge)).children(crate::reading::beside(app, &t, &kit, hair)),
            Page::Read => reader(app, &t, &kit, hair),
            Page::Write => pages::write(app, &t, &kit, hair),
            Page::Drafts => pages::drafts(app, &t, &kit, hair),
            Page::Rule => pages::rule(app, &t, &kit, hair),
            Page::Tasks => pages::tasks(app, &t, &kit, hair),
            Page::ListForm => pages::list_form(app, &t, &kit, hair),
            Page::Today => crate::home::today(app, &t, &kit, hair),
            Page::Pass => crate::home::pass(app, &t, &kit, hair),
            Page::Files => crate::home::files(app, &t, &kit, hair),
            Page::News => crate::home::news(app, &t, &kit, hair),
            Page::Person => crate::home::wide(&t, &kit, "page", crate::home::person(app, &t, hair), 760.0),
            Page::Subs => crate::home::subs(app, &t, &kit, hair),
            Page::Ai => crate::home::ai(app, &t, &kit, hair),
            Page::Road => crate::road::page(app, &t, &kit, hair),
            Page::Help => crate::help::page(app, &t, &kit, hair),
            Page::Clips => crate::reading::clips(app, &t, &kit, hair),
            Page::Issue => crate::reading::issue(app, &t, &kit, hair),
            Page::Together => crate::reading::together(app, &t, &kit, hair),
            Page::Week => crate::week::page(app, &t, &kit, hair),
            Page::Room => crate::room::page(app, &t, &kit, hair),
            Page::Folk => crate::folk::page(app, &t, &kit, hair),
            Page::Plans => crate::plan::page(app, &t, &kit, hair),
            Page::Agenda => crate::agenda::page(app, &t, &kit, hair),
            Page::Trips => crate::trip::page(app, &t, &kit, hair),
            Page::Feeds => crate::feeds::page(app, &t, &kit, hair),
            Page::Purse => crate::purse::page(app, &t, &kit, hair),
            Page::Dev => crate::dev::page(app, &t, &kit, hair),
            Page::Places => crate::places::page(app, &t, &kit, hair),
            Page::Guard => crate::guard::page(app, &t, &kit, hair),
            Page::Quit => crate::quit::page(app, &t, &kit, hair),
            Page::Sweep => crate::sweep::page(app, &t, &kit, hair),
            Page::Gate => crate::deck::page(app, &t, &kit, hair),
        })));
    if !alone {
        root = root.child(crate::shape::edge(app, &t, true)).children((listed && !spread).then(|| crate::shape::edge(app, &t, false)));
        if side == 0.0 {
            // With no sidebar there's still somewhere for the window's own buttons, and a way to bring it back.
            root = col().w_full().h_full().fill(t.bg).child(crate::shape::cap(&t, lights, hair)).child(row().w_full().grow(1.0).min_h(0.0).child(root));
        }
    }
    if app.prefs.strip && app.uses_calendar() && app.beside().is_none() && matches!(app.page, Page::Read | Page::Write) && app.space.get().0 >= crate::agenda::ROOM {
        root = root.child(el().w(hair).h_full().fill(t.edge)).child(crate::agenda::strip(app, &t, &kit));
    }
    root = root.children(crate::tour::card(app, &t));
    if let Some(n) = &app.notice {
        root = root.child(notice(&t, &n.text, n.undo));
    }
    if app.flying.is_some() {
        root = root.child(match &app.slept {
            Some((name, subject, y)) => crate::scene::asleep(&t, app.flights, name, subject, *y),
            None => crate::scene::flight(&t, app.flights),
        });
    }
    root = root.children(crate::wheel::view(app, &t));
    root = root.children(crate::wary::view(app, &t)).children(crate::wish::view(app, &t, false));
    if app.bar.is_some() {
        root = root.child(pages::bar(app, &t));
    }
    if let Some(req) = app.menu.as_ref().filter(|_| !app.settings_open) {
        let mut layer = Vec::new();
        Menu::from_popup_menu("menu", req, |s: &mut App, picked: Option<&str>, tx: &mut Tx| {
            s.menu = None;
            tx.resolve_popup_menu(picked);
        })
        .build(&kit, &mut layer);
        root = root.children(layer);
    }
    root
}

pub fn command(id: &'static str) -> impl Fn(&mut App, &mut Tx) {
    move |s, tx| s.command(id, tx)
}

pub fn icon_button(t: &Theme, id: &'static str, label: &str, glyph: &'static Icon) -> El {
    let label = &crate::keys::tip(id, label);
    el().key(id)
        .role("button")
        .label(label.to_string())
        // Right away, since a picture alone doesn't say what it does.
        .help(label.to_string()).help_delay(0.0)
        .focusable(true)
        .size(32.0, 30.0)
        .center()
        .radius(7.0)
        .hover(t.hover)
        .press(t.press)
        .press_scale(0.9)
        .hover_group()
        .child(icon(glyph, 18.0).color(t.soft).group_color(t.text).group_scale(1.14).group_motion(rune::Spring::new(0.26, 0.42), rune::Spring::new(0.2, 0.0)))
        .on_press(command(id))
}

/// A button in a bar with its name under it. Without room for names, only its picture shows.
pub fn named_button(t: &Theme, id: &'static str, label: &str, glyph: &'static Icon, name: &str, roomy: bool) -> El {
    if !roomy {
        return icon_button(t, id, label, glyph);
    }
    let label = &crate::keys::tip(id, label);
    col().key(id).role("button").label(label.to_string()).help(label.to_string()).help_delay(0.0).focusable(true).h(42.0).min_w(44.0).px(6.0).gap(1.0).center().radius(8.0).hover(t.hover).press(t.press).press_scale(0.94).hover_group()
        .child(icon(glyph, 18.0).color(t.soft).group_color(t.text))
        .child(text(name.to_string()).font(font(10.5, 550.0)).color(t.soft))
        .on_press(command(id))
}

// Who the mail is from


pub fn sort_icon(s: Sort) -> &'static Icon {
    if let Some(i) = crate::kinds::icon_for(s.name()) {
        return i;
    }
    match s {
        Sort::Orders => &icons::BAG,
        Sort::Deliveries => &icons::BOX,
        Sort::Bills => &icons::MONEY,
        Sort::Travel => &icons::PLANE,
        Sort::SignIns => &icons::KEY,
        Sort::Systems => &icons::BUG,
        Sort::Social => &icons::PEOPLE,
        Sort::Letters => &icons::NEWS,
        Sort::Offers => &icons::TAG,
        Sort::Updates => &icons::BELL,
        Sort::Own(_) => &icons::TAG,
    }
}

/// A list's icon, going by what's on it.
pub fn list_icon(l: &crate::lists::List) -> &'static Icon {
    let about = format!("{} {} {}", l.name, l.address, l.says).to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| about.contains(w));
    if l.invites || has(&["appointment", "reservation"]) {
        &icons::CALENDAR
    } else if has(&["github", "gitlab"]) {
        &icons::BRANCH
    } else if has(&["error", "exception", "alert"]) {
        &icons::BUG
    } else {
        &icons::LIST
    }
}

/// The picture for a sender, or their initials.
pub fn avatar(app: &App, address: &str, name: &str, bulk: bool, size: f32) -> El {
    let e = el().size(size, size).clip_rounded(size * 0.28).a11y_hidden();
    match app.face(address, bulk) {
        Some(p) => e.child(el().size(size, size).test_id(crate::shy::PICTURE).pixels(p)),
        None => e.center().fill(hue(crate::faces::hue(address))).child(
            text(crate::faces::initials(name, address)).font(font(size * 0.38, 600.0)).color(rune::Color::srgb(0xFFFFFF)),
        ),
    }
}

pub fn side_row(t: &Theme, key: &str, glyph: &'static Icon, name: &str, count: usize, on: bool) -> El {
    let e = row()
        .key(key.to_string())
        .role("button")
        .label(if count > 0 { format!("{name}, {count}") } else { name.to_string() })
        .focusable(true)
        .w_full()
        .h(30.0)
        .px(10.0)
        .gap(8.0)
        .items_center()
        .radius(7.0)
        .hover_group()
        .child(icon(glyph, 17.0).color(if on { t.accent } else { t.soft }).group_scale(1.16).group_motion(rune::Spring::new(0.26, 0.42), rune::Spring::new(0.2, 0.0)))
        .child(
            text(name.to_string())
                .font(font(13.0, if on { 600.0 } else { 400.0 }))
                .color(if on { t.accent } else { t.text })
                .truncate()
                .grow(1.0),
        )
        .children((count > 0).then(|| crate::scene::rolling(count, font(12.0, 400.0), if on { t.accent } else { t.soft })));
    if on { behind(e.current(rune::Current::Page), "side", t.accent.alpha(if t.dark { 0.18 } else { 0.11 }), 7.0) } else { e.hover(t.hover) }
}

/// Puts the gliding highlight behind what's in a row.
pub fn behind(e: El, name: &str, fill: rune::Color, radius: f32) -> El {
    e.child(crate::scene::glide(name, fill, radius).paint_order(-1))
}

/// What can be done with a mailbox, or with all of them.
pub fn box_menu(app: &App, of: Option<&str>) -> PopupMenu {
    let brief = if app.is_briefing(of) { "Reading Your Mail…" } else if app.brief_of(of).is_some() { "New Brief" } else { "Brief Me" };
    let menu = PopupMenu::new();
    let menu = if app.can_ask() { menu.item(PopupItem::new("today", "Today and Brief")).item(PopupItem::new("brief", brief)) } else { menu.item(PopupItem::new("today", "Today")) };
    menu
        .separator()
        .item(PopupItem::new("pass", "Clear the Inbox"))
        .item(PopupItem::new("read", "Mark All as Read"))
        .item(PopupItem::new("junk", "Show Junk"))
        .item(PopupItem::new("check", "Check for Mail"))
}

/// The same for the inbox as a whole, with what the numbers beside it count.
pub fn whole_menu(app: &App) -> PopupMenu {
    box_menu(app, None).submenu("Number Beside Them", crate::mine::count_menu(app, "inbox"))
}

pub fn pick_for_box(s: &mut App, of: Option<&str>, picked: Option<&str>, tx: &mut Tx) {
    let account = of.map(str::to_string);
    match picked {
        Some("today") => {
            s.today_of = account;
            s.open_today(tx);
        }
        Some("brief") => {
            s.today_of.clone_from(&account);
            s.open_today(tx);
            s.brief_for(account);
        }
        Some("pass") => s.pass_through(account, tx),
        Some("read") => {
            let now = crate::app::now();
            let mut threads: Vec<i64> = s.mail.iter().filter(|m| !m.seen && s.shows(of, &m.account) && !s.is_aside(m, now)).map(|m| m.thread).collect();
            threads.sort_unstable();
            threads.dedup();
            s.mark(&threads, true);
        }
        Some("junk") => {
            s.open_junk(tx);
            s.junk_of(account, tx);
        }
        Some("check") => s.check(),
        Some(c) if c.starts_with("count ") => s.count_by("inbox", &c[6..], tx),
        _ => {}
    }
}

pub fn account_menu(app: &App, email: &str) -> PopupMenu {
    let web = app.accounts.iter().find(|a| a.email == email).map_or("the Web", |a| a.kind.web());
    let menu = box_menu(app, Some(email))
        .item(PopupItem::new("write", "New Message From Here"))
        .separator()
        .item(PopupItem::new("copy", "Copy Address"))
        .item(PopupItem::new("web", format!("Open {web}")))
        .item(PopupItem::new("away", "Away Message on the Web…"))
        .submenu("Color", crate::side::color_menu(app, email))
        .item(PopupItem::new("settings", "Account Settings…"));
    let menu = match (app.shut.hidden.contains(email), app.accounts.len() > 1) {
        (true, _) => menu.item(PopupItem::new("stop-hiding", "Stop Hiding This Account")),
        (_, true) => menu.item(PopupItem::new("hide", "Hide Until Touch ID")),
        _ => menu,
    };
    let menu = menu.separator().item(PopupItem::new("again", "Sign In Again…"));
    let lost = match app.unsent(email) {
        0 => "Remove Account".to_string(),
        n => format!("Remove Account and Lose {}", plural(n, "Unsent Change")),
    };
    menu.separator().item(PopupItem::new("remove", lost))
}

pub fn pick_for_account(s: &mut App, email: &str, picked: Option<&str>, tx: &mut Tx) {
    match picked {
        Some("again") => s.sign_in_again(email, tx),
        Some("remove") => s.remove_account(email, tx),
        Some("hide") => s.hide_account(email, tx),
        Some("stop-hiding") => s.stop_hiding(email),
        Some("write") => s.write_new_from(email, tx),
        Some("copy") => {
            tx.copy(email);
            s.say("Copied");
        }
        Some("web") => {
            if let Some(a) = s.accounts.iter().find(|a| a.email == email) {
                tx.open_url(&a.kind.inbox(email)).ok();
            }
        }
        Some("away") => if let Some(a) = s.accounts.iter().find(|a| a.email == email) {
            tx.open_url(&a.kind.away(email).unwrap_or_else(|| a.kind.inbox(email))).ok();
            s.say(match a.kind {
                crate::provider::Kind::Google => "In Gmail it’s Vacation responder, near the bottom of General",
                crate::provider::Kind::Apple => "In iCloud Mail, open Settings, then Vacation Responder",
                crate::provider::Kind::Proton => "In Proton it’s Auto-reply, under Settings",
                crate::provider::Kind::Other => "Look for vacation or auto-reply in its settings",
            });
        },
        Some("settings") => s.open_settings_at(crate::settings::Pane::Accounts, tx),
        Some(c) if c.starts_with("color ") => {
            if let Ok(n) = c["color ".len()..].parse() {
                s.set_color(email, n);
            }
        }
        other => pick_for_box(s, Some(email), other, tx),
    }
}

/// Whether every account looked at that hears from a sender archives their mail.
fn ruled(app: &App, accounts: &[String], address: &str) -> bool {
    !accounts.is_empty() && accounts.iter().all(|a| app.is_ruled(a, address))
}

fn sender_menu(app: &App, accounts: &[String], address: &str) -> PopupMenu {
    let rule = if ruled(app, accounts, address) { "Stop Archiving New Mail" } else { "Always Archive" };
    let watched = app.watched.iter().any(|w| w == address);
    PopupMenu::new()
        .item(PopupItem::new("person", "Everything With Them"))
        .separator()
        .item(PopupItem::new("all", "Archive All"))
        .item(PopupItem::new("all-gone", "Delete All"))
        .separator()
        .item(PopupItem::new("rule", rule))
        .item(PopupItem::new("rule-form", "Make a Rule…"))
        .item(PopupItem::new("list-form", "Make a Checklist…"))
        .submenu("Show In", [Tab::People, Tab::Rest].into_iter().fold(PopupMenu::new(), |m, tab| {
            let at = app.mail.iter().find(|m| m.address == address).map(|m| app.tab_of(m));
            m.item(PopupItem::new(tab.word(), tab.name()).checked(at == Some(tab)))
        }))
        .separator()
        .item(PopupItem::new("digest", if app.is_digested(address) { "Take Out of the Daily Digest" } else { "Put in the Daily Digest" }))
        .item(PopupItem::new("watch", if watched { "Stop Notifying Me" } else { "Notify Me" }))
}

fn pick_for_sender(s: &mut App, accounts: &[String], address: &str, picked: Option<&str>, tx: &mut Tx) {
    match picked {
        Some(what @ ("all" | "all-gone")) => {
            let threads: Vec<i64> = (s.mail.iter())
                .filter(|m| m.address == address && accounts.contains(&m.account) && !s.is_asleep(m.thread, now()))
                .map(|m| m.thread)
                .collect();
            s.go(&threads, if what == "all" { Change::Archive } else { Change::Trash }, tx);
        }
        Some("person") => s.open_person(address, tx),
        Some("digest") => {
            let on = !s.is_digested(address);
            s.set_digest(address, on);
        }
        Some("rule") => {
            let on = !ruled(s, accounts, address);
            s.always_archive(accounts, address, on, tx);
        }
        Some("rule-form") => {
            if let Some(a) = accounts.first() {
                s.edit_rule(pages::rule_for(a, address), tx);
            }
        }
        Some("list-form") => {
            // The open message shows what kind of mail is meant. Otherwise it's the sender's newest.
            let open = s.letters.last().map(|l| &l.mail).filter(|m| m.address == address).map(|m| m.id);
            let newest = s.mail.iter().find(|m| m.address == address && accounts.contains(&m.account)).map(|m| m.id);
            if let Some(id) = open.or(newest) {
                let list = s.list_like(id);
                s.edit_list(list, tx);
            }
        }
        Some("watch") => {
            let on = !s.watched.iter().any(|w| w == address);
            s.watch(address, on);
        }
        Some(word) => {
            if let Some(tab) = Tab::of(word) {
                s.place(address, tab);
            }
        }
        _ => {}
    }
}

pub fn status(app: &App, t: &Theme) -> El {
    let now_status = app.status();
    let unsent = app.store.unsent();
    let (what, color) = match &now_status {
        Status::Checking => ("Checking for mail…".to_string(), t.soft),
        Status::Checked(at) => match (now() - at) / 60 {
            _ if unsent > 0 => (format!("Sending {}…", plural(unsent, "change")), t.soft),
            ..1 => ("Up to date".into(), t.soft),
            n => (format!("Checked {} ago", plural(n as usize, "minute")), t.soft),
        },
        Status::Offline(why) => (why.clone(), t.danger),
        Status::Denied => ("Sign in again".into(), t.danger),
    };
    let mut words =
        text(what.clone()).key("status").align_y(Align::Center).h(24.0).font(font(12.0, 400.0)).color(color).truncate().grow(1.0).help(what);
    if let Some(a) = app.in_sight().find(|a| a.status == Status::Denied) {
        let email = a.email.clone();
        words = words
            .role("button")
            .label(format!("Sign in to {email} again"))
            .help(format!("{email} needs its password again"))
            .focusable(true)
            .on_press(move |s: &mut App, tx: &mut Tx| s.sign_in_again(&email, tx));
    } else {
        words = words.role("button").focusable(true).on_press(command("live"));
    }
    let ready = app.updates.ready.as_ref().map(|r| {
        row().w_full().px(10.0).pb(2.0).child(
            row().key("update").role("button").label(format!("Letters {} is ready", r.version)).focusable(true).w_full().h(32.0).px(11.0).gap(9.0).items_center().radius(7.0)
                .fill(t.accent.alpha(if t.dark { 0.2 } else { 0.12 })).hover(t.hover)
                .child(icon(&icons::GIFT, 15.0).color(t.accent))
                .child(text(app.updates.doing.map_or_else(|| format!("Letters {} is ready", r.version), str::to_string)).font(font(12.5, 600.0)).color(t.accent).truncate().grow(1.0))
                .on_press(command("update")),
        )
    });
    let foot = row()
        .w_full()
        .pl(20.0)
        .pr(10.0)
        .py(7.0)
        .gap(0.0)
        .items_center()
        .child(words)
        .child(row().role("toolbar").label("Letters").focus_group()
            .children(app.last_deed().map(|d| icon_button(t, "undo-last", &format!("Undo: {d} (Z or ⌘Z). Right-click for more"), &icons::UNDO).on_press(command("undo-archive"))
                .on_secondary_press(|s: &mut App, at: PointerPress, tx: &mut Tx| s.undo_menu(at, tx))))
            .child(icon_button(t, "suggest", "Suggest a Change to This Screen", &icons::ASK))
            .child(icon_button(t, "check", "Check for Mail", &icons::REFRESH))
            .child(icon_button(t, "settings", "Settings (⌘,)", &icons::GEAR)));
    col().w_full().children(ready).child(foot)
}

// The conversations

fn conversations(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let mut search = row()
        .key("search-box")
        .grow(1.0)
        .min_w(0.0)
        .h(30.0)
        .px(8.0)
        .gap(6.0)
        .items_center()
        .radius(8.0)
        .fill(t.field)
        .child(icon(&icons::SEARCH, 15.0).color(t.soft))
        .child(
            text_input(&app.search, font(13.0, 400.0))
                .key("search")
                .label("Search all your mail")
                .placeholder("Search all your mail", t.soft)
                .single_line()
                .color(t.text)
                .caret(t.accent, t.accent.alpha(0.25))
                .align_y(Align::Center)
                .no_focus_ring()
                .grow(1.0)
                .h_full()
                .on_edit(|s: &mut App| &mut s.search)
                .on_submit(|s: &mut App, tx: &mut Tx| {
                    // Nothing says it that way, so other ways to say it are tried.
                    if s.rows.is_empty() && s.kin.is_none() && !s.search.text.trim().is_empty() && s.shelf != Shelf::Junk {
                        return s.look_related();
                    }
                    tx.blur();
                    s.step(0, tx);
                }),
        );
    if !app.search.text.is_empty() {
        search = search.child(
            el().key("clear-search")
                .role("button")
                .focusable(true)
                .label("Clear search")
                .size(18.0, 18.0)
                .center()
                .radius(9.0)
                .hover(t.hover)
                .child(icon(&icons::CLOSE, 13.0).color(t.soft))
                .on_press(|s: &mut App| {
                    s.search.clear();
                    s.list();
                }),
        );
    }
    let top = row().w_full().h(BAR_H).px(12.0).items_center().window_drag().child(search).child(
        icon_button(t, "arrange", "Group and Sort (G groups by sender)", &icons::ARRANGE).ml(4.0).on_press(|s: &mut App, tx: &mut Tx| crate::groups::open_menu(s, tx)),
    );

    let title = if !app.search.text.trim().is_empty() && app.shelf != Shelf::Junk { "Found" } else if app.shelf == Shelf::Group { app.people.circles.get(app.people.open).map_or("Group", |c| c.name.as_str()) } else if app.shelf == Shelf::Pins { "Pins" } else if app.shelf == Shelf::Sent { "Sent" } else if app.shelf == Shelf::Archive { "Archive" } else if app.shelf == Shelf::Snoozed { "Snoozed" } else if app.shelf == Shelf::Coming { "Coming Later" } else if app.shelf == Shelf::Aside { "Set Aside" } else if app.shelf == Shelf::Later { "Reply Later" } else if app.shelf == Shelf::Suspects { "Maybe Junk" } else if app.shelf == Shelf::Junk { app.mess.map_or("Junk", crate::mess::Mess::name) } else if app.shelf == Shelf::Door { "Waiting" } else if app.shelf == Shelf::Digest { "Digest" } else if let Some(s) = app.sort { s.name() } else { match &app.sender {
        Some(a) => app.senders.iter().find(|s| s.address == *a).map_or(a.as_str(), |s| &s.name),
        None => app.only.as_deref().unwrap_or("Everyone"),
    } };
    let mut head = row()
        .key("head")
        .w_full()
        .h(34.0)
        .pl(18.0)
        .pr(12.0)
        .gap(8.0)
        .items_center()
        .child(text(title.to_string()).font(font(13.0, 600.0)).color(t.text).truncate())
        .child(text(if app.shelf == Shelf::Junk { app.rows.len().to_string() } else { plural(app.rows.len(), "conversation") }).font(font(12.0, 400.0)).color(t.soft).grow(1.0).truncate());
    // Archiving a whole inbox is a menu command. Here it's for a list someone has narrowed.
    let narrowed = app.sender.is_some() || app.sort.is_some() || !app.search.text.trim().is_empty();
    if narrowed && app.shelf == Shelf::Inbox && !app.listed_in_inbox().is_empty() {
        head = head.child(
            row().key("archive-all")
                .role("button")
                .label("Archive all listed")
                .focusable(true)
                .h(26.0)
                .px(10.0)
                .items_center()
                .radius(7.0)
                .fill(t.accent)
                .child(text(if app.listed_in_inbox().len() == app.rows.len() { "Archive All".to_string() } else { format!("Archive {} in Inbox", app.listed_in_inbox().len()) }).font(font(12.0, 600.0)).color(t.on_accent))
                .on_press(command("archive-all")),
        );
    }

    if app.sender.is_some() || app.sort.is_some() {
        head = head.child(icon_button(t, "delete-all", "Delete All Listed", &icons::TRASH).size(26.0, 26.0).on_press(|s: &mut App, tx: &mut Tx| {
            let threads: Vec<i64> = s.rows.iter().map(|r| r.thread).collect();
            s.go(&threads, Change::Trash, tx);
        }));
        head = head.child(
            icon_button(t, "clear-sender", "Show Everyone (Esc)", &icons::CLOSE).size(26.0, 26.0)
                .on_press(|s: &mut App, tx: &mut Tx| s.filter(None, tx)),
        );
    }
    if app.shelf == Shelf::Junk {
        head = head.children((!app.rows.is_empty()).then(|| {
            pages::button(t, "junk-quit", "Unsubscribe…", false).h(26.0).help("Stop several senders at once").on_press(command("quit"))
        }));
        head = head.children((!app.rows.is_empty()).then(|| {
            pages::button(t, "empty-junk", "Delete All", false).h(26.0).on_press(|s: &mut App, tx: &mut Tx| s.ask_to_empty(tx))
        }));
    }
    if app.shelf == Shelf::Later && !app.rows.is_empty() {
        head = head.child(pages::button(t, "answer-all", "Answer Them All", true).h(26.0).on_press(command("answer-all")));
    }
    if app.shelf == Shelf::Door && !app.rows.is_empty() {
        head = head.child(pages::button(t, "all-in", "Let Everyone In", false).h(26.0).on_press(|s: &mut App| s.let_everyone_in()));
    }
    if app.is_tabbed() {
        head = tabs(app, t);
    }

    let th = *t;
    let body = if app.rows.is_empty() {
        let why = if app.is_narrowed() {
            "Nothing like that here now"
        } else if narrowed {
            if app.everywhere.as_ref().is_some_and(|e| e.waiting > 0) { "" } else { "Nothing matches" }
        } else if app.shelf == Shelf::Suspects {
            "Nothing looks like junk"
        } else if app.shelf == Shelf::Group {
            "No mail from this group is kept here"
        } else if app.shelf == Shelf::Pins {
            "Nothing is pinned. Point at a message and press ."
        } else if app.shelf == Shelf::Sent {
            "Nothing sent yet"
        } else if app.shelf == Shelf::Archive {
            "Nothing in the archive"
        } else if app.shelf == Shelf::Junk {
            "No junk"
        } else if app.shelf == Shelf::Door {
            "No one new"
        } else if app.shelf == Shelf::Digest {
            "Nothing in the digest"
        } else if app.shelf == Shelf::Snoozed {
            "Nothing is snoozed"
        } else if app.shelf == Shelf::Coming {
            "Nothing is waiting for its hour"
        } else if matches!(app.shelf, Shelf::Aside | Shelf::Later) {
            "Nothing on this pile"
        } else if app.status() == Status::Checking {
            "Getting your mail…"
        } else if app.mail.is_empty() {
            "Your inbox is empty"
        } else {
            match app.tab {
                Tab::People => "No one’s waiting on you",
                Tab::Invites => "No invitations",
                Tab::Rest => "Nothing else",
                Tab::All | Tab::Mine(_) => "All clear",
            }
        };
        let glyph = if narrowed { &icons::SEARCH } else if app.shelf == Shelf::Suspects { &icons::SHIELD } else if app.shelf == Shelf::Junk { &icons::BIN } else if app.shelf == Shelf::Snoozed { &icons::CLOCK } else {
            match app.tab {
                Tab::People => &icons::PERSON,
                Tab::Invites => &icons::CALENDAR,
                Tab::Rest => &icons::TAG,
                Tab::All | Tab::Mine(_) => &icons::SUN,
            }
        };
        col().w_full().grow(1.0).items_center().pt(70.0).gap(12.0).children((!why.is_empty()).then(|| crate::lively::picture(app, t, glyph))).child(
            text(why).key("empty").font(font(14.0, 400.0)).color(t.soft),
        )
    } else {
        col()
            .key(LIST)
            .on_scroll_offset({
                let at = app.scrolled.clone();
                move |p| at.set(p.offset[1])
            })
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(col().key(format!("rows-{}", app.lists_shown)).label("Conversations").focus_group().focus_group_axis(rune::FocusGroupAxis::Vertical).focus_group_memory(true).transition(rune::Transition::none()).w_full().px(8.0).pt(6.0).pb(10.0).growth(GrowthSpec::default()).virtual_rows(
                app.lines.len(),
                row_h(app, false),
                |s: &App, i| Cow::Borrowed(match &s.lines[i] {
                    Line::Row(r) => s.rows[*r].key.as_str(),
                    Line::Group(g) => g.key.as_str(),
                    Line::More(k, _) => return Cow::Owned(format!("{k} more")),
                }),
                move |s: &App, i| match &s.lines[i] {
                    Line::Row(r) => conversation(s, &th, &s.rows[*r]),
                    Line::Group(g) => heading(s, &th, g),
                    Line::More(k, n) => more(&th, k, *n, s.lines.iter().find_map(|l| match l { Line::Group(g) if g.key == *k => g.kind, _ => None })),
                },
            ))
            .scroll_bar(kit)
    };
    col()
        .w(list_w(app))
        .h_full()
        .fill(t.list)
        .child(top)
        .child(head)
        .child(el().w_full().h(hair).fill(t.edge))
        .children(junk_accounts(app, t))
        .children(crate::seek::filters(app, t))
        .children(wider(app, t))
        .children(crate::leave::strip(app, t))
        .children(crate::kinds::naming(app, t))
        .children(crate::kinds::strip(app, t))
        .children(app.code.as_ref().map(|c| fresh_code(t, c)))
        .children(crate::hours::banner(app, t))
        .children((app.pull > 0.0).then(|| pulled(t, app.pull)))
        .children((app.covered > 0).then(|| row().key("covered").w_full().h(38.0).pl(18.0).pr(8.0).gap(8.0).items_center().fill(t.accent.alpha(if t.dark { 0.12 } else { 0.07 }))
            .child(text(format!("{} you’ve seen, under the cover", app.covered)).font(font(12.5, 550.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
            .child(pages::button(t, "cover", "Lift", false).h(26.0).on_press(command("cover")))))
        .child(body)
}

/// The arrow that turns as the list is pulled down, and says when letting go will look for mail.
fn pulled(t: &Theme, pull: f32) -> El {
    let part = (pull / crate::slide::PULL).min(1.0);
    row().key("pulled").w_full().h(44.0 * part).center().gap(8.0).clip_rounded(0.0).transition(rune::Transition::opacity())
        .child(icon(&icons::REFRESH, 16.0).color(if part >= 1.0 { t.accent } else { t.soft }).rotate(part * 5.5))
        .child(text(if part >= 1.0 { "Let go to check" } else { "Pull to check for mail" }).font(font(12.0, 600.0)).color(if part >= 1.0 { t.accent } else { t.soft }))
}

/// Whose junk is listed, when it's from more than one mailbox. It's counted the way the list is, in conversations.
fn junk_accounts(app: &App, t: &Theme) -> Option<El> {
    if app.shelf != Shelf::Junk || app.accounts.len() < 2 {
        return None;
    }
    let count = |e: &str| app.junk.iter().filter(|m| m.account == e).map(|m| m.thread).collect::<std::collections::HashSet<_>>().len();
    let each: Vec<(String, usize)> = app.in_sight().filter(|a| app.shows(None, &a.email)).map(|a| (a.email.clone(), count(&a.email))).collect();
    let now = app.only.as_deref();
    if now.is_none() && each.iter().filter(|(_, n)| *n > 0).count() < 2 {
        return None;
    }
    let bar = crate::whose::bar(app, t, &each, now).map(|b| row().w_full().px(2.0).child(b));
    Some(col().w_full().px(12.0).pt(10.0).pb(8.0).gap(9.0).children(bar).child(crate::whose::line(app, t, crate::whose::Whose {
        id: "junk", room: list_w(app) - 32.0, all: "All".into(), now, each, fill: true, news: |_, _| false, pick: App::junk_of,
    })))
}

/// People, invitations, everything else, or all of it: one switch across the top of the list.
fn tabs(app: &App, t: &Theme) -> El {
    let made: Vec<(String, usize)> = app.prefs.made.iter().enumerate().filter(|(_, m)| m.tab).map(|(i, m)| (format!("made {}", m.name), i)).collect();
    let mut have: Vec<(&str, (Tab, &str, usize))> = Tab::EACH.into_iter().zip(app.tab_counts).map(|(tab, n)| (tab.word(), (tab, tab.name(), n))).collect();
    have.extend(made.iter().map(|(k, i)| (k.as_str(), (Tab::Mine(*i), app.prefs.made[*i].name.as_str(), app.kinds.made.get(*i).copied().unwrap_or(0)))));
    // With more, there's only room for the names.
    let many = have.len() > 4;
    let all = app.arranged("tabs", have).into_iter().map(|(tab, name, n)| {
        let on = app.tab == tab;
        let key = if let Tab::Mine(i) = tab { format!("made-tab-{i}") } else { tab.word().to_string() };
        let e = row().key(key).role("tab").checked(on).focus_selected(on).label(format!("{name}, {n}")).focusable(true)
            .grow(1.0).min_w(0.0).h(28.0).px(if many { 2.0 } else { 8.0 }).gap(6.0).center().radius(7.0)
            .child(text(name.to_string()).font(font(if many { 11.5 } else { 12.5 }, 600.0)).color(if on { t.text } else { t.soft }).truncate().min_w(0.0))
            .children((n > 0 && tab != Tab::All && !many).then(|| pages::badge(t, n, on)))
            .on_press(move |s: &mut App, tx: &mut Tx| s.turn_tab(tab, tx))
            .on_secondary_press(move |s: &mut App, at: PointerPress, tx: &mut Tx| {
                s.turn_tab(tab, tx);
                if let Tab::Mine(i) = tab { s.made_menu(i, at, tx) } else { clear_menu(s, at, tx) }
            });
        pages::raise(t, e, "tab", on)
    }).collect();
    row().w_full().h(46.0).pl(12.0).pr(8.0).gap(4.0).items_center()
        .child(pages::track(t, "tablist", all).key("tabs").grow(1.0).min_w(0.0))
        .child(if app.rows.is_empty() { el().size(26.0, 26.0) } else {
            icon_button(t, "clear", "Clear This Tab", &icons::MORE).size(26.0, 26.0).on_press(|s: &mut App, tx: &mut Tx| clear_menu(s, "clear", tx))
        })
}

/// Ways to deal with everything listed at once, or with everything listed from one sender.
pub fn clearing(app: &App) -> PopupMenu {
    let n = app.rows.len();
    let mut from: Vec<(&str, &str, usize)> = Vec::new();
    for r in &app.rows {
        match from.iter_mut().find(|(a, ..)| *a == r.address) {
            Some(f) => f.2 += 1,
            None => from.push((&r.address, &r.name, 1)),
        }
    }
    from.sort_by_key(|(.., n)| std::cmp::Reverse(*n));
    let each = |what: &str| from.iter().take(12).fold(PopupMenu::new(), |m, (a, name, n)| m.item(PopupItem::new(format!("{what} {a}"), format!("{name} ({n})"))));
    PopupMenu::new()
        .item(PopupItem::new("archive", format!("Archive All {n}")))
        .item(PopupItem::new("delete", format!("Delete All {n}")))
        .item(PopupItem::new("read", "Mark All as Read"))
        .separator()
        .submenu("Archive All From", each("archive"))
        .submenu("Delete All From", each("delete"))
}

fn clear_menu(s: &mut App, at: impl Into<rune::PopupAnchor>, tx: &mut Tx) {
    // What the menu counted is what goes, whatever comes in while it's open.
    let listed: Vec<(i64, String)> = s.rows.iter().map(|r| (r.thread, r.address.clone())).collect();
    tx.popup_menu(clearing(s), at, move |s: &mut App, picked, tx| {
        let Some((what, who)) = picked.map(|p| p.split_once(' ').unwrap_or((p, ""))) else { return };
        let threads: Vec<i64> = listed.iter().filter(|(_, a)| who.is_empty() || a == who).map(|(t, _)| *t).collect();
        s.unpick();
        match what {
            "archive" => s.go(&threads, Change::Archive, tx),
            "delete" => s.go(&threads, Change::Trash, tx),
            _ => s.mark(&threads, true),
        }
    });
}

/// Asks when a message should go.
pub fn ask_when_to_send(s: &mut App, tx: &mut Tx) {
    if s.writing.is_some() {
        let to = s.writing.as_ref().and_then(|w| App::only_to(&w.to.text));
        let usual = to.as_ref().and_then(|(_, a)| crate::tidy::likely(&s.store.wrote_at(a).unwrap_or_default(), now()));
        let menu = match (usual, to) {
            (Some(at), Some((name, address))) => {
                let who = if name.is_empty() { address } else { crate::pen::first_name(&name) };
                PopupMenu::new().item(PopupItem::new(format!("day {at} "), format!("When {who} Usually Writes, {}", moment(at)))).separator().submenu("Another Time", pages::snooze_menu())
            }
            _ => pages::snooze_menu(),
        };
        tx.popup_menu(menu, "send-later", |s: &mut App, picked, tx| {
            if let Some(at) = picked.and_then(pages::time_picked) {
                s.send_at(Some(at), tx);
            }
        });
    }
}

/// A sign-in code that came a moment ago, ready to copy.
fn fresh_code(t: &Theme, c: &crate::codes::Fresh) -> El {
    let (id, code) = (c.id, c.code.clone());
    row().key("fresh-code").w_full().px(10.0).pt(8.0).child(
        row().key("copy-fresh").role("button").label(format!("Copy the code {} from {}", c.code, c.who)).focusable(true)
            .w_full().h(52.0).px(12.0).gap(12.0).items_center().radius(10.0).fill(t.accent)
            .child(icon(&icons::KEY, 20.0).color(t.on_accent))
            .child(col().grow(1.0).min_w(0.0)
                .child(text(crate::codes::spaced(&c.code)).font(font(17.0, 700.0)).color(t.on_accent))
                .child(text(c.who.clone()).font(font(12.0, 500.0)).color(t.on_accent).truncate().w_full()))
            .child(text("Copy").font(font(13.0, 700.0)).color(t.on_accent))
            .on_press(move |s: &mut App, tx: &mut Tx| s.copy_code(id, &code, tx)),
    )
}

/// Offers to search beyond the inbox, and says how that's going.
fn wider(app: &App, t: &Theme) -> Option<El> {
    let words = app.search.text.trim();
    if words.is_empty() || app.shelf == Shelf::Junk {
        return None;
    }
    let said = |s: &str| text(s.to_string()).font(font(12.5, 400.0)).color(t.soft).truncate().grow(1.0).min_w(0.0);
    if let Some(k) = &app.kin {
        let words = k.told();
        let about = if !words.is_empty() { format!("Also: {words}") } else if k.thinking { "Thinking of words that go with it…".into() } else { "No other words for that".into() };
        return Some(row().key("kin").w_full().px(9.0).py(4.0).gap(6.0).items_center()
            .child(text(about).font(font(12.5, 400.0)).color(t.soft).wrap().max_lines(2).grow(1.0).min_w(0.0).pl(9.0))
            .child(pages::button(t, "kin-back", "Back", false).h(26.0).on_press(|s: &mut App| s.stop_related())));
    }
    let way = match &app.everywhere {
        None => el()
            .key("everywhere")
            .role("button")
            .label("Ask your mail services too")
            .help("For older mail that isn’t kept on this Mac (⌘⇧F)")
            .focusable(true)
            .h(26.0)
            .px(9.0)
            .center()
            .radius(7.0)
            .hover(t.hover)
            .child(text("Ask Services Too").font(font(12.5, 600.0)).color(t.accent))
            .on_press(command("everywhere")),
        Some(e) if e.waiting > 0 => said("Asking your mail services…").pl(9.0),
        Some(e) if !e.whole => said("Only some of your accounts could be asked").pl(9.0),
        Some(_) => said("With what your mail services found").pl(9.0),
    };
    Some(row().w_full().h(36.0).px(9.0).gap(6.0).items_center().child(way)
        .child(el().key("related").role("button").label("Search by meaning").help("Finds mail that says it in other words. It’s worked out on this Mac").focusable(true).h(26.0).px(9.0).center().radius(7.0).hover(t.hover)
            .child(text("By Meaning").font(font(12.5, 600.0)).color(t.accent)).on_press(command("related")))
        .children(app.everywhere.is_none().then(|| el().grow(1.0))).child(crate::seek::keep(app, t)))
}

/// The heading of a group. A press opens or shuts it, and the keys act on everything in it.
fn heading(app: &App, t: &Theme, g: &Group) -> El {
    let target = Target::Group(g.key.clone());
    let n = g.threads.len();
    let (key, over, left) = (g.key.clone(), target.clone(), target.clone());
    let size = if g.inside { 12.5 } else { 13.5 };
    let threads = g.threads.clone();
    let face = match (&g.address, g.sort) {
        (Some(a), _) => Some(avatar(app, a, &g.name, !app.rows.iter().any(|r| r.address == *a && r.tab == Tab::People), 22.0)),
        (None, Some(s)) => Some(icon(sort_icon(s), 17.0).color(Part::Sort(s).color(t))),
        _ => None,
    };
    let ink = g.kind.map(|k| k.color(t));
    let face = g.kind.zip(ink).map(|(k, c)| el().size(22.0, 22.0).radius(6.5).center().fill(c.alpha(if t.dark { 0.22 } else { 0.13 })).child(icon(k.icon(), 14.0).color(c))).or(face);
    let e = row().role("button").expanded(!g.folded).label(format!("{}, {}", g.name, plural(n, "conversation"))).focusable(true)
        .w_full().h(if g.inside { 30.0 } else { 40.0 }).pl(if g.inside { 20.0 } else { 6.0 }).pr(10.0).gap(8.0).items_center().radius(8.0).hover(t.hover)
        .child(icon(if g.folded { &icons::CHEVRON } else { &icons::DOWN }, 14.0).color(t.soft))
        .children(face)
        .child(text(g.name.clone()).font(font(size, if g.inside { 550.0 } else { 700.0 })).color(ink.unwrap_or(t.text)).truncate())
        .child(text(n.to_string()).font(font(12.0, 500.0)).color(t.soft))
        .children((g.unread > 0).then(|| {
            row().h(17.0).px(6.0).items_center().radius(8.5).fill(ink.unwrap_or(t.accent).alpha(if t.dark { 0.22 } else { 0.13 }))
                .child(text(format!("{} new", g.unread)).font(font(11.0, 600.0)).color(ink.unwrap_or(t.accent)))
        }))
        .children((g.kind.is_some() && g.folded).then(|| text(g.who.clone()).font(font(12.0, 400.0)).color(t.soft).truncate().grow(1.0).flex_basis(0.0).min_w(0.0)))
        .on_press(move |s: &mut App| s.fold(&key))
        .on_secondary_press(move |_: &mut App, at: PointerPress, tx: &mut Tx| {
            let threads = threads.clone();
            let menu = PopupMenu::new()
                .item(PopupItem::new("archive", format!("Archive All {n}")))
                .item(PopupItem::new("delete", format!("Delete All {n}")))
                .item(PopupItem::new("read", "Mark All as Read"))
                .submenu("Snooze", pages::snooze_menu())
                .item(PopupItem::new("quit", "Unsubscribe From These…"))
                .separator()
                .item(PopupItem::new("fold", "Fold All Groups"))
                .item(PopupItem::new("unfold", "Open All Groups"));
            tx.popup_menu(menu, at, move |s: &mut App, picked, tx| match picked {
                Some("archive") => s.go(&threads, Change::Archive, tx),
                Some("delete") => s.go(&threads, Change::Trash, tx),
                Some("read") => s.mark(&threads, true),
                Some("quit") => s.quit_threads(&threads, tx),
                Some("fold") => s.fold_all(true, tx),
                Some("unfold") => s.fold_all(false, tx),
                Some(at) => {
                    if let Some(at) = pages::time_picked(at) {
                        s.snooze_all(&threads, Some(at), tx);
                    }
                }
                None => {}
            });
        });
    el().w_full().h(if g.inside { 30.0 } else { 40.0 })
        .on_pointer_move(move |s: &mut App, _| s.point(over.clone()))
        .on_hover_change(move |s: &mut App, on, tx: &mut Tx| s.point_change(left.clone(), on, tx))
        .child(e)
        .children((app.is_rested(&target) && app.prefs.hover != "off").then(|| offers(app, t, &target, false)))
}

/// The button under a section that has more than it shows.
fn more(t: &Theme, key: &str, n: usize, kind: Option<Part>) -> El {
    let key = key.to_string();
    let name = if n > 0 { format!("{n} more") } else { "Show fewer".to_string() };
    el().w_full().h(34.0).pl(28.0).pt(2.0).child(row().role("button").label(format!("{name}, {}", kind.map_or("", Part::name))).focusable(true).h(26.0).px(10.0).items_center().radius(7.0).hover(t.hover)
        .child(text(name).font(font(12.5, 600.0)).color(kind.map_or(t.accent, |k| k.color(t))))
        .on_press(move |s: &mut App| s.show_more(&key)))
}

/// Who it's from, which turns into a box to tick when it's pointed at.
fn face_to_pick(app: &App, t: &Theme, r: &Row, size: f32) -> El {
    let picked = app.picked.contains(&r.key);
    let key = r.key.clone();
    let shown = if picked { 1.0 } else { 0.0 };
    el().key(format!("face-{}", r.key)).a11y_hidden().help("Pick it").size(size, size).radius(size * 0.28).hover_group().press_scale(0.9)
        .child(avatar(app, &r.address, &r.name, r.tab != Tab::People, size))
        .child(el().pin(Some(0.0), Some(0.0), None, None).size(size, size).radius(size * 0.28).center().fill(if picked { t.accent } else { rune::Color::srgba(0x10182899) }).group_opacity(shown, 1.0)
            .child(el().size(size * 0.5, size * 0.5).radius(size * 0.25).center().border(1.8, if picked { t.on_accent } else { rune::Color::WHITE }).child(icon(&icons::TICK, size * 0.34).color(if picked { t.on_accent } else { rune::Color::WHITE }))))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            let how = if tx.mods().shift { How::Through } else { How::Also };
            s.pick(&key, how, tx);
        })
}

fn conversation(app: &App, t: &Theme, r: &Row) -> El {
    let ink = app.kind_of(r).map(|k| k.color(t));
    let thread = r.thread;
    let picked = app.picked.contains(&r.key);
    let on = picked || (app.open == Some(thread));
    let strong = if r.unread { 650.0 } else { 500.0 };
    let count = (r.count > 1).then(|| text(r.count.to_string()).font(font(12.0, 400.0)).color(t.soft));
    // Which account it's in only matters when there is more than one listed.
    let own = r.under.sender;
    let tall = row_h(app, own) + crate::glance::taller(app, r);
    let person = r.tab == Tab::People;
    let compact = app.prefs.compact;
    let tag = (app.accounts.len() > 1 && app.only.is_none() && !r.under.account)
        .then(|| row().gap(5.0).items_center().child(el().size(7.0, 7.0).radius(3.5).fill(app.color_of(&r.account))).child(text(app.short(&r.account)).font(font(11.5, 500.0)).color(t.soft)));
    let sort = r.sort.filter(|s| app.sort != Some(*s) && !r.under.category).map(|s| text(s.name()).font(font(11.5, 600.0)).color(Part::Sort(s).color(t)));
    let (menu_address, account) = (r.address.clone(), r.account.clone());
    let (key, menu_key) = (r.key.clone(), r.key.clone());
    let dot = el().size(7.0, 7.0).radius(3.5);
    let dot = if r.unread { dot.fill(t.accent) } else { dot };
    let e = row()
        .role("button")
        .label({
            let more = if r.count > 1 { format!(", {} messages", r.count) } else { String::new() };
            format!("{}{}, {}, {}{more}{}. {}", if r.unread { "Unread, " } else { "" }, r.name, r.subject, when(r.received), if r.pinned { ", pinned" } else { "" }, r.snippet)
        })
        .focusable(true)
        .w_full()
        .h(tall - 4.0)
        .my(2.0)
        .pr(10.0)
        .items_center()
        .radius(11.0)
        // Its section's color, down the side.
        .children(ink.filter(|_| r.under.category).map(|c| el().pin(Some(0.0), Some(10.0), None, Some(10.0)).w(3.0).radius(1.5).fill(c.alpha(if r.unread { 1.0 } else { 0.45 }))))
        .child(if own { el().w(18.0).h_full().justify_center().pt(if app.prefs.compact { 14.5 } else { 16.0 }).child(dot) } else { el().w(18.0).h_full().center().child(dot) })
        .child(if own { el().w(14.0) } else { face_to_pick(app, t, r, if compact { 32.0 } else { 40.0 }).mr(11.0) })
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .items_center()
                        .child(text(if own { r.subject.clone() } else { r.name.clone() }).font(font(if own { 13.0 } else { 13.5 }, strong)).color(t.text).truncate())
                        .children(count)
                        .children(r.pinned.then(|| icon(&icons::PIN, 13.0).color(t.accent)))
                        .child(el().grow(1.0))
                        .child(text(match app.asleep.get(&r.thread) {
                            Some(at) if *at == crate::tidy::ANSWER => "Until an answer".into(),
                            Some(at) if !r.back => format!("Until {}", when(*at)),
                            Some(_) => "Back".into(),
                            None => when(r.received),
                        }).font(font(12.0, 400.0)).color(if r.back { t.accent } else { t.soft })),
                )
                .children((!own).then(|| row().w_full().gap(8.0).items_center()
                    .child(text(r.subject.clone()).font(font(13.0, strong)).color(if r.unread { t.text } else { t.text.alpha(0.82) }).truncate().grow(1.0).min_w(0.0))
                    .children(compact.then(|| crate::glance::brief(t, r)).flatten().map(|c| if app.picks_more { c.inert() } else { c }))))
                .children((!compact).then(|| {
                    // With nothing to read in it, such as one that's all pictures, the address says who it is.
                    let said = if r.snippet.trim().is_empty() && !own { &r.address } else { &r.snippet };
                    let begins = || text(said.clone()).font(font(12.5, 400.0)).color(t.soft).truncate().grow(1.0).min_w(0.0);
                    // While more are being picked, nothing on a row is in the way of pressing it.
                    let chips: Vec<El> = crate::glance::bits(t, r).into_iter().map(|c| if app.picks_more { c.inert() } else { c }).collect();
                    let many = chips.len() > 1;
                    let line = || row().w_full().gap(7.0).items_center();
                    if chips.is_empty() {
                        return line().child(begins()).children(sort).children(tag);
                    }
                    if person {
                        return col().w_full().gap(6.0).child(line().child(begins()).children(sort).children(tag)).child(line().h(23.0).children(chips));
                    }
                    // The words only come after what's short, and the account is down to its color.
                    let words = !many && r.bits[0].is_short() && !r.snippet.trim().is_empty();
                    let dot = tag.is_some().then(|| el().size(8.0, 8.0).radius(4.0).help(r.account.clone()).fill(app.color_of(&r.account)));
                    line().h(23.0).mt(1.0).children(chips).child(if words { begins() } else { el().grow(1.0) }).children(dot)
                })),
        )
        .on_press(move |s: &mut App, tx: &mut Tx| {
            let how = match tx.mods() {
                m if m.shift => How::Through,
                m if m.cmd => How::Also,
                _ => How::Only,
            };
            if tx.mods().alt {
                let at = s.pointer_at;
                return s.open_wheel(thread, at, false, tx);
            }
            tx.blur();
            if s.is_aslide() {
                return s.slide_back();
            }
            s.pick(&key, how, tx);
            if how != How::Only {
                return;
            }
            s.show(thread, tx);
            s.anchor = Some(key.clone());
        })
        .on_secondary_press(move |s: &mut App, at: PointerPress, tx: &mut Tx| {
            if s.picked.len() < 2 && s.wants_wheel(tx.mods().alt) {
                return s.open_wheel(thread, (at.x, at.y), false, tx);
            }
            // A row that's part of what's picked stands for all of it. Any other is just itself.
            let several = s.picked.len() > 1 && s.picked.contains(&menu_key);
            if !several {
                s.unpick();
            }
            s.slide_back();
            let threads = if several { s.meant() } else { vec![thread] };
            let menu = if several { several_menu(s, &threads) } else { { let r = s.rows.iter().find(|r| r.key == menu_key); thread_menu(s, thread, &account, &menu_address, r.map_or("", |r| &r.name), PopupMenu::new()) } };
            let (address, account) = (menu_address.clone(), account.clone());
            s.popup(if several { "menu-several" } else { "menu-message" }, menu, at, tx, move |s: &mut App, picked, tx| {
                pick_for_row(s, &threads, &account, &address, picked, tx);
            });
        })
        // Dragged to Calendar, or to a day beside a message, it becomes an event.
        .draggable(move |s: &App| (s.shelf != Shelf::Junk && !s.is_aslide()).then(|| crate::diary::drag(thread)).flatten())
        // Held down, the wheel opens, and letting go toward something does it.
        .long_press_delay(std::time::Duration::from_millis(300))
        .on_long_press_drag(move |s: &mut App, d: &mut rune::Drag, tx: &mut Tx| {
            let from = s.pointer_at;
            match d.phase {
                rune::Phase::Down => s.open_wheel(thread, from, true, tx),
                rune::Phase::Move => s.wheel_moves(from.0 + d.dx, from.1 + d.dy),
                rune::Phase::Up => {
                    s.wheel_moves(from.0 + d.dx, from.1 + d.dy);
                    s.wheel_let_go(tx);
                }
            }
        });
    let tint = t.accent.alpha(if t.dark { 0.2 } else { 0.11 });
    let aimed = app.aims_at(&Target::Row(thread));
    let e = if picked { e.fill(tint) } else if on { behind(e, "row", tint, 11.0) } else {
        // What's new sits up off the list, and whatever's pointed at a little more.
        let up = if t.dark { t.text.alpha(0.045) } else { t.bg };
        let e = if r.unread { e.fill(up).border(1.0, t.edge.alpha(if t.dark { 0.8 } else { 0.7 })).shadow(1.0, 4.0, t.shadow.alpha(0.07)) } else { e };
        if aimed { e.fill(up).border(1.0, ink.unwrap_or(t.accent).alpha(0.35)).shadow(3.0, 12.0, t.shadow.alpha(0.14)) } else { e.hover(t.hover) }
    };
    let key = r.key.clone();
    let row = el().w_full().h(tall).transition(crate::scene::row_moves()).on_wheel(move |s: &mut App, e, tx: &mut Tx| s.slide_row(&key, e, tx))
        .on_pointer_move(move |s: &mut App, p| {
            s.pointer_at = (p.x, p.y);
            s.point(Target::Row(thread));
        })
        .on_hover_change(move |s: &mut App, over, tx: &mut Tx| s.point_change(Target::Row(thread), over, tx));
    let Some(slide) = app.slide.as_ref().filter(|s| s.key == r.key) else {
        return row.child(e).children((aimed && app.is_rested(&Target::Row(thread)) && !app.picks_more && app.prefs.hover != "off").then(|| offers(app, t, &Target::Row(thread), !r.bits.is_empty() && !compact)));
    };
    let far = slide.far();
    let act = |id: &'static str, name: &str, glyph: &'static Icon, fill: rune::Color, ink: rune::Color| {
        col()
            .key(format!("slide-{id}"))
            .role("button")
            .label(name.to_string())
            .h_full()
            .center()
            .gap(4.0)
            .fill(fill)
            .child(icon(glyph, 18.0).color(ink).scale(if far { 1.35 } else { 1.0 }).scale_motion(rune::Spring::new(0.28, 0.45)))
            .child(text(name.to_string()).font(font(11.5, 600.0)).color(ink))
            .on_press(move |s: &mut App, tx: &mut Tx| s.slide_does(id, tx))
    };
    let white = rune::Color::srgb(0xFFFFFF);
    let (blue, red, grey, amber) =
        (rune::Color::srgb(0x2459C9), rune::Color::srgb(0xC22B21), rune::Color::srgb(0x5B6472), rune::Color::srgb(0x9A5B00));
    // The outer one fills the space as the row goes far enough to do it.
    let mark = if r.unread { "Read" } else { "Unread" };
    let one = |what: &str, wide: f32| {
        match what {
            "delete" => act("delete", "Delete", &icons::TRASH, red, white),
            "snooze" => act("snooze", "Snooze", &icons::CLOCK, amber, white),
            "mark" => act("mark", mark, &icons::UNREAD, grey, white),
            _ => act("archive", "Archive", &icons::ARCHIVE, blue, white),
        }
        .w(wide)
    };
    let each = crate::slide::EACH;
    // The color deepens as the row goes, and the icon jumps once letting go will do it.
    let deep = 0.45 + 0.55 * (slide.x.abs() / (each * 2.0)).min(1.0);
    let (outer, inner) = app.slides(slide.x > 0.0);
    let far = far && app.long_swipe(slide.x > 0.0).is_some();
    let tray = rune::row().a11y_hidden().h_full().opacity(deep);
    let tray = if slide.x >= 0.0 {
        tray.pin(Some(0.0), Some(0.0), None, Some(0.0)).child(one(outer, if far { slide.x } else { each })).children((!far).then(|| one(inner, each)))
    } else {
        tray.pin(None, Some(0.0), Some(0.0), Some(0.0)).children((!far).then(|| one(inner, each))).child(one(outer, if far { -slide.x } else { each }))
    };
    row.clip_rounded(8.0).child(tray).child(
        el().w_full().h_full().fill(t.list).live_offset(app.slid.smooth_with(rune::Spring::new(0.25, 0.0))).child(e),
    )
}

fn mark_and_snooze(app: &App, menu: PopupMenu, threads: &[i64]) -> PopupMenu {
    let of = |seen: bool| app.mail.iter().any(|m| m.seen == seen && threads.contains(&m.thread));
    let mut menu = menu;
    if of(false) {
        menu = menu.item(PopupItem::new("read", "Mark as Read"));
    }
    if of(true) {
        menu = menu.item(PopupItem::new("unread", "Mark as Unread"));
    }
    if threads.iter().any(|t| app.is_asleep(*t, now())) {
        menu.item(PopupItem::new("wake", "Back to the Inbox Now"))
    } else {
        menu.submenu("Snooze", pages::snooze_menu())
    }
}

pub fn several_menu(app: &App, threads: &[i64]) -> PopupMenu {
    let n = plural(threads.len(), "Conversation");
    let menu = PopupMenu::new()
        .item(PopupItem::new("archive", format!("Archive {n}")))
        .item(PopupItem::new("delete", format!("Delete {n}")));
    let menu = if threads.len() == 2 { menu.separator().item(PopupItem::new("beside", "Open Side by Side")) } else { menu.separator() };
    let menu = menu.item(PopupItem::new("later", "Reply Later")).item(PopupItem::new("aside", "Set Aside")).item(PopupItem::new("together", "Read Together"));
    let menu = if app.fits("compare") { menu.item(PopupItem::new("compare", app.named("Compare With Claude"))) } else { menu }.item(PopupItem::new("merge", "Make These One Conversation"));
    mark_and_snooze(app, menu.separator(), threads).separator().item(PopupItem::new("leave", "Unsubscribe From These")).item(PopupItem::new("spam", "Mark as Junk"))
        .item(PopupItem::new("block-all", "Block Everyone Who Sent These"))
        .submenu("Add to Checklist", app.lists.iter().fold(PopupMenu::new(), |m, l| m.item(PopupItem::new(format!("to-list {}", l.n), l.name.clone()))))
        .submenu("Add to Project", app.project_menu())
}

/// What can be done with a conversation in the list, or the one that's open.
pub fn thread_menu(app: &App, thread: i64, account: &str, address: &str, name: &str, start: PopupMenu) -> PopupMenu {
    let accounts = &[account.to_string()][..];
    let here = app.mail.iter().any(|m| m.thread == thread);
    let mine = app.is_mine(account, address);
    let suspected = app.mail.iter().any(|m| m.thread == thread && app.suspects.contains_key(&m.id));
    let mut menu = start
        .item(PopupItem::new("reply", "Reply"))
        .item(PopupItem::new("reply-all", "Reply All"))
        .item(PopupItem::new("forward", "Forward"))
        .separator();
    if here {
        menu = menu.item(PopupItem::new("archive", "Archive")).item(PopupItem::new("delete", "Delete"));
        menu = mark_and_snooze(app, menu, &[thread]);
        menu = menu.item(PopupItem::new("pin", if app.pins.contains(&thread) { "Unpin" } else { "Pin to the Top" }));
    } else if app.junk.iter().any(|m| m.thread == thread) {
        menu = menu.item(PopupItem::new("not-spam", "Not Junk")).item(PopupItem::new("delete", "Delete")).submenu("Folder in Junk", crate::mess::menu(app.junk.iter().find(|m| m.thread == thread).map(|m| app.mess_of(m))));
    } else {
        menu = menu.item(PopupItem::new("to-inbox", "Move to Inbox"));
    }
    if here {
        let on = app.mail.iter().find(|m| m.thread == thread).and_then(|m| app.pile_of(m));
        menu = menu.item(PopupItem::new("later", if on == Some(Pile::Later) { "Take Off Reply Later" } else { "Reply Later" }))
            .item(PopupItem::new("aside", if on == Some(Pile::Aside) { "Back to the Inbox" } else { "Set Aside" }));
    }
    menu = menu.separator();
    if !mine {
        // Letting someone in, or shutting them out.
        if app.mail.iter().any(|m| m.thread == thread && app.held.contains(&m.id)) {
            menu = menu.item(PopupItem::new("let-in", "Let In"));
        }
        if here {
            menu = menu.item(PopupItem::new("gone-all", "Delete and Block Sender"));
            menu = menu.item(if suspected { PopupItem::new("not-spam", "Not Junk") } else { PopupItem::new("spam", "Mark as Junk") });
        }
        if let Some(name) = app.leave_name(thread).filter(|n| *n != "Block") {
            menu = menu.item(PopupItem::new("leave", name));
        }
        menu = if app.is_blocked(address) {
            menu.item(PopupItem::new("unblock", format!("Unblock {address}")))
        } else {
            menu.submenu("Block", block_menu(app, address))
        };
        menu = menu.separator();
    }
    // Everything else, by what it's for.
    let read = PopupMenu::new();
    let mut read = if app.fits("gist") { read.item(PopupItem::new("gist", "Sum Up")) } else { read }
        .item(PopupItem::new("clean", "Reader View"))
        .item(PopupItem::new("aloud", "Read Aloud, or Stop"))
        .item(PopupItem::new("translate", "Translate, or Go Back"));
    if app.open.is_some_and(|o| o != thread) {
        read = read.item(PopupItem::new("beside", "Open Beside the Other"));
    }
    menu = menu.submenu("Read", read.separator().item(PopupItem::new("details", "Details")).item(PopupItem::new("heads", "Show Headers")).item(PopupItem::new("source", "View Source")).item(PopupItem::new("eml", "Save as .eml")).item(PopupItem::new("web", "Open on the Web")));
    let mut keep = PopupMenu::new();
    if let Some(m) = app.mail.iter().chain(&app.results).find(|m| m.thread == thread && m.address == address) {
        keep = keep.submenu("Category", crate::sorts::whole_menu(app, m));
    }
    keep = keep.submenu("Add to Checklist", (app.lists.iter().fold(PopupMenu::new(), |m, l| m.item(PopupItem::new(format!("to-list {}", l.n), l.name.clone())))).separator().item(PopupItem::new("list-like", "New Checklist for Mail Like This…")));
    keep = keep.submenu("Add to Project", app.project_menu());
    if here {
        keep = keep.submenu("Move to Folder", app.folder_menu(account));
        if app.accounts.len() > 1 {
            keep = keep.submenu("Move to Another Account", app.account_menu_to(account));
        }
    }
    keep = if !app.here.manifest { keep } else if app.boards.is_empty() { keep.item(PopupItem::new("to-board", "Add to Manifest")) } else { keep.submenu("Add to Manifest", crate::board::board_menu(app)) };
    keep = keep.separator().item(PopupItem::new("to-event", "Make an Event…"))
        .submenu("Remind Me in Reminders", crate::tidy::later(now()).into_iter().fold(PopupMenu::new(), |m, (name, at)| m.item(PopupItem::new(format!("remind {at}"), name))));
    keep = keep.separator().item(PopupItem::new("note", "Note to Yourself…")).item(PopupItem::new("call", "Call It Something Else…"));
    if here || app.is_muted(thread) {
        keep = keep.item(PopupItem::new("mute", if app.is_muted(thread) { "Unmute" } else { "Mute" }));
    }
    if app.store.is_whole(thread) {
        keep = keep.item(PopupItem::new("part", "Separate These Again"));
    }
    menu = menu.submenu("Organize", keep);
    menu = menu.submenu(format!("From {name}"), sender_menu(app, accounts, address).separator().item(PopupItem::new("only", "Show Only Their Mail")).item(PopupItem::new("write-them", "Write Them a New Message")));
    let mut copy = PopupMenu::new()
        .item(PopupItem::new("copy", "Copy Email Address"))
        .item(PopupItem::new("copy-named", "Copy Name and Address"))
        .item(PopupItem::new("copy-subject", "Copy Subject"))
        .item(PopupItem::new("copy-link", "Copy Link to This"));
    if app.open == Some(thread) && app.has_table {
        copy = copy.item(PopupItem::new("copy-table", "Copy Table for a Spreadsheet"));
    }
    menu = menu.submenu("Copy and Find", copy.separator()
        .item(PopupItem::new("find-subject", "Find Mail With This Subject"))
        .item(PopupItem::new("find-them", "Find Everything From Them"))
        .item(PopupItem::new("find-place", format!("Find Everything From {}", crate::provider::domain(address)))));
    let scripts = app.scripts();
    if !scripts.is_empty() {
        menu = menu.submenu("Scripts", scripts.into_iter().fold(PopupMenu::new(), |m, s| m.item(PopupItem::new(format!("script {}", s.name), s.name))));
    }
    if app.mail.iter().chain(&app.results).any(|m| m.thread == thread && app.store.has_files(m.id)) {
        menu = menu.item(PopupItem::new("save-files", "Save Attachments to Downloads"));
    }
    menu
}

/// Who to block: the address, everyone at its place, and whether what's here goes too.
fn block_menu(_: &App, address: &str) -> PopupMenu {
    let place = format!("@{}", crate::provider::domain(address));
    let menu = PopupMenu::new()
        .item(PopupItem::new("block", address.to_string()))
        .item(PopupItem::new("block-gone", format!("{address}, and Delete Their Mail")));
    // Anyone can have an address at some places.
    if crate::gate::is_anyones(&place) {
        return menu;
    }
    menu.separator()
        .item(PopupItem::new("block-place", format!("Everyone at {}", &place[1..])))
        .item(PopupItem::new("block-place-gone", format!("Everyone at {}, and Delete Their Mail", &place[1..])))
}

/// The same menu, opened from inside the message.
fn menu_inside(s: &mut App, at: PointerPress, tx: &mut Tx) {
    let Some((m, whole, m_code)) = s.letters.last().map(|l| (l.mail.clone(), l.body.clone(), l.code.clone())) else { return };
    let link = s.over.as_ref().map(|(_, url)| url.clone());
    let mut menu = PopupMenu::new();
    // What's selected, in text or on a drawn page.
    let picked_text = tx.text_selection().map(|t| t.text.to_string()).or_else(|| s.marked().map(web::text_of)).filter(|t| !t.is_empty());
    if picked_text.is_some() {
        menu = menu.item(PopupItem::new("copy-text", "Copy")).item(PopupItem::new("keep-clip", "Keep This Clip"));
    }
    if m_code.is_some() {
        menu = menu.item(PopupItem::new("copy-code", "Copy Sign-In Code"));
    }
    menu = menu.item(PopupItem::new("copy-all", "Copy Whole Message")).item(PopupItem::new("headers", "Show Headers")).separator();
    if link.is_some() {
        menu = menu.item(PopupItem::new("open-link", "Open Link")).item(PopupItem::new("copy-link", "Copy Link")).separator();
    }
    let menu = thread_menu(s, m.thread, &m.account, &m.address, &m.name, menu);
    s.popup("menu-message", menu, at, tx, move |s: &mut App, picked, tx| match (picked, &link) {
        (Some("open-link"), Some(url)) => {
            let shown = s.said_there(url);
            s.follow(url, &shown, tx);
        }
        (Some("copy-link"), Some(url)) => tx.copy(url),
        (Some("copy-text"), _) => {
            if let Some(words) = &picked_text {
                tx.copy(words);
            }
        }
        (Some("keep-clip"), _) => {
            if let Some(words) = &picked_text {
                s.keep_clip(words);
            }
        }
        (Some("headers"), _) => s.show_heads(m.id),
        (Some("copy-all"), _) => {
            tx.copy(&whole);
            s.say("Copied the whole message");
        }
        (Some("copy-code"), _) => {
            if let Some(code) = &m_code {
                s.copy_code(m.id, code, tx);
            }
        }
        _ => pick_for_row(s, &[m.thread], &m.account, &m.address, picked, tx),
    });
}

/// A subject without what answering and forwarding put before it.
fn bare(subject: &str) -> &str {
    let mut s = subject.trim();
    while let Some((k, rest)) = s.split_once(':').filter(|(k, _)| ["re", "fw", "fwd"].contains(&k.trim().to_lowercase().as_str())) {
        let _ = k;
        s = rest.trim();
    }
    s
}

pub fn pick_for_row(s: &mut App, threads: &[i64], account: &str, address: &str, picked: Option<&str>, tx: &mut Tx) {
    let Some(picked) = picked else { return };
    let first = threads.first().copied();
    // These work on the conversation that's open, so it opens first.
    let mut opened = |s: &mut App, id: &str| {
        if let Some(t) = first {
            s.show(t, tx);
            s.command(id, tx);
        }
    };
    match picked {
        "reply" | "reply-all" | "forward" | "to-inbox" | "web" => opened(s, picked),
        "leave" => s.leave_threads(threads, tx),
        "to-board" => opened(s, "to-board"),
        "gist" => opened(s, "gist"),
        "clean" => opened(s, "clean"),
        "aloud" => opened(s, "aloud"),
        "note" => opened(s, "note"),
        "call" => opened(s, "call"),
        "to-event" => opened(s, "to-event"),
        r if r.starts_with("remind ") => if let (Some(t), Ok(at)) = (first, r[7..].parse()) { s.remind(t, at) },
        "copy-table" => opened(s, "copy-table"),
        "together" => s.read_together(threads, tx),
        "compare" => s.compare(threads, tx),
        "translate" => opened(s, "translate"),
        "beside" => s.open_beside(threads, tx),
        "merge" => s.merge(threads, tx),
        "part" => threads.iter().for_each(|t| s.part(*t, tx)),
        "heads" => opened(s, "headers"),
        "details" => opened(s, "details"),
        "source" | "eml" | "fix" => opened(s, picked),
        what @ ("block" | "block-gone") => s.block_now(&[address.to_string()], what == "block-gone", tx),
        what @ ("block-place" | "block-place-gone") => s.block_now(&[format!("@{}", crate::provider::domain(address))], what == "block-place-gone", tx),
        "block-all" => {
            let mut all: Vec<String> = s.mail.iter().filter(|m| threads.contains(&m.thread) && !s.is_mine(&m.account, &m.address)).map(|m| m.address.clone()).collect();
            all.sort_unstable();
            all.dedup();
            s.block_now(&all, false, tx);
        }
        "gone-all" => s.block_senders(threads, tx),
        "unblock" => {
            s.off_the_lists(address);
            s.off_the_lists(&format!("@{}", crate::provider::domain(address)));
            s.say(&format!("Unblocked {address}"));
        }
        "list-like" => pick_for_sender(s, &[account.to_string()], address, Some("list-form"), tx),
        "write-them" => {
            let name = s.name_of(address).unwrap_or_default();
            s.write_to(&name, address, tx);
        }
        p if p.starts_with("to-project ") => s.picked_project(p, threads, tx),
        l if l.starts_with("to-list ") => {
            if let Ok(n) = l[8..].parse() {
                s.add_to_list(n, threads);
            }
        }
        p if p.starts_with("hand ") => s.hand_over(threads, &p[5..]),
        p if p.starts_with("folder ") => s.move_to_folder(threads, &p[7..]),
        "folders" => s.open_places(first.and_then(|t| s.mail.iter().find(|m| m.thread == t)).map(|m| m.account.clone()), tx),
        "copy-link" => {
            if let Some(m) = first.and_then(|t| s.mail.iter().chain(&s.results).chain(&s.junk).find(|m| m.thread == t)) {
                tx.copy(&format!("letters://message/{}", m.id));
                s.say("Copied a link that opens this in Letters");
            }
        }
        p if p.starts_with("script ") => {
            if let Some(id) = first.and_then(|t| s.mail.iter().chain(&s.results).chain(&s.junk).find(|m| m.thread == t)).map(|m| m.id) {
                s.run_script(&p[7..], id);
            }
        }
        what @ ("copy-named" | "copy-subject" | "find-subject" | "find-them" | "find-place") => {
            let of = first.and_then(|t| s.mail.iter().chain(&s.results).chain(&s.junk).find(|m| m.thread == t)).map(|m| (m.name.clone(), m.subject.clone()));
            let (name, subject) = of.unwrap_or_default();
            match what {
                "copy-named" => tx.copy(&if name.is_empty() || name == address { address.to_string() } else { format!("{name} <{address}>") }),
                "copy-subject" => tx.copy(&subject),
                _ => {
                    let words = match what {
                        "find-subject" => crate::look::quoted(bare(&subject)),
                        "find-them" => address.to_string(),
                        _ => crate::provider::domain(address).to_string(),
                    };
                    s.choose(None, tx);
                    s.search = rune::TextEdit::new(words);
                    s.search_everywhere();
                }
            }
        }
        "save-files" => {
            let with = first.and_then(|t| s.mail.iter().chain(&s.results).find(|m| m.thread == t && s.store.has_files(m.id)).map(|m| m.id));
            if let Some(id) = with {
                s.fetch_files(id, crate::files::Want::SaveAll);
            }
        }
        "let-in" => s.let_in(address),
        "mute" => s.mute(threads, tx),
        "aside" => s.to_pile(threads, Pile::Aside, tx),
        "later" => s.to_pile(threads, Pile::Later, tx),
        "turn-away" => s.turn_away(address, tx),
        f if f.starts_with("mess ") => if let Some(to) = crate::mess::Mess::of(&f[5..]) { s.put_mess(threads, to) },
        b if b.starts_with("board ") => {
            let newest = first.and_then(|t| s.mail.iter().chain(&s.results).find(|m| m.thread == t).map(|m| m.id));
            if let Some(id) = newest {
                s.add_to_board(id, &b[6..]);
            }
        }
        "archive" => {
            s.unpick();
            s.archive(threads, tx);
        }
        "delete" => {
            s.unpick();
            s.go(threads, Change::Trash, tx);
        }
        "spam" => {
            s.unpick();
            s.report_spam(threads, tx);
        }
        "not-spam" => s.not_spam(threads),
        "pin" => threads.iter().for_each(|t| s.pin(*t)),
        "read" => s.mark(threads, true),
        "unread" => s.mark(threads, false),
        "wake" => s.snooze_all(threads, None, tx),
        w if w.starts_with("sort") => {
            let m = first.and_then(|t| s.mail.iter().chain(&s.results).find(|m| m.thread == t && m.address == address).cloned());
            if let Some(m) = m {
                crate::sorts::picked(s, &m, w, tx);
            }
        }
        "only" => s.filter(Some(address.into()), tx),
        "copy" => tx.copy(address),
        at if pages::time_picked(at).is_some() => s.snooze_all(threads, pages::time_picked(at), tx),
        other => pick_for_sender(s, &[account.to_string()], address, Some(other), tx),
    }
}

/// What to do with everything picked.
fn several(app: &App, t: &Theme) -> El {
    let n = app.meant().len();
    let does = |key: &str, name: &str, strong: bool, id: &'static str| pages::button(t, key, name, strong).on_press(command(id));
    // What's picked gathers into a stack, the last one on top.
    let threads = app.meant();
    let shown: Vec<&Row> = threads.iter().rev().take(5).filter_map(|t| app.rows.iter().find(|r| r.thread == *t)).collect();
    let stack = el().size(300.0, 128.0).a11y_hidden().children(shown.iter().enumerate().rev().map(|(i, r)| {
        let lean = [0.0, -0.05, 0.045, -0.085, 0.08][i];
        row().key(format!("stacked-{}", r.thread)).pin(Some(20.0 + i as f32 * 3.0), Some(26.0 - i as f32 * 5.0), None, None).size(260.0, 76.0).px(14.0).gap(12.0).items_center()
            .radius(12.0).fill(t.bg).border(1.0, t.edge).shadow(4.0, 14.0, t.shadow).rotate(lean)
            .transition(rune::Transition::offset(-240.0, 0.0).combined(rune::Transition::opacity()).springs(rune::SpringPair::new(rune::Spring::new(0.38, 0.16), rune::Spring::new(0.2, 0.0))))
            .offset_motion(rune::Spring::new(0.35, 0.12)).rotate_motion(rune::Spring::new(0.35, 0.12))
            .child(avatar(app, &r.address, &r.name, r.tab != Tab::People, 34.0))
            .child(col().grow(1.0).min_w(0.0).gap(2.0)
                .child(text(r.name.clone()).font(font(13.0, 650.0)).color(t.text).truncate().w_full())
                .child(text(r.subject.clone()).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
    }));
    col().w_full().grow(1.0).center().pb(BAR_H).gap(14.0)
        .children((!crate::shape::is_tight(app, false)).then_some(stack))
        .child(text(format!("{} selected", plural(n, "conversation"))).key("several").font(font(18.0, 600.0)).color(t.text))
        .child(
            row().w_full().px(24.0).gap(8.0).flex_wrap().justify_center()
                .child(does("archive-picked", "Archive", true, "archive"))
                .child(does("delete-picked", "Delete", false, "delete"))
                .child(pages::button(t, "snooze", "Snooze", false).on_press(|s: &mut App, tx: &mut Tx| ask_when(s, tx)))
                .child(does("together", "Read Together", false, "together"))
                .child(does("read-picked", "Read", false, "read"))
                .child(does("unread-picked", "Unread", false, "unread"))
                .child(does("spam-picked", "Junk", false, "spam"))
                .children(threads.iter().any(|t| app.can_leave(*t)).then(|| pages::button(t, "leave-picked", "Unsubscribe", false).help("Stops all of these in the background, and deletes what they sent (⇧U)").on_press(|s: &mut App, tx: &mut Tx| { let all = s.meant(); s.leave_threads(&all, tx); })))
                .child(does("unpick", "Cancel", false, "unpick")),
        )
        .child(row().w_full().px(24.0).child(text("⌘-click adds one. Shift-click adds everything in between.").font(leaded(12.5, 400.0, 18.0)).color(t.soft).wrap().align(Align::Center).w_full()))
}

/// A time as a list shows it: the hour today, else the day.
pub fn when(at: i64) -> String {
    let (then, today) = (LocalTime::at(at * 1000), LocalTime::at(now() * 1000));
    let month = month(then.month);
    if (then.year, then.month, then.day) == (today.year, today.month, today.day) {
        clock(&then)
    } else if then.year == today.year {
        format!("{month} {}", then.day)
    } else {
        format!("{month} {}, {}", then.day, then.year)
    }
}

/// A month's short name, from its number.
pub fn month(n: u32) -> &'static str {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    MONTHS[(n as usize).clamp(1, 12) - 1]
}

/// A time in full, as a sentence says it.
pub fn moment(at: i64) -> String {
    let t = LocalTime::at(at * 1000);
    let today = LocalTime::at(now() * 1000);
    let year = if t.year == today.year { String::new() } else { format!(", {}", t.year) };
    format!("{} {}{year} at {}", month(t.month), t.day, clock(&t))
}

pub fn clock(t: &LocalTime) -> String {
    clock_as(t, DAY_LONG.load(std::sync::atomic::Ordering::Relaxed))
}

fn clock_as(t: &LocalTime, long: bool) -> String {
    if long {
        return format!("{}:{:02}", t.hour, t.minute);
    }
    let half = if t.hour < 12 { "AM" } else { "PM" };
    format!("{}:{:02} {half}", (t.hour + 11) % 12 + 1, t.minute)
}

// The conversation being read

/// The way back to the list, when there's only room for one of the two.
pub fn back(t: &Theme) -> El {
    icon_button(t, "back-to-list", "Back to the List (Esc)", &icons::BACK).on_press(|s: &mut App, tx: &mut Tx| s.back_to_list(tx))
}

fn reader(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let main = col().key("main").role("main").grow(1.0).flex_basis(0.0).min_w(0.0).h_full().fill(t.bg);
    if !app.picked.is_empty() {
        return main.child(el().w_full().h(BAR_H).window_drag()).child(several(app, t));
    }
    let Some(last) = app.letters.last() else {
        if app.is_all_clear() && app.shelf == Shelf::Inbox {
            return main.child(el().w_full().h(BAR_H).window_drag())
                .child(col().w_full().grow(1.0).center().pb(BAR_H).child(crate::scene::all_clear(app, t, now(), 440.0)));
        }
        return main.child(el().w_full().h(BAR_H).window_drag()).child(
            crate::lively::watches(col(), app.reading_room().max(200.0), (app.space.get().1 - BAR_H).max(200.0)).w_full().grow(1.0).center().pb(BAR_H).gap(10.0)
                .child(crate::lively::picture(app, t, &icons::LETTER))
                .child(text("Choose a conversation to read").font(font(14.0, 400.0)).color(t.soft))
                .children(crate::hero::next(app, t))
                .children(crate::tour::offer(app, t).map(|o| o.w(420.0).mt(16.0))),
        );
    };
    let address = last.mail.address.clone();
    let account = last.mail.account.clone();
    let here = !app.open_is_archived();
    let own = app.is_mine(&account, &address);
    let leave = app.leave_name(last.mail.thread);
    let list = leave.is_some();
    let web = app.open_account().map_or(Kind::Google, |a| a.kind).web();
    let sums = app.fits("gist") && !(list && app.space.get().0 < 1190.0) && app.is_long() && !app.gists.get(&last.mail.thread).is_some_and(|g| g.messages == app.letters.len());
    let roomy = app.reading_room() >= 560.0 + if list { 120.0 } else { 0.0 } + if sums { 80.0 } else { 0.0 };
    // Each that fits what's open, in the order someone likes.
    let on_web = format!("See pictures in {web} (O)");
    let it = last.mail.thread;
    let pile = app.mail.iter().find(|m| m.thread == it).and_then(|m| app.pile_of(m));
    let does: Vec<El> = app.arranged("bar", [
        ("reply", "Reply (R)", &icons::REPLY, "Reply", true), ("reply-all", "Reply All (A)", &icons::REPLY_ALL, "All", true), ("forward", "Forward (F)", &icons::FORWARD, "Forward", true),
        ("archive", "Archive (E)", &icons::ARCHIVE, "Archive", here), ("delete", "Delete (Delete)", &icons::TRASH, "Delete", true), ("block-gone", "Delete and Block Sender (⇧D)", &icons::BLOCK, "Block", here && !own),
        ("snooze", "Snooze (S)", &icons::CLOCK, "Snooze", here), ("unread", "Mark as Unread (U)", &icons::UNREAD, "Unread", here), ("web", on_web.as_str(), &icons::OUT, "Web", true),
        ("pin", if app.pins.contains(&it) { "Unpin (.)" } else { "Pin to the Top (.)" }, &icons::PIN, "Pin", here), ("later", if pile == Some(Pile::Later) { "Take Off Reply Later (Q)" } else { "Reply Later (Q)" }, &icons::HOURGLASS, "Later", here),
        ("aside", if pile == Some(Pile::Aside) { "Back to the Inbox (D)" } else { "Set Aside (D)" }, &icons::BOX, "Aside", here), ("clean", "Reader View (V)", &icons::NEWS, "Reader", true), ("note", "Note to Yourself (Y)", &icons::DRAFT, "Note", true),
    ].into_iter().filter(|x| x.4).map(|(id, label, glyph, name, _)| {
        let b = named_button(t, id, label, glyph, name, roomy);
        (id, if id == "snooze" { b.on_press(|s: &mut App, tx: &mut Tx| ask_when(s, tx)) } else { b })
    }).collect());
    let bar = row()
        .role("toolbar")
        .label("This conversation")
        .focus_group()
        .w_full()
        .h(BAR_H)
        .px(14.0)
        .gap(4.0)
        .items_center()
        .window_drag()
        .children(app.is_tucked().then(|| back(t).mr(6.0)))
        .children((!here && !own).then(|| named_button(t, "to-inbox", "Move to Inbox", &icons::INBOX, "To Inbox", roomy)))
        .children(does)
        .child(el().grow(1.0))
        .children(sums.then(|| {
            pages::button(t, "gist", if app.reading == Some(last.mail.thread) { "Reading…" } else { "Sum Up" }, false).help("Sums up this conversation (M)").on_press(command("gist"))
        }))
        .children(list.then(|| {
            let name = leave.unwrap_or_default();
            pages::button(t, "unsubscribe", name, false).help("Stops this sender (⇧U)").on_press(command("unsubscribe"))
        }))
        .child(
            el().key("more")
                .role("button")
                .label("More for this sender")
                .help("More for this sender")
                .focusable(true)
                .size(32.0, 30.0)
                .center()
                .radius(7.0)
                .hover(t.hover)
                .press(t.press)
                .child(icon(&icons::MORE, 18.0).color(t.soft))
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    let (address, accounts) = (address.clone(), [account.clone()]);
                    let menu = sender_menu(s, &accounts, &address);
                    s.popup("menu-sender", menu, "more", tx, move |s: &mut App, picked, tx| {
                        pick_for_sender(s, &accounts, &address, picked, tx);
                    });
                }),
        );
    // Only the latest word on an invitation still counts.
    let from = if last.extra.event.is_some() { app.letters.len() - 1 } else { 0 };
    let shown = &app.letters[from..];
    let subject = app.called.get(&last.mail.thread).map_or(if last.mail.subject.is_empty() { "No subject" } else { &shown[0].mail.subject }, String::as_str);
    let naming = crate::reading::name_box(app, t, last.mail.thread);
    let page = col()
        .w_full()
        .max_w(760.0)
        .px(32.0)
        .pt(24.0)
        .pb(60.0)
        .selection_group(true)
        .on_secondary_press(menu_inside)
        .child(if let Some(n) = naming { n } else {
            text(subject.to_string())
                .key("subject")
                .role("heading")
                .font(leaded(21.0, 700.0, 28.0))
                
                .color(t.text)
                .wrap()
                .selectable(true)
                .w_full()
        })
        .children(crate::reading::timeline(app, t, shown))
        .children(crate::plan::circle(app, t, shown))
        .children(crate::spare::card(app, t).or_else(|| crate::visit::card(app, t)))
        .children(shown.last().and_then(|l| crate::dev::strip(app, t, &l.mail, &l.body)))
        .children(crate::reading::note(app, t, last.mail.thread))
        .children(app.gists.get(&last.mail.thread).filter(|g| g.messages == app.letters.len()).map(|g| gist(t, g)))
        .children(thread(app, t, shown, hair, web));
    main.child(bar).child(el().w_full().h(hair).fill(t.edge)).child(
        col().key(format!("read-{}", last.mail.thread)).w_full().grow(1.0).min_h(0.0).origin(0.0, 0.2)
            .transition(crate::scene::opens())
            .transition_opacity_motion(rune::Curve::tween(0.16, rune::Easing::EASE_OUT), rune::Anim::INSTANT)
            .child(col()
            .instant_changes()
            .key(READER)
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(page)
            .scroll_bar(kit)),
    )
}

/// A conversation in short, above it.
fn gist(t: &Theme, g: &crate::gist::Gist) -> El {
    let part = |name: &str, all: &[String]| {
        (!all.is_empty()).then(|| {
            col().w_full().gap(3.0)
                .child(text(name.to_string()).font(font(12.5, 700.0)).color(t.accent))
                .children(all.iter().map(|s| row().w_full().gap(8.0).child(text("•").font(leaded(13.0, 400.0, 19.5)).color(t.soft)).child(text(s.clone()).font(leaded(13.0, 400.0, 19.5)).color(t.text).wrap().grow(1.0).min_w(0.0).selectable(true))))
        })
    };
    col().key("the-gist").w_full().mt(14.0).px(16.0).py(14.0).gap(10.0).radius(10.0).fill(t.accent.alpha(if t.dark { 0.13 } else { 0.07 }))
        .child(text(g.said.clone()).font(leaded(14.0, 500.0, 21.0)).color(t.text).wrap().w_full().selectable(true))
        .children(part("Settled", &g.decided))
        .children((!g.todo.is_empty()).then(|| {
            let line = |a: &str, b: &str, c: &str, head: bool| {
                let cell = |s: &str| text(s.to_string()).font(leaded(13.0, if head { 600.0 } else { 400.0 }, 19.5)).color(if head { t.soft } else { t.text }).wrap().selectable(true);
                row().w_full().gap(12.0).items_start().child(cell(a).w(110.0)).child(cell(b).grow(1.0).flex_basis(0.0).min_w(0.0)).child(cell(c).w(100.0))
            };
            col().w_full().gap(4.0).child(text("Who does what").font(font(12.5, 700.0)).color(t.accent))
                .children(g.todo.iter().map(|x| line(&x.who, &x.what, if x.by.is_empty() { "No date" } else { &x.by }, false)))
        }))
        .children(part("Still open", &g.open))
}

/// Lets a word too long for any line break, with a mark that takes no room.
fn breakable(s: &str) -> String {
    s.split_inclusive(' ').map(|w| {
        let c: Vec<char> = w.chars().collect();
        c.chunks(40).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>().join("\u{200b}")
    }).collect()
}

/// A message's headers: what matters most in them first, then every one as it came.
fn headers(t: &Theme, h: &crate::heads::Heads, hair: f32) -> El {
    use crate::heads::{checks, fields, first, hops};
    let id = h.id;
    let card = col().key("headers").w_full().mt(14.0).px(16.0).py(14.0).gap(10.0).radius(10.0).fill(t.field);
    let top = row().w_full().gap(8.0).items_center().child(text("Headers").font(font(14.0, 700.0)).color(t.text).grow(1.0));
    let close = pages::button(t, "close-headers", "Close", false).on_press(move |s: &mut App| s.show_heads(id));
    let Some(raw) = &h.raw else {
        let said = if h.gone { "That message isn’t on the server any more." } else { "Getting them from the server…" };
        return card.child(top.child(close)).child(text(said).font(font(13.0, 400.0)).color(t.soft));
    };
    let all = fields(raw);
    let copy = raw.clone();
    let top = top
        .child(pages::button(t, "copy-headers", "Copy All", false).on_press(move |s: &mut App, tx: &mut Tx| {
            tx.copy(&copy);
            s.say("Copied the headers");
        }))
        .child(close);
    let mono = |s: String, size: f32| text(s).font(leaded(size, 400.0, size * 1.55).mono()).color(t.text).wrap().selectable(true);
    let mut card = card.child(top);
    let passed = checks(&all);
    if !passed.is_empty() {
        card = card.child(row().w_full().gap(8.0).children(passed.into_iter().map(|(name, said)| {
            let (color, glyph) = match said.as_str() {
                "pass" => (t.accent, &icons::TICK),
                "none" | "neutral" => (t.soft, &icons::MORE),
                _ => (t.danger, &icons::CLOSE),
            };
            row().h(26.0).px(10.0).gap(6.0).items_center().radius(7.0).fill(color.alpha(0.13))
                .child(icon(glyph, 13.0).color(color)).child(text(format!("{name} {said}")).font(font(12.5, 600.0)).color(color))
        })));
    }
    for name in ["From", "Reply-To", "Return-Path", "To", "Date", "Message-ID", "X-Mailer", "User-Agent", "List-Unsubscribe"] {
        if let Some(v) = first(&all, name) {
            card = card.child(row().w_full().gap(12.0)
                .child(text(name).font(leaded(12.0, 600.0, 18.6)).color(t.soft).w(112.0))
                .child(col().grow(1.0).min_w(0.0).child(mono(breakable(v), 12.0).w_full())));
        }
    }
    let way = hops(&all);
    if !way.is_empty() {
        card = card.child(el().w_full().h(hair).fill(t.edge)).child(text("The way it came").font(font(13.0, 700.0)).color(t.text));
        for (i, hop) in way.iter().enumerate() {
            let from = if hop.from.is_empty() { "Handed over inside".to_string() } else { format!("From {}", hop.from) };
            let took = match hop.after {
                None => String::new(),
                Some(s) if s < 60 => format!("+{s} s"),
                Some(s) if s < 3600 => format!("+{} min", s / 60),
                Some(s) => format!("+{} h {} min", s / 3600, s % 3600 / 60),
            };
            let slow = hop.after.is_some_and(|s| s > 300);
            card = card.child(row().w_full().gap(12.0)
                .child(text((i + 1).to_string()).font(leaded(12.0, 700.0, 18.6)).color(t.accent).w(16.0))
                .child(mono(format!("{from}\nto {}", hop.by), 12.0).grow(1.0).min_w(0.0))
                .child(col().items_end()
                    .child(text(hop.at.map_or(String::new(), |a| clock(&LocalTime::at(a * 1000)))).font(leaded(12.0, 400.0, 18.6)).color(t.soft))
                    .child(text(took).font(leaded(12.0, 600.0, 18.6)).color(if slow { t.danger } else { t.soft }))));
        }
    }
    card.child(el().w_full().h(hair).fill(t.edge)).child(text("Everything").font(font(13.0, 700.0)).color(t.text)).child(mono(raw.clone(), 11.0).w_full())
}

/// Asks how long to put the open conversation off.
pub fn ask_when(s: &mut App, tx: &mut Tx) {
    let threads = s.meant();
    if threads.is_empty() || (s.picked.is_empty() && s.open_is_archived()) {
        return;
    }
    tx.popup_menu(pages::snooze_menu(), "snooze", move |s: &mut App, picked, tx| {
        if let Some(at) = picked.and_then(pages::time_picked) {
            s.snooze_all(&threads, Some(at), tx);
        }
    });
}

/// Asks when a conversation being pointed at should come back.
pub fn snooze_from(s: &mut App, target: &Target, threads: Vec<i64>, tx: &mut Tx) {
    let row = match target {
        Target::Row(t) => s.rows.iter().find(|r| r.thread == *t).map(|r| r.key.clone()).unwrap_or_default(),
        Target::Group(key) => key.clone(),
    };
    tx.popup_menu(pages::snooze_menu(), row.as_str(), move |s: &mut App, picked, tx| {
        if let Some(at) = picked.and_then(pages::time_picked) {
            s.snooze_all(&threads, Some(at), tx);
        }
    });
}

/// The picture for something a button does.
pub fn offer_icon(id: &str) -> &'static Icon {
    match id {
        "archive" => &icons::ARCHIVE,
        "delete" => &icons::TRASH,
        "block-gone" => &icons::BLOCK,
        "snooze" => &icons::CLOCK,
        "junk" => &icons::INBOX,
        "yes-junk" => &icons::BIN,
        "leave" => &icons::OUT,
        "pin" => &icons::PIN,
        "later" => &icons::HOURGLASS,
        "aside" => &icons::BOX,
        "reply" => &icons::REPLY,
        "reply-all" => &icons::REPLY_ALL,
        "forward" => &icons::FORWARD,
        "web" => &icons::OUT,
        "clean" => &icons::NEWS,
        "note" => &icons::DRAFT,
        "more" => &icons::MORE,
        _ => &icons::UNREAD,
    }
}

/// What can be done with the conversation being pointed at, with the key for each.
fn offers(app: &App, t: &Theme, target: &Target, high: bool) -> El {
    // Pictures, each with its name the moment it's pointed at. Low in the row, so its middle still opens the message,
    // or high when there's something else to press down there.
    let words = app.prefs.hover == "words";
    row().key("offers").a11y_hidden().pin(None, if matches!(target, Target::Group(_)) { Some(3.0) } else { high.then_some(1.0) }, Some(5.0), (matches!(target, Target::Row(_)) && !high).then_some(1.0)).h(28.0).px(2.0).gap(0.0).items_center().radius(8.0).fill(t.bg).border(1.0, t.edge).shadow(1.0, 5.0, t.shadow.alpha(0.5))
        .children(app.aim_offers(target).into_iter().map(|(id, name, key)| {
            let target = target.clone();
            let glyph = offer_icon(id);
            // There's room for a word, and the rest is in the tip.
            let word = match name {
                "Delete and Block" => "Block",
                other => other,
            };
            let e = row().key(format!("offer-{id}")).role("button").label(name.to_string()).help(format!("{name}  {}", crate::keys::now(key))).help_delay(0.0)
                .h(24.0).center().radius(6.0).hover(t.hover).press(t.press).hover_group();
            let e = if words { e.px(6.0).child(text(word).font(font(11.0, 600.0)).color(t.text)) } else { e.w(27.0).child(icon(glyph, 15.0).color(t.soft).group_color(t.text)) };
            e.on_press(move |s: &mut App, tx: &mut Tx| {
                if !matches!(target, Target::Row(t) if s.picked_instead(t, tx)) {
                    s.aim_does(&target, id, tx);
                }
            }).on_secondary_press(|_: &mut App, at: PointerPress, tx: &mut Tx| {
                // Which of these there are is up to whoever uses them.
                tx.popup_menu(PopupMenu::new().item(PopupItem::new("mine", "Change These Buttons…")), at, |s: &mut App, picked, tx| if picked.is_some() { s.make_mine("hover", tx) });
            })
        }))
}

fn invitation(app: &App, t: &Theme, e: &Event, latest: bool) -> El {
    let mut card = col()
        .key("event")
        .w_full()
        .mt(14.0)
        .px(16.0)
        .py(14.0)
        .gap(4.0)
        .radius(10.0)
        .fill(t.field)
        .child(text(e.title.clone()).font(leaded(15.0, 600.0, 21.0)).color(t.text).wrap().w_full())
        .child(text(e.when()).font(leaded(13.0, 500.0, 19.0)).color(t.text).wrap().w_full());
    let mut about = Vec::new();
    if !e.place.is_empty() {
        about.push(e.place.clone());
    }
    if e.guests.len() > 1 {
        about.push(plural(e.guests.len(), "guest"));
    }
    if !about.is_empty() {
        card = card.child(text(about.join(" · ")).font(leaded(13.0, 400.0, 19.0)).color(t.soft).wrap().w_full());
    }
    if e.cancelled {
        card = card.child(text("This was cancelled").font(font(13.0, 600.0)).color(t.danger).mt(4.0));
    }
    if !latest || e.cancelled || e.method == "REPLY" {
        return card;
    }
    card = card.children(crate::cal::beside(app, t, e));
    let given = app.answered(&e.uid);
    let choice = |key: &str, name: &str, a: Answer| {
        pages::button(t, key, name, given.as_deref() == Some(a.word())).on_press(move |s: &mut App| s.answer_event(a))
    };
    let mut buttons = row().w_full().gap(8.0).mt(10.0).wrap();
    if e.asks() && !app.is_mine(&app.letters.last().map(|l| l.mail.account.clone()).unwrap_or_default(), &e.organizer) {
        buttons = buttons
            .child(choice("event-yes", "Accept", Answer::Yes))
            .child(choice("event-maybe", "Maybe", Answer::Maybe))
            .child(choice("event-no", "Decline", Answer::No));
    }
    card.child(buttons.child(pages::button(t, "event-open", "Add to Calendar", false).on_press(|s: &mut App| s.open_event())))
}

/// A conversation's messages. In a long one, what's been read is folded to a line each, and a rule
/// marks where the new ones start.
fn thread(app: &App, t: &Theme, shown: &[Letter], hair: f32, web: &str) -> Vec<El> {
    let mut out = Vec::new();
    let mut told = false;
    let mut after_line = false;
    for (i, l) in shown.iter().enumerate() {
        let id = l.mail.id;
        if !told && i > 0 && app.fresh.contains(&id) {
            told = true;
            let n = shown[i..].iter().filter(|l| app.fresh.contains(&l.mail.id)).count();
            out.push(row().key("new-from-here").w_full().mt(22.0).gap(10.0).items_center()
                .child(text(if n == 1 { "New".to_string() } else { format!("{n} new") }).font(font(12.0, 700.0)).color(t.accent))
                .child(el().grow(1.0).h(1.0).fill(t.accent.alpha(0.45))));
            after_line = true;
        }
        if app.is_put_away(shown, i) {
            out.push(folded(app, t, l, i > 0 && !after_line, hair));
        } else {
            out.push(letter(app, t, l, i > 0 && !after_line, hair, web));
        }
        after_line = false;
    }
    out
}

/// A message that's been read, as one line.
fn folded(app: &App, t: &Theme, l: &Letter, rule: bool, hair: f32) -> El {
    let (id, m) = (l.mail.id, &l.mail);
    let start: String = crate::thread::parted(&l.body).0.split_whitespace().take(30).collect::<Vec<_>>().join(" ");
    let date = LocalTime::at(m.received * 1000);
    let day = when(m.received);
    col().key(format!("m{id:x}")).w_full().pt(if rule { 10.0 } else { 14.0 })
        .children(rule.then(|| el().w_full().h(hair).fill(t.edge).mb(6.0)))
        .child(row().key(format!("fold-{id:x}")).role("button").label(format!("Show the message from {}", m.name)).focusable(true).h(38.0).px(6.0).mx(-6.0).gap(8.0).items_center().radius(8.0).hover(t.hover)
            .child(avatar(app, &m.address, &m.name, m.bulk, 24.0))
            .child(text(m.name.clone()).font(font(13.5, 600.0)).color(t.text))
            .child(text(start).font(font(13.0, 400.0)).color(t.soft).truncate().grow(1.0).min_w(0.0))
            .child(text(if day.contains(':') { clock(&date) } else { day }).font(font(12.5, 400.0)).color(t.soft))
            .on_press(move |s: &mut App| s.unroll(id)))
}

fn letter(app: &App, t: &Theme, l: &Letter, rule: bool, hair: f32, web: &str) -> El {
    let m = &l.mail;
    let date = LocalTime::at(m.received * 1000);
    let day = when(m.received);
    let sent = if day.contains(':') { day } else { format!("{day}, {}", clock(&date)) };
    let mut out = col().key(format!("m{:x}", m.id)).w_full().pt(if rule { 22.0 } else { 18.0 });
    if rule {
        out = out.child(el().w_full().h(hair).fill(t.edge).mb(20.0));
    }
    // Their name leads to everything with them.
    let mut who = text(m.name.clone()).align_y(Align::Center).h(24.0).key(format!("who-{:x}", m.id)).font(font(14.0, 600.0)).color(t.text).truncate();
    if !app.is_mine(&m.account, &m.address) {
        let address = m.address.clone();
        who = who.role("button").label(format!("Everything with {}", m.name)).help("Everything with them (I)").focusable(true).hover(t.hover).radius(5.0)
            .on_press(move |s: &mut App, tx: &mut Tx| s.open_person(&address, tx));
    }
    out = out.child(
        row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(avatar(app, &m.address, &m.name, m.bulk, 32.0))
            .child(who)
            .children(
                (m.name != m.address)
                    .then(|| text(m.address.clone()).font(font(12.5, 400.0)).color(t.soft).truncate().selectable(true)),
            )
            .child(el().grow(1.0))
            .child(crate::facts::open(app, t, m.id))
            .child(text(sent).font(font(12.5, 400.0)).color(t.soft)),
    );
    // Once, on the newest message from them here.
    if app.letters.iter().rfind(|x| x.mail.address == m.address).is_some_and(|x| x.mail.id == m.id) {
        out = out.children(crate::folk::shown(app, t, &m.address));
    }
    if !app.is_mine(&m.account, &m.address) && l.extra.event.is_none() {
        let sort = app.sort_of(m);
        let mail = m.clone();
        let key = format!("sort-{:x}", m.id);
        let at = key.clone();
        out = out.child(row().w_full().pt(10.0).gap(8.0).items_center()
            .child(row().key(key).role("button").label(format!("{}, category. Change it", sort.map_or("Categorize", Sort::name))).help("Categorize (L)").focusable(true)
                .h(26.0).px(9.0).gap(6.0).items_center().radius(13.0).fill(t.accent.alpha(if t.dark { 0.16 } else { 0.09 })).hover(t.hover)
                .child(icon(sort.map_or(&icons::TAG, sort_icon), 14.0).color(t.accent))
                .child(text(sort.map_or("Categorize", Sort::name)).font(font(12.5, 600.0)).color(t.accent))
                .child(icon(&icons::DOWN, 11.0).color(t.accent))
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    let mail = mail.clone();
                    tx.popup_menu(crate::sorts::whole_menu(s, &mail), at.as_str(), move |s: &mut App, picked, tx| {
                        if let Some(p) = picked {
                            crate::sorts::picked(s, &mail, p, tx);
                        }
                    });
                })));
    }
    if let Some(n) = app.naming.as_ref().filter(|n| n.ids.contains(&m.id)) {
        let about = if n.one { "for only this message".to_string() } else { format!("for everything from {}", n.address) };
        out = out.child(row().key("naming-box").w_full().mt(10.0).px(12.0).py(9.0).gap(10.0).items_center().radius(10.0).fill(t.field)
            .child(text_input(&n.name, font(14.0, 500.0)).key("naming").label("Name of the new category").test_id(crate::shy::PICTURE).placeholder(format!("New category, {about}"), t.faint)
                .on_edit(|s: &mut App| &mut s.naming.as_mut().expect("a category is being named").name).single_line().color(t.text).caret(t.accent, t.accent.alpha(0.25))
                .align_y(Align::Center).no_focus_ring().grow(1.0).min_w(0.0).h(28.0).on_submit(|s: &mut App, tx: &mut Tx| s.name_sort(tx)))
            .child(pages::button(t, "name-sort", "Add", true).on_press(|s: &mut App, tx: &mut Tx| s.name_sort(tx)))
            .child(pages::button(t, "drop-naming", "Cancel", false).on_press(|s: &mut App| s.naming = None)));
    }
    if let Some(f) = app.facts.as_ref().filter(|f| f.id == m.id) {
        out = out.child(crate::facts::card(t, f, hair));
    }
    if let Some(h) = app.heads.as_ref().filter(|h| h.id == m.id) {
        out = out.child(headers(t, h, hair));
    }
    if let Some(e) = &l.extra.event {
        let latest = app.letters.last().is_some_and(|x| x.mail.id == l.mail.id);
        out = out.child(invitation(app, t, e, latest));
        if app.letters.len() > 1 {
            let n = plural(app.letters.len() - 1, "earlier version");
            out = out.child(text(format!("Replaces {n}")).font(font(12.5, 400.0)).color(t.soft).mt(8.0));
        }
    }
    out = out.children(crate::hat::over(app, t, l));
    if let Some(found) = app.within.get(&m.id) {
        out = out.child(col().key(format!("within-{:x}", m.id)).w_full().mt(12.0).px(12.0).py(9.0).gap(2.0).radius(9.0).fill(t.accent.alpha(if t.dark { 0.14 } else { 0.08 }))
            .child(row().w_full().gap(8.0).items_center()
                .child(text(match (&found.file, found.page) {
                    (Some(f), Some(p)) => format!("In {f}, page {p}"),
                    (Some(f), None) => format!("In {f}"),
                    _ => "In an attachment".into(),
                }).font(font(12.0, 700.0)).color(t.accent).truncate().grow(1.0).min_w(0.0))
                .children(found.file.clone().zip(found.page).map(|(f, p)| {
                    let id = m.id;
                    pages::button(t, &format!("to-page-{id:x}"), "Go There", false).h(26.0).on_press(move |s: &mut App| {
                        let words = crate::look::read(&s.listed, now()).marks();
                        s.fetch_files(id, crate::files::Want::Page(f.clone(), p, words));
                    })
                })))
            .child(text(found.said.clone()).font(leaded(13.0, 400.0, 19.0)).color(t.text).wrap_anywhere().selectable(true).w_full()));
    }
    if !l.attachments.is_empty() {
        out = out.child(row().w_full().gap(8.0).pt(10.0).wrap().children(l.attachments.iter().enumerate().map(|(i, a)| {
            let (id, name, many) = (m.id, a.clone(), l.attachments.len() > 1);
            let key = format!("file-{id:x}-{i}");
            let anchor = key.clone();
            row()
                .key(key)
                .role("button")
                .label(format!("Attachment: {a}"))
                .focusable(true)
                .h(28.0)
                .px(10.0)
                .gap(5.0)
                .items_center()
                .radius(6.0)
                .fill(t.field)
                .hover(t.hover)
                .max_w_full()
                .child(icon(&icons::CLIP, 14.0).color(t.soft))
                .child(text(a.clone()).font(font(12.0, 500.0)).color(t.text).truncate())
                .on_press(move |_: &mut App, tx: &mut Tx| {
                    let mut menu = PopupMenu::new();
                    // One that could run a program is only saved.
                    if !files::runs(&name) {
                        menu = menu.item(PopupItem::new("look", "Quick Look")).item(PopupItem::new("open", "Open"));
                    }
                    menu = menu.item(PopupItem::new("save", "Save to Downloads"));
                    if many {
                        menu = menu.item(PopupItem::new("all", "Save All to Downloads"));
                    }
                    let name = name.clone();
                    tx.popup_menu(menu, anchor.as_str(), move |s: &mut App, picked, _| {
                        let want = match picked {
                            Some("look") => Want::Look(Some(name.clone())),
                            Some("open") => Want::Open(name.clone()),
                            Some("save") => Want::Save(name.clone()),
                            Some(_) => Want::SaveAll,
                            None => return,
                        };
                        s.fetch_files(id, want);
                    });
                })
        })));
    }
    if let Some(code) = l.code.clone().filter(|_| !app.suspects.contains_key(&m.id)) {
        let id = m.id;
        out = out.child(
            row().key(format!("code-{id:x}")).w_full().mt(14.0).px(16.0).py(12.0).gap(14.0).items_center().radius(12.0).fill(t.accent.alpha(if t.dark { 0.16 } else { 0.08 }))
                .child(icon(&icons::KEY, 22.0).color(t.accent))
                .child(col().grow(1.0).min_w(0.0).gap(1.0)
                    .child(text(crate::codes::spaced(&code)).font(font(22.0, 700.0)).color(t.text))
                    .child(text("Sign-in code").font(font(12.5, 400.0)).color(t.soft)))
                .child(pages::button(t, "copy-this-code", "Copy", true).on_press(move |s: &mut App, tx: &mut Tx| s.copy_code(id, &code, tx))),
        );
    }
    if app.in_junk(m.id) {
        let why = app.suspects.get(&m.id).map_or("Your mail service or someone put it here".to_string(), Clone::clone);
        out = out.child(
            col().key(format!("junk-{:x}", m.id)).w_full().mt(14.0).px(16.0).py(14.0).gap(10.0).radius(10.0).fill(t.danger.alpha(0.1))
                .child(text("This is in Junk").font(font(14.0, 600.0)).color(t.text))
                .child(text(format!("{why}.")).font(leaded(13.0, 400.0, 19.0)).color(t.text).wrap().w_full())
                .child(row().gap(8.0)
                    .child(pages::button(t, "not-spam", "Not Junk", true).on_press(command("not-spam")))
                    .child(pages::button(t, "delete-junk", "Delete", false).on_press(command("delete")))),
        );
    } else if let Some(why) = app.suspects.get(&m.id) {
        out = out.child(
            col().key(format!("suspect-{:x}", m.id)).w_full().mt(14.0).px(16.0).py(14.0).gap(10.0).radius(10.0).fill(t.danger.alpha(0.1))
                .child(text("This looks like junk").font(font(14.0, 600.0)).color(t.text))
                .child(text(format!("{why}.")).font(leaded(13.0, 400.0, 19.0)).color(t.text).wrap().w_full())
                .child(row().gap(8.0)
                    .child(pages::button(t, "spam", "Mark as Junk", true).on_press(command("spam")))
                    .child(pages::button(t, "not-spam", "Not Junk", false).on_press(command("not-spam")))),
        );
    }
    if let Some(why) = app.strange.get(&m.id) {
        let (them, away) = (m.address.clone(), m.thread);
        out = out.child(
            col().key(format!("strange-{:x}", m.id)).role("alert").w_full().mt(14.0).px(16.0).py(14.0).gap(10.0).radius(10.0).fill(t.danger.alpha(0.1))
                .child(text("Check who this is from").font(font(14.0, 600.0)).color(t.text))
                .child(text(format!("{why} Don’t send money, passwords or files until you’re sure.")).font(leaded(13.0, 400.0, 19.0)).color(t.text).wrap().w_full())
                .child(row().gap(8.0)
                    .child(pages::button(t, "its-them", "It’s Really Them", false).on_press(move |s: &mut App| s.is_them(&them)))
                    .child(pages::button(t, "not-them", "Mark as Junk", false).on_press(move |s: &mut App, tx: &mut Tx| s.report_spam(&[away], tx)))),
        );
    }
    if let Some(why) = app.pay_care.get(&m.id) {
        let (id, them) = (m.id, m.address.clone());
        out = out.child(
            col().key(format!("pay-{:x}", m.id)).role("alert").w_full().mt(14.0).px(16.0).py(14.0).gap(10.0).radius(10.0).fill(t.danger.alpha(0.1))
                .child(text("Call before you pay").font(font(14.0, 600.0)).color(t.text))
                .child(text(format!("{why} This is how invoices get stolen, even from a real person’s mailbox. Call them on a number you already had, not one in this message.")).font(leaded(13.0, 400.0, 19.0)).color(t.text).wrap().w_full())
                .child(row().gap(8.0)
                    .child(pages::button(t, "pay-checked", "I Called, It’s Right", false).on_press(move |s: &mut App| s.checked_payment(id)))
                    .child(pages::button(t, "pay-who", "Everything From Them", false).on_press(move |s: &mut App, tx: &mut Tx| s.open_person(&them, tx)))),
        );
    }
    if app.held.contains(&m.id) {
        let (who, away) = (m.address.clone(), m.address.clone());
        out = out.child(
            col().key(format!("caller-{:x}", m.id)).w_full().mt(14.0).px(16.0).py(14.0).gap(10.0).radius(10.0).fill(t.accent.alpha(if t.dark { 0.13 } else { 0.07 }))
                .child(text("This is their first message to you").font(font(14.0, 600.0)).color(t.text))
                .child(text(format!("Letters has no other mail from {}. It stays out of the inbox until you say.", m.address)).font(leaded(13.0, 400.0, 19.0)).color(t.soft).wrap().w_full())
                .child(row().gap(8.0)
                    .child(pages::button(t, "let-in", "Let In", true).on_press(move |s: &mut App| s.let_in(&who)))
                    .child(pages::button(t, "turn-away", "Block", false).on_press(move |s: &mut App, tx: &mut Tx| s.turn_away(&away, tx)))),
        );
    }
    let clean = app.reading_in.clean.contains(&m.id);
    if !app.reading_in.turned.contains_key(&m.id) && app.letters.last().is_some_and(|x| x.mail.id == m.id) && web::can_draw() && crate::reading::is_foreign(&l.body) {
        out = out.child(row().w_full().pt(12.0).child(small_link(t, format!("translate-{:x}", m.id), "Translate").help("On this Mac. Nothing is sent anywhere").on_press(command("translate"))));
    }
    // Something long enough to settle into can be read as clean text.
    if clean || (m.bulk && l.body.len() > 900 && !app.in_junk(m.id) && !app.suspects.contains_key(&m.id)) {
        let id = m.id;
        out = out.child(row().w_full().pt(12.0).child(small_link(t, format!("clean-{id:x}"), if clean { "Leave Reader View" } else { "Reader View" }).help("Just the words (V)").on_press(move |s: &mut App| {
            if !s.reading_in.clean.remove(&id) {
                s.reading_in.clean.insert(id);
            }
        })));
    }
    if let Some(e) = crate::reading::in_words(app, t, l) {
        return out.child(e);
    }
    if clean {
        return out.child(crate::reading::clean(app, t, &l.body));
    }
    if l.has_html && web::can_draw() {
        let (id, on) = (m.id, app.as_designed(m.id, m.bulk));
        let mut line = row().w_full().gap(16.0).pt(12.0).items_center().child(
            small_link(t, format!("designed-{id:x}"), if on { "Show as Text" } else { "Show Formatting" })
                .on_press(move |s: &mut App| s.show_designed(id, !on)),
        );
        // Suspected mail never gets to load anything.
        if on && !app.with_pictures.contains(&id) && !app.suspects.contains_key(&id) && !app.in_junk(id) {
            line = line.child(
                small_link(t, format!("pictures-{id:x}"), "Load Pictures")
                    .help("Pictures come from the sender, who can tell that you looked")
                    .on_press(move |s: &mut App| s.show_pictures(id)),
            );
        }
        if on && t.dark && app.prefs.dark_mail {
            line = line.child(small_link(t, format!("colors-{id:x}"), if app.own_colors.contains(&id) { "Dark" } else { "Original Colors" }).on_press(move |s: &mut App| s.turn_colors(id)));
        }
        if let Some((_, url)) = app.over.as_ref().filter(|(o, _)| *o == id) {
            line = line.child(text(url.clone()).font(font(12.0, 400.0)).color(t.soft).truncate().grow(1.0).min_w(0.0));
        }
        out = out.child(line);
        if on {
            match app.webs.get(&id) {
                Some(Web::Drawn(p)) => return out.child(drawn(app, t, id, p)),
                Some(Web::Drawing) | None => {
                    return out.child(text("Drawing the page…").font(font(13.0, 400.0)).color(t.soft).mt(16.0));
                }
                // The text is always there to fall back on.
                Some(Web::Failed) => {}
            }
        }
    }
    // What it answers is right above, so it's put away. The first message may answer something that isn't.
    let first = app.letters.first().is_some_and(|x| x.mail.id == m.id);
    let (own, old) = if first || app.unquoted.contains(&m.id) { (l.body.as_str(), "") } else { crate::thread::parted(&l.body) };
    let long = own.len() > LONGEST;
    let body = if long { own.get(..own.floor_char_boundary(LONGEST)).unwrap_or_default() } else { own };
    let line = |s: &str| {
        text(s.to_string())
            .font(crate::theme::read_in(&app.prefs.face, app.prefs.size as f32))
            
            .color(t.text)
            .wrap()
            .selectable(true)
            .w_full()
    };
    let mut words = col().w_full().pt(16.0).gap(12.0);
    if body.trim().is_empty() {
        words = words.child(line(&format!("There’s no text in this message. Open it in {web} to see it.")).color(t.soft));
    }
    // Links in suspected mail stay words.
    let live = !app.suspects.contains_key(&m.id) && !app.in_junk(m.id);
    words = words.children(body.split("\n\n").filter(|p| !p.trim().is_empty()).map(|p| {
        let (shown, links) = crate::links::shorten(p);
        if links.is_empty() || !live {
            return line(if live { &shown } else { p }).wrap_anywhere();
        }
        let size = app.prefs.size as f32;
        let spans = links.iter().map(|(at, _)| rune::Span::new(at.start, at.end).color(t.accent)).collect();
        // Pointing at one shows all of where it goes.
        let words = links.into_iter().fold(rune::rich(shown, spans), |e, (at, url)| e.link(rune::Link::new(at, url.clone()).help(url)));
        words.font(crate::theme::read_in(&app.prefs.face, size)).color(t.text).wrap_anywhere().selectable(true).w_full()
            .on_link(|s: &mut App, url: &str, tx: &mut Tx| s.follow(url, "", tx))
    }));
    if long {
        words = words.child(line(&format!("The rest is too long to show here. Open it in {web} to read it all.")).color(t.soft));
    }
    if !old.is_empty() {
        let id = m.id;
        words = words.child(row().child(el().key(format!("quoted-{id:x}")).role("button").label("Show what it answers").help("Show what it answers").focusable(true).h(20.0).px(8.0).center().radius(6.0).fill(t.field).hover(t.hover)
            .child(text("•••").font(font(9.0, 700.0)).color(t.soft)).on_press(move |s: &mut App| {
                s.unquoted.insert(id);
            })));
    }
    out.child(words)
}

fn small_link(t: &Theme, key: String, name: &str) -> El {
    text(name.to_string()).key(key).role("button").focusable(true).font(font(12.5, 600.0)).color(t.accent).align_y(Align::Center).h(24.0)
}

/// A message's page, as the pieces it was drawn in.
pub fn drawn(app: &App, t: &Theme, id: i64, p: &web::Page) -> El {
    let mut page = col().key(format!("page-{id:x}")).w_full().max_w(web::WIDE).mt(12.0).radius(8.0);
    let mut top = 0.0;
    let marked = app.mark.as_ref().filter(|m| m.id == id).and_then(|_| app.marked()).map(web::boxes).unwrap_or_default();
    let k = app.page_shown / web::WIDE;
    for (i, (pixels, height)) in p.tiles.iter().enumerate() {
        let from = top;
        top += height;
        let on_link = app.over.as_ref().is_some_and(|(o, _)| *o == id);
        page = page.child(
            el().key(format!("tile-{id:x}-{i}"))
                .w_full()
                .test_id(crate::shy::PICTURE)
                .pixels(pixels)
                .cursor(if on_link { rune::Cursor::Pointer } else { rune::Cursor::Text })
                .on_pointer_move_local(move |s: &mut App, e, _| {
                    if (s.page_shown - e.w).abs() > 0.5 {
                        s.page_shown = e.w;
                    }
                    // The page may be shown narrower than it was drawn.
                    let k = web::WIDE / e.w.max(1.0);
                    let (x, y) = (e.x * k, e.y * k + from);
                    let Some(Web::Drawn(p)) = s.webs.get(&id) else { return };
                    let link = p.links.iter().rev().find(|l| x >= l.x && x < l.x + l.w && y >= l.y && y < l.y + l.h);
                    let over = link.map(|l| (id, l.url.clone()));
                    if s.over != over {
                        s.over = over;
                    }
                })
                .on_drag(move |s: &mut App, d: &mut rune::Drag, tx: &mut Tx| s.mark_page(id, d, from, tx))
                .children(marked.iter().filter(|b| b[1] < top && b[1] + b[3] > from).map(|b| {
                    // Placed by share of the width, since the page may be shown narrower than drawn.
                    el().fill(rune::Color::srgba(0x2459C94D)).radius(2.0).pin(Some(b[0] * k), Some((b[1] - from) * k), None, None).size(b[2] * k, b[3] * k)
                })),
        );
    }
    let mut out = col().w_full().child(page);
    if p.cut {
        out = out.child(text("The rest is too long to show here").font(font(12.5, 400.0)).color(t.soft).mt(10.0));
    }
    out
}

fn notice(t: &Theme, what: &str, undo: Undo) -> El {
    let ink = rune::Color::srgb(0xF3F5F8);
    let mut pill = row()
        .key("notice")
        .role("status")
        .label(what.to_string())
        .h(38.0)
        .px(16.0)
        .gap(14.0)
        .items_center()
        .radius(10.0)
        .fill(t.panel)
        .shadow(6.0, 20.0, t.shadow)
        .anchored("main", Side::Bottom, Align::Center, -58.0)
        .child(text(what.to_string()).font(font(13.0, 500.0)).color(ink));
    if undo != Undo::Nothing {
        pill = pill.child(
            text(if undo == Undo::Promise { "Remind Me" } else { "Undo" })
                .key("undo")
                .role("button")
                .focusable(true)
                .h(28.0)
                .align_y(Align::Center)
                .font(font(13.0, 700.0))
                .color(rune::Color::srgb(0x9CC0FF))
                .on_press(move |s: &mut App, tx: &mut Tx| match undo {
                    Undo::Promise => s.keep_promise(),
                    Undo::Send => s.undo(tx),
                    _ => s.undo_deed(tx),
                }),
        );
    }
    pill
}
