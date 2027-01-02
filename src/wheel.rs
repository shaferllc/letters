//! The wheel: what's done most with a message, in a circle around the pointer. Which way the pointer
//! goes is what counts, so nothing has to be hit exactly.

use std::f32::consts::TAU;

use rune::{El, Icon, Key, KeyEvent, PopupMenu, PointerPress, Shape, Tx, col, el, icon, text};

use crate::aim::Target;
use crate::app::{App, Page, Shelf};
use crate::theme::{Theme, icons, leaded};

/// How far it reaches, how much of the middle picks nothing, and where the icons are.
pub const REACH: f32 = 142.0;
const MIDDLE: f32 = 40.0;
const RING: f32 = 93.0;

pub struct Wheel {
    /// The middle of it, in the window.
    pub at: (f32, f32),
    pub thread: i64,
    /// The one the pointer is toward.
    pub hot: Option<usize>,
    /// Whether the mouse is still down from opening it, so letting go picks.
    held: bool,
}

/// One that's open, for pictures of it.
#[cfg(any(test, debug_assertions))]
pub fn sample(thread: i64, at: (f32, f32), hot: Option<usize>) -> Wheel {
    Wheel { at, thread, hot, held: false }
}

pub struct Slice {
    pub id: &'static str,
    pub name: &'static str,
    pub glyph: &'static Icon,
    color: u32,
}

const fn slice(id: &'static str, name: &'static str, glyph: &'static Icon, color: u32) -> Slice {
    Slice { id, name, glyph, color }
}

const BLUE: u32 = 0x2459C9;
const RED: u32 = 0xC22B21;
const AMBER: u32 = 0x9A5B00;
const GREY: u32 = 0x5B6472;

/// What's on it, clockwise from the top. Archive is to the right and Delete to the left, as swipes are.
pub fn slices(app: &App, thread: i64) -> Vec<Slice> {
    let more = slice("more", "More…", &icons::MORE, GREY);
    if app.shelf == Shelf::Junk {
        return vec![slice("reply", "Reply", &icons::REPLY, BLUE), slice("junk", "Not Junk", &icons::INBOX, BLUE), more, slice("delete", "Delete", &icons::TRASH, RED)];
    }
    let unread = app.mail.iter().any(|m| m.thread == thread && !m.seen);
    vec![
        slice("reply", "Reply", &icons::REPLY, BLUE),
        slice("snooze", "Snooze", &icons::CLOCK, AMBER),
        slice("archive", "Archive", &icons::ARCHIVE, BLUE),
        slice("pin", if app.pins.contains(&thread) { "Unpin" } else { "Pin" }, &icons::PIN, BLUE),
        more,
        slice("block-gone", "Delete\nand Block", &icons::BLOCK, RED),
        slice("delete", "Delete", &icons::TRASH, RED),
        slice("mark", if unread { "Read" } else { "Unread" }, &icons::UNREAD, GREY),
    ]
}

/// Which of `n` a point is toward, counted clockwise from the top.
pub fn toward(dx: f32, dy: f32, n: usize) -> Option<usize> {
    if n == 0 || dx.hypot(dy) < MIDDLE {
        return None;
    }
    let turn = (dx.atan2(-dy) / TAU).rem_euclid(1.0);
    Some((turn * n as f32).round() as usize % n)
}

/// Keeps the wheel inside the window, however close to an edge it was opened.
pub fn within(at: (f32, f32), room: (f32, f32)) -> (f32, f32) {
    let edge = REACH + 8.0;
    let keep = |v: f32, all: f32| if all < edge * 2.0 { all / 2.0 } else { v.clamp(edge, all - edge) };
    (keep(at.0, room.0), keep(at.1, room.1))
}

impl App {
    /// Opens the wheel on a conversation, around a point in the window.
    pub fn open_wheel(&mut self, thread: i64, at: (f32, f32), held: bool, tx: &mut Tx) {
        self.unpick();
        self.slide_back();
        tx.blur();
        self.wheel = Some(Wheel { at: within(at, self.space.get()), thread, hot: None, held });
    }

    /// Opens it from the keyboard: on what's pointed at, or on what's open.
    /// Opens the right-click menu from the keyboard, on what's pointed at or open.
    pub fn menu_here(&mut self, tx: &mut Tx) {
        let several = self.picked.len() > 1;
        let threads = if several { self.meant() } else { self.pointed_row().or(self.open.filter(|_| self.page == Page::Read)).into_iter().collect() };
        let Some(row) = threads.first().and_then(|t| self.rows.iter().find(|r| r.thread == *t)) else { return self.say("Point at a message or open one first") };
        let (key, account, address, name) = (row.key.clone(), row.account.clone(), row.address.clone(), row.name.clone());
        let menu = if several { crate::ui::several_menu(self, &threads) } else { crate::ui::thread_menu(self, threads[0], &account, &address, &name, rune::PopupMenu::new()) };
        // In a narrow window the list may be out of sight.
        let at = if self.shows_list() { key } else { "more".into() };
        self.popup(if several { "menu-several" } else { "menu-message" }, menu, at.as_str(), tx, move |s: &mut App, picked, tx| crate::ui::pick_for_row(s, &threads, &account, &address, picked, tx));
    }

    pub fn wheel_here(&mut self, tx: &mut Tx) {
        let pointed = self.pointed_row();
        let room = self.space.get();
        match (pointed, self.open.filter(|_| self.page == Page::Read)) {
            (Some(t), _) => self.open_wheel(t, self.pointer_at, false, tx),
            (None, Some(t)) => self.open_wheel(t, (room.0 * 0.72, room.1 * 0.45), false, tx),
            _ => self.say("Point at a message or open one first"),
        }
    }

    pub fn wheel_moves(&mut self, x: f32, y: f32) {
        let Some((at, thread, was)) = self.wheel.as_ref().map(|w| (w.at, w.thread, w.hot)) else { return };
        let hot = toward(x - at.0, y - at.1, slices(self, thread).len());
        if hot != was && let Some(w) = &mut self.wheel {
            w.hot = hot;
        }
    }

    /// The mouse was let go. From a press that was held, the middle leaves it open to click on.
    pub fn wheel_let_go(&mut self, tx: &mut Tx) {
        if self.wheel.as_ref().is_some_and(|w| w.held && w.hot.is_none()) {
            if let Some(w) = &mut self.wheel {
                w.held = false;
            }
            return;
        }
        self.wheel_does(tx);
    }

    /// Does what the pointer is toward, or closes it when that's nothing.
    pub fn wheel_does(&mut self, tx: &mut Tx) {
        let Some(w) = self.wheel.take() else { return };
        let Some(id) = w.hot.and_then(|i| slices(self, w.thread).get(i).map(|s| s.id)) else { return };
        let at = PointerPress { x: w.at.0, y: w.at.1 };
        let thread = w.thread;
        match id {
            "snooze" => tx.popup_menu(crate::pages::snooze_menu(), at, move |s: &mut App, picked, tx| {
                if let Some(at) = picked.and_then(crate::pages::time_picked) {
                    s.snooze_all(&[thread], Some(at), tx);
                }
            }),
            "more" => self.menu_for(thread, at, tx),
            other => self.aim_does(&Target::Row(thread), other, tx),
        }
    }

    /// The whole menu for a conversation.
    pub fn menu_for(&mut self, thread: i64, at: PointerPress, tx: &mut Tx) {
        let Some(m) = self.mail.iter().chain(&self.results).chain(&self.junk).find(|m| m.thread == thread).cloned() else { return };
        let menu = crate::ui::thread_menu(self, thread, &m.account, &m.address, &m.name, PopupMenu::new());
        tx.popup_menu(menu, at, move |s: &mut App, picked, tx| crate::ui::pick_for_row(s, &[thread], &m.account, &m.address, picked, tx));
    }

    pub fn wheel_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(w) = &self.wheel else { return false };
        let n = slices(self, w.thread).len();
        let turn = |by: usize| Some(w.hot.map_or(if by == 1 { 0 } else { n - 1 }, |h| (h + by) % n));
        let hot = match &e.key {
            Key::Escape => {
                self.wheel = None;
                return true;
            }
            Key::Right | Key::Down => turn(1),
            Key::Left | Key::Up => turn(n - 1),
            Key::Enter => {
                self.wheel_does(tx);
                return true;
            }
            Key::Text(k) if k == "w" || k == " " => {
                self.wheel_does(tx);
                return true;
            }
            _ => return true,
        };
        // The wheel is only a picture to VoiceOver, so what's picked on it is said.
        let named = self.wheel.as_ref().map(|w| w.thread).zip(hot).and_then(|(t, h)| slices(self, t).get(h).map(|s| s.name.replace('\n', " ")));
        if let Some(n) = named {
            tx.announce(n, rune::LiveRegion::Assertive);
        }
        if let Some(w) = &mut self.wheel {
            w.hot = hot;
        }
        true
    }

    /// The menu or the wheel, whichever a right-click is set to open. The other is an Option-click away.
    pub fn wants_wheel(&self, alt: bool) -> bool {
        self.prefs.wheel != alt
    }
}

/// One slice of the ring, as a path around the middle of a square.
fn arc(i: usize, n: usize, inner: f32, outer: f32) -> String {
    let c = REACH;
    // A sliver between them.
    let half = TAU / n as f32 / 2.0;
    let mid = i as f32 * half * 2.0;
    let p = |r: f32, a: f32| (c + r * a.sin(), c - r * a.cos());
    let (gi, go) = (1.5 / inner, 1.5 / outer);
    let (a, b) = (p(outer, mid - half + go), p(outer, mid + half - go));
    let (d, e) = (p(inner, mid + half - gi), p(inner, mid - half + gi));
    format!("M{} {}A{outer} {outer} 0 0 1 {} {}L{} {}A{inner} {inner} 0 0 0 {} {}Z", a.0, a.1, b.0, b.1, d.0, d.1, e.0, e.1)
}

pub fn view(app: &App, t: &Theme) -> Option<El> {
    let w = app.wheel.as_ref()?;
    let all = slices(app, w.thread);
    let n = all.len();
    let white = rune::Color::srgb(0xFFFFFF);
    let mut shape = Shape::new();
    for (i, s) in all.iter().enumerate() {
        let on = w.hot == Some(i);
        shape = shape.fill_svg(&arc(i, n, MIDDLE + 6.0, if on { REACH } else { REACH - 7.0 }), if on { rune::Color::srgb(s.color) } else { t.bg });
    }
    let named = w.hot.and_then(|i| all.get(i)).map(|s| s.name);
    let wheel = el().key("wheel-ring").pin(Some(w.at.0 - REACH), Some(w.at.1 - REACH), None, None).size(REACH * 2.0, REACH * 2.0).radius(REACH)
        .transition(rune::Transition::scale(0.82).combined(rune::Transition::opacity()).springs(rune::SpringPair::new(rune::Spring::new(0.2, 0.18), rune::Spring::new(0.12, 0.0))))
        .child(el().pin(Some(7.0), Some(7.0), Some(7.0), Some(7.0)).radius(REACH).fill(t.edge).shadow(8.0, 28.0, t.shadow))
        .child(el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).shape(shape))
        .child(el().pin(Some(REACH - MIDDLE), Some(REACH - MIDDLE), None, None).size(MIDDLE * 2.0, MIDDLE * 2.0).radius(MIDDLE).fill(t.bg).center()
            .child(if named.is_some() { icon(&icons::TICK, 20.0).color(t.accent) } else { icon(&icons::CLOSE, 18.0).color(t.soft) }))
        .children(all.iter().enumerate().map(|(i, s)| {
            let a = i as f32 / n as f32 * TAU;
            let on = w.hot == Some(i);
            let (x, y) = (REACH + RING * a.sin(), REACH - RING * a.cos());
            let ink = if on { white } else { t.text };
            col().key(format!("wheel-{}", s.id)).role("button").label(s.name.replace('\n', " ")).pin(Some(x - 36.0), Some(y - 22.0), None, None).size(72.0, 44.0).gap(3.0).center()
                .child(icon(s.glyph, 20.0).color(ink).scale(if on { 1.15 } else { 1.0 }))
                .children(s.name.lines().map(|l| text(l).font(leaded(11.5, 650.0, 12.5)).color(ink)))
        }));
    Some(el().key("wheel").a11y_hidden().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(rune::Color::srgb(0x000000).alpha(if t.dark { 0.28 } else { 0.1 }))
        .transition(rune::Transition::opacity()).transition_opacity_motion(rune::Curve::tween(0.1, rune::Easing::EASE_OUT), rune::Curve::tween(0.1, rune::Easing::EASE_OUT))
        .on_pointer_move(|s: &mut App, p| s.wheel_moves(p.x, p.y))
        .on_press(|s: &mut App, tx: &mut Tx| {
            // A click is where it lands, even with no move before it.
            if let Some(p) = tx.press_point() {
                s.wheel_moves(p.window_x, p.window_y);
            }
            s.wheel_does(tx);
        })
        .on_secondary_press(|s: &mut App, _: PointerPress, _: &mut Tx| s.wheel = None)
        .child(wheel))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_way_the_pointer_goes_is_what_counts() {
        assert_eq!(toward(5.0, -8.0, 8), None);
        assert_eq!(toward(0.0, -60.0, 8), Some(0));
        assert_eq!(toward(400.0, 30.0, 8), Some(2), "far past it is still toward it");
        assert_eq!(toward(-80.0, 0.0, 8), Some(6));
        assert_eq!(toward(-10.0, -90.0, 8), Some(0), "just left of the top is the top");
        assert_eq!(toward(0.0, 90.0, 4), Some(2));
    }

    #[test]
    fn it_stays_inside_the_window() {
        assert_eq!(within((3.0, 700.0), (1200.0, 780.0)), (REACH + 8.0, 780.0 - REACH - 8.0));
        assert_eq!(within((600.0, 400.0), (1200.0, 780.0)), (600.0, 400.0));
    }
}
