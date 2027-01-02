//! Two fingers across a row: a short way shows what can be done, and a long way does the first.

use rune::{GesturePhase, Tx, WheelEvent};

use crate::app::App;
use crate::store::Change;

/// How wide each thing to do is, and the two on a side.
pub const EACH: f32 = 76.0;
const BOTH: f32 = EACH * 2.0;
/// How far across shows them, and how far does the outer one.
const SHOWS: f32 = 44.0;
const DOES: f32 = 215.0;
/// How far down the list is pulled to look for mail.
pub const PULL: f32 = 150.0;

/// The row moved aside, and how far: right is positive.
#[derive(Clone, Debug, PartialEq)]
pub struct Slide {
    pub key: String,
    pub x: f32,
    /// Whether the fingers are still on it.
    held: bool,
}

impl Slide {
    #[cfg(any(test, debug_assertions))]
    pub fn at(key: &str, x: f32) -> Self {
        Self { key: key.into(), x, held: false }
    }

    /// Whether letting go now does the outer thing.
    pub fn far(&self) -> bool {
        self.x.abs() > DOES
    }
}

impl App {
    /// Follows the fingers. False leaves the movement to the list, which scrolls.
    pub fn slide_row(&mut self, key: &str, e: WheelEvent, tx: &mut Tx) -> bool {
        let wide = crate::ui::list_w(self);
        // A mouse wheel has no fingers to let go.
        if e.touch || !e.precise || self.shelf == crate::app::Shelf::Junk {
            return false;
        }
        if self.pull_down(&e, tx) {
            return true;
        }
        let mine = self.slide.as_ref().is_some_and(|s| s.key == key);
        if e.momentum {
            return mine;
        }
        if mine && self.slide.as_ref().is_some_and(|s| s.held) {
            if e.phase == GesturePhase::Ended {
                self.let_go(e.cancelled, tx);
            } else if let Some(s) = &mut self.slide {
                s.x = (s.x + e.dx).clamp(-wide, wide);
                self.slid.snap([s.x, 0.0]);
            }
            return true;
        }
        if e.dx == 0.0 && e.dy == 0.0 {
            return false;
        }
        if e.dx.abs() <= e.dy.abs() {
            self.slide_back();
            return false;
        }
        let Some(thread) = self.rows.iter().find(|r| r.key == key).map(|r| r.thread) else { return false };
        if !self.mail.iter().any(|m| m.thread == thread) {
            return false;
        }
        let from = if mine { self.slide.as_ref().map_or(0.0, |s| s.x) } else { 0.0 };
        self.slide = Some(Slide { key: key.into(), x: from + e.dx, held: true });
        self.slid.snap([from + e.dx, 0.0]);
        true
    }

    /// Follows a pull past the top of the list, and looks for mail when it's let go far enough.
    fn pull_down(&mut self, e: &WheelEvent, tx: &mut Tx) -> bool {
        if e.phase == GesturePhase::Ended || e.momentum {
            let far = self.pull >= PULL && !e.cancelled;
            let was = std::mem::take(&mut self.pull) > 0.0;
            if was && far {
                self.command("check", tx);
            }
            return was;
        }
        if self.is_aslide() || (self.pull == 0.0 && (e.dy <= 0.0 || e.dx.abs() >= e.dy || self.scrolled.get() > 0.5)) {
            return false;
        }
        self.pull = (self.pull + e.dy).max(0.0);
        self.pull > 0.0
    }

    fn let_go(&mut self, cancelled: bool, tx: &mut Tx) {
        let Some(s) = &mut self.slide else { return };
        s.held = false;
        let x = s.x;
        if cancelled || x.abs() < SHOWS {
            self.slide_back();
        } else if s.far() {
            if let Some(what) = self.long_swipe(x > 0.0) {
                self.slide_does(&what, tx);
            } else if let Some(s) = &mut self.slide {
                s.x = BOTH.copysign(x);
                self.slid.set([s.x, 0.0]);
            }
        } else {
            s.x = BOTH.copysign(x);
            self.slid.set([s.x, 0.0]);
        }
    }

    /// What a long swipe does, if anything.
    pub fn long_swipe(&self, right: bool) -> Option<String> {
        let what = if right { &self.prefs.right } else { &self.prefs.left };
        (what != "nothing").then(|| what.clone())
    }

    /// The two things a swipe shows on one side, the outer one first.
    pub fn slides(&self, right: bool) -> (&str, &str) {
        let long = if right { self.prefs.right.as_str() } else { self.prefs.left.as_str() };
        let usual = if right { ["archive", "mark"] } else { ["delete", "snooze"] };
        let outer = if long == "nothing" { usual[0] } else { long };
        (outer, usual.into_iter().find(|u| *u != outer).unwrap_or("mark"))
    }

    /// Whether a row is standing aside.
    pub fn is_aslide(&self) -> bool {
        self.slide.as_ref().is_some_and(|s| s.x != 0.0)
    }

    pub fn slide_back(&mut self) {
        if let Some(s) = &mut self.slide {
            s.x = 0.0;
            s.held = false;
            self.slid.set([0.0, 0.0]);
        }
    }

    pub fn slide_does(&mut self, what: &str, tx: &mut Tx) {
        let Some(key) = self.slide.as_ref().map(|s| s.key.clone()) else { return };
        let Some(r) = self.rows.iter().find(|r| r.key == key) else { return };
        let (threads, unread) = ([r.thread], r.unread);
        match what {
            "archive" => self.go(&threads, Change::Archive, tx),
            "delete" => self.go(&threads, Change::Trash, tx),
            "snooze" => {
                tx.popup_menu(crate::pages::snooze_menu(), "slide-snooze", move |s: &mut App, picked, tx| {
                    s.slide_back();
                    if let Some(at) = picked.and_then(crate::pages::time_picked) {
                        s.snooze_all(&threads, Some(at), tx);
                    }
                });
                return;
            }
            _ => self.mark(&threads, unread),
        }
        self.slide_back();
    }
}
