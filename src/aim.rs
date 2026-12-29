//! Pointing at a conversation in the list, so a key acts on it without opening it first.

use rune::{Key, KeyEvent, Tx};

use crate::app::{App, Shelf};
use crate::store::Change;
use crate::{pages, ui};

/// Where the mouse is over the list, and whether it's the mouse that was used last.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Aim {
    over: Option<i64>,
    /// Moving through the list by keys scrolls rows under a mouse that's only resting there.
    mouse: bool,
}

impl App {
    /// The conversation being pointed at.
    pub fn aimed(&self) -> Option<i64> {
        self.aim.over.filter(|t| self.prefs.points && self.aim.mouse && self.picked.is_empty() && self.rows.iter().any(|r| r.thread == *t))
    }

    pub fn point(&mut self, thread: i64) {
        self.aim = Aim { over: Some(thread), mouse: true };
    }

    /// A row came under the mouse, or left it, which can happen with the mouse at rest.
    pub fn point_change(&mut self, thread: i64, over: bool) {
        if over {
            self.aim.over = Some(thread);
        } else if self.aim.over == Some(thread) {
            self.aim.over = None;
        }
    }

    pub fn stop_pointing(&mut self) {
        self.aim.mouse = false;
    }

    /// Does what a key says to the conversation being pointed at.
    pub fn aim_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(t) = self.aimed() else { return false };
        let what = match &e.key {
            Key::Backspace | Key::Delete => "delete",
            Key::Enter => "open",
            Key::Text(k) => match k.as_str() {
                "e" => "archive",
                "#" => "delete",
                "s" => "snooze",
                "u" => "mark",
                "!" => "junk",
                "x" => "pick",
                "r" => "reply",
                "a" => "reply-all",
                "f" => "forward",
                "o" => "web",
                _ => return false,
            },
            _ => return false,
        };
        self.aim_does(t, what, tx);
        true
    }

    pub fn aim_does(&mut self, thread: i64, what: &str, tx: &mut Tx) {
        let at = self.rows.iter().position(|r| r.thread == thread);
        self.aim_did(thread, what, tx);
        // The next one slides under the mouse, which hasn't moved to say so.
        if self.rows.iter().all(|r| r.thread != thread) {
            self.aim.over = at.and_then(|i| self.rows.get(i)).map(|r| r.thread);
        }
    }

    fn aim_did(&mut self, thread: i64, what: &str, tx: &mut Tx) {
        match what {
            "archive" => self.archive(&[thread], tx),
            "delete" => self.go(&[thread], Change::Trash, tx),
            "mark" => {
                let unread = self.rows.iter().any(|r| r.thread == thread && r.unread);
                self.mark(&[thread], unread);
            }
            "junk" if self.shelf == Shelf::Junk => self.rescue(&[thread]),
            "junk" => self.report_spam(&[thread], tx),
            "snooze" if self.shelf != Shelf::Junk => ui::snooze_from(self, thread, tx),
            "snooze" => {}
            "pick" => {
                if let Some(r) = self.rows.iter().find(|r| r.thread == thread) {
                    self.picked.insert(r.key.clone());
                }
            }
            "open" => self.show(thread, tx),
            other => {
                self.show(thread, tx);
                self.command(other, tx);
            }
        }
    }
}

/// What the row being pointed at offers: the action, its name, and its key.
pub fn offers(app: &App) -> &'static [(&'static str, &'static str, &'static str)] {
    if app.shelf == Shelf::Junk {
        &[("junk", "Not Junk", "!"), ("delete", "Delete", "⌫")]
    } else {
        &[("archive", "Archive", "E"), ("delete", "Delete", "⌫"), ("snooze", "Snooze", "S"), ("mark", "Read or Unread", "U")]
    }
}

pub fn snoozes(picked: Option<&str>) -> Option<i64> {
    picked.and_then(pages::time_picked)
}
