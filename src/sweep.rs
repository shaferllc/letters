//! One message at a time, with one key for each: a two-minute sweep of the inbox, or straight
//! through what's new. The list never shows, so there's nothing to pick from.

use rune::{El, Key, KeyEvent, Tx, col, el, row, text};

use crate::app::{App, Page, now, plural};
use crate::home::wide;
use crate::pages::{button, soft};
use crate::piles::Pile;
use crate::store::{Change, Mail};
use crate::theme::{Theme, font, icons};

/// How long a sweep lasts, in seconds.
pub const LASTS: f64 = 120.0;

/// What can be done: the word for it, its name and its key.
pub const WAYS: [(&str, &str, &str); 5] = [("archive", "Archive", "E"), ("delete", "Delete", "⌫"), ("later", "Reply Later", "Q"), ("aside", "Set Aside", "D"), ("keep", "Keep", "K")];

#[derive(Clone, Debug, Default)]
pub struct Sweep {
    /// Conversations to go through, and how far it has got.
    pub threads: Vec<i64>,
    pub at: usize,
    pub did: Vec<(&'static str, i64, Option<i64>, u64)>,
    /// Whether there's a clock, and when it runs out once it has started.
    pub timed: bool,
    pub ends: Option<f64>,
    /// Whole seconds left, for showing.
    pub left: i64,
    pub over: bool,
}

/// About how much a message asks for: a glance, a few minutes, or sitting down.
pub fn effort(bulk: bool, body: &str, files: bool) -> i64 {
    let own = crate::thread::parted(body).0;
    let (long, asks) = (own.split_whitespace().take(400).count(), own.matches('?').count());
    if bulk && long < 250 {
        return 0;
    }
    if long > 220 || asks >= 3 || (files && asks > 0) {
        return 2;
    }
    if long > 60 || asks > 0 || files { 1 } else { 0 }
}

impl App {
    /// Starts on the inbox, or only on what hasn't been read.
    pub fn start_sweep(&mut self, timed: bool, tx: &mut Tx) {
        let now = now();
        let mut all: Vec<&Mail> = self.mail.iter().filter(|m| !self.is_aside(m, now) && !self.is_mine(&m.account, &m.address) && (timed || !m.seen)).collect();
        // The quickest first against the clock, and otherwise in the order they came.
        all.sort_by_key(|m| (if timed { effort(m.bulk, &m.snippet, false) } else { 0 }, std::cmp::Reverse(m.received)));
        let mut threads: Vec<i64> = Vec::new();
        for m in all {
            if !threads.contains(&m.thread) {
                threads.push(m.thread);
            }
        }
        if threads.is_empty() {
            return self.say(if timed { "The inbox is empty" } else { "Nothing new to go through" });
        }
        self.turn_to(Page::Sweep, tx);
        self.stop_pointing();
        self.sweep = Sweep { threads, timed, left: LASTS as i64, ..Sweep::default() };
        self.sweep_seen();
    }

    /// The newest thing someone else said in the conversation being decided on.
    pub fn sweep_mail(&self) -> Option<&Mail> {
        let t = self.sweep.threads.get(self.sweep.at).filter(|_| !self.sweep.over)?;
        self.mail.iter().filter(|m| m.thread == *t).max_by_key(|m| (!self.is_mine(&m.account, &m.address), m.received))
    }

    /// What's shown has been read.
    fn sweep_seen(&mut self) {
        let Some(t) = self.sweep_mail().map(|m| m.thread) else { return };
        let ids: Vec<i64> = self.mail.iter().filter(|m| m.thread == t && !m.seen).map(|m| m.id).collect();
        if self.prefs.marks_read && !ids.is_empty() {
            self.change(&ids, Change::Read);
            self.refresh();
        }
    }

    pub fn sweep_does(&mut self, what: &'static str, tx: &mut Tx) {
        let Some(t) = self.sweep_mail().map(|m| m.thread) else { return };
        let ids: Vec<i64> = self.mail.iter().filter(|m| m.thread == t).map(|m| m.id).collect();
        let (mut logged, since) = (None, self.deed_mark());
        match what {
            "archive" | "delete" => {
                self.put(ids, if what == "archive" { Change::Archive } else { Change::Trash }, "You");
                logged = self.undo.last().map(|s| s.logged);
                self.refresh();
            }
            "later" | "aside" => {
                self.to_pile(&[t], if what == "later" { Pile::Later } else { Pile::Aside }, tx);
                self.notice = None;
            }
            _ => {}
        }
        self.sweep.did.push((what, t, logged, since));
        self.sweep.at += 1;
        self.sweep_on(tx);
    }

    /// Goes to the next one that's still here.
    fn sweep_on(&mut self, tx: &mut Tx) {
        while self.sweep.at < self.sweep.threads.len() && self.sweep_mail().is_none() {
            self.sweep.at += 1;
        }
        if self.sweep.at >= self.sweep.threads.len() {
            self.sweep.over = true;
        }
        tx.scroll_to_instant("page", 0.0, 0.0);
        self.sweep_seen();
    }

    pub fn sweep_back(&mut self, tx: &mut Tx) {
        let Some((what, t, logged, since)) = self.sweep.did.pop() else { return };
        if let Some(n) = logged {
            self.activity = self.store.logged().unwrap_or_default();
            self.undo_logged(n);
        }
        if matches!(what, "later" | "aside") {
            self.to_pile(&[t], if what == "later" { Pile::Later } else { Pile::Aside }, tx);
        }
        self.forget_deeds(since);
        self.notice = None;
        self.sweep.over = false;
        self.sweep.at = self.sweep.threads.iter().position(|x| *x == t).unwrap_or(self.sweep.at);
    }

    /// Two more minutes on what's left.
    pub fn sweep_more(&mut self) {
        self.sweep.over = false;
        self.sweep.ends = None;
        self.sweep.left = LASTS as i64;
        self.sweep_seen();
    }

    pub fn sweep_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        let what = match &e.key {
            Key::Escape => {
                if self.sweep.over { self.open_today(tx) } else { self.sweep.over = true }
                return true;
            }
            Key::Enter => {
                if let Some(t) = self.sweep_mail().map(|m| m.thread) {
                    self.show(t, tx);
                }
                return true;
            }
            Key::Backspace | Key::Delete => "delete",
            Key::Right | Key::Down => "keep",
            Key::Left => {
                self.sweep_back(tx);
                return true;
            }
            Key::Text(k) => match k.as_str() {
                "e" => "archive",
                "#" => "delete",
                "q" => "later",
                "d" => "aside",
                "k" | "j" | " " => "keep",
                "z" => {
                    self.sweep_back(tx);
                    return true;
                }
                _ => return false,
            },
            _ => return false,
        };
        self.sweep_does(what, tx);
        true
    }

    /// Counts the clock down while a sweep is on.
    pub fn poll_sweep(&mut self, clock: f64, tx: &mut Tx) -> bool {
        if self.page != Page::Sweep || !self.sweep.timed || self.sweep.over {
            return false;
        }
        let ends = *self.sweep.ends.get_or_insert(clock + LASTS);
        let left = (ends - clock).max(0.0).ceil() as i64;
        tx.wake_at((clock + 1.0).min(ends));
        if clock >= ends {
            self.sweep.over = true;
            return true;
        }
        std::mem::replace(&mut self.sweep.left, left) != left
    }

    /// What it came to.
    pub fn sweep_told(&self) -> String {
        let n = |what: &str| self.sweep.did.iter().filter(|(w, ..)| *w == what).count();
        let all: Vec<String> = [("archive", "archived"), ("delete", "deleted"), ("later", "to answer later"), ("aside", "set aside"), ("keep", "kept")].iter()
            .filter(|(w, _)| n(w) > 0).map(|(w, said)| format!("{} {said}", n(w))).collect();
        if all.is_empty() { "Everything stayed where it was".into() } else { all.join(", ") }
    }
}

pub fn page(app: &App, t: &Theme, kit: &rune_kit::Kit, _: f32) -> El {
    let s = &app.sweep;
    let Some(m) = app.sweep_mail() else {
        let left = s.threads.len().saturating_sub(s.at);
        let body = col().w_full().items_center().pt(110.0).gap(14.0)
            .child(crate::lively::picture(app, t, &icons::TICK))
            .child(text(plural(s.did.len(), "message")).key("sweep-over").font(font(30.0, 700.0)).color(t.text))
            .child(text(app.sweep_told()).font(font(14.0, 400.0)).color(t.soft))
            .children((left > 0).then(|| text(format!("{left} left")).font(font(14.0, 400.0)).color(t.soft)))
            .child(row().gap(8.0).mt(8.0)
                .children((!s.did.is_empty()).then(|| button(t, "sweep-back", "Undo the Last One (Z)", false).on_press(|s: &mut App, tx: &mut Tx| s.sweep_back(tx))))
                .children((left > 0).then(|| button(t, "sweep-more", if s.timed { "Two More Minutes" } else { "Go On" }, false).on_press(|s: &mut App| s.sweep_more())))
                .child(button(t, "sweep-done", "Done", true).on_press(|s: &mut App, tx: &mut Tx| s.open_today(tx))));
        return wide(t, kit, "page", body, 620.0);
    };
    let far = if s.timed { s.left as f32 / LASTS as f32 } else { s.at as f32 / s.threads.len().max(1) as f32 };
    let said = if s.timed { format!("{}:{:02}", s.left / 60, s.left % 60) } else { format!("{} of {}", s.at + 1, s.threads.len()) };
    let hurry = s.timed && s.left <= 15;
    let bar = row().w_full().gap(14.0).items_center()
        .child(row().grow(1.0).h(6.0).radius(3.0).clip_rounded(3.0).fill(t.field).child(el().h_full().w_frac(far).radius(3.0).fill(if hurry { t.danger } else { t.accent })))
        .child(text(said).font(font(15.0, 700.0)).color(if hurry { t.danger } else { t.text }))
        .child(button(t, "sweep-stop", "Stop (Esc)", false).on_press(|s: &mut App| s.sweep.over = true));
    let ways = row().w_full().gap(8.0).mt(4.0).children(WAYS.iter().map(|(id, name, key)| {
        let id = *id;
        row().key(format!("sweep-{id}")).role("button").label(*name).focusable(true).grow(1.0).flex_basis(0.0).min_w(0.0).h(44.0).gap(8.0).center().radius(10.0).fill(t.field).hover(t.hover).press(t.press)
            .child(text(*key).font(font(12.0, 700.0)).color(t.accent))
            .child(text(*name).font(font(13.0, 650.0)).color(t.text).truncate())
            .on_press(move |s: &mut App, tx: &mut Tx| s.sweep_does(id, tx))
    }));
    let body = app.store.body(m.id).ok().flatten().map(|(b, _)| b).unwrap_or_default();
    let page = col().w_full().gap(12.0).child(bar).child(ways)
        .child(row().w_full().gap(12.0).items_center().mt(14.0)
            .child(crate::ui::avatar(app, &m.address, &m.name, m.bulk, 40.0))
            .child(col().grow(1.0).min_w(0.0).gap(2.0)
                .child(text(if m.subject.is_empty() { "No subject".to_string() } else { m.subject.clone() }).key("sweep-subject").font(font(19.0, 700.0)).color(t.text).wrap().w_full())
                .child(text(format!("{} · {}", m.name, crate::ui::when(m.received))).font(font(13.0, 400.0)).color(t.soft).truncate().w_full())))
        .child(crate::reading::body(app, t, m.bulk, &body))
        .child(soft(t, "Return opens it in full. Z goes back one."));
    wide(t, kit, "page", page, 760.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effort_goes_by_what_is_asked_and_how_long_it_is() {
        assert_eq!(effort(true, "Your receipt from Stackyard. Total $12.", false), 0);
        assert_eq!(effort(false, "Thanks, got it.", false), 0);
        assert_eq!(effort(false, "Can you do Thursday?", false), 1);
        assert_eq!(effort(false, "Can you look over the contract?", true), 2);
        assert_eq!(effort(false, &"word ".repeat(300), false), 2);
    }
}
