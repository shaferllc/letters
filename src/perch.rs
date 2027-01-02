//! The panel under the menu bar item: what came, what's next, and what can be done about it, without opening Letters.

use std::time::Instant;

use rune::{Color, Cx, El, Icon, Key, KeyEvent, LocalTime, SharedWindowSpec, Tx, WindowOptions, col, el, icon, row, text};

use crate::app::{App, Shelf, now};
use crate::store::{Change, Mail};
use crate::theme::{Theme, font, hue, icons, leaded};

const WINDOW: &str = "perch";
const WIDE: f32 = 384.0;
/// How many messages it lists.
const LISTED: usize = 5;
const WHITE: Color = Color::WHITE;

#[derive(Default)]
pub struct Perch {
    handle: Option<rune::WindowHandle>,
    /// When it last closed. A press on the icon takes the focus away first, which shuts it, and isn't for opening it again.
    shut: Option<Instant>,
    /// Shows it in the main window, for tests and pictures.
    pub peek: bool,
}

impl App {
    /// Opens the panel under the icon, or shuts it.
    pub fn toggle_perch(&mut self, tx: &mut Tx) {
        if let Some(h) = self.perch.handle.take() {
            return h.close();
        }
        if self.perch.shut.take().is_some_and(|at| at.elapsed().as_millis() < 350) {
            return;
        }
        if cfg!(test) {
            self.perch.peek = true;
            return;
        }
        self.look_at_today();
        let mut options = WindowOptions::default().borderless(true).transparent(true).resizable(false).always_on_top(true).min_size((0.0, 0.0))
            // On the level of menus, and on whichever Space is showing.
            .macos(|m| m.nonactivating_panel(true).shadow(true).corner_radius(16.0).level(25).collection_behavior((1 << 1) | (1 << 8)));
        if let Some(at) = self.tray.as_ref().and_then(|t| t.lock().ok()?.rect()).map(under) {
            options = options.position(at);
        }
        self.press_icon(true);
        self.perch.handle = Some(tx.open_shared_window(
            SharedWindowSpec::new(WINDOW, "Letters", (WIDE, 560.0), view).options(options).fit_content_height().on_key(key)
                .on_focus(|_: &mut App, on, tx| if !on { tx.close_window() })
                .on_close(|s: &mut App, _| {
                    (s.perch.handle, s.perch.shut) = (None, Some(Instant::now()));
                    s.press_icon(false);
                }),
        ));
    }

    /// Puts up the menu bar item over made-up mail, to try it.
    #[cfg(debug_assertions)]
    pub fn try_perch(&mut self, handle: rune::AppHandle<Self>) {
        self.handle = Some(handle);
        self.prefs.counts = "all".into();
        self.prefs.badge = false;
        self.set_menu_bar();
        println!("icon at {:?}, screens {:?}", self.tray.as_ref().and_then(|t| t.lock().ok()?.rect()), rune::displays().iter().map(|d| (d.position, d.size, d.scale)).collect::<Vec<_>>());
    }

    /// Has the icon look pressed for as long as the panel is open.
    fn press_icon(&self, on: bool) {
        if let Some(t) = self.tray.as_ref().and_then(|t| t.lock().ok()) {
            t.set_highlighted(on);
        }
    }

    /// Does something in the big window, which comes to the front, and shuts the panel.
    fn from_perch(&mut self, tx: &mut Tx, f: impl FnOnce(&mut Self, &mut Tx)) {
        f(self, tx);
        self.perch.peek = false;
        if let Some(h) = &self.handle {
            h.open();
        }
        if self.perch.handle.is_some() {
            tx.close_window();
        }
    }

    fn seen_there(&mut self, thread: i64) {
        let ids: Vec<i64> = self.mail.iter().filter(|m| m.thread == thread && !m.seen).map(|m| m.id).collect();
        self.read_these(ids);
    }

    /// Puts a conversation from the inbox away, whatever the big window is showing.
    fn shelve_now(&mut self, thread: i64, change: Change, tx: &mut Tx) {
        let shelf = std::mem::replace(&mut self.shelf, Shelf::Inbox);
        self.go(&[thread], change, tx);
        if self.shelf == Shelf::Inbox && shelf != Shelf::Inbox {
            self.shelf = shelf;
            self.list();
        }
    }
}

/// Where the panel goes: centered under the icon, and not past the edge of the screen it's on. An icon that another
/// app keeps out of sight says it's nowhere, and then it's the corner of the main screen.
fn under(at: [i32; 4]) -> (i32, i32) {
    let all = rune::displays();
    let [x, y, w, h] = at;
    let holds = |d: &&rune::Display| (d.position.0..d.position.0 + d.size.0 as i32).contains(&(x + w / 2)) && (d.position.1..d.position.1 + (60.0 * d.scale) as i32).contains(&(y + h / 2));
    if let Some(d) = all.iter().find(holds) {
        return place(at, d.position.0, d.position.0 + d.size.0 as i32, d.scale);
    }
    let Some(d) = all.iter().find(|d| d.primary).or(all.first()) else { return (x, y + h) };
    let right = d.position.0 + d.size.0 as i32;
    place([right, d.position.1, 0, (30.0 * d.scale) as i32], d.position.0, right, d.scale)
}

fn place([x, y, w, h]: [i32; 4], left: i32, right: i32, scale: f64) -> (i32, i32) {
    let (wide, gap) = ((f64::from(WIDE) * scale) as i32, (8.0 * scale) as i32);
    ((x + w / 2 - wide / 2).min(right - wide - gap).max(left + gap), y + h + (5.0 * scale) as i32)
}

fn key(s: &mut App, e: &KeyEvent, tx: &mut Tx) -> bool {
    match &e.key {
        Key::Escape => tx.close_window(),
        Key::Command('z') => s.undo(tx),
        Key::Text(k) if k == "z" => s.undo(tx),
        _ => return false,
    }
    true
}

/// A number with what it counts, that goes to it.
fn tile(t: &Theme, key: &'static str, glyph: &'static Icon, c: u32, n: usize, name: &str, goes: &'static str) -> El {
    let c = t.readable(Color::srgb(c));
    let some = n > 0;
    col().key(key).role("button").label(format!("{n} {name}")).focusable(true).grow(1.0).flex_basis(0.0).min_w(0.0).h(68.0).px(10.0).py(9.0).gap(3.0).justify_between().radius(12.0)
        .fill(if some { c.alpha(if t.dark { 0.2 } else { 0.1 }) } else { t.field.alpha(if t.dark { 0.06 } else { 0.045 }) }).hover_brightness(if t.dark { 1.15 } else { 0.96 }).press_scale(0.95)
        .child(row().w_full().items_center().child(text(n.to_string()).font(font(20.0, 750.0)).color(if some { c } else { t.soft }).grow(1.0)).child(icon(glyph, 16.0).color(if some { c } else { t.soft })))
        .child(text(name.to_string()).font(font(11.5, 600.0)).color(if some { t.text } else { t.soft }).truncate().w_full())
        .on_press(move |s: &mut App, tx: &mut Tx| s.from_perch(tx, |s, tx| s.command(goes, tx)))
}

/// A button in the panel, in words with its picture.
fn act(t: &Theme, key: &'static str, name: &str, glyph: &'static Icon) -> El {
    row().key(key).role("button").label(name.to_string()).focusable(true).h(32.0).px(10.0).gap(7.0).center().radius(9.0).fill(t.field).hover(t.hover).press_scale(0.96)
        .child(icon(glyph, 15.0).color(t.text)).child(text(name.to_string()).font(font(12.5, 600.0)).color(t.text))
}

fn message(app: &App, t: &Theme, m: &Mail, count: usize) -> El {
    let thread = m.thread;
    let tint = if t.dark { t.panel } else { t.bg };
    let does = |id: &str, name: &'static str, glyph: &'static Icon| col().key(format!("perch-{id}-{thread}")).role("button").label(format!("{name}: {}", m.name)).h(36.0).min_w(44.0).px(5.0).center().radius(8.0).hover(t.hover).press(t.press)
        .child(icon(glyph, 15.0).color(t.text)).child(text(name).font(font(10.5, 600.0)).color(t.text));
    let subject = app.called.get(&thread).cloned().unwrap_or_else(|| if m.subject.is_empty() { "No subject".into() } else { m.subject.clone() });
    row().key(format!("perch-mail-{thread}")).role("button").label(format!("{}, {subject}", m.name)).focusable(true).w_full().h(54.0).px(10.0).gap(11.0).items_center().radius(11.0).hover(t.hover).hover_group()
        .transition(crate::scene::row_moves())
        .child(crate::ui::avatar(app, &m.address, &m.name, m.bulk, 36.0))
        .child(col().grow(1.0).min_w(0.0).gap(2.0)
            .child(row().w_full().gap(6.0).items_center()
                .child(text(m.name.clone()).font(font(13.5, 650.0)).color(t.text).truncate().min_w(0.0))
                .children((count > 1).then(|| text(count.to_string()).font(font(11.5, 500.0)).color(t.soft)))
                .child(el().grow(1.0))
                .child(text(crate::ui::when(m.received)).font(font(11.5, 400.0)).color(t.soft)))
            .child(text(subject).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
        .child(row().a11y_hidden().pin(None, Some(7.0), Some(6.0), None).h(40.0).px(2.0).items_center().radius(10.0).fill(tint).border(1.0, t.edge).shadow(2.0, 8.0, t.shadow).group_opacity(0.0, 1.0)
            .child(does("archive", "Archive", &icons::ARCHIVE).on_press(move |s: &mut App, tx: &mut Tx| s.shelve_now(thread, Change::Archive, tx)))
            .child(does("read", "Read", &icons::TICK).on_press(move |s: &mut App, _: &mut Tx| s.seen_there(thread)))
            .child(does("delete", "Delete", &icons::TRASH).on_press(move |s: &mut App, tx: &mut Tx| s.shelve_now(thread, Change::Trash, tx))))
        // The same by keyboard, for the one Tab is on.
        .on_key(move |s: &mut App, e: &KeyEvent, tx: &mut Tx| {
            match &e.key {
                Key::Text(k) if k == "e" => s.shelve_now(thread, Change::Archive, tx),
                Key::Text(k) if k == "u" => s.seen_there(thread),
                Key::Backspace | Key::Delete => s.shelve_now(thread, Change::Trash, tx),
                _ => return false,
            }
            true
        })
        .on_press(move |s: &mut App, tx: &mut Tx| s.from_perch(tx, |s, tx| {
            s.choose(None, tx);
            s.show(thread, tx);
        }))
}

/// Something coming up, with its picture.
fn coming(t: &Theme, key: String, pic: El, name: String, about: String) -> El {
    row().key(key).role("button").label(format!("{name}, {about}")).focusable(true).w_full().px(10.0).py(7.0).gap(11.0).items_center().radius(11.0).hover(t.hover).press_scale(0.985)
        .child(pic)
        .child(col().grow(1.0).min_w(0.0).gap(1.0)
            .child(text(name).font(font(13.0, 650.0)).color(t.text).truncate().w_full())
            .child(text(about).font(font(12.0, 400.0)).color(t.soft).truncate().w_full()))
}

fn part(t: &Theme, name: &str) -> El {
    text(name.to_string()).role("heading").font(font(11.5, 700.0)).color(t.soft).pl(10.0).pt(8.0).pb(2.0)
}

pub fn view(app: &App, cx: &mut Cx<App>) -> El {
    cx.keyboard_focus_only();
    cx.press_on_return();
    match app.prefs.motion.as_str() {
        "none" => cx.reduced_motion(true),
        "all" => cx.reduced_motion(false),
        _ => {}
    }
    let (t, _, hair) = crate::ui::look(app, cx);
    let t = &t;
    let page = col().w(WIDE).clip_rounded(16.0).radius(16.0).fill(t.bg);
    if app.lock.on {
        return page.child(col().w_full().h(190.0).center().gap(12.0)
            .child(icon(&icons::KEY, 28.0).color(t.accent))
            .child(text("Letters is locked").font(font(15.0, 700.0)).color(t.text))
            .child(act(t, "perch-open", "Open Letters", &icons::LETTER).on_press(|s: &mut App, tx: &mut Tx| s.from_perch(tx, |_, _| {}))));
    }
    let at = now();
    let new = app.lately(LISTED);
    let unread = app.shown.count.max(new.len());
    let hour = LocalTime::at(at * 1000).hour;
    let (a, b, light) = crate::hero::sky(hour);
    let said = match hour { 5..=11 => "Good morning", 12..=17 => "Good afternoon", _ => "Good evening" };
    let about = match (&app.status(), unread) {
        (crate::app::Status::Denied, _) => "An account needs you to sign in again".to_string(),
        (crate::app::Status::Offline(why), _) => why.clone(),
        (crate::app::Status::Checking, _) => "Checking for mail…".into(),
        (_, 0) => "You’re all caught up".into(),
        (_, n) => crate::app::plural(n, "new conversation"),
    };
    let round = |key: &'static str, label: &str, glyph: &'static Icon| el().key(key).role("button").label(label.to_string()).help(label.to_string()).focusable(true).size(30.0, 30.0).center().radius(15.0).fill(WHITE.alpha(0.18)).hover(WHITE.alpha(0.3)).press_scale(0.88).child(icon(glyph, 16.0).color(WHITE));
    let top = row().w_full().h(78.0).px(18.0).gap(8.0).items_center().clip_rounded(0.0).gradient(Color::srgb(a), Color::srgb(b))
        .child(el().pin(Some(WIDE * 0.5), Some(-34.0), None, None).size(120.0, 120.0).radius(60.0).fill(Color::srgb(light).alpha(0.16)).a11y_hidden())
        .child(el().pin(Some(WIDE * 0.5 + 34.0), Some(0.0), None, None).size(52.0, 52.0).radius(26.0).fill(Color::srgb(light).alpha(0.9)).a11y_hidden())
        .child(el().pin(Some(WIDE * 0.3), Some(52.0), None, None).size(300.0, 300.0).radius(150.0).fill(Color::srgb(0x0B1026).alpha(0.2)).a11y_hidden())
        .child(el().pin(Some(-90.0), Some(60.0), None, None).size(340.0, 340.0).radius(170.0).fill(Color::srgb(0x0B1026).alpha(0.16)).a11y_hidden())
        .child(col().grow(1.0).min_w(0.0).gap(2.0)
            .child(text(said).role("heading").font(leaded(19.0, 750.0, 24.0)).color(WHITE))
            .child(text(about).font(font(12.5, 550.0)).color(WHITE).truncate().w_full()))
        .child(round("perch-check", "Check for Mail", &icons::REFRESH).on_press(|s: &mut App| {
            s.check();
            s.ring(crate::ring::Ring::Looks);
        }))
        .child(round("perch-settings", "Settings", &icons::GEAR).on_press(|s: &mut App, tx: &mut Tx| {
            s.command("settings", tx);
            if s.perch.handle.is_some() {
                tx.close_window();
            }
        }));
    let mut page = page.child(top);
    let mut body = col().w_full().px(10.0).pt(10.0).pb(8.0).gap(2.0);
    // What can't wait goes first.
    let wide = |key: &'static str, glyph: &'static Icon, c: Color, name: String, about: String| row().key(key).role("button").label(format!("{name}. {about}")).focusable(true).w_full().px(12.0).py(9.0).mb(6.0).gap(11.0).items_center().radius(12.0).fill(c.alpha(if t.dark { 0.2 } else { 0.1 })).hover_brightness(if t.dark { 1.15 } else { 0.96 }).press_scale(0.98)
        .child(icon(glyph, 19.0).color(c))
        .child(col().grow(1.0).min_w(0.0).gap(1.0).child(text(name).font(font(14.0, 700.0)).color(t.text).truncate().w_full()).child(text(about).font(font(12.0, 450.0)).color(t.soft).truncate().w_full()));
    if let Some((says, link)) = app.next_meeting(at) {
        body = body.child(wide("perch-join", &icons::VIDEO, t.readable(Color::srgb(0x1A7A56)), says, "Press to join".into()).on_press(move |_: &mut App, tx: &mut Tx| { tx.open_url(&link).ok(); }));
    }
    if let Some(b) = app.meeting_now() {
        let about = crate::app::plural(b.people.iter().filter(|p| !p.me).count(), "other person").replace("other persons", "other people");
        body = body.child(wide("perch-chat", &icons::CHAT, t.accent, "Running late?".into(), format!("Tell {about} on {}", b.title)).on_press(move |s: &mut App, tx: &mut Tx| s.chat_about(&b, "perch-chat", tx)));
    }
    if let Some(c) = &app.code {
        let (id, code) = (c.id, c.code.clone());
        body = body.child(wide("perch-code", &icons::KEY, t.accent, format!("Copy {}", crate::codes::spaced(&code)), format!("Code from {}", c.who)).on_press(move |s: &mut App, tx: &mut Tx| {
            s.copy_code(id, &code, tx);
            if s.perch.handle.is_some() {
                tx.close_window();
            }
        }));
    }
    let soon = app.bills.iter().filter(|b| b.due.is_some_and(|d| d.div_euclid(86_400) - crate::purse::today() <= 14)).count();
    let way: Vec<&crate::money::Delivery> = app.boxes.iter().filter(|b| !b.is_here()).collect();
    let door = app.callers(None).len();
    body = body.child(row().w_full().gap(8.0)
        .child(tile(t, "perch-new", &icons::INBOX, 0x2459C9, unread, "New", "inbox"))
        .child(if app.prefs.door { tile(t, "perch-door", &icons::SHIELD, 0x7C3FB5, door, "To let in", "gate") } else { tile(t, "perch-drafts", &icons::DRAFT, 0x7C3FB5, app.drafts.len(), "Drafts", "drafts") })
        .child(tile(t, "perch-due", &icons::MONEY, 0x1A7A56, soon, "Due soon", "money"))
        .child(tile(t, "perch-boxes", &icons::BOX, 0x98560F, way.len(), "On the way", "today")));
    if new.is_empty() {
        body = body.child(row().w_full().h(64.0).gap(10.0).center().child(icon(&icons::TICK, 18.0).color(t.readable(Color::srgb(0x1A7A56)))).child(text("Nothing new to read").font(font(13.0, 550.0)).color(t.soft)));
    } else {
        body = body.child(part(t, "New mail")).children(new.iter().map(|(m, n)| message(app, t, m, *n)));
        if unread > new.len() {
            body = body.child(row().key("perch-rest").role("button").label(format!("Show {} more", unread - new.len())).focusable(true).w_full().h(28.0).center().radius(9.0).hover(t.hover).child(text(format!("{} more in Letters", unread - new.len())).font(font(12.5, 600.0)).color(t.accent)).on_press(|s: &mut App, tx: &mut Tx| s.from_perch(tx, |s, tx| s.command("inbox", tx))));
        }
    }
    let mut next: Vec<El> = Vec::new();
    if let Some(b) = app.agenda.coming.iter().find(|b| !b.whole && b.ends > at && b.starts < at + 86_400) {
        let (b2, said) = (b.clone(), if b.starts <= at { "On now".to_string() } else { crate::agenda::said(b.starts, b.ends, false) });
        next.push(coming(t, "perch-event".into(), crate::hero::leaf(t, b.starts, crate::agenda::hue(b), 34.0), b.title.clone(), said).on_press(move |s: &mut App, tx: &mut Tx| s.from_perch(tx, |s, tx| {
            s.open_agenda(tx);
            s.look_at_event(&b2);
        })));
    }
    for (i, s) in app.today.soon.iter().filter(|s| s.bill).take(1).enumerate() {
        let id = s.id;
        next.push(coming(t, format!("perch-soon-{i}"), crate::hero::leaf(t, at + s.days * 86_400, Color::srgb(0x1A7A56), 34.0), s.title.clone(), format!("{} · {}", s.day(at), s.about)).on_press(move |a: &mut App, tx: &mut Tx| a.from_perch(tx, |a, tx| a.open_task(id, tx))));
    }
    if let Some(b) = way.first() {
        let id = b.id;
        next.push(coming(t, "perch-box".into(), el().size(34.0, 34.0).radius(10.0).center().fill(hue(4).alpha(0.16)).child(icon(&icons::BOX, 18.0).color(t.readable(hue(4)))), b.name.clone(), b.going(at)).on_press(move |a: &mut App, tx: &mut Tx| a.from_perch(tx, |a, tx| a.open_task(id, tx))));
    }
    if !next.is_empty() {
        body = body.child(part(t, "Up next")).children(next);
    }
    page = page.child(body);
    // What was just done here can be taken back here.
    let undo = app.last_deed().filter(|_| app.deeds.last().is_some_and(|d| at - d.at < 60)).map(|d| {
        row().key("perch-undo").role("button").label(format!("Undo: {d}")).focusable(true).w_full().h(34.0).px(18.0).gap(8.0).items_center().fill(t.panel).transition(rune::Transition::opacity())
            .child(text(d.to_string()).font(font(12.5, 500.0)).color(Color::srgb(0xF3F5F8)).truncate().grow(1.0).min_w(0.0))
            .child(text("Undo").font(font(12.5, 700.0)).color(Color::srgb(0x9CC0FF)))
            .on_press(|s: &mut App, tx: &mut Tx| s.undo_deed(tx))
    });
    let focused = app.is_focused(at);
    page.children(undo).child(el().w_full().h(hair).fill(t.edge)).child(row().w_full().px(10.0).py(9.0).gap(7.0).items_center()
        .child(act(t, "perch-write", "New", &icons::WRITE).help("New Message").on_press(|s: &mut App, tx: &mut Tx| {
            s.open_jot(tx);
            if s.perch.handle.is_some() {
                tx.close_window();
            }
        }))
        .child(act(t, "perch-quiet", if focused { "End Focus" } else { "Focus 1 Hour" }, &icons::CLOCK).help(if focused { "Let notifications through again" } else { "Hold notifications for an hour" }).on_press(move |s: &mut App, tx: &mut Tx| s.command(if focused { "hours-end" } else { "hours-1" }, tx)))
        .child(el().grow(1.0))
        .child(act(t, "perch-open", "Open Letters", &icons::LETTER).fill(t.accent.alpha(if t.dark { 0.25 } else { 0.12 })).on_press(|s: &mut App, tx: &mut Tx| s.from_perch(tx, |_, _| {}))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stays_on_the_screen() {
        // In the middle it's centered under the icon.
        assert_eq!(place([1000, 0, 60, 48], 0, 3024, 2.0), (1030 - 384, 58));
        // By the edge it stops short of it, on either side and on a second screen.
        assert_eq!(place([2960, 0, 60, 48], 0, 3024, 2.0).0, 3024 - 768 - 16);
        assert_eq!(place([1930, 0, 40, 24], 1920, 3840, 1.0).0, 1928);
    }
}
