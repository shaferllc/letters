//! Messages being written in windows of their own, beside the main one. Each window has the whole
//! writing page: before a window's turn its message takes the main one's place, and after it they
//! change back, so everything that works on a message works in any window.

use std::collections::HashMap;
use std::path::PathBuf;

use rune::{Cx, El, Key, KeyEvent, Pixels, SharedWindowSpec, TextEdit, Titlebar, Tx, col};

use crate::app::{App, Page};
use crate::compose::Writing;
use crate::ink::Ink;

const PREFIX: &str = "desk ";

/// What belongs to one window's message, and not to the app.
#[derive(Default)]
pub struct Desk {
    pub writing: Option<Writing>,
    ink: Option<Ink>,
    shots: HashMap<PathBuf, (Pixels, f32, f32)>,
    quick: Option<(i64, TextEdit)>,
    slash_at: usize,
    slash_off: Option<usize>,
    page: Page,
}

#[derive(Default)]
pub struct Desks {
    pub all: HashMap<String, Desk>,
    /// Whose turn it is, when it's one of these.
    now: Option<String>,
    n: usize,
}

impl App {
    fn swap_desk(&mut self, d: &mut Desk) {
        use std::mem::swap;
        swap(&mut self.writing, &mut d.writing);
        swap(&mut self.ink, &mut d.ink);
        swap(&mut self.shots, &mut d.shots);
        swap(&mut self.quick, &mut d.quick);
        swap(&mut self.slash_at, &mut d.slash_at);
        swap(&mut self.slash_off, &mut d.slash_off);
        swap(&mut self.page, &mut d.page);
    }

    /// Before a window's turn.
    pub fn enter_window(&mut self, key: Option<&str>) {
        let Some(key) = key.filter(|k| k.starts_with(PREFIX)) else { return };
        if let Some(mut d) = self.desks.all.remove(key) {
            self.swap_desk(&mut d);
            self.desks.all.insert(key.into(), d);
            self.desks.now = Some(key.into());
        }
    }

    /// After it.
    pub fn leave_window(&mut self, _: Option<&str>) {
        let Some(key) = self.desks.now.take() else { return };
        if let Some(mut d) = self.desks.all.remove(&key) {
            self.swap_desk(&mut d);
            self.desks.all.insert(key, d);
        }
    }

    /// Whether this is a window with only a message in it.
    pub fn at_desk(&self) -> bool {
        self.desks.now.is_some()
    }

    /// The window a draft is open in, if it has one.
    pub fn desk_of(&self, id: i64) -> Option<String> {
        self.desks.all.iter().find(|(k, d)| Some(*k) != self.desks.now.as_ref() && id != 0 && d.writing.as_ref().is_some_and(|w| w.draft.id == id)).map(|(k, _)| k.clone())
    }

    /// Moves the message being written to a window of its own.
    pub fn open_desk(&mut self, tx: &mut Tx) {
        if self.at_desk() {
            return;
        }
        if self.ghost || self.wanted.iter().any(|(_, w)| *w == crate::files::Want::Forward) {
            return self.say("Wait for the message to be ready first");
        }
        self.save_writing();
        let Some(writing) = self.writing.take() else { return self.say("Start a message first") };
        self.desks.n += 1;
        let key = format!("{PREFIX}{}", self.desks.n);
        let title = if writing.draft.subject.trim().is_empty() { "New Message".to_string() } else { writing.draft.subject.trim().to_string() };
        let desk = Desk { writing: Some(writing), shots: std::mem::take(&mut self.shots), page: Page::Write, ..Desk::default() };
        self.desks.all.insert(key.clone(), desk);
        self.page = Page::Read;
        self.read_drafts();
        if !cfg!(test) {
            tx.open_shared_window(
                SharedWindowSpec::new(key, title, (720.0, 640.0), view)
                    .min_size((560.0, 420.0))
                    .titlebar(Titlebar::new(crate::ui::BAR_H))
                    .poll(poll)
                    .on_key(key_in)
                    .on_close(|s: &mut App, tx| s.shut_desk(tx)),
            );
        }
        tx.focus("body", false);
    }

    /// The window went. What was in it is a draft, unless there was nothing.
    pub fn shut_desk(&mut self, tx: &mut Tx) {
        let Some(key) = self.desks.now.clone() else { return };
        self.ink = None;
        if self.writing.is_some() {
            self.stop_writing(tx);
        }
        // Back to the main window's own things, and nothing left of this one.
        self.leave_window(Some(&key));
        self.desks.all.remove(&key);
        self.read_drafts();
    }
}

pub fn view(app: &App, cx: &mut Cx<App>) -> El {
    if app.lock.on {
        return crate::lock::view(app, cx);
    }
    cx.keyboard_focus_only();
    cx.press_on_return();
    let (t, kit, hair) = crate::ui::look(app, cx);
    app.space.set(cx.window_size());
    col().w_full().h_full().fill(t.bg).child(crate::pages::write(app, &t, &kit, hair))
}

fn poll(s: &mut App, _: f64, tx: &mut Tx) -> bool {
    if s.writing.is_none() {
        // It was sent or thrown away.
        tx.close_window();
    } else {
        s.save_writing();
    }
    false
}

fn key_in(s: &mut App, e: &KeyEvent, tx: &mut Tx) -> bool {
    if s.lock.on {
        return true;
    }
    if e.key == Key::Escape && s.ink.take().is_some() {
        return true;
    }
    if s.slash_key(&e.key, tx) {
        return true;
    }
    if e.key == Key::Escape {
        tx.close_window();
        return true;
    }
    false
}
